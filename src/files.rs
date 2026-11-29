use crate::model::*;
use std::{collections::BTreeSet, fs::{self,OpenOptions},io::Write,path::Path,process::Command};
type Result<T>=std::result::Result<T,String>;
pub fn atomic(path:&Path,bytes:&[u8])->Result<()>{
    let parent=path.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if !parent.is_dir(){return Err("The destination folder does not exist.".into())}
    let file=path.file_name().ok_or("Choose a file name.")?.to_string_lossy();
    let mut pair=None;
    for index in 0..60{let tmp=parent.join(format!(".{file}.{}.{}.part",std::process::id(),index));
        match OpenOptions::new().write(true).create_new(true).open(&tmp){Ok(f)=>{pair=Some((tmp,f));break},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(e.to_string())}}
    let (tmp,mut f)=pair.ok_or("Could not create a temporary save file.")?;
    let result=(||{f.write_all(bytes)?;f.sync_all()?;drop(f);fs::rename(&tmp,path)})();if result.is_err(){let _=fs::remove_file(&tmp);}result.map_err(|e:std::io::Error|e.to_string())
}
pub fn save(path:&Path,s:&Show)->Result<()>{validate(s)?;atomic(path,&serde_json::to_vec_pretty(s).map_err(|e|e.to_string())?)}
pub fn open(path:&Path)->Result<(Show,Option<Vec<String>> )>{
    if fs::metadata(path).map_err(|e|e.to_string())?.len()>96*1024*1024{return Err("The show exceeds the 96 MB file limit.".into())}
    let bytes=fs::read(path).map_err(|e|e.to_string())?;let value:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    let original=value["fixtures"].is_array() && value["scenes"].is_array() &&
        (value["version"].as_u64()==Some(2) || value["version"].as_u64()==Some(1) && (value["cues"].is_object()||value["fixtures"].as_array().is_some_and(|f|f.iter().any(|v|v["profileId"].is_string()))));
    if original {let (show,notes)=crate::legacy::import(&value,path)?;return Ok((show,Some(notes)))}
    if value.get("version").and_then(|v|v.as_u64())!=Some(1)||!value.get("fixtures").is_some_and(|v|v.is_array())||!value.get("stage").is_some_and(|v|v.is_object()){return Err("Choose a Lumora show. Use Import for a fixture profile, patch or 3D model.".into())}
    let mut s:Show=serde_json::from_value(value).map_err(|e|e.to_string())?;validate(&s)?;crate::catalog::restore_beam_modes(&mut s);Ok((s,None))
}
pub fn validate(s:&Show)->Result<()>{
    if s.version!=1||s.profiles.is_empty()||s.profiles.len()>12000||s.fixtures.len()>8192||s.scenes.len()>8192||s.presets.len()>2048||s.tracks.is_empty()||s.tracks.len()>16||s.pages.is_empty()||s.pages.len()>20||s.stage.objects.len()>300{return Err("Invalid show size, version or scene pages.".into())}
    let g=&s.stage;if !(2.0..=60.).contains(&g.width)||!(2.0..=40.).contains(&g.depth)||!(0.0..=3.).contains(&g.height)||!(2.0..=20.).contains(&g.rig)||!(0.0..=1.).contains(&g.haze)||!(20.0..=400.).contains(&s.bpm)||![24,25,30].contains(&s.fps)||!(0.0..=1.).contains(&s.master){return Err("Stage dimensions or playback settings are out of range.".into())}
    if s.profiles.iter().any(|p|p.channels.is_empty()||p.channels.len()>512||p.pan<=0.||p.tilt<=0.){return Err("A fixture profile has invalid channels or travel.".into())}
    let mut ids=BTreeSet::new();let mut slots=BTreeSet::new();let mut lamps=BTreeSet::new();
    for f in &s.fixtures{let p=s.profiles.get(f.profile).ok_or("A fixture refers to a missing profile.")?;
        if f.id==0||!ids.insert(f.id)||f.universe==0||f.universe>63999||f.address==0||f.address as usize+p.channels.len()>513||!f.pos.finite()||!f.rot.finite(){return Err(format!("Invalid patch for {}.",f.name))}
        if f.channels.keys().any(|i|*i>=p.channels.len()){return Err("Invalid channel override.".into())}
        lamps.insert(f.id);for a in 0..p.channels.len(){if !slots.insert((f.universe,f.address as usize+a)){return Err(format!("Channel overlap in universe {}.",f.universe))}}
    }
    for o in &g.objects{if o.id==0||!ids.insert(o.id)||!o.pos.finite()||!o.size.finite()||o.size.x<=0.||o.size.y<=0.||o.size.z<=0.||!o.rot.finite()||o.triangles.len()>100000||!o.surface.valid(){return Err("Invalid scenery geometry.".into())}}
    let mut scene_ids=BTreeSet::new();
    for sc in &s.scenes{if sc.id==0||!ids.insert(sc.id)||sc.page>=s.pages.len()||sc.looks.keys().any(|id|!lamps.contains(id))||sc.fade<0.||!(0.0..=1.).contains(&sc.level)||sc.chase.mode>3||sc.chase.steps.len()>128||!(0.05..=120.).contains(&sc.chase.seconds)||!(0.25..=16.).contains(&sc.chase.beats)||!(0.0..=1.).contains(&sc.chase.crossfade)||sc.chase.steps.iter().any(|st|!(0.5..=4.).contains(&st.length)||st.looks.keys().any(|id|!lamps.contains(id))){return Err("A scene contains invalid references or timing.".into())}scene_ids.insert(sc.id);}
    for pr in &s.presets{if pr.id==0||!ids.insert(pr.id)||pr.looks.keys().any(|id|!lamps.contains(id)){return Err("A preset contains invalid references.".into())}}
    if s.programmer.keys().any(|id|!lamps.contains(id))||s.groups.iter().any(|g|!(0.0..=1.).contains(&g.level)||g.fixtures.iter().any(|id|!lamps.contains(id)))||s.cues.iter().any(|c|(c.action==CueAction::Look&&!scene_ids.contains(&c.scene))||c.track>=s.tracks.len()||c.at<0.||c.fade<0.||c.delay<0.||c.hold<0.){return Err("A cue, group or programmer entry has an invalid reference.".into())}
    if s.next_id<=*ids.last().unwrap_or(&0)||s.next_id==u32::MAX{return Err("Invalid project ID counter.".into())}
    let p=&s.pixels;if p.cols==0||p.rows==0||p.cols>64||p.rows>64||p.image_w.checked_mul(p.image_h)!=Some(p.image.len())||p.image.len()>512*512{return Err("Invalid pixel map.".into())}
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
    if tris.is_empty(){return Err("No mesh faces were found.".into())}
    let (mut lo,mut hi)=(tris[0][0],tris[0][0]);for p in tris.iter().flatten(){lo=v(lo.x.min(p.x),lo.y.min(p.y),lo.z.min(p.z));hi=v(hi.x.max(p.x),hi.y.max(p.y),hi.z.max(p.z));}
    let size=v((hi.x-lo.x).max(0.01),(hi.y-lo.y).max(0.01),(hi.z-lo.z).max(0.01));let center=(lo+hi)*0.5;
    for p in tris.iter_mut().flatten(){let d=*p-center;*p=v(d.x/size.x,d.y/size.y,d.z/size.z)}
    Ok(Object{id:0,kind:"Mesh".into(),name:path.file_stem().unwrap_or_default().to_string_lossy().into(),pos:v(0.,size.y*0.5,0.),rot:V::default(),size,color:[126,136,153],triangles:std::sync::Arc::new(tris),surface:Default::default()})
}
pub fn import_patch(path:&Path,show:&mut Show)->Result<String>{
    let result=Command::new("python3").args(["-c",include_str!("interchange.py")]).arg(path).output().map_err(|e|format!("The file importer needs Python 3. {e}"))?;
    if !result.status.success(){return Err(String::from_utf8_lossy(&result.stderr).trim().to_owned())}
    #[derive(serde::Deserialize)]struct Imported{profiles:Vec<Profile>,#[serde(default)] raw_profiles:Vec<serde_json::Value>,fixtures:Vec<(String,usize,u16,u16,V,V)>}
    let mut item:Imported=serde_json::from_slice(&result.stdout).map_err(|e|e.to_string())?;
    for raw in &item.raw_profiles {item.profiles.push(crate::catalog::read_profile(raw).ok_or("Invalid fixture profile.")?);}
    let mut copy=show.clone();let mut remap=vec![];let n=item.fixtures.len();let modes=item.profiles.len();
    if modes==0{return Err("No fixture modes were found.".into())}
    for p in item.profiles{let idx=if let Some(i)=copy.profiles.iter().position(|a|*a==p){i}else{copy.profiles.push(p);copy.profiles.len()-1};remap.push(idx);}
    for (name,prof,u,a,pos,rot) in item.fixtures{let k=*remap.get(prof).ok_or("Missing profile.")?;copy.patch(k,&name,u,a,1,false)?;let f=copy.fixtures.last_mut().unwrap();f.name=name;f.pos=pos;f.rot=rot;}
    validate(&copy)?;*show=copy;Ok(format!("Loaded {modes} fixture modes and {n} patched fixtures."))
}

