use crate::model::*;
use std::{collections::{BTreeMap,BTreeSet}, fs::{self,OpenOptions},io::Write,path::{Path,PathBuf}};
type Result<T>=std::result::Result<T,String>;
pub fn atomic(path:&Path,bytes:&[u8])->Result<()>{
    write_atomic(path,bytes,false).map_err(|e|e.to_string())
}
fn write_atomic(path:&Path,bytes:&[u8],new_only:bool)->std::io::Result<()>{
    let parent=path.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if !parent.is_dir(){return Err(std::io::Error::other("The destination folder does not exist."))}
    let file=path.file_name().ok_or_else(||std::io::Error::other("Choose a file name."))?.to_string_lossy();
    let mut pair=None;
    for index in 0..60{let tmp=parent.join(format!(".{file}.{}.{}.part",std::process::id(),index));
        match OpenOptions::new().write(true).create_new(true).open(&tmp){Ok(f)=>{pair=Some((tmp,f));break},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(e)}}
    let (tmp,mut f)=pair.ok_or_else(||std::io::Error::other("Could not create a temporary save file."))?;
    let result=(||{
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // Link, rather than a check followed by rename, makes concurrent version saves exclusive.
        if new_only {fs::hard_link(&tmp,path)} else {fs::rename(&tmp,path)}
    })();
    if new_only || result.is_err(){let _=fs::remove_file(&tmp);}
    result
}

pub fn save_version(base:&Path,show:&Show)->Result<(PathBuf,Show)>{
    let bytes=show_bytes(show,SHOW_LIMIT)?;
    let name=base.file_stem().unwrap_or_default().to_string_lossy();
    let stem=name.rsplit_once(" - v").filter(|(_,v)|v.len()>=2 && v.bytes().all(|b|b.is_ascii_digit())).map_or(name.as_ref(),|(s,_)|s);
    for n in 2..=9999 {
        let path=base.with_file_name(format!("{stem} - v{n:02}.lumora"));
        if path==base || path.exists(){continue;}
        match write_atomic(&path,&bytes,true) {
            Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(format!("Cannot write a separate show version. {e}")),
            Ok(())=> {
                let (loaded,_)=open(&path).map_err(|e|format!("Cannot verify {}. {e}",path.display()))?;
                return Ok((path,loaded))
            }
        }
    }
    Err("No unused version name available.".into())
}
const SHOW_LIMIT: usize = 96 * 1024 * 1024;
fn show_bytes(s: &Show, limit:usize) -> Result<Vec<u8>> {
    validate(s)?;
    for p in &s.profiles { p.validate_startup_safety()?; }
    let mut bytes = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
    if bytes.len() >= limit {
        // A large, multi-lane show may fit the reader's size limit without indentation.
        bytes.clear();
        serde_json::to_writer(&mut bytes,s).map_err(|e|e.to_string())?;
        if bytes.len() >= limit {return Err("The show exceeds the 96 MB file limit.".into());}
    }
    bytes.push(b'\n');
    Ok(bytes)
}
pub fn save(path:&Path,s:&Show)->Result<()>{atomic(path,&show_bytes(s,SHOW_LIMIT)?)}
pub fn open(path:&Path)->Result<(Show,Option<Vec<String>> )>{
    if fs::metadata(path).map_err(|e|e.to_string())?.len()>SHOW_LIMIT as u64{return Err("The show exceeds the 96 MB file limit.".into())}
    let bytes=fs::read(path).map_err(|e|e.to_string())?;let value:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    let original=value["fixtures"].is_array() && value["scenes"].is_array() &&
        (value["version"].as_u64()==Some(2) || value["version"].as_u64()==Some(1) && (value["cues"].is_object()||value["fixtures"].as_array().is_some_and(|f|f.iter().any(|v|v["profileId"].is_string()))));
    if original {let (show,notes)=crate::legacy::import(&value,path)?;return Ok((show,Some(notes)))}
    if value.get("version").and_then(|v|v.as_u64())!=Some(1)||!value.get("fixtures").is_some_and(|v|v.is_array())||!value.get("stage").is_some_and(|v|v.is_object()){return Err("Choose a Lumora show. Use Import for a fixture profile, patch or 3D model.".into())}
    let mut s:Show=serde_json::from_value(value).map_err(|e|e.to_string())?;validate(&s)?;crate::catalog::restore_beam_modes(&mut s);Ok((s,None))
}
pub fn validate(s:&Show)->Result<()>{
    if s.version!=1||s.profiles.is_empty()||s.profiles.len()>12000||s.fixtures.len()>8192||s.scenes.len()>8192||s.presets.len()>2048||s.tracks.is_empty()||s.tracks.len()>16||s.pages.is_empty()||s.pages.len()>20||s.stage.objects.len()>300{return Err("Invalid show size, version or scene pages.".into())}
    for p in &s.profiles{
        p.physics.validate()?;
        p.validate_axes()?;
        p.validate_extensions()?;
        if p.mode_masters.iter().any(|&[ch,a,b,ctrl,c,d]|ch as usize>=p.channels.len() || ctrl as usize>=p.channels.len() || a>b || b>255 || c>d || d>255){
            return Err("Invalid ModeMaster range.".into())
        }
    }
    let g=&s.stage;if !(2.0..=60.).contains(&g.width)||!(2.0..=40.).contains(&g.depth)||!(0.0..=3.).contains(&g.height)||!(2.0..=20.).contains(&g.rig)||!(0.0..=1.).contains(&g.haze)||!(-2.0..=2.).contains(&g.exposure)||!(0.0..=1.5).contains(&g.haze_turbulence)||!(0.0..=3.).contains(&g.beam_visibility)||!(0.0..=1.).contains(&g.work_light)||!(0.0..=1.5).contains(&g.bloom)||!(0.0..=1.).contains(&g.floor_gloss)||!(0.0..=1.5).contains(&g.lens_flare)||!(20.0..=400.).contains(&s.bpm)||![24,25,30].contains(&s.fps)||!(0.0..=1.).contains(&s.master){return Err("Stage dimensions or playback settings are out of range.".into())}
    if s.profiles.iter().any(|p|p.channels.is_empty()||p.channels.len()>512||p.pan<=0.||p.tilt<=0.){return Err("A fixture profile has invalid channels or travel.".into())}
    let mut ids=BTreeSet::new();let mut slots=BTreeMap::new();let mut lamps=BTreeSet::new();
    for f in &s.fixtures{let p=s.profiles.get(f.profile).ok_or("A fixture refers to a missing profile.")?;
        let unpatched=f.is_unpatched();
        if f.id==0||!ids.insert(f.id)||((f.universe==0)!=(f.address==0))||(!unpatched&&(f.universe>63999||f.address as usize+p.channels.len()>513))||!f.pos.finite()||!f.rot.finite(){return Err(format!("Invalid patch for {}.",f.name))}
        if f.channels.keys().any(|i|*i>=p.channels.len()){return Err("Invalid channel override.".into())}
        lamps.insert(f.id);
        if !unpatched{
            for a in 0..p.channels.len(){
                let key=(f.universe,f.address as usize+a);
                let val=(f.profile,f.address);
                if let Some(&existing)=slots.get(&key){
                    if existing!=val{return Err(format!("Channel overlap in universe {}.",f.universe))}
                }else{slots.insert(key,val);}
            }
        }
    }
    for o in &g.objects{if o.id==0||!ids.insert(o.id)||!o.pos.finite()||!o.size.finite()||o.size.x<=0.||o.size.y<=0.||o.size.z<=0.||!o.rot.finite()||o.triangles.len()>100000||!o.surface.valid(){return Err("Invalid scenery geometry.".into())}}
    let mut scene_ids=BTreeSet::new();
    for sc in &s.scenes{if sc.id==0||!ids.insert(sc.id)||sc.page>=s.pages.len()||sc.looks.keys().any(|id|!lamps.contains(id))||sc.fade<0.||!(0.0..=1.).contains(&sc.level)||sc.chase.mode>3||sc.chase.steps.len()>128||!(0.05..=120.).contains(&sc.chase.seconds)||!(0.25..=16.).contains(&sc.chase.beats)||!(0.0..=1.).contains(&sc.chase.crossfade)||sc.chase.steps.iter().any(|st|!(0.5..=4.).contains(&st.length)||st.looks.keys().any(|id|!lamps.contains(id))){return Err("A scene contains invalid references or timing.".into())}scene_ids.insert(sc.id);}
    for pr in &s.presets{if pr.id==0||!ids.insert(pr.id)||pr.looks.keys().any(|id|!lamps.contains(id)){return Err("A preset contains invalid references.".into())}}
    if s.programmer.keys().any(|id|!lamps.contains(id))||s.groups.iter().any(|g|!(0.0..=1.).contains(&g.level)||g.fixtures.iter().any(|id|!lamps.contains(id)))||s.cues.iter().any(|c|(c.action==CueAction::Look&&!scene_ids.contains(&c.scene))||c.haze.is_some_and(|x|!(0.0..=1.).contains(&x))||c.track>=s.tracks.len()||c.at<0.||c.fade<0.||!c.out_fade.is_none_or(|v|v>=0.)||c.delay<0.||c.hold<0.){return Err("A cue, group or programmer entry has an invalid reference.".into())}
    let mut slot_ids=BTreeSet::new();
    for slot in &s.media_slots {
        if !slot_ids.insert(slot.id) || slot.cues.iter().any(|c| c.track>=s.tracks.len() ||
            (c.action==CueAction::Look && !scene_ids.contains(&c.scene)) ||
            c.at<0. || c.delay<0. || c.fade<0. || c.hold<0.) {
            return Err(format!("Invalid cue or duplicate media ID in {}.",slot.name));
        }
    }
    if s.active_media_slot.is_some_and(|id|!slot_ids.contains(&id)){return Err("Active media is missing.".into());}
    if s.next_id<=*ids.last().unwrap_or(&0)||s.next_id==u32::MAX{return Err("Invalid project ID counter.".into())}
    let p=&s.pixels;if p.cols==0||p.rows==0||p.cols>64||p.rows>64||p.image_w.checked_mul(p.image_h)!=Some(p.image.len())||p.image.len()>512*512{return Err("Invalid pixel map.".into())}
    if s.layouts.len()>32||s.layouts.iter().any(|l|l.positions.values().any(|p|!p[0].is_finite()||!p[1].is_finite())){return Err("Invalid 2D layout.".into())}
    Ok(())
}
fn csv_field(value:&str)->String{format!("\"{}\"",value.replace('"',"\"\""))}
pub fn csv(s:&Show)->String{let mut out=String::from("Name,Profile,Kind,Universe,Address,X,Y,Z,RotationX,RotationY,RotationZ,Channels\n");
    for f in &s.fixtures{let p=&s.profiles[f.profile];out.push_str(&format!("{},{},{},{},{},{},{},{},{},{},{},{}\n",csv_field(&f.name),csv_field(&p.name),csv_field(&p.kind),f.universe,f.address,f.pos.x,f.pos.y,f.pos.z,f.rot.x,f.rot.y,f.rot.z,csv_field(&p.channels.join(" "))));}out}
