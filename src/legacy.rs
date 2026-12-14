use crate::{catalog, model::*, playback::{Chase,Step}, stage_tools::{Artwork, Content, LedGrid}};
use serde_json::Value;
use std::{collections::{BTreeMap, BTreeSet}, path::Path, sync::Arc};

fn items(v:&Value)->&[Value]{v.as_array().map(Vec::as_slice).unwrap_or_default()}
fn word<'a>(v:&'a Value,key:&str,default:&'a str)->&'a str{v[key].as_str().unwrap_or(default)}
fn num(v:&Value,key:&str,default:f32)->f32{v[key].as_f64().filter(|n|n.is_finite()).map(|n|n as f32).unwrap_or(default)}
fn yes(v:&Value,key:&str)->bool{v[key].as_bool().unwrap_or(false)}
fn vec3(vv:&Value)->V{v(num(vv,"x",0.),num(vv,"y",0.),num(vv,"z",0.))}
fn color(v:&Value,default:[u8;3])->[u8;3]{v.as_str().and_then(|s|s.strip_prefix('#')).filter(|s|s.len()==6)
    .and_then(|s|u32::from_str_radix(s,16).ok()).map(|n|[(n>>16) as u8,(n>>8) as u8,n as u8]).unwrap_or(default)}
fn index_list(rows:&Value,limit:usize)->Result<(Vec<String>,BTreeMap<String,usize>),String>{
    let mut names=vec![];let mut ids=BTreeMap::new();
    for row in items(rows){let Some(id)=row["id"].as_str() else{continue};if ids.contains_key(id){return Err("Two entries in the source have the same ID.".into())}
        if names.len()==limit{return Err(format!("The source exceeds the limit of {limit} entries."))}
        ids.insert(id.into(),names.len());names.push(word(row,"name",id).into());}
    if names.is_empty(){names.push("Main".into());ids.insert("main".into(),0);}
    Ok((names,ids))
}
const TYPES:&[&str]=&["truss","trussCircle","corner","tower","screen","case","riser","speaker","booth","crowd","layher","hoist","barrier","platform","runway","stageRound","plan","pool","garden","stairs","pillar","wall","roof","tentPagoda","tentFrame","tentRound","tentStretch","flooring","drape","mirrorBall","danceFloor"];
pub(crate) fn embedded_image(uri:&str)->Result<image::DynamicImage,String>{
    let (mime,text)=uri.split_once(',').filter(|(mime,_)|mime.starts_with("data:image/")&&mime.ends_with(";base64")).ok_or("unsupported image encoding")?;
    if text.len()>5_600_000{return Err("image is too large".into())}
    let mut bytes=Vec::with_capacity(text.len()/4*3);let mut bits=0u8;let mut acc=0u32;
    for b in text.bytes(){let n=match b{b'A'..=b'Z'=>b-b'A',b'a'..=b'z'=>26+b-b'a',b'0'..=b'9'=>52+b-b'0',b'+'=>62,b'/'=>63,b'='=>break,b if b.is_ascii_whitespace()=>continue,_=>return Err("invalid image data".into())};
        acc=(acc<<6)|n as u32;bits+=6;if bits>=8{bits-=8;bytes.push((acc>>bits) as u8);}}
    image::load_from_memory(&bytes).map_err(|_|format!("unsupported {mime} image"))
}
fn embedded_art(uri:&str)->Result<Artwork,String>{
    let img=embedded_image(uri)?.thumbnail(1024,1024).into_rgb8();
    Ok(Artwork{width:img.width() as usize,height:img.height() as usize,rgb:img.pixels().map(|p|p.0).collect()})
}
fn program(v:&Value,p:&Profile,notes:&mut BTreeSet<String>,where_:&str)->Program{
    let out=p.look(|name|v[name].as_f64().map(|n|n.round().clamp(0.,255.) as u8),255);
    if let Some(attrs)=v.as_object(){for a in attrs.keys(){if !matches!(a.as_str(),"red"|"green"|"blue"|"white"|"amber"|"uv"|"zoom"|"gobo"|"goboRotation"|"prism"|"prismRotation"|"frost"|"focus"|"strobe"|"pan"|"panFine"|"tilt"|"tiltFine"|"colorWheel"|"cyan"|"magenta"|"yellow"|"dimmer"){
        notes.insert(format!("{where_} — channel {a} needs manual programming."));}}}
    out
}
fn effect_slot(index:usize,count:usize,fx:&Value)->f32{
    let wings=(num(fx,"wings",1.) as usize).clamp(1,8);
    let span=count.div_ceil(wings);
    let mut index_in_wing=index%span;
    if (index/span)%2==1{index_in_wing=span.min(count-index/span*span)-1-index_in_wing;}
    let (position,positions)=match word(fx,"order","normal"){
        "reverse"=>((span-1-index_in_wing) as f32,span),
        "center"=>((index_in_wing as f32-(span-1) as f32/2.).abs(),span.div_ceil(2)),
        _=>(index_in_wing as f32,span),
    };
    let block=(num(fx,"blocks",1.) as usize).clamp(1,32);
    let mut slot=position as usize/block;
    let mut slots=positions.div_ceil(block);
    let groups=(num(fx,"groups",0.) as usize).min(32);
    if groups>1{slot%=groups;slots=slots.min(groups);}
    slot as f32/slots as f32
}
fn looks(data:&Value,show:&Show,fixtures:&BTreeMap<String,u32>,notes:&mut BTreeSet<String>,name:&str)->Looks{
    let mut looks=Looks::new();
    if let Some(map)=data["values"].as_object(){for (orig,attrs) in map{
        if let Some(f)=fixtures.get(orig).and_then(|id|show.fixture(*id)){looks.insert(f.id,program(attrs,&show.profiles[f.profile],notes,name));}
    }}
    for fx in items(&data["effects"]){let kind=word(fx,"type","");let k=match kind{"circle"=>1,"eight"=>2,"panSweep"=>3,"tiltSweep"=>4,"fanOpen"=>5,"rainbow"=>6,"colorFade"=>7,"chase"=>8,"pulse"=>9,"saw"=>10,"tiltSaw"=>0,
        other=>{notes.insert(format!("{name} — effect {other} needs manual programming."));continue}};
        let targets=items(&fx["fixtures"]);
        for (i,target) in targets.iter().enumerate(){
            let Some(key)=target.as_str() else{continue};
            let Some(f)=fixtures.get(key).and_then(|id|show.fixture(*id))else{continue};
            let p=looks.entry(f.id).or_insert(f.home);
            let slot=effect_slot(i,targets.len(),fx);
            if kind=="tiltSaw"{
                p.tilt_saw=Some(TiltSaw{beats:num(fx,"beats",4.).clamp(0.0625,64.),size:num(fx,"size",0.35).clamp(0.,1.)*num(fx,"sizeTilt",1.).clamp(0.,1.),phase:slot*num(fx,"spread",0.).clamp(0.,1.)});
                continue
            }
            if p.fx!=0 {notes.insert(format!("{name} — overlapping effects on {} need review.",f.name));}
            p.set_fx(k);p.fx_slot=Some(slot);p.beats=num(fx,"beats",p.beats).clamp(0.0625,64.);p.spread=num(fx,"spread",p.spread).clamp(0.,1.);p.size=num(fx,"size",p.size).clamp(0.,1.);
            if (8..=10).contains(&k)&&data["values"][key]["dimmer"].is_null(){p.dim=1.;}
        }
        if !matches!(kind,"chase"|"pulse"|"saw"|"tiltSaw") || num(fx,"width",1.)!=1. || word(fx,"timing","smooth")!="smooth"{
            notes.insert(format!("{name} — check the rebuilt {kind} effect on stage."));
        }
    }
    looks
}