pub fn report(s:&Show)->String{let mut out=format!("{}\nGenerated with Lumora by {}\n\nStage   {} × {} m\nDeck    {} m\nRig     {} m\n\nPATCH\n\n",s.name,env!("CARGO_PKG_AUTHORS"),s.stage.width,s.stage.depth,s.stage.height,s.stage.rig);
    for f in &s.fixtures{out+=&format!("U{} / {:03}    {}    {}\n",f.universe,f.address,f.name,s.profiles[f.profile].name)}
    out+="\nEQUIPMENT\n\n";let mut counts=std::collections::BTreeMap::new();
    for o in &s.stage.objects{
        let label=if o.surface.led_shape!=crate::stage_tools::LedShape::Rectangle{format!("{} ({})",o.kind,o.surface.led_shape.label())}else{o.kind.clone()};
        *counts.entry(format!("{label}  {:.2} × {:.2} × {:.2} m",o.size.x,o.size.y,o.size.z)).or_insert(0)+=1;
        if let Some(g)=o.surface.led{let [w,h]=g.resolution();*counts.entry(format!("LED cabinet {} mm · P{} · {} ({w} × {h} px)",crate::stage_tools::CABINETS[g.module].0,g.pitch,o.name)).or_insert(0)+=g.cols as i32*g.rows as i32;}}
    for (k,n) in counts{out+=&format!("{n:>3}    {k}\n")}out+="\nCUES\n\n";for (i,c) in s.cues.iter().enumerate(){out+=&format!("{:02}    {}    {}    fade {:.2} s\n",i+1,tc(c.at,s.fps),c.name,c.fade)}out}
pub fn import_mesh(path:&Path)->Result<Object>{
    if fs::metadata(path).map_err(|e|e.to_string())?.len()>20_000_000{return Err("The mesh is too large.".into())}
    let text=fs::read_to_string(path).map_err(|e|e.to_string())?;let mut verts:Vec<V>=vec![];let mut tris=vec![];
    for line in text.lines(){let mut w=line.split('#').next().unwrap_or("").split_whitespace();match w.next(){Some("v")=>{
        let mut next=||w.next().and_then(|i|i.parse::<f32>().ok()).ok_or("Invalid vertex.");let p=v(next()?,next()?,next()?);if !p.finite(){return Err("Invalid mesh coordinate.".into())}verts.push(p);}
        Some("f")=>{let face=w.map(|s|{let i=s.split('/').next()?.parse::<isize>().ok()?;let j=if i>0{i-1}else{verts.len() as isize+i};if j<0{return None}verts.get(j as usize).copied()}).collect::<Option<Vec<_>>>().ok_or("Invalid mesh face.")?;
            if face.len()>=3{for i in 1..face.len()-1{if tris.len()>=100000{return Err("The mesh exceeds 100,000 triangles.".into())}tris.push([face[0],face[i],face[i+1]])}}}
        _=>{}}}
    let mut mesh=mesh_object(path.file_stem().unwrap_or_default().to_string_lossy().into(),tris)?;
    mesh.pos=v(0.,mesh.size.y*0.5,0.);
    Ok(mesh)
}
fn mesh_object(name:String,mut tris:Vec<[V;3]>)->Result<Object>{
    if tris.is_empty() || tris.len()>100000 || tris.iter().flatten().any(|p|!p.finite()){return Err("Missing or invalid mesh faces.".into())}
    let (mut lo,mut hi)=(tris[0][0],tris[0][0]);for p in tris.iter().flatten(){lo=v(lo.x.min(p.x),lo.y.min(p.y),lo.z.min(p.z));hi=v(hi.x.max(p.x),hi.y.max(p.y),hi.z.max(p.z));}
    let size=v((hi.x-lo.x).max(0.01),(hi.y-lo.y).max(0.01),(hi.z-lo.z).max(0.01));let center=(lo+hi)*0.5;
    for p in tris.iter_mut().flatten(){let d=*p-center;*p=v(d.x/size.x,d.y/size.y,d.z/size.z)}
    Ok(Object{id:0,kind:"Mesh".into(),name,pos:center,rot:V::default(),size,color:[126,136,153],triangles:std::sync::Arc::new(tris),surface:Default::default(),mvr_uuid:String::new(),mvr_layer:String::new(),mvr_class:String::new()})
}
fn parse_imported_profile(raw: serde_json::Value) -> Result<Profile> {
    let opt_f32 = |key: &str| -> Option<f32> {
        raw.get(key).and_then(|v| v.as_f64()).map(|n| n as f32).filter(|n| n.is_finite())
    };
    let mut p: Profile = serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
    if p.luminous_flux_lm <= 0.0 {
        if let Some(v) = opt_f32("luminous_flux") { p.luminous_flux_lm = v; }
    }
    if p.beam_angle_deg <= 0.0 {
        if let Some(v) = opt_f32("beam_angle") { p.beam_angle_deg = v; }
    }
    if p.field_angle_deg <= 0.0 {
        if let Some(v) = opt_f32("field_angle") { p.field_angle_deg = v; }
    }
    if p.color_temp_k <= 0.0 {
        if let Some(v) = opt_f32("color_temp") { p.color_temp_k = v; }
    }
    p.pan = if p.pan.is_finite() && p.pan > 0.0 { p.pan.clamp(1.0, 1080.0) } else { 540.0 };
    p.tilt = if p.tilt.is_finite() && p.tilt > 0.0 { p.tilt.clamp(1.0, 720.0) } else { 270.0 };
    p.zoom_min_deg = if p.zoom_min_deg.is_finite() && p.zoom_min_deg > 0.0 { p.zoom_min_deg.clamp(0.5, 160.0) } else { 0.0 };
    p.zoom_max_deg = if p.zoom_max_deg.is_finite() && p.zoom_max_deg > 0.0 { p.zoom_max_deg.clamp(0.5, 160.0) } else { 0.0 };
    if p.zoom_min_deg > 0.0 && p.zoom_max_deg > 0.0 && p.zoom_min_deg > p.zoom_max_deg {
        std::mem::swap(&mut p.zoom_min_deg, &mut p.zoom_max_deg);
    }
    p.luminous_flux_lm = if p.luminous_flux_lm.is_finite() && p.luminous_flux_lm > 0.0 { p.luminous_flux_lm.clamp(10.0, 500_000.0) } else { 0.0 };
    p.beam_angle_deg = if p.beam_angle_deg.is_finite() && p.beam_angle_deg > 0.0 { p.beam_angle_deg.clamp(0.5, 160.0) } else { 0.0 };
    p.field_angle_deg = if p.field_angle_deg.is_finite() && p.field_angle_deg > 0.0 { p.field_angle_deg.clamp(0.5, 175.0) } else { 0.0 };
    if p.beam_angle_deg > 0.0 && p.field_angle_deg > 0.0 && p.field_angle_deg < p.beam_angle_deg {
        p.field_angle_deg = p.beam_angle_deg;
    }
    p.color_temp_k = if p.color_temp_k.is_finite() && p.color_temp_k > 0.0 { p.color_temp_k.clamp(1500.0, 20_000.0) } else { 0.0 };
    p.pan_speed_dps = if p.pan_speed_dps.is_finite() && p.pan_speed_dps > 0.0 { p.pan_speed_dps.clamp(10.0, 2000.0) } else { 0.0 };
    p.tilt_speed_dps = if p.tilt_speed_dps.is_finite() && p.tilt_speed_dps > 0.0 { p.tilt_speed_dps.clamp(10.0, 2000.0) } else { 0.0 };
    p.physics.validate()?;
    p.shutter.retain(|s| s.from <= s.to);
    p.gobos.retain(|g| g.from <= g.to);
    Ok(p)
}

pub fn import_patch(path:&Path,show:&mut Show)->Result<String>{
    let item=crate::interchange::read(path)?;
    let mesh_meta=if path.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case("mvr")){
        fs::read(path).ok().map(|b|extract_mvr_mesh_meta(&b)).unwrap_or_default()
    }else{Vec::new()};
    let notes:BTreeSet<_>=item.warnings.into_iter().chain(item.profiles.iter().filter_map(|p|p["warning"].as_str().map(str::to_owned))).collect();
    let mut profiles:Vec<Profile>=Vec::with_capacity(item.profiles.len()+item.raw_profiles.len());
    for raw in item.profiles {profiles.push(parse_imported_profile(raw)?);}
    for raw in &item.raw_profiles {profiles.push(crate::catalog::read_profile(raw).ok_or("Invalid fixture profile.")?);}
    let mut copy=show.clone();let mut remap=vec![];let n=item.fixtures.len();let modes=profiles.len();
    if modes==0 && item.meshes.is_empty(){return Err("No fixture modes or supported meshes were found.".into())}
    let mesh_count=item.meshes.len();
    let to_v=|pt:crate::interchange::Point|v(pt.x,pt.y,pt.z);
    for (m_idx,(name,tris)) in item.meshes.into_iter().enumerate(){
        let tris_v:Vec<[V;3]>=tris.into_iter().map(|t|[to_v(t[0]),to_v(t[1]),to_v(t[2])]).collect();
        let mut object=mesh_object(name,tris_v)?;
        object.id=copy.id();
        if let Some((uuid,layer,class))=mesh_meta.get(m_idx){
            object.mvr_uuid=uuid.clone();
            object.mvr_layer=layer.clone();
            object.mvr_class=class.clone();
        }
        copy.stage.objects.push(object);
    }
    for p in profiles{let idx=if let Some(i)=copy.profiles.iter().position(|a|*a==p){i}else{copy.profiles.push(p);copy.profiles.len()-1};remap.push(idx);}
    for (index,(name,prof,u,a,pos,rot)) in item.fixtures.into_iter().enumerate(){
        let k=*remap.get(prof).ok_or("Missing profile.")?;
        copy.patch(k,&name,u,a,1,false)?;
        let f=copy.fixtures.last_mut().unwrap();
        f.mvr_uuid=item.uuids.get(index).cloned().unwrap_or_default();
        f.fixture_id=item.fixture_ids.get(index).cloned().unwrap_or_default();
        f.mvr_layer=item.mvr_layers.get(index).cloned().unwrap_or_default();
        f.mvr_class=item.mvr_classes.get(index).cloned().unwrap_or_default();
        f.name=name;f.pos=to_v(pos);f.rot=to_v(rot);
    }
    validate(&copy)?;
    *show=copy;
    let mut report=format!("Loaded {modes} fixture modes and {n} patched fixtures.");
    if mesh_count>0{report.push_str(&format!(" Imported {mesh_count} stage meshes."));}
    for note in notes{report.push('\n');report.push_str(&note);}
    Ok(report)
}

pub fn save_gdtf(path:&Path,profile:&Profile)->Result<String>{
    let bytes=crate::gdtf_export::export_profile_gdtf(profile)?;
    crate::gdtf_export::validate_gdtf_bytes(&bytes)?;
    atomic(path,&bytes)?;
    Ok(format!("Exported GDTF to {}",path.display()))
}

pub fn save_mvr(path:&Path,show:&mut Show)->Result<String>{
    let bytes=crate::mvr_export::export_mvr(show)?;
    atomic(path,&bytes)?;
    Ok(format!("Exported MVR to {}",path.display()))
}

pub(crate) fn public_label(name: &str) -> String {
    let mut label = name.to_owned();
    for (i, old) in name.to_ascii_lowercase().rmatch_indices("cueframe") {
        label.replace_range(i..i + old.len(), "Lumora");
    }
    label
}

pub fn save_pdf_plot(path: &Path, show: &Show) -> Result<()> {
    atomic(path, &crate::pdf_plot::export_pdf(show))
}

pub fn save_hdr(path: &Path, w: usize, h: usize, rgba: &[f32]) -> Result<()> {
    let ext = path.extension().unwrap_or_default();
    let bytes = if ext.eq_ignore_ascii_case("exr") {
        crate::hdr_export::encode_exr(w, h, rgba)?
    } else if ext.eq_ignore_ascii_case("hdr") {
        crate::hdr_export::encode_hdr(w, h, rgba)?
    } else {
        return Err("Choose an .exr or .hdr file.".into());
    };
    atomic(path, &bytes)
}

#[derive(Clone,Debug,Default,PartialEq,Eq)]
pub struct MvrDiffReport{
    pub added:Vec<String>,
    pub updated:Vec<String>,
    pub unchanged:usize,
    pub missing:Vec<String>,
    pub conflicts:Vec<String>,
    pub warnings:Vec<String>,
}
impl MvrDiffReport{
    pub fn summary(&self)->String{
        let mut s=format!(
            "MVR diff re-import: +{} added, {} updated, {} missing (kept)",
            self.added.len(),self.updated.len(),self.missing.len()
        );
        if !self.conflicts.is_empty(){
            s.push_str(&format!(", {} conflict(s) moved to Unpatched",self.conflicts.len()));
        }
        s.push('.');
        s
    }
    pub fn notes(&self)->Vec<String>{
        let mut out=vec![self.summary()];
        for c in &self.conflicts{out.push(format!("[CONFLICT] {c}"));}
        for a in &self.added{out.push(format!("[ADDED] {a}"));}
        for u in &self.updated{out.push(format!("[UPDATED] {u}"));}
        for m in &self.missing{out.push(format!("[MISSING · KEPT] {m}"));}
        for w in &self.warnings{out.push(format!("[WARNING] {w}"));}
        out
    }
}

fn extract_mvr_mesh_meta(data:&[u8])->Vec<(String,String,String)>{
    let Ok(zip)=crate::zip_io::ZipArchive::from_bytes(data) else{return vec![]};
    let mut zip_map=BTreeMap::new();
    let mut scene_key=None;
    for name in zip.namelist(){
        let low=name.to_ascii_lowercase();
        if low.ends_with("generalscenedescription.xml") && scene_key.is_none(){
            scene_key=Some(name.to_owned());
        }
        zip_map.insert(low,name.to_owned());
    }
    let Some(scene_key)=scene_key else{return vec![]};
    let Ok(xml_bytes)=zip.read_capped(&scene_key,32*1024*1024) else{return vec![]};
    let Ok(root)=crate::xml_io::parse_bytes(&xml_bytes) else{return vec![]};
    fn walk(
        node:&crate::xml_io::XmlNode,
        layer:&str,
        depth:usize,
        zip_map:&BTreeMap<String,String>,
        out:&mut Vec<(String,String,String)>,
    ){
        if depth>64{return}
        let cur_layer=if node.tag=="Layer"{node.attr("name").unwrap_or(layer)}else{layer};
        if matches!(node.tag.as_str(),"SceneObject"|"Truss"|"Support"|"VideoScreen"){
            if let Some(geos)=node.child("Geometries"){
                let uuid=node.attr("uuid").unwrap_or("").trim().to_owned();
                let classing=node.child_text("Classing").or_else(||node.attr("classing")).unwrap_or("").trim().to_owned();
                for geo in &geos.children{
                    let fname=geo.attr("fileName").unwrap_or("");
                    if geo.tag=="Geometry3D" && zip_map.get(&fname.to_ascii_lowercase()).is_some_and(|k|k.to_ascii_lowercase().ends_with(".3ds")){
                        out.push((uuid.clone(),cur_layer.to_owned(),classing.clone()));
                    }
                }
            }
        }
        for ch in &node.children{
            if !matches!(ch.tag.as_str(),"Matrix"|"Addresses"|"Geometries"|"CustomCommands"){
                walk(ch,cur_layer,depth+1,zip_map,out);
            }
        }
    }
    let mut out=Vec::new();
    walk(&root,"",0,&zip_map,&mut out);
    out
}