pub fn import(input:&Value,path:&Path)->Result<(Show,Vec<String>),String>{
    let mut s=Show::default();let mut notes=BTreeSet::new();let mut modes=BTreeMap::new();let mut lamps=BTreeMap::new();let mut scenes=BTreeMap::new();
    let fallbacks:Value=serde_json::from_str(include_str!("builtin_modes.json")).map_err(|e|e.to_string())?;
    s.name=input["name"].as_str().map(String::from).unwrap_or_else(||path.file_stem().unwrap_or_default().to_string_lossy().into());
    let st=&input["stage"];s.stage.width=num(st,"width",12.).clamp(2.,60.);s.stage.depth=num(st,"depth",8.).clamp(2.,40.);
    s.stage.height=num(st,"height",1.).clamp(0.,3.);s.stage.rig=num(st,"trussHeight",6.).clamp(2.,20.);s.stage.haze=num(st,"haze",0.5).clamp(0.,1.);s.stage.backdrop=yes(st,"backdrop");s.stage.platform=st["platform"].as_bool().unwrap_or(true);
    s.exclusive=yes(&input["playback"],"exclusive");
    if yes(st,"autoTruss"){notes.insert("Automatic rigging — add the truss sections in the stage editor.".into());}
    if items(&st["objects"]).len()>300{return Err("The source exceeds 300 scenery objects.".into())}
    for data in items(&st["objects"]){let kind=word(data,"type","");let name=word(data,"name",kind);
        let Some(i)=TYPES.iter().position(|k|*k==kind)else{notes.insert(format!("Scenery {name} — unknown type {kind}."));continue};
        let id=s.add_object(i).unwrap();let o=s.stage.objects.last_mut().unwrap();o.id=id;o.name=name.into();
        if data["position"].is_object(){o.pos=vec3(&data["position"]);}
        o.rot=vec3(&data["rotation"]);let sz=&data["size"];o.size=v(num(sz,"w",o.size.x).max(0.01),num(sz,"h",o.size.y).max(0.01),num(sz,"d",o.size.z).max(0.01));o.color=color(&data["color"],o.color);
        o.surface.locked=yes(data,"locked");o.surface.doorway=yes(&data["params"],"door");
        o.surface.brightness=num(data,"brightness",1.).clamp(0.,1.);o.surface.content=match word(data,"content","gradient"){"off"=>Content::Off,"image"=>Content::Image,"color"=>Content::Solid,_=>Content::Animated};
        if let Some(uri)=data["image"].as_str(){match embedded_art(uri){Ok(img)=>o.surface.artwork=Some(Arc::new(img)),Err(e)=>{notes.insert(format!("{name} — reattach artwork ({e})."));}}}
        let params=&data["params"];o.surface.round=word(params,"shape","")=="round";o.surface.handrail=yes(params,"handrail");
        o.surface.rails=match word(params,"system","F34"){"F33"=>3,"F32"=>2,_=>4};
        if kind=="crowd"{o.surface.audience=num(params,"count",100.).round().clamp(1.,5000.) as u16;}
        if kind=="speaker"{
            let model=word(params,"model","");
            o.kind=match model{
                "k1"|"k2"|"kara2"|"muse210la"|"array12"|"array10"=>"Line array",
                "ks28"|"sb28"|"sub218"=>"Double subwoofer",
                "mitus118fsa"|"xsub118sa"|"sub118"|"sub115"=>"Single subwoofer",
                "monitor12"|"monitor15"=>"Wedge monitor",
                _ if yes(params,"tripod")=>"Speaker on stand",
                _=>"Speaker",
            }.into();
            if o.kind=="Line array"{o.surface.modules=num(params,"modules",4.).round().clamp(1.,24.) as u8;o.surface.splay=num(params,"splay",3.).clamp(0.,10.);}
        }
        if kind=="screen" && params["module"].is_string(){
            if let Some(module)=["500x500","500x1000","960x960","640x480","600x337"].iter().position(|v|Some(*v)==params["module"].as_str()){
                let g=LedGrid{module,cols:num(params,"cols",8.) as u16,rows:num(params,"rows",4.) as u16,pitch:num(params,"pitch",3.9)};
                if g.valid(){o.surface.led=Some(g);}
            }
        }
        if let Some(params)=params.as_object(){
            let handled=|key:&str|match key{
                "door"|"handrail"|"system"|"module"|"cols"|"rows"|"pitch"|"length"|"shape"=>true,
                "count"=>kind=="crowd",
                "tripod"=>kind=="speaker",
                "model"=>kind=="speaker"&&o.kind!="Speaker",
                "modules"|"splay"=>o.kind=="Line array",
                _=>false,
            };
            if params.keys().any(|k|!handled(k)){notes.insert(format!("{name} — dimensions imported with generic construction details."));}
        }
    }
    let (page_names,pages)=index_list(&input["pages"],20)?;s.pages=page_names;
    let (track_names,tracks)=index_list(&input["cues"]["tracks"],16)?;s.tracks=track_names;
    for row in items(&input["profiles"]){if let (Some(id),Some(p))=(row["id"].as_str(),catalog::read_profile(row)){modes.insert(id.to_string(),s.profiles.len());s.profiles.push(p);}}
    if items(&input["fixtures"]).len()>8192{return Err("The source exceeds the fixture limit.".into())}
    for row in items(&input["fixtures"]){let orig=word(row,"id","");let profile=word(row,"profileId","");let name=word(row,"name","Fixture");
        if orig.is_empty()||lamps.contains_key(orig){return Err(format!("Invalid fixture identifier for {name}."))}
        if !modes.contains_key(profile){if let Some(mut p)=catalog::read_profile(&fallbacks[profile]){
            p.name=format!("{} · {} ch ({})",p.kind,p.channels.len(),modes.len()+1);modes.insert(profile.into(),s.profiles.len());s.profiles.push(p);
        }}
        let Some(&p)=modes.get(profile)else{notes.insert(format!("Fixture {name} — missing mode {profile}. Import its definition and patch it."));continue};
        let u=u16::try_from(row["universe"].as_u64().unwrap_or(1)).map_err(|_|format!("{name}: invalid universe."))?;
        let a=u16::try_from(row["address"].as_u64().unwrap_or(1)).map_err(|_|format!("{name}: invalid address."))?;
        let id=match s.patch(p,name,u,a,1,false){Ok(ids)=>ids[0],Err(e)=>{notes.insert(format!("Fixture {name} — {e}"));continue}};
        let f=s.fixtures.last_mut().unwrap();f.name=name.into();if row["position"].is_object(){f.pos=vec3(&row["position"]);}
        f.rot=vec3(&row["rotation"]);f.invert_pan=yes(row,"invertPan")^yes(row,"mirrorPan");f.invert_tilt=yes(row,"invertTilt");
        lamps.insert(orig.into(),id);
    }
    for row in items(&input["groups"]){s.groups.push(Group{name:word(row,"name","Group").into(),fixtures:items(&row["fixtures"]).iter().filter_map(Value::as_str).filter_map(|id|lamps.get(id).copied()).collect(),..Default::default()});}
    for row in items(&input["scenes"]){let name=word(row,"name","Scene");let id=s.id();let orig=word(row,"id","");
        if orig.is_empty()||scenes.insert(orig.to_string(),id).is_some(){return Err(format!("Invalid scene identifier for {name}."))}
        let base=looks(row,&s,&lamps,&mut notes,name);
        let steps=items(&row["steps"]).iter().map(|st|Step{looks:looks(st,&s,&lamps,&mut notes,name),length:num(st,"len",1.).clamp(0.5,4.)}).collect();
        let chase=Chase{steps,seconds:num(row,"stepTime",1.).clamp(0.05,120.),beats:num(row,"stepBeats",1.).clamp(0.25,16.),crossfade:num(row,"xfade",0.5).clamp(0.,1.),speed:num(row,"speed",1.).clamp(0.125,8.),sync:yes(row,"sync"),mode:match word(row,"repeat","loop"){"once"=>1,"pingpong"=>2,"random"=>3,_=>0}};
        s.scenes.push(Scene{id,name:name.into(),page:pages.get(word(row,"page","main")).copied().unwrap_or(0),color:color(&row["color"],[153,111,224]),flash:word(row,"mode","toggle")=="flash",fade:num(row,"fadeIn",0.).max(0.),looks:base,level:1.,chase,merge:MergeMode::Htp,source_fx:None,..Default::default()});
        if (num(row,"fadeOut",0.)-num(row,"fadeIn",0.)).abs()>0.001||yes(row,"pinned")||items(&row["steps"]).iter().any(|step|!step["xf"].is_null()){
            notes.insert(format!("{name} — check pinned status and individual fade settings."));}
    }
    for row in items(&input["palettes"]){let name=word(row,"name","Palette");let map=looks(row,&s,&lamps,&mut notes,name);
        if let Some(p)=map.values().next(){s.palettes.push((name.into(),*p));notes.insert(format!("{name} — palette uses the first fixture look across the selection."));}}
    let clock=&input["cues"]["timecode"];s.bpm=num(&clock["grid"],"bpm",120.).clamp(20.,400.);s.fps=match clock["fps"].as_u64(){Some(24)=>24,Some(25)=>25,_=>30};
    for row in items(&input["cues"]["list"]){let name=word(row,"name","Cue");let track=word(row,"track","main");let action=match word(row,"kind","look"){
        "blackout"=>CueAction::Blackout{all:track=="*"||row["track"].is_null()},
        "strobe"=>CueAction::Strobe{duration:num(row,"duration",1.).clamp(0.1,60.),rate:num(row,"rate",12.).clamp(1.,15.),mode:match word(row,"mode","all"){"slide"=>1,"bounce"=>2,"random"=>3,_=>0},white:yes(row,"white")},_=>CueAction::Look};
        let scene=scenes.get(word(row,"sceneId","")).copied().unwrap_or(0);if action==CueAction::Look&&scene==0{notes.insert(format!("Cue {name} — missing scene."));continue}
        s.cues.push(Cue{scene,name:name.into(),timed:row["tc"].is_number(),at:num(row,"tc",0.).max(0.),fade:num(row,"fade",s.scene(scene).map_or(0.,|sc|sc.fade)).max(0.),hold:num(row,"wait",0.).max(0.),follow:yes(row,"auto"),track:tracks.get(track).copied().unwrap_or(0),action,..Default::default()});
        if row["times"].is_object(){notes.insert(format!("Cue {name} — review individual attribute timings."));}
    }
    for row in items(&input["midi"]["mappings"]){let a=&row["action"];let target=match word(a,"type",""){"scene"=>"Scene","sceneHold"=>"Hold scene","grandMaster"=>"Grand master","blackout"=>"Blackout","tap"=>"Tap tempo","cueGo"=>"Next cue","cueBack"=>"Previous cue","releaseAll"=>"Release",
        other=>{notes.insert(format!("MIDI — reassign {other}."));continue}};
        let scene=scenes.get(word(a,"sceneId","")).copied().unwrap_or(0);
        if matches!(target,"Scene"|"Hold scene")&&scene==0{notes.insert("MIDI — reassign the control for a missing scene.".into());continue}
        if row["device"].as_str().is_some_and(|d|!d.is_empty()){notes.insert("MIDI — select the matching input device before using its controls.".into());}
        s.midi.push(crate::midi::Mapping{status:if word(row,"kind","note")=="cc"{0xb0}else{0x90}|((num(row,"channel",1.) as u8).clamp(1,16)-1),key:(num(row,"number",0.) as u8).min(127),target:target.into(),scene,group:0});
    }
    for song in items(&input["setlist"]["songs"]){notes.insert(format!("Set list — set up the song “{}” and its reference track separately.",word(song,"name","Song")));}
    if !items(&input["keyboard"]["mappings"]).is_empty(){notes.insert("Custom keyboard assignments — scenes use this desk’s page shortcuts.".into());}
    if num(clock,"offsetMs",0.)!=0.||num(clock,"recLatencyMs",0.)!=0.{notes.insert("Timecode — recheck source latency and clock offset.".into());}
    crate::files::validate(&s)?;Ok((s,notes.into_iter().collect()))
}