/// P2.3 MVR Diff Re-Import: add/update by `(mvr_uuid, dmx_break)` (fixtures) and `mvr_uuid` (objects),
/// never deleting missing local items and preserving `Fixture.id` so cues, chases, presets, groups,
/// programmer looks and 2D layouts stay intact. Any kept-missing fixture whose old DMX slot is claimed
/// by a new or moved MVR fixture is moved to `Unpatched` (`universe=0, address=0`) with a conflict note.
pub fn reimport_mvr_diff(path:&Path,show:&mut Show)->Result<MvrDiffReport>{
    if fs::metadata(path).map_err(|e|e.to_string())?.len()>96*1024*1024{
        return Err("The MVR file exceeds the 96 MB limit.".into());
    }
    let bytes=fs::read(path).map_err(|e|e.to_string())?;
    let item=crate::interchange::parse_mvr(&bytes)?;
    let mesh_meta=extract_mvr_mesh_meta(&bytes);
    let mut report=MvrDiffReport::default();
    let notes:BTreeSet<String>=item.warnings.into_iter()
        .chain(item.profiles.iter().filter_map(|p|p["warning"].as_str().map(str::to_owned)))
        .collect();
    report.warnings.extend(notes);

    let mut profiles:Vec<Profile>=Vec::with_capacity(item.profiles.len()+item.raw_profiles.len());
    for raw in item.profiles{profiles.push(parse_imported_profile(raw)?);}
    for raw in &item.raw_profiles{profiles.push(crate::catalog::read_profile(raw).ok_or("Invalid fixture profile.")?);}
    if profiles.is_empty() && item.meshes.is_empty() && item.fixtures.is_empty(){
        return Err("No fixture modes, fixtures, or supported meshes were found in MVR.".into());
    }

    let mut copy=show.clone();
    let mut remap=Vec::with_capacity(profiles.len());
    for p in profiles{
        let idx=if let Some(i)=copy.profiles.iter().position(|a|*a==p){i}else{copy.profiles.push(p);copy.profiles.len()-1};
        remap.push(idx);
    }

    let orig_fixture_count=copy.fixtures.len();
    let mut existing_by_uuid_break:BTreeMap<(String,u16),usize>=BTreeMap::new();
    let mut existing_uuid_count:BTreeMap<String,usize>=BTreeMap::new();
    for (idx,f) in copy.fixtures.iter().enumerate(){
        if !f.mvr_uuid.is_empty(){
            let br=copy.profiles.get(f.profile).map_or(0,|p|p.dmx_break);
            existing_by_uuid_break.entry((f.mvr_uuid.clone(),br)).or_insert(idx);
            *existing_uuid_count.entry(f.mvr_uuid.clone()).or_insert(0)+=1;
        }
    }

    let to_v=|pt:crate::interchange::Point|v(pt.x,pt.y,pt.z);
    let mut matched_fixtures:BTreeSet<usize>=BTreeSet::new();
    let mut incoming_indices:Vec<usize>=Vec::with_capacity(item.fixtures.len());

    for (index,(name,prof,u,a,pos,rot)) in item.fixtures.into_iter().enumerate(){
        let k=*remap.get(prof).ok_or("Missing profile.")?;
        let inc_break=copy.profiles[k].dmx_break;
        let uuid=item.uuids.get(index).cloned().unwrap_or_default();
        let fid=item.fixture_ids.get(index).cloned().unwrap_or_default();
        let layer=item.mvr_layers.get(index).cloned().unwrap_or_default();
        let class=item.mvr_classes.get(index).cloned().unwrap_or_default();
        let new_pos=to_v(pos);
        let new_rot=to_v(rot);

        let hit=if !uuid.is_empty(){
            existing_by_uuid_break.get(&(uuid.clone(),inc_break)).copied().or_else(||{
                if inc_break<=1 && existing_uuid_count.get(&uuid)==Some(&1){
                    existing_by_uuid_break.get(&(uuid.clone(),1-inc_break)).copied()
                }else{None}
            })
        }else{None};

        if let Some(ex_idx)=hit{
            matched_fixtures.insert(ex_idx);
            incoming_indices.push(ex_idx);
            let ch_len=copy.profiles[k].channels.len();
            let f=&mut copy.fixtures[ex_idx];
            let mut diffs:Vec<String>=Vec::new();
            if f.universe!=u || f.address!=a{
                diffs.push(format!("DMX U{}.{:03}->U{}.{:03}",f.universe,f.address,u,a));
            }
            if (f.pos-new_pos).len()>0.0005{
                diffs.push(format!("pos ({:.2},{:.2},{:.2})->({:.2},{:.2},{:.2})",f.pos.x,f.pos.y,f.pos.z,new_pos.x,new_pos.y,new_pos.z));
            }
            if (f.rot-new_rot).len()>0.05{
                diffs.push("rot".into());
            }
            if f.profile!=k{
                diffs.push("profile".into());
            }
            if f.name!=name || f.fixture_id!=fid || f.mvr_layer!=layer || f.mvr_class!=class{
                diffs.push("metadata".into());
            }
            f.name=name;
            f.profile=k;
            f.universe=u;
            f.address=a;
            f.pos=new_pos;
            f.rot=new_rot;
            f.fixture_id=fid;
            f.mvr_layer=layer;
            f.mvr_class=class;
            f.channels.retain(|&i,_|i<ch_len);
            if !diffs.is_empty(){
                report.updated.push(format!("{} (#{}): {}",f.name,f.id,diffs.join(", ")));
            }else{
                report.unchanged+=1;
            }
        }else{
            let p=&copy.profiles[k];
            let home=if p.defaults.is_empty(){Program{dim:0.,..Default::default()}}else{p.look(|_|None,0)};
            let id=copy.id();
            let label=format!("{name} (U{u}.{a:03})");
            copy.fixtures.push(Fixture{
                mvr_uuid:uuid,
                id,
                name,
                profile:k,
                universe:u,
                address:a,
                pos:new_pos,
                rot:new_rot,
                home,
                invert_pan:false,
                invert_tilt:false,
                channels:BTreeMap::new(),
                blackout_color_jump:false,
                blackout_gobo_jump:false,
                front_display:None,
                swap_pan_tilt:false,
                pan_offset:0.,
                tilt_offset:0.,
                pan_limit:None,
                tilt_limit:None,
                dimmer_curve:DimmerCurve::Linear,
                fixture_id:fid,
                mvr_layer:layer,
                mvr_class:class,
            });
            incoming_indices.push(copy.fixtures.len()-1);
            report.added.push(label);
        }
    }

    // Build claimed DMX slot map for incoming (added + matched) fixtures first.
    let mut claimed:BTreeMap<(u16,usize),(usize,u16,String)>=BTreeMap::new();
    for &idx in &incoming_indices{
        let f=&copy.fixtures[idx];
        if f.is_unpatched(){continue}
        let span=copy.profiles[f.profile].channels.len();
        if f.universe>63999 || f.address==0 || f.address as usize+span>513{
            return Err(format!("Invalid MVR DMX address U{}.{:03} for {}.",f.universe,f.address,f.name));
        }
        for off in 0..span{
            let key=(f.universe,f.address as usize+off);
            if let Some((ep,ea,ename))=claimed.get(&key){
                if *ep!=f.profile || *ea!=f.address{
                    return Err(format!("MVR fixture '{}' overlaps '{}' at U{}.{:03}.",f.name,ename,f.universe,key.1));
                }
            }else{
                claimed.insert(key,(f.profile,f.address,f.name.clone()));
            }
        }
    }

    // Never delete missing local fixtures; move to Unpatched if their old DMX slot is now claimed.
    for idx in 0..orig_fixture_count{
        if matched_fixtures.contains(&idx){continue}
        let span=copy.profiles[copy.fixtures[idx].profile].channels.len();
        let f=&mut copy.fixtures[idx];
        let old_u=f.universe;
        let old_a=f.address;
        if f.is_unpatched(){
            report.missing.push(format!("{} (#{}, Unpatched)",f.name,f.id));
        }else{
            report.missing.push(format!("{} (#{}, U{}.{:03})",f.name,f.id,old_u,old_a));
            let mut collider:Option<String>=None;
            for off in 0..span{
                let key=(old_u,old_a as usize+off);
                if let Some((ep,ea,ename))=claimed.get(&key){
                    if *ep!=f.profile || *ea!=old_a{
                        collider=Some(ename.clone());
                        break;
                    }
                }
            }
            if let Some(claimer)=collider{
                f.universe=0;
                f.address=0;
                report.conflicts.push(format!(
                    "Kept fixture '{}' (#{}) moved to Unpatched because U{}.{:03} was claimed by '{}'.",
                    f.name,f.id,old_u,old_a,claimer
                ));
            }
        }
    }

    // Reconcile MVR objects (add/update by mvr_uuid, never delete).
    let orig_obj_count=copy.stage.objects.len();
    let mut matched_objs:BTreeSet<usize>=BTreeSet::new();
    for (m_idx,(mesh_name,tris)) in item.meshes.into_iter().enumerate(){
        let tris_v:Vec<[V;3]>=tris.into_iter().map(|t|[to_v(t[0]),to_v(t[1]),to_v(t[2])]).collect();
        let mut obj=mesh_object(mesh_name,tris_v)?;
        if let Some((uuid,layer,class))=mesh_meta.get(m_idx){
            obj.mvr_uuid=uuid.clone();
            obj.mvr_layer=layer.clone();
            obj.mvr_class=class.clone();
        }
        let existing=if !obj.mvr_uuid.is_empty(){
            (0..orig_obj_count).find(|&i|!matched_objs.contains(&i) && copy.stage.objects[i].mvr_uuid==obj.mvr_uuid)
        }else{None};
        if let Some(ex_i)=existing{
            matched_objs.insert(ex_i);
            let cur=&mut copy.stage.objects[ex_i];
            let moved=(cur.pos-obj.pos).len()>0.0005 || (cur.size-obj.size).len()>0.0005 || cur.name!=obj.name || cur.mvr_layer!=obj.mvr_layer || cur.mvr_class!=obj.mvr_class;
            cur.name=obj.name;
            cur.pos=obj.pos;
            cur.size=obj.size;
            cur.rot=obj.rot;
            cur.triangles=obj.triangles;
            cur.mvr_layer=obj.mvr_layer;
            cur.mvr_class=obj.mvr_class;
            if moved{
                report.updated.push(format!("Object '{}' (#{})",cur.name,cur.id));
            }else{
                report.unchanged+=1;
            }
        }else if copy.stage.objects.len()<300{
            obj.id=copy.id();
            report.added.push(format!("Object '{}'",obj.name));
            copy.stage.objects.push(obj);
        }else{
            report.warnings.push("Scenery limit (300 objects) reached; skipped additional MVR mesh.".into());
        }
    }
    for i in 0..orig_obj_count{
        let o=&copy.stage.objects[i];
        if !o.mvr_uuid.is_empty() && !matched_objs.contains(&i){
            report.missing.push(format!("Object '{}' (#{})",o.name,o.id));
        }
    }

    validate(&copy)?;
    *show=copy;
    Ok(report)
}

pub(crate) struct PatchRow<'a> {
    pub fixture: &'a Fixture,
    pub fid: String,
    pub span: usize,
    pub dmx_str: String,
    abs_str: String,
    pub prof_str: String,
    pub pos_str: String,
    mod_str: String,
    pub flag_str: String,
}

pub(crate) struct ConsolePatch<'a> {
    pub rows: Vec<PatchRow<'a>>,
    pub warnings: Vec<String>,
    pub used_universes: BTreeMap<u16,usize>,
    pub unpatched_count: usize,
    pub unverified_count: usize,
    pub pyro_count: usize,
}

pub(crate) fn console_patch(s: &Show) -> ConsolePatch<'_> {
    let mut warnings:Vec<String>=Vec::new();

    // 1. Overlap & overflow checks across all fixtures
    let mut slots:BTreeMap<(u16,usize),Vec<&Fixture>>=BTreeMap::new();
    let mut unpatched_count=0usize;
    let mut unverified_count=0usize;
    let mut pyro_count=0usize;
    let mut used_universes:BTreeMap<u16,usize>=BTreeMap::new();

    for f in &s.fixtures{
        let Some(p)=s.profiles.get(f.profile) else{
            warnings.push(format!("[MISSING PROFILE] Fixture '{}' (#{}) references missing profile #{}.",f.name,f.id,f.profile));
            continue;
        };
        let span=p.channels.len();
        if p.unverified{unverified_count+=1;}
        if s.is_pyro(f){pyro_count+=1;}
        if f.is_unpatched(){
            unpatched_count+=1;
            continue;
        }
        *used_universes.entry(f.universe).or_insert(0)+=span;
        let end=f.address as usize+span.saturating_sub(1);
        if f.universe==0 || f.address==0 || end>512{
            warnings.push(format!("[OVERFLOW] '{}' (#{}) U{}.{:03}..{} ({span}ch) exceeds DMX-512.",f.name,f.id,f.universe,f.address,end));
        }
        for off in 0..span{
            let ch=f.address as usize+off;
            if ch<=512{
                slots.entry((f.universe,ch)).or_default().push(f);
            }
        }
    }
    let mut reported_overlaps:BTreeSet<(u16,u32,u32)>=BTreeSet::new();
    for ((u,ch),owners) in &slots{
        if owners.len()<2{continue}
        let first=&owners[0];
        for other in &owners[1..]{
            if other.profile!=first.profile || other.address!=first.address{
                let pair=(*u,first.id.min(other.id),first.id.max(other.id));
                if reported_overlaps.insert(pair){
                    warnings.push(format!("[OVERLAP] U{u}.{ch:03}: '{}' (#{}) overlaps '{}' (#{}).",first.name,first.id,other.name,other.id));
                }
            }
        }
    }

    // 2. Startup safety ±5 checks on used profiles
    let used_profiles:BTreeSet<usize>=s.fixtures.iter().map(|f|f.profile).collect();
    for &pi in &used_profiles{
        if let Some(p)=s.profiles.get(pi){
            if let Err(err)=p.validate_startup_safety(){
                warnings.push(format!("[STARTUP SAFETY ±5] {err}"));
            }
        }
    }

    // 3. Group mode-mismatch & fixture-family mode-mismatch warnings
    let family_key=|p:&Profile|->String{
        let base=if !p.model_name.trim().is_empty(){
            if !p.manufacturer.trim().is_empty(){
                format!("{} {}",p.manufacturer.trim(),p.model_name.trim())
            }else{p.model_name.trim().to_owned()}
        }else{
            p.name.split(" · ").next().unwrap_or(&p.name).trim().to_owned()
        };
        base.to_ascii_lowercase()
    };
    let mode_label=|p:&Profile|->String{
        if !p.gdtf_mode.trim().is_empty(){
            format!("{} ({}ch)",p.gdtf_mode.trim(),p.channels.len())
        }else{
            format!("{} ({}ch)",p.name.trim(),p.channels.len())
        }
    };
    let mut family_modes:BTreeMap<String,(String,BTreeMap<u16,BTreeSet<String>>) >=BTreeMap::new();
    for f in &s.fixtures{
        if let Some(p)=s.profiles.get(f.profile){
            let fk=family_key(p);
            if fk.is_empty(){continue}
            let display=if !p.model_name.trim().is_empty(){
                if !p.manufacturer.trim().is_empty(){format!("{} {}",p.manufacturer.trim(),p.model_name.trim())}else{p.model_name.trim().to_owned()}
            }else{p.name.split(" · ").next().unwrap_or(&p.name).trim().to_owned()};
            let entry=family_modes.entry(fk).or_insert_with(||(display,BTreeMap::new()));
            entry.1.entry(p.dmx_break).or_default().insert(mode_label(p));
        }
    }
    for (_,(display,by_break)) in &family_modes{
        for (br,modes) in by_break{
            if modes.len()>1{
                let list:Vec<&str>=modes.iter().map(String::as_str).collect();
                let br_txt=if *br>0{format!(" (Break {br})")}else{String::new()};
                warnings.push(format!("[MODE MISMATCH] Family '{display}'{br_txt} uses multiple DMX modes: {}.",list.join(" vs ")));
            }
        }
    }
    for g in &s.groups{
        let mut by_fam:BTreeMap<String,BTreeSet<String>>=BTreeMap::new();
        for &fid in &g.fixtures{
            if let Some(f)=s.fixture(fid){
                if let Some(p)=s.profiles.get(f.profile){
                    by_fam.entry(family_key(p)).or_default().insert(mode_label(p));
                }
            }
        }
        for (_,modes) in &by_fam{
            if modes.len()>1{
                let list:Vec<&str>=modes.iter().map(String::as_str).collect();
                warnings.push(format!("[MODE MISMATCH] Group '{}' mixes DMX modes: {}.",g.name,list.join(" vs ")));
            }
        }
    }

    let mut ordered:Vec<&Fixture>=s.fixtures.iter().collect();
    ordered.sort_by(|a,b|{
        a.is_unpatched().cmp(&b.is_unpatched())
            .then(a.universe.cmp(&b.universe))
            .then(a.address.cmp(&b.address))
            .then(a.fixture_id.cmp(&b.fixture_id))
            .then(a.id.cmp(&b.id))
    });

    let mut rows=Vec::with_capacity(ordered.len());
    for f in ordered{
        let fid=if !f.fixture_id.trim().is_empty(){f.fixture_id.trim().to_owned()}else{format!("#{}",f.id)};
        let p=s.profiles.get(f.profile);
        let span=p.map_or(0,|pr|pr.channels.len());
        let (dmx_str,abs_str)=if f.is_unpatched(){
            ("UNPATCHED".to_owned(),"-".to_owned())
        }else{
            let end=f.address as usize+span.saturating_sub(1);
            let abs=(f.universe.saturating_sub(1) as usize)*512+f.address as usize;
            (format!("U{}.{:03}-{:03}",f.universe,f.address,end),format!("{abs}"))
        };
        let prof_str=if let Some(pr)=p{
            let mut s_p=pr.name.clone();
            if !pr.gdtf_mode.trim().is_empty() && !s_p.contains(pr.gdtf_mode.trim()){
                s_p.push_str(" / ");
                s_p.push_str(pr.gdtf_mode.trim());
            }
            if pr.dmx_break>0{
                s_p.push_str(&format!(" [Br{}]",pr.dmx_break));
            }
            s_p
        }else{"<missing>".into()};
        let pos_str=format!("({:+.2},{:+.2},{:+.2})",f.pos.x,f.pos.y,f.pos.z);
        let mut mods:Vec<&str>=Vec::new();
        if f.invert_pan{mods.push("InvP");}
        if f.invert_tilt{mods.push("InvT");}
        if f.swap_pan_tilt{mods.push("SwapPT");}
        match f.dimmer_curve{
            DimmerCurve::Linear=>{}
            DimmerCurve::Square=>mods.push("Square"),
            DimmerCurve::SCurve=>mods.push("SCurve"),
            DimmerCurve::Halogen=>mods.push("Halogen"),
        }
        let mod_str=if mods.is_empty(){"-".to_owned()}else{mods.join(",")};
        let mut flags:Vec<&str>=Vec::new();
        if f.is_unpatched(){flags.push("UNPATCHED");}
        if p.is_some_and(|pr|pr.unverified){flags.push("UNVERIFIED");}
        if s.is_pyro(f){flags.push("PYRO");}
        let flag_str=if flags.is_empty(){"-".to_owned()}else{flags.join(",")};
        rows.push(PatchRow { fixture: f, fid, span, dmx_str, abs_str, prof_str, pos_str, mod_str, flag_str });
    }
    ConsolePatch { rows, warnings, used_universes, unpatched_count, unverified_count, pyro_count }
}

/// P2.5 Console Patch Report for lighting desk technicians:
/// Fixture ID, Name, U.Addr-End, Abs DMX, Profile/Mode/Break, Footprint, Hanging Pos,
/// invert/swap/curve modifiers, UNVERIFIED/PYRO/UNPATCHED flags, plus overlap/overflow,
/// family/group mode-mismatch, and startup ±5 safety warnings.
pub fn console_patch_report(s:&Show)->String{
    let ConsolePatch { rows, warnings, used_universes, unpatched_count, unverified_count, pyro_count } = console_patch(s);
    let mut out=format!(
        "CONSOLE PATCH REPORT — {}\nGenerated with Lumora\nStage: {:.2} x {:.2} x {:.2} m  |  Rig: {:.2} m\nFixtures: {} total ({} patched, {} unpatched)  |  Universes: {}  |  Pyro: {}  |  Unverified: {}\n",
        s.name,s.stage.width,s.stage.depth,s.stage.height,s.stage.rig,
        s.fixtures.len(),s.fixtures.len().saturating_sub(unpatched_count),unpatched_count,
        used_universes.len(),pyro_count,unverified_count
    );

    out.push_str("\nWARNINGS\n");
    if warnings.is_empty(){
        out.push_str("  None — no overlaps, overflows, mode mismatches, or startup ±5 safety issues detected.\n");
    }else{
        for w in &warnings{
            out.push_str("  ");
            out.push_str(w);
            out.push('\n');
        }
    }

    out.push_str("\nPATCH TABLE\n");
    out.push_str("FixID   | Name                     | DMX           | Abs   | Profile / Mode / Break             | Ch  | Hanging Pos (m)        | Modifiers              | Flags\n");
    out.push_str("--------+--------------------------+---------------+-------+------------------------------------+-----+------------------------+------------------------+-------------------------\n");

    for PatchRow { fixture: f, fid, span, dmx_str, abs_str, prof_str, pos_str, mod_str, flag_str } in rows {
        out.push_str(&format!(
            "{fid:<7} | {:<24} | {dmx_str:<13} | {abs_str:>5} | {:<34} | {span:>3} | {pos_str:<22} | {mod_str:<22} | {flag_str}\n",
            f.name,prof_str
        ));
    }

    if !used_universes.is_empty(){
        out.push_str("\nUNIVERSE SUMMARY\n");
        for (u,ch) in used_universes{
            out.push_str(&format!("  Universe {u:>2}: {ch:>3} / 512 ch\n"));
        }
    }
    out
}

fn acceptance_array(p: &mut Profile, count: usize, pitch: f32) {
    let moving = p.channels.iter().any(|ch| ch == "pan");
    let unit = if moving { "Head" } else { "Pixel" };
    let width = p.channels.len();
    p.geometries.push(GeometryNode { name: "Body".into(), ..Default::default() });
    if moving {
        p.geometries.push(GeometryNode { name: unit.into(), kind: GeometryKind::Head, ..Default::default() });
    }
    p.geometries.push(GeometryNode {
        name: if moving { "Lens" } else { unit }.into(),
        kind: GeometryKind::Beam,
        parent: moving.then_some(1),
        beam: Some(BeamMeta { beam_radius_m: if moving { 0.08 } else { 0.04 }, ..Default::default() }),
        ..Default::default()
    });
    for i in 0..count {
        let name = format!("{unit} {:02}", i + 1);
        let mut matrix = IDENTITY_MAT3X4;
        matrix[3] = (i as f32 - (count - 1) as f32 * 0.5) * pitch;
        p.geometries.push(GeometryNode {
            name: name.clone(), kind: GeometryKind::Reference, parent: Some(0), matrix,
            ref_geometry: unit.into(),
            breaks: vec![DmxBreakOffset { dmx_break: 1, dmx_offset: (i * width + 1) as u16 }],
            ..Default::default()
        });
        // Bind absolute offsets to each instance so the GDTF contains the entire footprint.
        for (j, ch) in p.channels.iter().enumerate() {
            if ch.ends_with("Fine") { continue; }
            let offset = (i * width + j) as u16;
            let axis = matches!(ch.as_str(), "pan" | "tilt");
            let (phys_from, phys_to) = match ch.as_str() {
                "pan" => (-p.pan / 2., p.pan / 2.),
                "tilt" => (-p.tilt / 2., p.tilt / 2.),
                "zoom" => (p.zoom_min_deg, p.zoom_max_deg),
                _ => (0., 1.),
            };
            p.channel_functions.push(ChannelFunction {
                name: ch.clone(), attribute: ch.clone(), geometry: name.clone(),
                offsets: if axis { vec![offset, offset + 1] } else { vec![offset] },
                dmx_to: if axis { 65535 } else { 255 }, default_dmx: if axis { 32768 } else { 0 },
                phys_from: Some(phys_from), phys_to: Some(phys_to), ..Default::default()
            });
        }
    }
    p.channels = p.channels.iter().cycle().take(width * count).cloned().collect();
    p.cells = p.cells();
}

fn acceptance_rig() -> Result<Show> {
    let mut show = Show {
        name: "Lumora Console Acceptance".into(), profiles: vec![], exclusive: true,
        ..Default::default()
    };
    let mut beam = Profile::new("Beam", "Beam", "pan panFine tilt tiltFine dimmer colorWheel gobo strobe zoom");
    let mut spot = Profile::new("Spot", "Spot", "pan panFine tilt tiltFine dimmer colorWheel gobo strobe zoom prism focus");
    for p in [&mut beam, &mut spot] {
        p.wheel = vec![(0, [255; 3]), (64, [0, 220, 255]), (128, [255, 96, 0]), (192, [255, 0, 0])];
        p.gobos = crate::optics::wheel(&["dots", "star", "ring"], 32);
        p.shutter = vec![
            ShutterRange { from: 0, to: 15, kind: ShutterMode::Open },
            ShutterRange { from: 16, to: 31, kind: ShutterMode::Closed },
            ShutterRange { from: 32, to: 255, kind: ShutterMode::Strobe },
        ];
    }
    (beam.zoom_min_deg, beam.zoom_max_deg) = (2.5, 12.);
    (beam.beam_angle_deg, beam.field_angle_deg) = (2.5, 4.);
    (spot.zoom_min_deg, spot.zoom_max_deg) = (8., 40.);
    spot.prism_on = vec![[128, 255]];
    let mut wash = Profile::new("Wash", "Wash", "pan panFine tilt tiltFine dimmer red green blue white zoom");
    (wash.zoom_min_deg, wash.zoom_max_deg) = (12., 55.);
    let mut bar = Profile::new("LED Bar 10", "Pixel bar", "red green blue");
    acceptance_array(&mut bar, 10, 0.1);
    let mut dual = Profile::new("Multi-Head 2", "Moving head", "dimmer pan panFine tilt tiltFine red green blue zoom");
    (dual.zoom_min_deg, dual.zoom_max_deg) = (8., 40.);
    acceptance_array(&mut dual, 2, 0.7);
    let mut hazard = Profile::new("Pyro Monitor", "Flame machine", "arm output");
    hazard.labels = vec!["Safety Arm".into(), "Flame".into()];

    for (mut p, fid, universe, address, layer, pos) in [
        (beam, 101, 1, 1, "Overhead", v(-4., 5.65, -2.)),
        (spot, 102, 1, 17, "Overhead", v(-1.4, 5.65, -2.)),
        (wash, 103, 1, 33, "Overhead", v(1.4, 5.65, -2.)),
        (bar, 201, 2, 1, "Deck", v(-2.5, 1.1, 1.8)),
        (dual, 202, 2, 33, "Overhead", v(4., 5.65, -2.)),
        (hazard, 901, 2, 65, "Safety", v(2.5, 1.1, 1.8)),
    ] {
        p.manufacturer = "Lumora".into();
        p.model_name = p.name.clone();
        p.gdtf_mode = format!("{}ch", p.channels.len());
        p.fixture_type_id = crate::gdtf_export::new_uuid_v4();
        p.dmx_break = 1;
        p.defaults = p.channels.iter().map(|ch| match ch.as_str() {
            "pan" | "tilt" | "focus" => 128, _ => 0,
        }).collect();
        let name = p.name.clone();
        let profile = show.profiles.len();
        show.profiles.push(p);
        show.patch(profile, &name, universe, address, 1, layer != "Overhead")?;
        let f = show.fixtures.last_mut().unwrap();
        f.name = name.clone();
        f.fixture_id = fid.to_string();
        f.mvr_layer = layer.into();
        f.mvr_class = name;
        f.pos = pos;
    }

    // Native scenery is procedural. MVR needs a closed, normalized mesh for each 3DS object.
    let corners: [V; 8] = std::array::from_fn(|i| v(
        (i & 1) as f32 - 0.5, ((i >> 1) & 1) as f32 - 0.5, ((i >> 2) & 1) as f32 - 0.5,
    ));
    let mut mesh = Vec::new();
    for face in [[0,1,5,4], [2,6,7,3], [0,2,3,1], [4,5,7,6], [0,4,6,2], [1,3,7,5]] {
        let [a,b,c,d] = face.map(|i| corners[i]);
        mesh.extend([[a,b,c], [a,c,d]]);
    }
    for (kind, class, size, pos) in [
        ("Truss", "Rigging", v(10., 0.3, 0.3), v(0., 6., -2.)),
        ("LED wall", "VideoScreen", v(6.4, 3.6, 0.15), v(0., 3.2, -3.7)),
    ] {
        let mut obj = crate::stage_tools::place(show.id(), kind, size, &show.stage, 0);
        obj.pos = pos;
        obj.mvr_layer = "Scenery".into();
        obj.mvr_class = class.into();
        obj.triangles = std::sync::Arc::new(mesh.clone());
        show.stage.objects.push(obj);
    }

    show.pixels.colors = [[0, 220, 255], [255, 96, 0]];
    for (at, name, color) in [
        (0., "Home - White", [255; 3]),
        (5., "Cell Chase - Color", [0, 220, 255]),
        (10., "Pyro Safe - Check", [255, 96, 0]),
    ] {
        let id = show.id();
        let mut scene = Scene { id, name: name.into(), color, level: 1., ..Default::default() };
        for f in &show.fixtures {
            let p = &show.profiles[f.profile];
            let mut look = f.home;
            if !show.is_pyro(f) {
                look.rgb = color;
                match show.scenes.len() {
                    0 => {
                        look.dim = 1.;
                        if p.kind == "Wash" { look.white = 255; }
                    }
                    1 => {
                        look.dim = 0.6;
                        if p.kind == "Pixel bar" {
                            look.set_fx(12);
                        } else {
                            look.pan = if f.pos.x < 0. { 30. } else { -30. };
                            look.tilt = 25.;
                            look.zoom = 0.5;
                            look.gobo = 64;
                            look.prism = 128;
                            look.focus = 160;
                        }
                    }
                    _ => if p.kind == "Wash" { look.dim = 0.25; },
                }
            }
            scene.looks.insert(f.id, look);
        }
        show.scenes.push(scene);
        show.cues.push(Cue { scene: id, name: name.into(), at, timed: true, hold: 5., ..Default::default() });
    }
    show.on_air.push(show.scenes[0].id);
    Ok(show)
}

fn acceptance_ma2(show: &Show) -> String {
    use crate::xml_io::XmlNode;
    let mut root = XmlNode::new("MA").with_attr("major_vers", "3").with_attr("minor_vers", "9");
    for p in &show.profiles {
        let mut ft = XmlNode::new("FixtureType")
            .with_attr("name", &p.model_name).with_attr("manufacturer", &p.manufacturer);
        let mut module = XmlNode::new("Module").with_attr("name", "Main");
        for (i, ch) in p.channels.iter().enumerate() {
            if ch.ends_with("Fine") { continue; }
            let attr = match ch.as_str() {
                "dimmer" => "DIM", "colorWheel" => "COLOR1", "gobo" => "GOBO1",
                "strobe" => "SHUTTER", "prism" => "PRISMA1",
                "red" => "COLORRGB1", "green" => "COLORRGB2", "blue" => "COLORRGB3", "white" => "COLORRGB5",
                _ => ch,
            };
            let mut channel = XmlNode::new("ChannelType")
                .with_attr("attribute", attr.to_ascii_uppercase()).with_attr("name", ch)
                .with_attr("coarse", (i + 1).to_string())
                .with_attr("default", (u32::from(p.defaults[i]) << 16).to_string());
            if p.channels.get(i + 1).is_some_and(|fine| fine.ends_with("Fine")) {
                channel.set_attr("fine", (i + 2).to_string());
            }
            module.children.push(channel);
        }
        let mut modules = XmlNode::new("Modules");
        modules.children.push(module);
        ft.children.push(modules);
        if !p.cells.is_empty() {
            let mut instances = XmlNode::new("Instances");
            for c in &p.cells {
                instances.children.push(XmlNode::new("Instance").with_attr("name", &c.name)
                    .with_attr("pos_x", c.local_pos.x.to_string())
                    .with_attr("pos_y", (-c.local_pos.z).to_string())
                    .with_attr("pos_z", c.local_pos.y.to_string()));
            }
            ft.children.push(instances);
        }
        root.children.push(ft);
    }
    let mut layers = BTreeMap::new();
    for f in &show.fixtures {
        let layer = layers.entry(&f.mvr_layer)
            .or_insert_with(|| XmlNode::new("Layer").with_attr("name", &f.mvr_layer));
        let mut fx = XmlNode::new("Fixture").with_attr("name", &f.name)
            .with_attr("fix_id", &f.fixture_id)
            .with_attr("fixture_type", &show.profiles[f.profile].model_name)
            .with_attr("patch", format!("{}.{}", f.universe, f.address));
        fx.children.push(XmlNode::new("AbsolutePosition")
            .with_attr("x", f.pos.x.to_string()).with_attr("y", (-f.pos.z).to_string()).with_attr("z", f.pos.y.to_string())
            .with_attr("rot_x", f.rot.x.to_string()).with_attr("rot_y", (-f.rot.z).to_string()).with_attr("rot_z", f.rot.y.to_string()));
        layer.children.push(fx);
    }
    let mut patch = XmlNode::new("Layers");
    patch.children.extend(layers.into_values());
    root.children.push(patch);
    root.to_xml_document()
}

const ACCEPTANCE_GUIDE: &str = "Lumora | Console acceptance

Open acceptance_rig.lumora. Keep Pyro Safe locked and leave physical outputs
off. These are synthetic profiles. Never connect effects hardware to this rig.
Check IDs and addresses against acceptance_patch_report.txt and the PDF plot.

1. grandMA3 onPC
Import the six Lumora@Model.gdtf files as fixture types in a test show.
In a fresh show import acceptance_rig.mvr. Expect six fixtures, a truss and
a video screen. Compare UUIDs, layers, classes, positions (<1 mm) and rotation
(<0.1 deg). MVR carries the rig. Recreate the looks to compare the DMX Sheet.
Home - White (0 s) gives Beam 101 at U1.001-009 in decimal
128 0 128 0 255 0 0 0 0  (pan/tilt 16-bit, dimmer, color, gobo, shutter, zoom).
Cell Chase - Color (5 s) changes the wheel and gobo and moves the RGB bands.
Pyro Safe - Check (10 s) leaves only Wash 103 at 25%. U2.065-066 must stay 0
in all three looks. Fixture 901 is a monitor only. Expect unverified imports.

2. ChamSys MagicQ PC
Match U1 and U2 in MagicQ and Lumora. Use one protocol at a time, Art-Net
or sACN. Enable DMX In in Lumora and select VisualizerOnly. Send the ten
RGB triplets in order on U2.001-030, then compare heads on U2.033-041 and
U2.042-050. Check the preview with Lumora output disabled.

3. Clean macOS
Install Lumora on a Mac without Xcode Command Line Tools or python3. Drop
a GDTF, the MVR and acceptance_ma2_fixture_and_patch.xml into separate blank
shows. Expect one type, six fixtures and six fixtures respectively, with no
installer prompt. Confirm Pyro Safe is on after each import.

4. Isolated DMX/RDM bench
Use a test node, a moving head and an RGB bar with matching channel charts.
Verify Discovery and Identify. Confirm an address change by GET and the RDM
audit log. Check cells 1-10 in Live Fixture Test and verify U2.065-066 on a
DMX monitor only. Check Blackout, then disable output and restore addresses.
";

/// Build and validate the complete pack in memory before replacing any destination file.
pub fn export_acceptance_pack(out_dir: &Path) -> Result<Vec<PathBuf>> {
    let mut show = acceptance_rig()?;
    // Export first so the saved show carries the same fixture and scenery UUIDs.
    let mvr = crate::mvr_export::export_mvr(&mut show)?;
    let archive = crate::zip_io::ZipArchive::from_bytes(&mvr)?;
    let mut files = Vec::new();
    for p in &show.profiles {
        let name = crate::gdtf_export::suggested_gdtf_filename(p);
        let bytes = archive.read(&name)?;
        crate::gdtf_export::validate_gdtf_bytes(&bytes).map_err(|e| format!("{name}: {e}"))?;
        files.push((name, bytes));
    }
    files.extend([
        ("acceptance_rig.lumora".into(), show_bytes(&show,SHOW_LIMIT)?),
        ("acceptance_rig.mvr".into(), mvr),
        ("acceptance_patch_report.txt".into(), console_patch_report(&show).into_bytes()),
        ("acceptance_lighting_plot.pdf".into(), crate::pdf_plot::export_pdf(&show)),
        ("acceptance_ma2_fixture_and_patch.xml".into(), acceptance_ma2(&show).into_bytes()),
        ("README.txt".into(), ACCEPTANCE_GUIDE.as_bytes().to_vec()),
    ]);
    fs::create_dir_all(out_dir).map_err(|e| format!("Cannot create output directory: {e}"))?;
    for (name, _) in &files {
        if out_dir.join(name).is_dir() {
            return Err(format!("Cannot replace a directory named {name}."));
        }
    }
    files.into_iter().map(|(name, bytes)| {
        let path = out_dir.join(&name);
        atomic(&path, &bytes).map_err(|e| format!("Cannot write {name}: {e}"))?;
        Ok(path)
    }).collect()
}

pub fn app_support_dir()->std::path::PathBuf{
    let home=std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    #[cfg(target_os="macos")]{
        let name=match option_env!("LUMORA_TIMECODE_PREVIEW"){
            Some("1")=>"Lumora Timecode",
            Some("genre")=>"Lumora Motion",
            Some("geometry")=>"Lumora Geometry",
            _=>"Lumora",
        };
        home.join("Library").join("Application Support").join(name)
    }
    #[cfg(not(target_os="macos"))]{home.join(".lumora")}
}

pub fn save_autosave(show:&Show)->Result<std::path::PathBuf>{
    let dir=app_support_dir();
    fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
    let path=dir.join("autosave.lumora");
    save(&path,show)?;
    Ok(path)
}

pub fn write_rolling_backup(show:&Show,tag:&str)->Result<std::path::PathBuf>{
    let dir=app_support_dir().join("backups");
    fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
    let clean:String=tag.chars().map(|c|if c.is_ascii_alphanumeric()||c=='-'||c=='_'{c}else{'_'}).take(32).collect();
    let clean=clean.trim_matches('_');
    let clean=if clean.is_empty(){"backup"}else{clean};
    let ts_ms=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let mut path=dir.join(format!("{ts_ms:013}_{clean}.lumora"));
    let mut seq=1u32;
    while path.exists(){
        path=dir.join(format!("{ts_ms:013}_{clean}_{seq}.lumora"));
        seq+=1;
    }
    save(&path,show)?;
    let mut entries:Vec<(std::time::SystemTime,String,std::path::PathBuf)>=fs::read_dir(&dir)
        .map_err(|e|e.to_string())?
        .flatten()
        .filter_map(|e|{
            let p=e.path();
            if p.extension().and_then(|x|x.to_str())!=Some("lumora"){return None}
            let name=e.file_name().to_string_lossy().into_owned();
            let mtime=e.metadata().and_then(|m|m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            Some((mtime,name,p))
        })
        .collect();
    entries.sort_by(|a,b|b.0.cmp(&a.0).then_with(||b.1.cmp(&a.1)));
    for (_,_,old) in entries.into_iter().skip(5){
        let _=fs::remove_file(old);
    }
    Ok(path)
}

pub fn list_backups()->Vec<(String,std::path::PathBuf)>{
    let mut items:Vec<(std::time::SystemTime,String,std::path::PathBuf)>=Vec::new();
    let auto=app_support_dir().join("autosave.lumora");
    if auto.is_file(){
        let mtime=fs::metadata(&auto).and_then(|m|m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        items.push((mtime,"Autosave".to_owned(),auto));
    }
    let dir=app_support_dir().join("backups");
    if let Ok(rd)=fs::read_dir(&dir){
        for e in rd.flatten(){
            let p=e.path();
            if p.is_file() && p.extension().and_then(|x|x.to_str())==Some("lumora"){
                let mtime=e.metadata().and_then(|m|m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                let label=p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                items.push((mtime,label,p));
            }
        }
    }
    items.sort_by(|a,b|b.0.cmp(&a.0).then_with(||b.1.cmp(&a.1)));
    items.into_iter().map(|(_,label,path)|(label,path)).collect()
}

#[cfg(test)]
mod wave2_files_tests {
    use super::*;
    use crate::checks::Scratch;

    #[test]
    fn oversized_pretty_show_falls_back_to_compact_json_within_the_read_limit() {
        let show = Show::demo();
        let size = serde_json::to_vec(&show).unwrap().len();
        let bytes = show_bytes(&show, size + 1).unwrap();
        assert_eq!(bytes.len(), size + 1);
        let reopened: Show = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(reopened.cues, show.cues);
        assert!(show_bytes(&show, size).is_err());
    }

    #[test]
    fn p23_mvr_diff_reimport_preserves_ids_cues_groups_presets_and_handles_swap_and_conflict() {
        let dir = Scratch::new("p23_mvr_diff");
        let mut show = Show::default();
        let mut prof = Profile::new("Spot · 16", "Spot", "pan panFine tilt tiltFine dimmer red green blue");
        prof.manufacturer = "Acme".into();
        prof.model_name = "Spot16".into();
        prof.gdtf_mode = "Standard".into();
        let pi = show.profiles.len();
        show.profiles.push(prof);

        let a = show.patch(pi, "Spot A", 1, 1, 1, false).unwrap()[0];
        let b = show.patch(pi, "Spot B", 1, 20, 1, false).unwrap()[0];
        let c = show.patch(pi, "Spot C", 1, 40, 1, false).unwrap()[0];
        show.fixtures.iter_mut().find(|f| f.id == a).unwrap().pos = v(-2.0, 5.0, 0.0);
        show.fixtures.iter_mut().find(|f| f.id == b).unwrap().pos = v(0.0, 5.0, 0.0);
        show.fixtures.iter_mut().find(|f| f.id == c).unwrap().pos = v(2.0, 5.0, 0.0);
        show.fixtures.iter_mut().find(|f| f.id == a).unwrap().channels.insert(7, 99);

        // Attach Scene, Chase, Preset, Group, Programmer, Layout2D to A, B, C
        let mut looks = Looks::new();
        looks.insert(a, Program { rgb: [255, 0, 0], dim: 0.9, ..Default::default() });
        looks.insert(b, Program { rgb: [0, 255, 0], dim: 0.8, ..Default::default() });
        looks.insert(c, Program { rgb: [0, 0, 255], dim: 0.7, ..Default::default() });
        let sc_id = show.id();
        show.scenes.push(Scene { id: sc_id, name: "Main Look".into(), looks: looks.clone(), ..Default::default() });
        let pr_id = show.id();
        show.presets.push(Preset { id: pr_id, name: "Color".into(), kind: PresetKind::Color, looks: looks.clone(), universal: None });
        let g_id = show.id();
        show.groups.push(Group { id: g_id, name: "Spots".into(), fixtures: vec![a, b, c], level: 1.0 });
        show.programmer = looks;
        show.layouts.push(Layout2D {
            name: "Plot".into(),
            positions: BTreeMap::from([(a, [0.1, 0.2]), (b, [0.5, 0.2]), (c, [0.9, 0.2])]),
            grid: BTreeMap::new(),
        });

        // Initial export assigns persistent UUIDv4s to A, B, C
        let mvr1 = dir.0.join("v1.mvr");
        save_mvr(&mvr1, &mut show).unwrap();
        let uuid_a = show.fixture(a).unwrap().mvr_uuid.clone();
        let uuid_b = show.fixture(b).unwrap().mvr_uuid.clone();
        let uuid_c = show.fixture(c).unwrap().mvr_uuid.clone();
        assert!(!uuid_a.is_empty() && !uuid_b.is_empty() && !uuid_c.is_empty());

        // Build edited MVR v2:
        // 1) Move A to x=5.0 AND swap addresses A<->B (A->U1.020, B->U1.001)
        // 2) Remove C from MVR AND add new fixture D at C's old address U1.040
        let mut edited = show.clone();
        edited.fixtures.retain(|f| f.id != c);
        {
            let fa = edited.fixtures.iter_mut().find(|f| f.id == a).unwrap();
            fa.pos = v(5.0, 5.0, 0.0);
            fa.address = 20;
            let fb = edited.fixtures.iter_mut().find(|f| f.id == b).unwrap();
            fb.address = 1;
        }
        let d_id = edited.patch(pi, "Spot D", 1, 40, 1, false).unwrap()[0];
        edited.fixtures.iter_mut().find(|f| f.id == d_id).unwrap().pos = v(3.0, 5.0, 0.0);
        let mvr2 = dir.0.join("v2.mvr");
        save_mvr(&mvr2, &mut edited).unwrap();

        let diff = reimport_mvr_diff(&mvr2, &mut show).expect("diff reimport succeeds");
        assert_eq!(diff.added.len(), 1, "added: {:?}", diff.added);
        assert_eq!(diff.updated.len(), 2, "updated: {:?}", diff.updated);
        assert_eq!(diff.missing.len(), 1, "missing: {:?}", diff.missing);
        assert_eq!(diff.conflicts.len(), 1, "conflicts: {:?}", diff.conflicts);

        // Existing Fixture.ids preserved; A moved & swapped, B swapped, C kept as Unpatched, D added
        let fa = show.fixture(a).expect("A id preserved");
        assert_eq!(fa.mvr_uuid, uuid_a);
        assert!((fa.pos.x - 5.0).abs() < 0.002);
        assert_eq!((fa.universe, fa.address), (1, 20));

        let fb = show.fixture(b).expect("B id preserved");
        assert_eq!(fb.mvr_uuid, uuid_b);
        assert_eq!((fb.universe, fb.address), (1, 1));

        let fc = show.fixture(c).expect("C never deleted");
        assert_eq!(fc.mvr_uuid, uuid_c);
        assert!(fc.is_unpatched(), "conflicting kept fixture C moved to Unpatched");

        let fd = show.fixtures.iter().find(|f| f.name.contains("Spot D")).expect("D added");
        assert_eq!((fd.universe, fd.address), (1, 40));

        // Cues / Scenes / Presets / Groups / Programmer / Layout2D completely intact
        assert_eq!(show.scene(sc_id).unwrap().looks[&a].rgb, [255, 0, 0]);
        assert_eq!(show.scene(sc_id).unwrap().looks[&b].rgb, [0, 255, 0]);
        assert_eq!(show.scene(sc_id).unwrap().looks[&c].rgb, [0, 0, 255]);
        assert_eq!(show.preset(pr_id).unwrap().looks.len(), 3);
        assert_eq!(show.groups.iter().find(|g| g.id == g_id).unwrap().fixtures, vec![a, b, c]);
        assert_eq!(show.programmer.len(), 3);
        assert_eq!(show.layouts[0].positions.len(), 3);
        validate(&show).expect("show remains valid after diff reimport");

        // Profile shrink prunes stale channel overrides + Desk::do_file re-locks Pyro Safe
        let mut shrunk = edited.clone();
        let mut p_small = Profile::new("Spot · 4", "Spot", "dimmer red green blue");
        p_small.manufacturer = "Acme".into();
        p_small.model_name = "Spot16".into();
        p_small.gdtf_mode = "Compact".into();
        let ps = shrunk.profiles.len();
        shrunk.profiles.push(p_small);
        shrunk.fixtures.iter_mut().find(|f| f.id == a).unwrap().profile = ps;
        let mvr3 = dir.0.join("v3_shrink.mvr");
        save_mvr(&mvr3, &mut shrunk).unwrap();

        let mut desk = crate::desk::Desk::new(show);
        desk.set_pyro_locked(false);
        assert!(!desk.pyro_locked);
        desk.do_file(crate::desk::FileAction::ReimportMvrDiff, mvr3).unwrap();
        assert!(desk.pyro_locked, "MVR diff re-import must always re-lock Pyro Safe");
        assert!(desk.import_report);
        assert!(!desk.show.fixture(a).unwrap().channels.contains_key(&7), "stale override pruned on profile shrink");
        validate(&desk.show).unwrap();

        // Duplicate fixture clears mvr_uuid so duplicated units never collide with original UUID
        desk.select(a, false);
        desk.duplicate_selection();
        let dup = desk.show.fixtures.last().unwrap();
        assert_ne!(dup.id, a);
        assert!(dup.mvr_uuid.is_empty(), "duplicated fixture must clear mvr_uuid");
    }

    #[test]
    fn p25_console_patch_report_detects_overlaps_mode_mismatch_and_safety_flags() {
        let mut show = Show::default();
        let mut p16 = Profile::new("MegaSpot · 16ch", "Spot", "pan tilt dimmer red green blue");
        p16.manufacturer = "ProLight".into();
        p16.model_name = "MegaSpot".into();
        p16.gdtf_mode = "16ch".into();
        let mut p24 = Profile::new("MegaSpot · 24ch", "Spot", "pan panFine tilt tiltFine dimmer red green blue white amber");
        p24.manufacturer = "ProLight".into();
        p24.model_name = "MegaSpot".into();
        p24.gdtf_mode = "24ch".into();
        p24.unverified = true;
        let mut risky = Profile::new("Risky Lamp", "Beam", "dimmer reset");
        risky.reset_val = Some(200);
        risky.defaults = vec![0, 198]; // within ±5 of reset_val 200!
        let mut pyro = Profile::new("Flame Jet", "Flame machine", "dimmer arm");
        pyro.dmx_break = 1;

        let i16 = show.profiles.len(); show.profiles.push(p16);
        let i24 = show.profiles.len(); show.profiles.push(p24);
        let irisky = show.profiles.len(); show.profiles.push(risky);
        let ipyro = show.profiles.len(); show.profiles.push(pyro);

        let f1 = show.patch(i16, "Spot 1", 1, 1, 1, false).unwrap()[0];
        let f2 = show.patch(i24, "Spot 2", 1, 20, 1, false).unwrap()[0];
        let f3 = show.patch(irisky, "Beam 3", 1, 50, 1, false).unwrap()[0];
        let f4 = show.patch(ipyro, "Jet 4", 2, 1, 1, false).unwrap()[0];

        // Force an overlap (f2 shifted onto f1's U1.003) and an unpatched fixture + invert/curve flags
        {
            let fx1 = show.fixtures.iter_mut().find(|f| f.id == f1).unwrap();
            fx1.fixture_id = "101".into();
            fx1.invert_pan = true;
            fx1.swap_pan_tilt = true;
            fx1.dimmer_curve = DimmerCurve::Halogen;
            let fx2 = show.fixtures.iter_mut().find(|f| f.id == f2).unwrap();
            fx2.address = 3; // overlaps Spot 1 (U1.001-006)
            let fx3 = show.fixtures.iter_mut().find(|f| f.id == f3).unwrap();
            fx3.universe = 0;
            fx3.address = 0; // unpatched
        }
        let gid = show.id();
        show.groups.push(Group { id: gid, name: "Front Truss".into(), fixtures: vec![f1, f2, f4], level: 1.0 });

        let text = console_patch_report(&show);
        assert!(text.contains("CONSOLE PATCH REPORT"));
        assert!(text.contains("101"));
        assert!(text.contains("[OVERLAP]"));
        assert!(text.contains("[MODE MISMATCH]"));
        assert!(text.contains("[STARTUP SAFETY ±5]"));
        assert!(text.contains("UNVERIFIED"));
        assert!(text.contains("PYRO"));
        assert!(text.contains("UNPATCHED"));
        assert!(text.contains("InvP,SwapPT,Halogen"));
        assert!(!text.to_ascii_lowercase().contains("cueframe"));
    }
}

