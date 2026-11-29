use super::*;
use crate::model::{evaluate, v, Cue, CueAction, Looks, Matricks, MergeMode, PresetKind, Program, Scene, Show};
use eframe::egui;
use std::{path::{Path,PathBuf}, fs};
use serde_json::json;

pub(super) struct Scratch(pub(super) PathBuf);
impl Scratch {
    pub(super) fn new(label:&str)->Self{
        let suffix=getrandom::u64().unwrap();
        let dir=std::env::temp_dir().join(format!("lumora-{label}-{suffix:x}"));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}

#[test]
fn stage_dimensions_match_reference_and_preserve_locked_scenery(){
    let mut show=Show::default();let id=show.add_object(0).unwrap();
    assert_eq!(show.stage.objects[0].pos,v(-4.5,6.,-3.));
    show.add_hall(20.,25.,4.).unwrap();let room=&show.stage.objects[1..];
    assert_eq!(room.len(),5);assert_eq!(room[0].pos,v(0.,2.,-5.125));assert_eq!(room[1].pos,v(0.,2.,19.875));
    assert_eq!(room[2].pos,v(-10.,2.,7.375));assert_eq!(room[3].pos,v(10.,2.,7.375));
    assert_eq!(room[4].pos,v(0.,4.15,7.375));assert_eq!(room[4].size,v(20.25,0.3,25.25));assert!(room[1].surface.doorway);
    show.stage.objects[0].surface.locked=true;let mut desk=Desk::new(show);desk.transform_selection(id,v(40.,9.,5.),false);
    assert_eq!(desk.show.stage.objects[0].pos,v(-4.5,6.,-3.));
    assert_eq!(stage_tools::LedGrid::default().resolution(),[1026,513]);
    let initial=desk.show.stage.objects.len();assert!(desk.show.add_hall(121.,14.,6.).is_err());assert_eq!(initial,desk.show.stage.objects.len());

    let mut stage=model::Stage::default();
    let projection=render::Projection::new(&render::Camera::default(),640,400,&stage);
    for (platform,target) in [(true,v(1.,stage.height,0.)),(false,v(1.,0.,0.)),(true,v(6.,0.,6.))]{
        stage.platform=platform;
        let [x,y]=projection.screen(target).unwrap();
        let actual=projection.aim_point(x,y,&stage).unwrap();
        assert!((actual-target).len()<0.001,"expected {target:?}, found {actual:?}");
    }
}

#[test]
fn saved_stage_settings_match_the_stage_limits(){
    let dir=Scratch::new("stage-limits");
    let sheet=[("stage width",12.),("stage depth",8.),("deck height",1.),("rig height",6.),("haze",0.5),
        ("minimum width",2.),("minimum depth",2.),("minimum deck height",0.),("minimum rig height",2.),
        ("maximum width",60.),("maximum depth",40.),("maximum deck height",3.),("maximum rig height",20.)];
    let value=|name:&str|sheet.iter().find(|row|row.0==name).unwrap().1;
    let ctx=egui::Context::default();
    for (case,input,names,haze) in [
        ("new",None,["stage width","stage depth","deck height","rig height"],value("haze")),
        ("lower",Some(-1),["minimum width","minimum depth","minimum deck height","minimum rig height"],0.),
        ("upper",Some(100),["maximum width","maximum depth","maximum deck height","maximum rig height"],1.),
    ]{
        let mut desk=Desk::default();
        if let Some(n)=input{
            let path=dir.0.join(format!("{case}.json"));
            let source=json!({"version":2,"fixtures":[],"scenes":[],"stage":{"width":n,"depth":n,"height":n,"trussHeight":n,"haze":n}});
            fs::write(&path,source.to_string()).unwrap();
            desk.do_file(desk::FileAction::Open,path).unwrap();
        }else{desk.replace(desk::Replace::Empty,&ctx,true);}
        let path=dir.0.join(format!("{case}.lumora"));
        desk.do_file(desk::FileAction::Save,path.clone()).unwrap();
        let file:serde_json::Value=serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let actual=["width","depth","height","rig","haze"].map(|key|file["stage"][key].as_f64().unwrap());
        let [w,d,h,r]=names.map(value);
        assert_eq!(actual,[w,d,h,r,haze]);
        println!("Lumora saved stage {case} (width, depth, deck, rig, haze): {actual:?}");
    }
}

#[test]
fn led_wall_preserves_size_and_renders_its_cabinets(){
    let mut show=Show::default();
    let id=show.add_object(4).unwrap();
    let wall=&mut show.stage.objects[0];
    assert_eq!(wall.kind,"LED wall");
    let grid=stage_tools::LedGrid{cols:3,rows:2,..Default::default()};
    wall.surface.led=Some(grid);
    let size=v(4.,2.,0.12);
    wall.size=size;
    let mut desk=Desk::new(show);
    let ctx=egui::Context::default();
    let _=ctx.run(Default::default(),|ctx|{egui::CentralPanel::default().show(ctx,|ui|desk.surface_controls(ui,id));});
    assert_eq!(desk.show.stage.objects[0].size,size);
    let drawing=|show:&Show,time|serde_json::to_value(render::client_geometry(show,&Looks::new(),time,&Default::default())).unwrap();
    let tiled=drawing(&desk.show,0.);
    assert_eq!(tiled["images"].as_array().unwrap().len(),1);
    assert_ne!(tiled["images"],drawing(&desk.show,1.)["images"]);
    desk.show.stage.objects[0].surface.led=None;
    assert_eq!(tiled["rods"].as_array().unwrap().len(),drawing(&desk.show,0.)["rods"].as_array().unwrap().len()+3);
}

#[test]
fn patch_record_cues_output_save_and_open_again(){
    let dir=Scratch::new("show");let mut show=Show::default();
    let ids=show.patch(0,"Wash",1,1,2,false).unwrap();assert!(show.patch(1,"Collision",1,12,1,false).is_err());
    assert_eq!(show.free_address(1,0,1),Some(23));let mut desk=Desk::new(show);
    desk.sel=ids.iter().copied().collect();desk.edit_lamps(|l|{l.dim=0.8;l.rgb=[25,120,230]});desk.record();
    let a=desk.show.scenes[0].id;desk.sel=std::collections::BTreeSet::from([ids[1]]);desk.selected_only=true;
    desk.edit_lamps(|l|{l.dim=0.4;l.rgb=[255,40,30]});desk.record();let b=desk.show.scenes[1].id;
    desk.show.tracks.push("Accent".into());for (track,scene) in [(0,a),(1,b)]{desk.show.cues.push(Cue{track,scene,name:"Cue".into(),at:track as f32,timed:true,action:CueAction::Look,fade:0.,hold:1.,follow:true,..Default::default()});}
    desk.release();desk.fire_cue(0);desk.fire_cue(1);let look=desk.source();
    assert_eq!(look[&ids[0]].rgb,[25,120,230]);assert_eq!(look[&ids[1]].rgb,[255,40,30]);
    let buf=output::frames(&desk.show,&look,0.);assert_eq!(buf[&1][5],204);assert_eq!(&buf[&1][7..10],&[25,120,230]);assert_eq!(buf[&1][16],102);
    let path=dir.0.join("night.lumora");desk.do_file(desk::FileAction::Save,path.clone()).unwrap();let reopened=Desk::open_document(&path).unwrap();assert_eq!(reopened.show,desk.show);
    let art=output::packet(output::Protocol::ArtNet,2,3,&[1;16],100,false,&buf[&1]).unwrap();
    assert_eq!(&art[..8],b"Art-Net\0");assert_eq!(&art[14..18],&[1,0,2,0]);assert_eq!(&art[18..],&buf[&1]);
    let sacn=output::packet(output::Protocol::Sacn,7,3,&[1;16],100,true,&buf[&1]).unwrap();
    assert_eq!(sacn.len(),638);assert_eq!(&sacn[108..115],&[100,0,0,3,0x40,0,7]);assert_eq!(&sacn[126..],&buf[&1]);assert!(output::packet(output::Protocol::ArtNet,32769,1,&[0;16],100,false,&[0;512]).is_err());
    println!("Two-track show: dimmer levels {} and {}. Art-Net {} bytes and sACN {} bytes, each carrying the 512 monitored levels.",buf[&1][5],buf[&1][16],art.len(),sacn.len());
}

#[test]
fn chase_timing_and_strobe_match_reference_boundaries(){
    let steps=[50,100,200].map(|v|playback::Step{looks:Looks::from([(1,Program{rgb:[v,0,0],..Default::default()})]),length:1.});
    let mut chase=playback::Chase{steps:steps.to_vec(),..Default::default()};
    let at=|c:&playback::Chase,t|{let (a,b,u)=c.blend(t,0.).unwrap();playback::faded(a,b,u)[&1].rgb[0]};
    assert_eq!(at(&chase,0.),50);assert_eq!(at(&chase,1.25),75);assert_eq!(at(&chase,2.75),200);
    chase.mode=2;assert_eq!(at(&chase,3.75),100);chase.mode=1;assert_eq!(at(&chase,10.),200);
    assert!(playback::strobe_lit(0,0.04,8.,0,2));assert!(!playback::strobe_lit(0,0.05,8.,0,2));
    assert!(playback::strobe_lit(1,0.13,8.,1,2));assert!(!playback::strobe_lit(1,0.13,8.,0,2));
}

#[test]
fn reference_audio_and_bounded_cue_assignment(){
    let mut samples=vec![0f32;11025*20];
    for beat in 0..40{let start=(beat as f32*11025./2.).round() as usize;for i in 0..550{samples[start+i]=(if beat%4==0{1.0}else{0.65})*(-(i as f32)/80.).exp()*(std::f32::consts::TAU*180.*i as f32/11025.).sin();}}
    let track=music::analyze(&samples).unwrap();let slots=track.assign(&[None;4],false,2,false);
    println!("Measured {:.3} BPM, first downbeat {:.3} s, cues {slots:?}",track.bpm,track.first);
    assert!((track.bpm-120.).abs()<0.6);
    let slots:Vec<_>=slots.into_iter().flatten().collect();assert_eq!(slots.len(),4);
    assert!((track.first-1.999936).abs()<0.015);
    assert_eq!(slots,[2.0,6.0,10.0,14.0]);
    for (t,next) in slots.iter().zip(slots.iter().skip(1)){assert!((next-t-4.).abs()<0.04)}
    let locked=track.assign(&[Some(0.),None,Some(12.),None],true,1,true);assert_eq!(locked[0],None);assert_eq!(locked[2],None);
    assert!(locked[1].unwrap()>0.&&locked[1].unwrap()<12.);assert!(locked[3].unwrap()>12.);
    assert!(music::analyze(&[0.;100]).is_err());
}

#[test]
fn import_report_and_client_export_leave_original_intact(){
    let dir=Scratch::new("import");let source=dir.0.join("tour.json");
    let original=json!({"version":2,"name":"Tour </script>","stage":{"width":14,"depth":9,"trussHeight":6.5,"objects":[{"type":"screen","name":"Wall","params":{"cols":8,"rows":4,"pitch":3.9,"module":"500x500"}},{"type":"plan","name":"PrivatePlanMarker"}]},
        "fixtures":[{"id":"a","profileId":"rgb","name":"Lamp","universe":1,"address":10}],
        "scenes":[{"id":"red","name":"Intro","values":{"a":{"red":255,"green":12,"blue":8}}}],
        "cues":{"list":[{"sceneId":"red","tc":2},{"kind":"blackout","track":"*","tc":7}]},
        "keyboard":{"mappings":[{"key":"G"}]}});
    let bytes=serde_json::to_vec(&original).unwrap();fs::write(&source,&bytes).unwrap();let mut desk=Desk::open_document(&source).unwrap();
    assert!(desk.path.is_none()&&desk.dirty&&desk.import_report);assert!(desk.import_notes.iter().any(|m|m.contains("keyboard")));
    assert_eq!(desk.show.fixtures.len(),1);assert_eq!(desk.show.stage.objects.len(),2);assert_eq!(desk.show.cues.len(),2);
    assert!(desk.do_file(desk::FileAction::Save,source.clone()).is_err());assert_eq!(fs::read(&source).unwrap(),bytes);
    desk.fire_cue(0);assert_eq!(desk.source()[&desk.show.fixtures[0].id].rgb,[255,12,8]);desk.fire_cue(1);assert!(desk.show.on_air.is_empty());
    let dest=dir.0.join("Tour.lumora");desk.do_file(desk::FileAction::Save,dest.clone()).unwrap();assert_eq!(Desk::open_document(&dest).unwrap().show,desk.show);
    let viewer=dir.0.join("client.html");desk.do_file(desk::FileAction::Client,viewer.clone()).unwrap();let html=fs::read_to_string(viewer).unwrap();assert!(!html.contains("PrivatePlanMarker")&&!html.contains("Tour </script>"));assert!(html.contains("Tour \\u003c/script>"));
    let json=html.split("id=\"scene\">").nth(1).unwrap().split("</script>").next().unwrap();let payload:serde_json::Value=serde_json::from_str(json).unwrap();
    assert!(payload["drawing"]["faces"].as_array().unwrap().len()>10);assert_eq!(payload["fixtures"],1);
}

#[test]
fn imported_tracks_keep_their_lights_during_a_momentary_scene(){
    let source=json!({"version":2,"stage":{"platform":false,"objects":[
        {"type":"crowd","params":{"count":100}},{"type":"speaker","params":{"model":"k1","modules":8,"splay":3}}]},
        "fixtures":[{"id":"a","profileId":"drgb","address":1},{"id":"b","profileId":"mhwash11","address":5}],
        "scenes":[{"id":"wash","values":{"a":{"dimmer":128,"red":20}}},
            {"id":"move","values":{"b":{"dimmer":255}},"effects":[{"type":"saw","fixtures":["b"],"beats":1},{"type":"tiltSaw","fixtures":["b"],"beats":1,"size":0.1}]}],
        "cues":{"tracks":[{"id":"main"},{"id":"accent"}],"list":[{"sceneId":"wash","tc":0},{"sceneId":"move","track":"accent","tc":1},
            {"kind":"blackout","track":"accent","tc":2},{"kind":"blackout","tc":3}]},
        "midi":{"mappings":[{"kind":"note","channel":2,"number":60,"action":{"type":"sceneHold","sceneId":"wash"}},
            {"kind":"cc","action":{"type":"encoder"}}]}});
    let (show,notes)=legacy::import(&source,Path::new("tracks.json")).unwrap();
    assert!(!show.stage.platform);assert_eq!(show.stage.objects[0].surface.audience,100);
    let array=&show.stage.objects[1];assert_eq!((array.kind.as_str(),array.surface.modules,array.surface.splay),("Line array",8,3.));
    assert!(notes.iter().any(|s|s.contains("encoder")));assert_eq!(show.midi[0].status,0x91);assert_eq!(show.midi[0].target,"Hold scene");
    let mut desk=Desk::new(show);let a=desk.show.fixtures[0].id;let b=desk.show.fixtures[1].id;let hold=desk.show.midi[0].scene;
    desk.fire_cue(0);desk.fire_cue(1);assert_eq!(desk.source()[&a].rgb,[20,255,255]);
    let look=desk.source()[&b];let lamp=desk.show.fixture(b).unwrap();
    let first=model::evaluate(look,0,1,0.,&desk.show,lamp);
    let half=model::evaluate(look,0,1,0.5,&desk.show,lamp);
    assert_eq!((first.dim,half.dim),(1.,0.125));assert!((first.tilt-half.tilt+13.5).abs()<0.01);
    desk.flash(hold,true);assert_eq!(desk.source()[&b].dim,0.);
    desk.flash(hold,false);assert_eq!(desk.source()[&b],look);
    desk.fire_cue(2);assert_eq!(desk.source()[&a].dim,128./255.);assert_eq!(desk.source()[&b].dim,0.);
    desk.fire_cue(3);assert!(desk.show.on_air.is_empty());
}

#[test]
fn fixture_library_loads_a_mode_with_real_channel_homes(){
    let dir=Scratch::new("library");
    let profile=catalog::read_profile(&json!({"name":"Bench","panRange":530,"tiltRange":280,"channels":[
        {"attr":"other","label":"Macro","default":85},{"attr":"pan","default":76},{"attr":"panFine","default":29},{"attr":"tilt"},
        {"attr":"strobe","ranges":[{"from":0,"to":31,"kind":"closed"},{"from":32,"to":63,"kind":"open"},{"from":64,"to":255,"kind":"strobe"}]},
        {"attr":"red","default":103},{"attr":"green"},{"attr":"dimmer"}]})).unwrap();
    assert!(profile.shutter_lit(32./255.,0.5));assert!(!profile.shutter_lit(0.,0.));
    let mut s=Show::default();s.profiles.push(profile);let index=s.profiles.len()-1;let id=s.patch(index,"Bench",1,505,1,false).unwrap()[0];
    assert_eq!(&output::frames(&s,&Looks::new(),0.)[&1][504..],&[85,76,29,128,32,103,255,0]);
    s.fixtures[0].channels.insert(0,33);assert_eq!(output::frames(&s,&Looks::from([(id,Program::default())]),0.)[&1][504],33);
    let path=dir.0.join("patch.lumora");files::save(&path,&s).unwrap();
    let reopened=Desk::open_document(&path).unwrap();assert_eq!(reopened.show,s);
    assert_eq!(output::frames(&reopened.show,&Looks::new(),0.),output::frames(&s,&Looks::new(),0.));
}

#[test]
fn space_and_escape_work_via_the_window(){
    use egui::{Event,Key,Pos2,Rect,Vec2,Modifiers};
    let mut desk=Desk::default();let ctx=egui::Context::default();style::setup(&ctx);
    fn run(d:&mut Desk,c:&egui::Context,t:f64,events:Vec<Event>)->egui::FullOutput{
        c.run(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(1240.,790.))),time:Some(t),events,focused:true,..Default::default()},|ctx|d.ui(ctx))
    }
    let scene=desk.show.scenes[0].id;desk.switch_scene(scene,true,Some(0.));run(&mut desk,&ctx,0.,vec![]);assert!(!desk.show.on_air.is_empty());
    let press=|key|Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers:Modifiers::NONE};
    run(&mut desk,&ctx,0.1,vec![press(Key::Space)]);assert!(desk.black);assert!(desk.live.values().all(|p|p.dim==0.));
    run(&mut desk,&ctx,0.2,vec![press(Key::Escape)]);assert!(desk.show.on_air.is_empty());
}

#[test]
fn rotation_updates_a_still_stage_and_stops_when_released() {
    let mut show=Show::default();
    let spot=optics::templates().into_iter().map(|p|p.1).find(|p|p.name.starts_with("Moving spot with")).unwrap();
    let index=show.profiles.len();show.profiles.push(spot);
    let id=show.patch(index,"Spot",1,1,1,false).unwrap()[0];
    show.programmer.insert(id,Program{prism:200,prism_rot:160,gobo:66,..Default::default()});
    let mut d=Desk::new(show);let ctx=egui::Context::default();
    let frame=|d:&mut Desk,time|{let _=ctx.run(egui::RawInput{time:Some(time),..Default::default()},|ctx|{
        d.tick(ctx);d.texture(ctx,520,340);});d.stage_frame.as_ref().unwrap().pixels.clone()};
    let a=frame(&mut d,100.);let b=frame(&mut d,100.08);
    assert!(a.pixels.iter().zip(&b.pixels).filter(|(a,b)|a!=b).count()>20);
    d.show.programmer.get_mut(&id).unwrap().prism=0;
    let a=frame(&mut d,100.16);let b=frame(&mut d,100.24);
    assert!(std::sync::Arc::ptr_eq(&a,&b));
}

#[test]
fn older_beam_modes_regain_their_optics_without_touching_the_source() {
    let builtins:serde_json::Value=serde_json::from_str(include_str!("builtin_modes.json")).unwrap();
    let mut p=catalog::read_profile(&builtins["own-contour-7r-16"]).unwrap();
    let expected=p.clone();p.name="Moving head · 16 ch (22)".into();
    p.kind="Moving head".into();p.gobos.clear();p.prism_on.clear();
    let mut show=Show::default();let i=show.profiles.len();show.profiles.push(p);
    show.patch(i,"7R",1,1,1,false).unwrap();
    let dir=Scratch::new("older-beam");let path=dir.0.join("saved.cueframe");
    let original=serde_json::to_vec(&show).unwrap();fs::write(&path,&original).unwrap();
    let desk=Desk::open_document(&path).unwrap();let p=&desk.show.profiles[i];
    assert_eq!((&p.kind,&p.gobos,&p.prism_on),(&expected.kind,&expected.gobos,&expected.prism_on));
    assert_eq!(fs::read(path).unwrap(),original);
}

#[test]
fn user_gobo_image_survives_patch_save_and_projection() {
    let dir=Scratch::new("wheel-art");let path=dir.0.join("wheel.json");
    let def=json!({"name":"Test beam","visual":"beam","channels":[{"attr":"gobo","gobos":[
        {"from":8,"to":255,"gobo":"custom","image":"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAAASElEQVR4nO3RMQoAIAxD0TT3v3OddJcKGfxvcql8iPS72o/u7qvDqnM74RefEDBhhZkAMUGYCRAThJkAMUGYCRAThPn7AChtASB6BDZXrcroAAAAAElFTkSuQmCC"}]},"frost","goboRotation","prismRotation","dimmer"]});
    fs::write(&path,def.to_string()).unwrap();let mut show=Show::default();files::import_patch(&path,&mut show).unwrap();
    let i=show.profiles.len()-1;show.patch(i,"Test",1,1,1,false).unwrap();
    show.fixtures.last_mut().unwrap().home=Program{gobo:8,..Default::default()};
    let saved=dir.0.join("show.lumora");files::save(&saved,&show).unwrap();
    let desk=Desk::open_document(&saved).unwrap();let p=&desk.show.profiles[i];
    assert_eq!(p.kind,"Beam");assert_eq!(p.channels[2],"goboRotation");assert_eq!(p.channels[3],"prismRotation");
    let mask=optics::slot_image(p,8).unwrap().mask().unwrap();
    assert!(mask.sample(0.3,0.5)>0.6 && mask.sample(0.7,0.5)<0.01);
    let data=serde_json::to_value(render::client_geometry(&desk.show,&Looks::new(),0.,&Default::default())).unwrap();
    assert_eq!(data["rays"][0][0]["gobo"],14);assert!(data["masks"]["14"].as_str().unwrap().len()>100);
}
#[test]
fn bundled_library_loads_and_searches(){
    let lib=catalog::Catalog::installed().unwrap();
    assert!(lib.entries.len()>=2417,"{}",lib.entries.len());assert!(lib.brands>=150,"{}",lib.brands);
    let all=lib.search("",None,None);assert_eq!(all.len(),lib.entries.len());
    let movers=lib.search("",Some("moving"),None);assert!(movers.iter().all(|&i|lib.entries[i].kind=="moving"));
    let sixteen=lib.search("",None,Some(16));assert!(!sixteen.is_empty()&&sixteen.iter().all(|&i|lib.entries[i].modes.contains(&16)));
    let spica=lib.search("5 STAR spíca",None,None);assert!(spica.iter().any(|&i|lib.entries[i].model=="Spica 250M"));
    let compact=lib.search("spica250m",None,None);assert!(!compact.is_empty());
    let i=lib.entries.iter().position(|e|e.model=="Spica 250M").unwrap();
    assert!(lib.modes(i).unwrap().iter().any(|p|p.channels.len()==16));
    let folder=catalog::Catalog::open(Path::new(concat!(env!("CARGO_MANIFEST_DIR"),"/library")));assert_eq!(folder.unwrap().entries.len(),2417);
}
#[test]
fn effect_machines_fire_from_the_intensity(){
    let t=optics::templates();
    for name in ["RGB animation laser","DMX fog machine","Hazer","DMX confetti","CO2 jet","Cold spark","DMX flame machine (1","DMX flame machine with safety"]{
        let (g,p)=t.iter().find(|(_,p)|p.name.starts_with(name)).unwrap_or_else(||panic!("{name}"));
        assert!(p.is_effect(),"{name}");assert!(*g=="Special effects"||*g=="Lasers, LED bars and blinders");
    }
    assert!(t.iter().filter(|(g,_)|*g=="My equipment").count()>=14);
    let flame=t.into_iter().map(|x|x.1).find(|p|p.name.starts_with("DMX flame machine with safety")).unwrap();
    let mut s=Show::default();s.profiles.push(flame);let id=s.patch(s.profiles.len()-1,"Flame",1,1,1,false).unwrap()[0];
    let off=Program{dim:0.,..Default::default()};assert_eq!(&output::frames(&s,&Looks::from([(id,off)]),0.)[&1][0..2],&[0,0]);
    let half=Program{dim:0.5,..Default::default()};assert_eq!(&output::frames(&s,&Looks::from([(id,half)]),0.)[&1][0..2],&[255,128]);
}
#[test]
fn effect_machines_draw_on_stage(){
    let mut d=Desk::default();let mut s=Show::default();
    for (n,name) in ["RGB animation laser","DMX fog machine","DMX confetti","CO2 jet","Cold spark","DMX flame machine (1"].iter().enumerate(){
        let p=optics::templates().into_iter().map(|x|x.1).find(|p|p.name.starts_with(name)).unwrap();
        s.profiles.push(p);let id=s.patch(s.profiles.len()-1,name,9,1+n as u16*16,1,true).unwrap()[0];
        let f=s.fixtures.iter_mut().find(|f|f.id==id).unwrap();f.pos=v(-5.+2.*n as f32,s.stage.height+0.15,1.);f.rot=v(0.,0.,0.);
        f.home.dim=1.;
    }
    d.show=s;d.live=d.show.fixtures.iter().map(|f|(f.id,f.home)).collect();
    let img=render::StageCache::default().draw(0,&d.show,&d.live,&d.camera,1200,700,d.grid,true,2.0,d.cutaway,&d.phases);
    let lit=img.pixels.pixels.iter().filter(|c|{let [r,g,b,_]=c.to_array();r>200&&g>90&&b<80}).count();assert!(lit>200,"warm effect pixels {lit}");
    if std::env::var_os("LUMORA_SHOTS").is_some(){desk::save_image(&Path::new(env!("CARGO_MANIFEST_DIR")).join("shots/effects.png"),&img.pixels).unwrap();}
}
#[test]
fn fixture_models_close_up(){
    let mut d=Desk::default();let mut s=Show::default();
    let t=optics::templates();
    let picks=["LED PAR dimmer + RGBW","Moving wash RGBW (11","Moving beam 7R","Mini moving spot 30–60 W (11","Pixel LED bar 8","LED strobe","Dimmer (1","Mini Brute 4","LED PAR 18× RGBWA"];
    for (n,name) in picks.iter().enumerate(){
        let p=t.iter().map(|x|&x.1).find(|p|p.name.starts_with(name)).unwrap_or_else(||panic!("{name}")).clone();
        s.profiles.push(p);let id=s.patch(s.profiles.len()-1,name,10,1+n as u16*60,1,false).unwrap()[0];
        let f=s.fixtures.iter_mut().find(|f|f.id==id).unwrap();f.pos=v(-4.+0.9*n as f32,3.0,0.);f.rot=v(0.,0.,0.);f.home.dim=0.6;f.home.tilt=35.;f.home.pan=-15.;
    }
    d.show=s;d.show.stage.haze=0.15;d.live=d.show.fixtures.iter().map(|f|(f.id,f.home)).collect();
    d.camera.target=v(0.,2.7,0.);d.camera.eye_at(v(-0.4,2.1,3.6));
    let img=render::StageCache::default().draw(0,&d.show,&d.live,&d.camera,1400,700,false,true,1.0,d.cutaway,&d.phases);
    if std::env::var_os("LUMORA_SHOTS").is_some(){desk::save_image(&Path::new(env!("CARGO_MANIFEST_DIR")).join("shots/models.png"),&img.pixels).unwrap();}
}
#[test]
fn presets_update_referencing_scenes_selectively(){
    let mut d=Desk::default();
    let f0=d.show.fixtures[0].id;
    d.sel=[f0].into_iter().collect();
    d.edit_lamps(|p|{p.rgb=[255,20,40];p.pan=25.;p.dim=0.8;});
    let col_pid=d.store_preset(PresetKind::Color,"Red");
    d.edit_lamps(|p|{p.rgb=[20,40,255];p.pan=45.;p.tilt=-15.;});
    let pos_pid=d.store_preset(PresetKind::Position,"Stage Center");
    // Reference both selective presets on f0 and save into a new scene
    d.apply_preset(col_pid);
    d.apply_preset(pos_pid);
    d.record();
    let sc_id=d.show.scenes.last().unwrap().id;
    d.switch_scene(sc_id,true,Some(0.));
    let initial=d.source()[&f0];
    assert_eq!(initial.rgb,[255,20,40]);
    assert!((initial.pan-45.).abs()<0.1 && (initial.tilt+15.).abs()<0.1);
    // Updating the Color preset must update the scene live without overwriting position
    d.sel=[f0].into_iter().collect();
    d.edit_lamps(|p|{p.rgb=[10,240,120];p.pan=-60.;});
    d.update_preset(col_pid);
    d.clear_programmer();
    let updated=d.source()[&f0];
    assert_eq!(updated.rgb,[10,240,120]);
    assert!((updated.pan-45.).abs()<0.1,"position preset must remain untouched");
}
#[test]
fn htp_temp_merge_mib_and_matricks_console_engine(){
    let mut s=Show::default();
    let id1=s.patch(0,"Wash",1,1,1,false).unwrap()[0];
    let id2=s.patch(0,"Wash",1,20,1,false).unwrap()[0];
    let id3=s.patch(0,"Wash",1,40,1,false).unwrap()[0];
    let id4=s.patch(0,"Wash",1,60,1,false).unwrap()[0];
    let base_id=s.id();
    s.scenes.push(Scene{id:base_id,name:"Base".into(),color:[255,0,0],page:0,flash:false,fade:0.,level:1.,
        looks:Looks::from([(id1,Program{dim:0.8,rgb:[255,0,0],..Default::default()})]),chase:Default::default(),merge:MergeMode::Htp});
    let low_htp=s.id();
    s.scenes.push(Scene{id:low_htp,name:"Low HTP".into(),color:[0,255,0],page:0,flash:false,fade:0.,level:1.,
        looks:Looks::from([(id1,Program{dim:0.3,rgb:[0,255,0],..Default::default()})]),chase:Default::default(),merge:MergeMode::Htp});
    let temp_id=s.id();
    s.scenes.push(Scene{id:temp_id,name:"Temp".into(),color:[0,0,255],page:0,flash:false,fade:0.,level:0.5,
        looks:Looks::from([(id1,Program{dim:1.0,rgb:[0,0,255],..Default::default()})]),chase:Default::default(),merge:MergeMode::Temp});
    let res_htp=s.resolved(&[base_id,low_htp],0.,0.,&Default::default());
    assert!((res_htp[&id1].dim-0.8).abs()<1e-5,"HTP must keep max dimmer");
    let res_temp=s.resolved(&[base_id,temp_id],0.,0.,&Default::default());
    assert!(res_temp[&id1].rgb[2]>100 && res_temp[&id1].rgb[0]>100,"Temp merge should blend channels proportionally to scene level");

    // MIB + per-attribute delay/fade test
    let dark_sc=s.id();
    s.scenes.push(Scene{id:dark_sc,name:"Dark".into(),color:[0,0,0],page:0,flash:false,fade:0.,level:1.,
        looks:Looks::from([(id1,Program{dim:0.,pan:0.,..Default::default()})]),chase:Default::default(),merge:MergeMode::Htp});
    let next_sc=s.id();
    s.scenes.push(Scene{id:next_sc,name:"Reveal".into(),color:[255,255,255],page:0,flash:false,fade:0.,level:1.,
        looks:Looks::from([(id1,Program{dim:1.,pan:72.,tilt:18.,..Default::default()})]),chase:Default::default(),merge:MergeMode::Ltp});
    s.cues.push(Cue{scene:dark_sc,name:"Dark".into(),at:0.,fade:0.,hold:2.,follow:false,track:0,timed:true,action:CueAction::Look,..Default::default()});
    s.cues.push(Cue{scene:next_sc,name:"Reveal".into(),at:2.,fade:2.,hold:4.,follow:false,track:0,timed:true,action:CueAction::Look,delay:1.,pos_fade:Some(4.),color_fade:None,mib:true});
    let mut d=Desk::new(s);
    d.fire_cue(0);
    let mib_look=d.source()[&id1];
    assert!(mib_look.dim<=0.005 && (mib_look.pan-72.).abs()<0.1,"MIB must pre-position dark fixture before next cue");

    // MAtricks symmetrical wings test
    let mut fx_prog=Program{fx:3,beats:4.,size:0.5,spread:1.,matricks:Some(Matricks{groups:0,blocks:1,wings:2,form:0,phase:0.}),..Default::default()};
    fx_prog.dim=1.;
    let p_left=evaluate(fx_prog,0,4,1.0,&d.show,&d.show.fixtures[0]);
    let p_right=evaluate(fx_prog,3,4,1.0,&d.show,&d.show.fixtures[3]);
    assert!((p_left.pan+p_right.pan).abs()<0.1 && (id2!=id3 && id3!=id4),"Wings=2 must mirror pan symmetrically");
}
#[test]
fn command_line_controls_selection_dimmer_and_presets(){
    let mut d=Desk::default();
    d.sel=[d.show.fixtures[0].id].into_iter().collect();
    d.edit_lamps(|p|p.rgb=[0,180,255]);
    d.store_preset(PresetKind::Color,"Cyan");
    assert!(d.run_command_line("fix 1..4 at 75").is_ok());
    assert_eq!(d.sel.len(),4);
    assert!((d.base(d.show.fixtures[1].id).dim-0.75).abs()<1e-4);
    assert!(d.run_command_line("odd at 100").is_ok());
    assert_eq!(d.sel.len(),2);
    assert!((d.base(d.show.fixtures[0].id).dim-1.0).abs()<1e-4);
    assert!(d.run_command_line("color red").is_ok());
    assert_eq!(d.base(d.show.fixtures[0].id).rgb,[255,32,32]);
    assert!(d.run_command_line("preset 1").is_ok());
    assert_eq!(d.base(d.show.fixtures[0].id).rgb,[0,180,255]);
    assert!(d.run_command_line("park 1 200").is_ok());
    assert_eq!(d.parked.get(&(d.mon_u,0)),Some(&200));
    assert!(d.run_command_line("unpark all").is_ok());
    assert!(d.parked.is_empty());
    assert!(d.run_command_line("clear all").is_ok());
    assert!(d.show.programmer.is_empty());
}
#[test]
fn artpoll_and_usb_dmx_pro_packets_match_spec(){
    let poll=output::artpoll_packet();
    assert_eq!(&poll[0..8],b"Art-Net\0");
    assert_eq!(u16::from_le_bytes([poll[8],poll[9]]),0x2000);
    assert_eq!(poll.len(),14);

    let mut reply=[0u8;207];
    reply[0..8].copy_from_slice(b"Art-Net\0");
    reply[8..10].copy_from_slice(&0x2100u16.to_le_bytes());
    reply[10..14].copy_from_slice(&[192,168,1,50]);
    reply[26..33].copy_from_slice(b"CueNode");
    let node=output::parse_artpoll_reply(std::net::Ipv4Addr::new(192,168,1,50),&reply).expect("valid ArtPollReply");
    assert_eq!(node.short_name,"CueNode");

    let mut dmx=[0u8;512];
    dmx[0]=123;
    dmx[511]=250;
    let pkt=output::usb_pro_packet(&dmx);
    assert_eq!(pkt.len(),518);
    assert_eq!(pkt[0],0x7E);
    assert_eq!(pkt[1],6);
    assert_eq!(u16::from_le_bytes([pkt[2],pkt[3]]),513);
    assert_eq!(pkt[4],0);
    assert_eq!(pkt[5],123);
    assert_eq!(pkt[516],250);
    assert_eq!(pkt[517],0xE7);
}
#[test]
fn concert_200_rig_validates_and_saves_cleanly(){
    let dir=Scratch::new("concert");
    let show=Show::concert();
    files::validate(&show).expect("concert show must validate cleanly");
    let beam_count=show.fixtures.iter().filter(|f|show.profiles[f.profile].kind=="Beam").count();
    assert_eq!(beam_count,200);
    assert_eq!(show.fixtures.len(),296);
    assert!(show.presets.len()>=12);
    assert!(show.scenes.len()>=10);
    assert_eq!(show.cues.len(),8);
    let path=dir.0.join("concert.lumora");
    files::save(&path,&show).unwrap();
    let reopened=Desk::open_document(&path).unwrap();
    assert_eq!(reopened.show.fixtures.len(),296);
    if let Ok(dest)=std::env::var("LUMORA_EXPORT_CONCERT"){
        files::save(Path::new(&dest),&show).unwrap();
    }
}
#[test]
fn beat_synced_fx_triggers_arm_and_fire_on_exact_beat(){
    let mut show=Show::default();
    let flame=optics::templates().into_iter().map(|x|x.1).find(|p|p.name.starts_with("DMX flame machine (1")).unwrap();
    let co2=optics::templates().into_iter().map(|x|x.1).find(|p|p.name.starts_with("CO2 jet")).unwrap();
    show.profiles.push(flame);let pf_flame=show.profiles.len()-1;
    show.profiles.push(co2);let pf_co2=show.profiles.len()-1;
    let fid=show.patch(pf_flame,"Flame",1,1,1,false).unwrap()[0];
    let cid=show.patch(pf_co2,"CO2",1,2,1,false).unwrap()[0];
    let mut d=Desk::new(show);
    let ctx=egui::Context::default();
    d.set_pyro_locked(false); // the lock is on by default

    // Beat-quantized trigger arms at beat 1.3 and waits until beat 2.0
    d.fx_quant=desk::BeatQuant::Beat;
    d.fx_beats=1.0;
    d.beat=1.3;
    d.trigger_fx(desk::FxKind::Flame);
    assert_eq!(d.fx_state(desk::FxKind::Flame),(true,false));
    d.beat=1.9;
    d.tick(&ctx);
    assert!(d.live[&fid].dim<0.01 && d.levels[&1][0]==0,"must remain armed until next beat");

    // On beat 2.0 + attack window -> Flame fires at full intensity on 3D + DMX, CO2 stays 0
    d.beat=2.25;
    d.tick(&ctx);
    assert_eq!(d.fx_state(desk::FxKind::Flame),(false,true));
    assert!(d.live[&fid].dim>0.9 && d.levels[&1][0]>230);
    assert_eq!(d.levels[&1][1],0);

    // After burst ends (beat >= 3.0) -> expired cleanly
    d.beat=3.1;
    d.tick(&ctx);
    assert_eq!(d.fx_state(desk::FxKind::Flame),(false,false));
    assert_eq!(d.levels[&1][0],0);

    // Bar quantize + Loop latches AllPyro on Beat 4.0 and toggles off cleanly
    d.fx_quant=desk::BeatQuant::Bar;
    d.fx_loop=true;
    d.beat=2.5;
    d.trigger_fx(desk::FxKind::AllPyro);
    d.beat=3.8;d.tick(&ctx);
    assert_eq!(d.levels[&1][0],0);
    assert_eq!(d.levels[&1][1],0);
    d.beat=4.5;d.tick(&ctx);
    assert!(d.levels[&1][0]>230 && d.levels[&1][1]>230);
    d.trigger_fx(desk::FxKind::AllPyro);
    assert_eq!(d.fx_state(desk::FxKind::AllPyro),(false,false));
    let _=(fid,cid);
}
#[test]
fn multi_fixture_position_preserves_other_axis_and_supports_sym_fan(){
    use crate::position_pad::{PositionEdit,PositionMode};
    let mut d=Desk::new(Show::concert());
    // Select first 4 front beams (which use Position Preset `Fan Out`)
    let mut ids:Vec<u32>=d.show.groups[0].fixtures[0..4].to_vec();
    ids.sort_by(|&a,&b|d.show.fixture(a).unwrap().pos.x.total_cmp(&d.show.fixture(b).unwrap().pos.x).then(a.cmp(&b)));
    d.sel=ids.iter().copied().collect();

    let resolved=|desk:&Desk,id:u32|desk.show.resolve_presets(id,desk.base(id));
    let initial:Vec<(f32,f32)>=ids.iter().map(|&id|{let p=resolved(&d,id);(p.pan,p.tilt)}).collect();

    // 1. Adjust Pan only (Relative) -> EVERY tilt must remain 100% unchanged!
    d.edit_position(PositionEdit{d_pan:12.5,mode:PositionMode::Relative,..Default::default()});
    for (k,&id) in ids.iter().enumerate(){
        let now=resolved(&d,id);
        assert!((now.pan-(initial[k].0+12.5)).abs()<1e-3,"pan shifted cleanly");
        assert!((now.tilt-initial[k].1).abs()<1e-4,"tilt must NOT change when adjusting pan");
    }

    // 2. Adjust Tilt only (Relative) -> EVERY pan must remain unchanged!
    let after_pan:Vec<f32>=ids.iter().map(|&id|resolved(&d,id).pan).collect();
    d.edit_position(PositionEdit{d_tilt:-8.0,mode:PositionMode::Relative,..Default::default()});
    for (k,&id) in ids.iter().enumerate(){
        let now=resolved(&d,id);
        assert!((now.pan-after_pan[k]).abs()<1e-4,"pan must NOT change when adjusting tilt");
        assert!((now.tilt-(initial[k].1-8.0)).abs()<1e-3,"tilt shifted cleanly");
    }

    // 3. Mirror (Sym) pan -> left pair +10°, right pair -10°, tilt untouched!
    let before_sym:Vec<(f32,f32)>=ids.iter().map(|&id|{let p=resolved(&d,id);(p.pan,p.tilt)}).collect();
    d.edit_position(PositionEdit{d_pan:10.0,mode:PositionMode::Mirror,..Default::default()});
    for (k,&id) in ids.iter().enumerate(){
        let now=resolved(&d,id);
        let expected_dp=if k<2{10.0}else{-10.0};
        assert!((now.pan-(before_sym[k].0+expected_dp)).abs()<1e-3);
        assert!((now.tilt-before_sym[k].1).abs()<1e-4);
    }

    // 4. Fan pan -> ends move -20° and +20°, tilt untouched!
    let before_fan:Vec<(f32,f32)>=ids.iter().map(|&id|{let p=resolved(&d,id);(p.pan,p.tilt)}).collect();
    d.edit_position(PositionEdit{d_pan:20.0,mode:PositionMode::Fan,..Default::default()});
    assert!((resolved(&d,ids[0]).pan-(before_fan[0].0-20.0)).abs()<1e-3);
    assert!((resolved(&d,ids[3]).pan-(before_fan[3].0+20.0)).abs()<1e-3);
    for (k,&id) in ids.iter().enumerate(){
        assert!((resolved(&d,id).tilt-before_fan[k].1).abs()<1e-4);
    }

    // 5. Align Pan -> all match lead pan while keeping individual tilts!
    let lead_pan=resolved(&d,ids[0]).pan;
    d.edit_position(PositionEdit{align_pan:true,..Default::default()});
    for (k,&id) in ids.iter().enumerate(){
        let now=resolved(&d,id);
        assert!((now.pan-lead_pan).abs()<1e-4);
        assert!((now.tilt-before_fan[k].1).abs()<1e-4);
    }
}
#[test]
fn blind_mode_isolates_dmx_and_crossfades_on_apply(){
    let mut show=Show::default();
    let id=show.patch(0,"Wash",1,1,1,false).unwrap()[0];
    let live=show.patch(0,"Wash",1,12,1,false).unwrap()[0];
    let mut d=Desk::new(show);
    let ctx=egui::Context::default();
    let tick_at=|desk:&mut Desk,t:f64|{let _=ctx.run(egui::RawInput{time:Some(t),..Default::default()},|c|desk.tick(c));};
    // A live programmer value on the second fixture; the first is dark.
    d.sel=[live].into_iter().collect();d.edit_lamps(|l|l.dim=1.0);
    tick_at(&mut d,1.0);
    assert_eq!((d.levels[&1][5],d.levels[&1][16]),(0,255));

    // Enable Blind and edit programmer to dim = 1.0 -> 3D live preview shows 1.0, DMX stays 0!
    d.set_blind(true);
    d.sel=[id].into_iter().collect();
    d.edit_lamps(|l|{l.dim=1.0;l.rgb=[255,40,40];});
    tick_at(&mut d,1.1);
    assert!((d.live[&id].dim-1.0).abs()<1e-4,"3D preview must show blind edits");
    assert_eq!(d.levels[&1][5],0,"DMX output must stay isolated in Blind mode");
    assert_eq!(d.levels[&1][16],255,"the programmer that was live stays live in Blind");
    // Freeze in Blind holds the DMX look, not the preview.
    d.freeze_pad=true;tick_at(&mut d,1.15);tick_at(&mut d,1.5);
    assert_eq!((d.levels[&1][5],d.levels[&1][16]),(0,255),"freeze in Blind holds DMX");
    d.freeze_pad=false;tick_at(&mut d,1.55);tick_at(&mut d,1.7);
    // A blind edit made to the live fixture must not reach DMX either.
    d.sel=[live].into_iter().collect();d.edit_lamps(|l|l.dim=0.);d.sel=[id].into_iter().collect();
    tick_at(&mut d,1.8);assert_eq!(d.levels[&1][16],255);
    d.show.programmer.insert(live,Program{dim:1.,..Default::default()});

    // Set 2.0s programmer fade and apply blind -> DMX crossfades smoothly instead of snapping!
    d.prog_fade=2.0;
    d.apply_blind();
    tick_at(&mut d,2.8); // elapsed = 1.0s of 2.0s => smooth(0.5) = 0.5 -> dimmer ~128
    assert!(!d.blind);
    assert!((80..=175).contains(&d.levels[&1][5]),"expected mid crossfade dimmer, got {}",d.levels[&1][5]);
    assert_eq!(d.levels[&1][16],255,"the live fixture does not dip during Apply");
    tick_at(&mut d,4.0);
    assert_eq!(d.levels[&1][5],255);
}
#[test]
fn group_masters_and_speed_master_scale_output_and_roundtrip(){
    let dir=Scratch::new("group-master");
    let mut show=Show::default();
    let g1_ids=show.patch(1,"Front",1,1,2,false).unwrap();
    show.groups.push(model::Group{name:"Front".into(),fixtures:g1_ids.clone(),level:0.5,..Default::default()});
    files::validate(&show).expect("valid group master");
    let path=dir.0.join("gm.lumora");
    files::save(&path,&show).unwrap();
    let reopened=Desk::open_document(&path).unwrap();
    assert!((reopened.show.groups[0].level-0.5).abs()<1e-5);

    let mut d=Desk::new(reopened.show);
    let ctx=egui::Context::default();
    d.sel=g1_ids.iter().copied().collect();
    d.edit_lamps(|l|l.dim=1.0);
    let _=ctx.run(egui::RawInput{time:Some(1.0),..Default::default()},|c|d.tick(c));
    assert!((126..=129).contains(&d.levels[&1][0]),"group submaster 50% must scale DMX dimmer, got {}",d.levels[&1][0]);

    // Speed master scales beat progression
    d.speed_mult=2.0;
    let b0=d.beat;
    let _=ctx.run(egui::RawInput{time:Some(1.5),..Default::default()},|c|d.tick(c));
    assert!((d.beat-b0-2.0).abs()<0.05,"2x speed_mult at 120 BPM over 0.5s must advance 2 beats");
}
#[test]
fn midi_wing_maps_scene_faders_group_masters_and_beat_fx(){
    let mut show=Show::default();
    let ids=show.patch(1,"Wash",1,1,2,false).unwrap();
    let flame=optics::templates().into_iter().map(|x|x.1).find(|p|p.name.starts_with("DMX flame machine (1")).unwrap();
    show.profiles.push(flame);
    let fid=show.patch(show.profiles.len()-1,"Flame",1,20,1,false).unwrap()[0];
    show.groups.push(model::Group{name:"Washes".into(),fixtures:ids.clone(),..Default::default()});
    let mut d=Desk::new(show);
    d.sel=ids.iter().copied().collect();
    d.edit_lamps(|l|l.dim=1.0);
    d.record();
    let sid=d.show.scenes[0].id;
    d.clear_programmer();

    d.show.midi=vec![
        midi::Mapping{status:0xb0,key:1,target:"Scene level".into(),scene:sid,..Default::default()},
        midi::Mapping{status:0xb0,key:2,target:"Group master".into(),scene:0,group:d.show.groups[0].id},
        midi::Mapping{status:0xb0,key:3,target:"Speed master".into(),..Default::default()},
        midi::Mapping{status:0x90,key:36,target:"FX: Flame".into(),..Default::default()},
        midi::Mapping{status:0x90,key:37,target:"Blind toggle".into(),..Default::default()},
    ];

    d.handle_midi_message(midi::Message::Control(0xb0,1,64),None);
    assert!((d.show.scene(sid).unwrap().level-64./127.).abs()<1e-3);
    d.handle_midi_message(midi::Message::Control(0xb0,2,32),None);
    assert!((d.show.groups[0].level-32./127.).abs()<1e-3);
    assert!(d.dirty,"MIDI level edits mark the show dirty");
    d.handle_midi_message(midi::Message::Control(0xb0,3,127),None);
    assert!((d.speed_mult-4.0).abs()<1e-3);

    // The flame pad respects the pyro lock, which is on by default.
    let ctx=egui::Context::default();
    d.fx_quant=desk::BeatQuant::Now;
    assert!(d.pyro_locked);
    d.handle_midi_message(midi::Message::Control(0x90,36,127),None);
    assert!(d.fx_triggers.is_empty(),"locked: MIDI flame pad must not arm");
    d.show.programmer.insert(fid,Program{dim:1.,..Default::default()});
    tick_at(&mut d,&ctx,1.0);
    assert_eq!(d.levels[&1][19],0,"locked: flame DMX stays zero");
    d.show.programmer.remove(&fid);
    d.handle_midi_message(midi::Message::Control(0x90,36,0),None);
    d.set_pyro_locked(false);tick_at(&mut d,&ctx,1.02); // unlocking holds pyro until it has been at zero once
    d.handle_midi_message(midi::Message::Control(0x90,36,127),None);
    assert_eq!(d.fx_triggers.len(),1);
    tick_at(&mut d,&ctx,1.05);
    assert!(d.levels[&1][19]>0,"unlocked: the flame fires");
    d.handle_midi_message(midi::Message::Control(0x90,37,127),None);
    assert!(d.blind);
}

// ---- F1 output safety ----------------------------------------------------------------
pub(super) fn frames_digest(f:&output::Frames)->u64{
    // FNV-1a over (universe, 512 bytes) in universe order: stable across Rust versions.
    let mut h:u64=0xcbf29ce484222325;
    for (u,buf) in f{for b in u.to_le_bytes().iter().chain(buf.iter()){h^=*b as u64;h=h.wrapping_mul(0x100000001b3);}}
    h
}
pub(super) fn tick_at(d:&mut Desk,ctx:&egui::Context,t:f64){let _=ctx.run(egui::RawInput{time:Some(t),..Default::default()},|c|d.tick(c));}
/// Pins DMX for a normal show (no effect fixtures, no Blind/lock/freeze use) to the bytes
/// produced at 639b47b, so the safety work cannot change ordinary output.
#[test]
fn dmx_output_is_byte_identical_when_safety_features_are_unused(){
    let mut d=Desk::new(Show::demo());
    let ctx=egui::Context::default();
    let mut got=vec![];
    tick_at(&mut d,&ctx,1.0);got.push(frames_digest(&d.levels));
    let (s0,s1)=(d.show.scenes[0].id,d.show.scenes[1].id);
    d.switch_scene(s0,false,Some(2.0));
    tick_at(&mut d,&ctx,2.0);got.push(frames_digest(&d.levels)); // mid scene fade
    tick_at(&mut d,&ctx,3.5);got.push(frames_digest(&d.levels)); // fade done
    let first=d.show.fixtures[0].id;d.sel=[first].into_iter().collect();
    d.edit_lamps(|p|{p.dim=0.6;p.rgb=[200,40,90];});
    tick_at(&mut d,&ctx,3.6);got.push(frames_digest(&d.levels)); // programmer value
    d.show.groups[0].level=0.5;
    tick_at(&mut d,&ctx,3.7);got.push(frames_digest(&d.levels)); // group below 100%
    d.show.cues.push(Cue{scene:s1,name:"X".into(),fade:2.,hold:1.,..Default::default()});
    d.fire_cue(d.show.cues.len()-1);
    tick_at(&mut d,&ctx,4.7);got.push(frames_digest(&d.levels)); // mid cue crossfade
    d.edit_lamps(|p|p.dim=0.9);d.prog_fade=1.0;d.clear_programmer();
    tick_at(&mut d,&ctx,5.2);got.push(frames_digest(&d.levels)); // mid programmer fade
    tick_at(&mut d,&ctx,7.0);got.push(frames_digest(&d.levels));
    let want:[u64;8]=[13888317860614892911,17316239104147036548,8506136718903855705,16092619403464701348,5350860778191223280,11704542168416627815,10569710671177691925,12332102942746078427];
    assert_eq!(got,want);
}
fn template(prefix:&str)->model::Profile{optics::templates().into_iter().map(|x|x.1).find(|p|p.name.starts_with(prefix)).unwrap_or_else(||panic!("{prefix}"))}
/// Every byte of a fixture's patched range.
fn patched_bytes(d:&Desk,id:u32)->Vec<u8>{
    let f=d.show.fixture(id).unwrap();let n=d.show.profiles[f.profile].channels.len();
    let a=f.address as usize-1;d.levels[&f.universe][a..(a+n).min(512)].to_vec()
}
/// C1/C2/C3: the lock is the last step before frames leave. Freeze, parked channels,
/// per-fixture overrides and the programmer cannot fire a flame or a laser; nor does the preview.
#[test]
fn pyro_lock_is_the_last_step_before_dmx_leaves(){
    let mut show=Show::default();
    show.profiles.push(template("DMX flame machine with safety"));let pf=show.profiles.len()-1;
    show.profiles.push(template("RGB animation laser"));let pl=show.profiles.len()-1;
    let fid=show.patch(pf,"Flame",1,1,1,false).unwrap()[0];
    let lid=show.patch(pl,"Laser",1,10,1,false).unwrap()[0];
    let mut d=Desk::new(show);let ctx=egui::Context::default();
    d.pyro_locked=false;
    d.show.programmer.insert(fid,Program{dim:1.,..Default::default()});
    d.show.programmer.insert(lid,Program{dim:1.,..Default::default()});
    tick_at(&mut d,&ctx,1.0);
    assert!(patched_bytes(&d,fid).iter().any(|b|*b>0),"unlocked flame fires (sanity)");
    // Freeze the firing look, then lock: the frozen copy must not refire the flame (C1).
    d.freeze_pad=true;tick_at(&mut d,&ctx,1.1);
    d.pyro_locked=true;
    for t in [1.2,1.5,2.0]{
        tick_at(&mut d,&ctx,t);
        assert!(patched_bytes(&d,fid).iter().all(|b|*b==0),"frozen flame must be zero at {t}: {:?}",patched_bytes(&d,fid));
        assert!(patched_bytes(&d,lid).iter().all(|b|*b==0),"laser must be zero while locked (C3): {:?}",patched_bytes(&d,lid));
        assert_eq!(d.live[&fid].dim,0.,"preview must not show the locked flame");
        assert_eq!(d.live[&lid].dim,0.,"preview must not show the locked laser");
    }
    d.freeze_pad=false;
    // Parked channels and fixture overrides (C2).
    d.parked.insert((1,1),255);d.parked.insert((1,9),255);
    d.show.fixtures.iter_mut().find(|f|f.id==lid).unwrap().channels.insert(0,220);
    tick_at(&mut d,&ctx,3.0);
    assert!(patched_bytes(&d,fid).iter().all(|b|*b==0),"parked flame channel must be zero");
    assert!(patched_bytes(&d,lid).iter().all(|b|*b==0),"overridden laser channel must be zero");
    // Laser trigger is refused while locked (C3).
    d.fx_quant=desk::BeatQuant::Now;d.trigger_fx(desk::FxKind::Laser);
    assert!(d.fx_triggers.is_empty(),"locked: the laser trigger is refused");
    // Blind cannot fire it either.
    d.set_blind(true);d.edit_lamps(|p|p.dim=1.);d.apply_blind();
    tick_at(&mut d,&ctx,4.0);
    assert!(patched_bytes(&d,fid).iter().all(|b|*b==0));
}
/// I4: one classifier, fed by every route a profile can arrive by.
#[test]
fn pyro_lock_catches_every_profile_route(){
    let dir=Scratch::new("pyro-routes");
    let mut show=Show::default();
    let add=|show:&mut Show,p:model::Profile,name:&str|->u32{show.profiles.push(p);let at=show.fixtures.iter().map(|f|f.address as usize+show.profiles[f.profile].channels.len()).max().unwrap_or(1) as u16;show.patch(show.profiles.len()-1,name,1,at,1,false).unwrap()[0]};
    let mut ids=vec![];
    // Builtin template, by kind.
    ids.push(("template CO2",add(&mut show,template("CO2 jet"),"Jet A")));
    // Bundled library, visual=laser.
    let lib=catalog::Catalog::installed().unwrap();
    let pick=|q:&str|{let i=lib.search(q,None,None)[0];lib.modes(i).unwrap().remove(0)};
    let laser=pick("boom box fx2");assert_eq!(laser.kind,"Laser");
    ids.push(("library laser",add(&mut show,laser,"Unit 1")));
    // Bundled library, visual=auto: only the name says it is a flame.
    let flame=pick("magicfx stage flame");assert!(!flame.is_effect(),"library flame arrives as {}",flame.kind);
    ids.push(("library flame",add(&mut show,flame,"Unit 2")));
    let spark=pick("showven sparkular");
    ids.push(("library sparkular",add(&mut show,spark,"Unit 3")));
    // A generic dimmer profile patched as a flame by its fixture name.
    let generic=show.profiles[3].clone();
    ids.push(("named fixture",add(&mut show,generic,"Flame SL")));
    // CSV import keeps the Kind column verbatim (any case).
    let csv=dir.0.join("patch.csv");
    fs::write(&csv,"Name,Profile,Kind,Universe,Address,X,Y,Z,RotationX,RotationY,RotationZ,Channels\nDownstage,Burner 2ch,flame machine,2,1,0,0,0,0,0,0,dimmer other\n").unwrap();
    files::import_patch(&csv,&mut show).unwrap();
    ids.push(("csv kind",show.fixtures.last().unwrap().id));
    // QXF (interchange.py) never emits an effect kind; the model name carries it.
    let qxf=dir.0.join("x.qxf");
    fs::write(&qxf,r#"<?xml version="1.0"?><FixtureDefinition xmlns="http://www.qlcplus.org/FixtureDefinition"><Manufacturer>Acme</Manufacturer><Model>Pyro Flame Jet</Model><Channel Name="Fire"><Group Byte="0">Intensity</Group></Channel><Mode Name="1ch"><Channel Number="0">Fire</Channel></Mode></FixtureDefinition>"#).unwrap();
    files::import_patch(&qxf,&mut show).unwrap();
    let q=show.profiles.iter().position(|p|p.name.contains("Pyro Flame Jet")).expect("qxf profile");
    assert!(!show.profiles[q].is_effect());
    ids.push(("qxf name",show.patch(q,"Unit 4",3,1,1,false).unwrap()[0]));
    // QXF <Type>Laser</Type>: no word in the name or channels says laser.
    let qxf=dir.0.join("galactic.qxf");
    fs::write(&qxf,r#"<?xml version="1.0"?><FixtureDefinition xmlns="http://www.qlcplus.org/FixtureDefinition"><Manufacturer>Acme</Manufacturer><Model>Galactic RGB-300</Model><Type>Laser</Type><Channel Name="Pattern"><Group Byte="0">Effect</Group></Channel><Channel Name="Size"><Group Byte="0">Effect</Group></Channel><Mode Name="2ch"><Channel Number="0">Pattern</Channel><Channel Number="1">Size</Channel></Mode></FixtureDefinition>"#).unwrap();
    files::import_patch(&qxf,&mut show).unwrap();
    let q=show.profiles.iter().position(|p|p.name.contains("Galactic RGB-300")).expect("qxf laser");
    ids.push(("qxf type laser",show.patch(q,"Unit 5",3,10,1,false).unwrap()[0]));
    // OFL JSON with categories ["Laser"].
    let ofl=dir.0.join("scorpion.json");
    fs::write(&ofl,json!({"name":"Scorpion Storm FX RGB","categories":["Laser"],"availableChannels":{"Mode":{"capability":{"type":"Generic"}},"Pattern":{"capability":{"type":"Generic"}}},"modes":[{"name":"2ch","channels":["Mode","Pattern"]}]}).to_string()).unwrap();
    files::import_patch(&ofl,&mut show).unwrap();
    let o=show.profiles.iter().position(|p|p.name.contains("Scorpion Storm")).expect("ofl laser");
    ids.push(("ofl category laser",show.patch(o,"Unit 6",3,20,1,false).unwrap()[0]));
    // Saved and reopened as .lumora.
    let path=dir.0.join("routes.lumora");files::save(&path,&show).unwrap();
    let mut d=Desk::open_document(&path).unwrap();let ctx=egui::Context::default();
    d.pyro_locked=true;
    for (_,id) in &ids{d.show.programmer.insert(*id,Program{dim:1.,..Default::default()});d.show.fixtures.iter_mut().find(|f|f.id==*id).unwrap().channels.insert(0,255);}
    tick_at(&mut d,&ctx,1.0);
    for (route,id) in &ids{
        assert!(patched_bytes(&d,*id).iter().all(|b|*b==0),"{route}: {:?}",patched_bytes(&d,*id));
        assert_eq!(d.live[id].dim,0.,"{route}: preview");
    }
    // An ordinary light stays untouched by the lock.
    let wash=d.show.patch(1,"Wash",4,1,1,false).unwrap()[0];
    d.show.programmer.insert(wash,Program{dim:1.,rgb:[255,0,0],..Default::default()});
    tick_at(&mut d,&ctx,1.1);
    assert_eq!(patched_bytes(&d,wash)[0..2],[255,255]);
}
/// I1: the lock is on after startup, open, new and demo, and after any show replacement.
#[test]
fn pyro_lock_is_on_after_startup_open_new_and_demo(){
    let dir=Scratch::new("pyro-default");let ctx=egui::Context::default();
    assert!(Desk::default().pyro_locked,"startup");
    assert!(Desk::new(Show::concert()).pyro_locked);
    let path=dir.0.join("a.lumora");files::save(&path,&Show::concert()).unwrap();
    assert!(Desk::open_document(&path).unwrap().pyro_locked,"open");
    let mut d=Desk::default();
    for (i,a) in [desk::Replace::Empty,desk::Replace::Demo,desk::Replace::Concert].into_iter().enumerate(){
        d.run_command_line("pyro unlock").unwrap();assert!(!d.pyro_locked);
        d.replace(a,&ctx,true);assert!(d.pyro_locked,"replace {i}");
    }
    d.run_command_line("pyro unlock").unwrap();
    d.do_file(desk::FileAction::Open,path).unwrap();assert!(d.pyro_locked,"File > Open");
}
/// I2: engaging the lock removes running triggers; unlocking never resumes an old loop.
#[test]
fn engaging_pyro_lock_drops_running_triggers(){
    let mut show=Show::default();show.profiles.push(template("DMX flame machine (1"));
    let fid=show.patch(show.profiles.len()-1,"Flame",1,1,1,false).unwrap()[0];
    let mut d=Desk::new(show);let ctx=egui::Context::default();
    d.run_command_line("pyro unlock").unwrap();
    d.fx_quant=desk::BeatQuant::Now;d.fx_loop=true;d.trigger_fx(desk::FxKind::Flame);d.trigger_fx(desk::FxKind::Laser);
    assert_eq!(d.fx_triggers.len(),2);
    d.run_command_line("pyro lock").unwrap();
    assert!(d.fx_triggers.is_empty(),"lock clears triggers");
    d.run_command_line("pyro unlock").unwrap();
    for t in [1.,2.,3.,4.]{tick_at(&mut d,&ctx,t);assert!(d.fx_triggers.is_empty());assert_eq!(d.levels[&1][0],0,"no old loop at {t}");}
    let _=fid;
}
/// C4/I6: speed rejects non-finite values and floors at 0.25; a burst always ends in seconds.
#[test]
fn speed_is_bounded_and_pyro_bursts_always_end(){
    let mut d=Desk::default();
    d.run_command_line("speed 2").unwrap();
    for bad in ["speed nan","speed inf","speed -inf","speed NaN"]{assert!(d.run_command_line(bad).is_err(),"{bad}");assert_eq!(d.speed_mult,2.,"{bad} keeps speed");}
    d.run_command_line("speed 0").unwrap();assert_eq!(d.speed_mult,0.25);
    d.run_command_line("speed -3").unwrap();assert_eq!(d.speed_mult,0.25);
    d.run_command_line("speed 9").unwrap();assert_eq!(d.speed_mult,4.);
    d.show.midi=vec![serde_json::from_value(json!({"status":176,"key":3,"target":"Speed master","scene":0})).unwrap()];
    d.handle_midi_message(midi::Message::Control(0xb0,3,0),None);assert_eq!(d.speed_mult,0.25);

    let mut show=Show::default();show.profiles.push(template("DMX flame machine (1"));show.bpm=20.;
    show.patch(show.profiles.len()-1,"Flame",1,1,1,false).unwrap();
    for (label,speed) in [("frozen",0.0f32),("nan",f32::NAN),("slow",0.25)]{
        let mut d=Desk::new(show.clone());let ctx=egui::Context::default();
        d.run_command_line("pyro unlock").unwrap();
        d.speed_mult=speed;d.fx_quant=desk::BeatQuant::Now;d.fx_beats=4.;
        tick_at(&mut d,&ctx,10.0);d.trigger_fx(desk::FxKind::Flame);
        tick_at(&mut d,&ctx,12.0);
        assert!(d.levels[&1][0]>0||label!="slow","{label}: burst starts");
        for t in [16.0,30.0,60.0]{tick_at(&mut d,&ctx,t);assert_eq!(d.levels[&1][0],0,"{label}: flame still on at {t}s");}
        assert!(d.fx_triggers.is_empty(),"{label}: trigger ended");
        // A looping burst is cut each cycle too.
        d.fx_loop=true;d.trigger_fx(desk::FxKind::Flame);
        let mut longest=0.;let mut on_since=None;
        for k in 0..600{let t=61.0+k as f64*0.1;tick_at(&mut d,&ctx,t);
            if d.levels[&1][0]>0{let s=*on_since.get_or_insert(t);longest=f64::max(longest,t-s);}else{on_since=None;}}
        assert!(longest<=4.05,"{label}: loop held the flame {longest:.1}s");
    }
}
/// Two wash PARs (dimmer on byte 0 and byte 6) and three scenes: both at 50%, both at 30%, and A at 80%.
fn blind_rig()->(Desk,u32,u32,[u32;3]){
    let mut show=Show::default();
    let ids=show.patch(1,"Wash",1,1,2,false).unwrap();let (a,b)=(ids[0],ids[1]);
    let scene=|show:&mut Show,name:&str,looks:Looks|{let id=show.id();show.scenes.push(Scene{id,name:name.into(),fade:0.,level:1.,looks,..Default::default()});id};
    let at=|d:f32|Program{dim:d,..Default::default()};
    let s1=scene(&mut show,"Half",Looks::from([(a,at(0.5)),(b,at(0.5))]));
    let s2=scene(&mut show,"Low",Looks::from([(a,at(0.3)),(b,at(0.3))]));
    let s3=scene(&mut show,"A high",Looks::from([(a,at(0.8))]));
    (Desk::new(show),a,b,[s1,s2,s3])
}
fn dimmer(d:&Desk,id:u32)->u8{patched_bytes(d,id)[0]}
/// C7: entering Blind never changes live output. The live programmer stays live; later edits are isolated.
#[test]
fn entering_blind_keeps_the_live_programmer_on_dmx(){
    let (mut d,a,b,_)=blind_rig();let ctx=egui::Context::default();
    d.sel=[b].into_iter().collect();d.edit_lamps(|p|p.dim=1.);
    tick_at(&mut d,&ctx,1.0);assert_eq!(dimmer(&d,b),255);
    d.set_blind(true);
    tick_at(&mut d,&ctx,1.1);assert_eq!(dimmer(&d,b),255,"entering Blind must not drop the live programmer");
    d.edit_lamps(|p|p.dim=0.2);d.sel=[a].into_iter().collect();d.edit_lamps(|p|p.dim=0.9);
    tick_at(&mut d,&ctx,1.2);
    assert_eq!((dimmer(&d,a),dimmer(&d,b)),(0,255),"blind edits stay off DMX");
    assert!((d.live[&b].dim-0.2).abs()<1e-4&&(d.live[&a].dim-0.9).abs()<1e-4,"preview shows blind edits");
    d.apply_blind();tick_at(&mut d,&ctx,1.3);
    assert_eq!((dimmer(&d,a),dimmer(&d,b)),(230,51),"Apply sends the blind programmer live");
}
/// C5: scene, cue, blackout cue and record while Blind neither leak blind values to DMX nor discard them.
#[test]
fn scene_and_cue_changes_in_blind_do_not_leak_or_discard_the_programmer(){
    let (mut d,a,b,[s1,s2,_])=blind_rig();let ctx=egui::Context::default();
    tick_at(&mut d,&ctx,1.0);
    d.set_blind(true);d.sel=[a].into_iter().collect();d.edit_lamps(|p|p.dim=1.);
    let blind=d.show.programmer.clone();
    // Scene with a 1 s fade: A fades 0 -> 50%, never through the blind 100%.
    d.switch_scene(s1,false,Some(1.0));
    let mut peak=0;for k in 1..=15{tick_at(&mut d,&ctx,1.0+k as f64*0.1);peak=peak.max(dimmer(&d,a));}
    assert!(peak<=128,"scene fade leaked the blind value: peak {peak}");
    assert_eq!((dimmer(&d,a),dimmer(&d,b)),(128,128));
    assert_eq!(d.show.programmer,blind,"scene switch keeps the blind programmer");
    assert!((d.live[&a].dim-1.).abs()<1e-4,"preview still shows the blind edit");
    // Look cue with a 1 s fade.
    d.show.cues=vec![Cue{scene:s2,name:"Low".into(),fade:1.,hold:1.,..Default::default()},
        Cue{name:"Out".into(),fade:1.,hold:1.,action:CueAction::Blackout{all:true},..Default::default()}];
    d.fire_cue(0);
    let mut peak=0;for k in 1..=15{tick_at(&mut d,&ctx,2.5+k as f64*0.1);peak=peak.max(dimmer(&d,a));}
    assert!(peak<=128,"cue fade leaked the blind value: peak {peak}");assert_eq!(dimmer(&d,a),77);
    assert_eq!(d.show.programmer,blind,"cue keeps the blind programmer");
    // Blackout cue.
    d.fire_cue(1);
    let mut peak=0;for k in 1..=15{tick_at(&mut d,&ctx,4.0+k as f64*0.1);peak=peak.max(dimmer(&d,a));}
    assert!(peak<=77,"blackout cue leaked the blind value: peak {peak}");assert_eq!(dimmer(&d,a),0);
    assert_eq!(d.show.programmer,blind,"blackout cue keeps the blind programmer");
    // Record in Blind stores the scene but does not put it live.
    d.switch_scene(s1,false,Some(0.));tick_at(&mut d,&ctx,5.6);
    let (scenes,on_air)=(d.show.scenes.len(),d.show.on_air.clone());
    d.record();tick_at(&mut d,&ctx,5.7);
    assert_eq!(d.show.scenes.len(),scenes+1,"recorded");
    assert_eq!(d.show.on_air,on_air,"record in Blind does not change what is live");
    assert_eq!(dimmer(&d,a),128,"record in Blind does not change DMX");
}
/// C6: freeze while Blind freezes the live (DMX) look, not the preview.
#[test]
fn freeze_in_blind_freezes_the_dmx_look(){
    let (mut d,a,b,[s1,_,s3])=blind_rig();let ctx=egui::Context::default();
    d.switch_scene(s1,false,Some(0.));tick_at(&mut d,&ctx,1.0);
    d.set_blind(true);d.sel=[a,b].into_iter().collect();d.edit_lamps(|p|p.dim=1.);
    tick_at(&mut d,&ctx,1.1);assert_eq!((dimmer(&d,a),dimmer(&d,b)),(128,128));
    d.freeze_pad=true;
    for k in 2..=10{tick_at(&mut d,&ctx,1.0+k as f64*0.1);assert_eq!((dimmer(&d,a),dimmer(&d,b)),(128,128),"frozen DMX keeps the live look");}
    // A live change under freeze stays held on DMX.
    d.switch_scene(s3,true,Some(0.));
    for k in 1..=5{tick_at(&mut d,&ctx,2.0+k as f64*0.1);assert_eq!((dimmer(&d,a),dimmer(&d,b)),(128,128));}
    d.freeze_pad=false;
    tick_at(&mut d,&ctx,3.0);tick_at(&mut d,&ctx,3.6);
    assert_eq!((dimmer(&d,a),dimmer(&d,b)),(204,0),"after freeze ends, DMX shows the live scene, not the blind edit");
}
/// I7: release, blackout cue, scene switch and cue fire cancel a running programmer fade.
#[test]
fn live_changes_cancel_the_programmer_fade(){
    let (mut d0,a,_,[s1,s2,_])=blind_rig();
    d0.show.cues=vec![Cue{scene:s2,name:"Low".into(),hold:1.,..Default::default()},Cue{name:"Out".into(),hold:1.,action:CueAction::Blackout{all:true},..Default::default()}];
    let start=|d0:&Desk|{let mut d=Desk::new(d0.show.clone());let ctx=egui::Context::default();
        d.sel=[a].into_iter().collect();d.edit_lamps(|p|p.dim=1.);tick_at(&mut d,&ctx,1.0);
        d.prog_fade=2.;d.clear_programmer();(d,ctx)};
    let cases:[(&str,&dyn Fn(&mut Desk),u8);4]=[("release",&|d|d.release(),0),("scene",&|d|d.switch_scene(s1,false,Some(0.)),128),
        ("cue",&|d|d.fire_cue(0),77),("blackout cue",&|d|d.fire_cue(1),0)];
    for (name,act,want) in cases{
        let (mut d,ctx)=start(&d0);act(&mut d);
        for t in [1.2,1.6,2.5]{tick_at(&mut d,&ctx,t);assert_eq!(dimmer(&d,a),want,"{name}: stale programmer fade at {t}");}
    }
}
/// I5: a MIDI "Group master" mapping stays on its group when groups are reordered or others deleted,
/// does nothing once its group is gone, and old files (which stored the group's index) still load.
#[test]
fn midi_group_master_follows_its_group(){
    let dir=Scratch::new("midi-group");
    let mut show=Show::default();
    let ids=show.patch(1,"Wash",1,1,3,false).unwrap();
    for (i,n) in ["A","B","C"].iter().enumerate(){show.groups.push(model::Group{name:(*n).into(),fixtures:vec![ids[i]],..Default::default()});}
    // An old file: the mapping's `scene` is the index of group B, and groups have no id.
    let mut v=serde_json::to_value(&show).unwrap();
    v["midi"]=json!([{"status":176,"key":2,"target":"Group master","scene":1}]);
    for g in v["groups"].as_array_mut().unwrap(){g.as_object_mut().unwrap().remove("id");}
    let path=dir.0.join("old.lumora");fs::write(&path,v.to_string()).unwrap();
    let mut d=Desk::open_document(&path).unwrap();
    let level=|d:&Desk,n:&str|d.show.groups.iter().find(|g|g.name==n).map(|g|g.level);
    let cc=|d:&mut Desk,v:u8|d.handle_midi_message(midi::Message::Control(0xb0,2,v),None);
    cc(&mut d,64);assert!((level(&d,"B").unwrap()-64./127.).abs()<1e-4,"old index mapping drives B");
    d.show.groups.swap(0,1);cc(&mut d,32);
    assert!((level(&d,"B").unwrap()-32./127.).abs()<1e-4,"reordered: still B");assert_eq!(level(&d,"A"),Some(1.));
    d.show.groups.retain(|g|g.name!="C");cc(&mut d,16);
    assert!((level(&d,"B").unwrap()-16./127.).abs()<1e-4,"another group deleted: still B");
    // Save and reopen: still B, after another reorder.
    let path2=dir.0.join("new.lumora");files::save(&path2,&d.show).unwrap();
    let mut d=Desk::open_document(&path2).unwrap();d.show.groups.reverse();
    cc(&mut d,100);assert!((level(&d,"B").unwrap()-100./127.).abs()<1e-4,"reopened: still B");assert_eq!(level(&d,"A"),Some(1.));
    // Its group deleted: the mapping moves nothing.
    d.show.groups.retain(|g|g.name!="B");
    let before:Vec<f32>=d.show.groups.iter().map(|g|g.level).collect();
    cc(&mut d,5);assert_eq!(d.show.groups.iter().map(|g|g.level).collect::<Vec<_>>(),before,"deleted group: no other group moves");
}
/// M: MIDI level edits mark the show dirty.
#[test]
fn midi_level_edits_mark_the_show_dirty(){
    let (d0,a,_,[s1,..])=blind_rig();
    let mut show=d0.show.clone();show.groups.push(model::Group{name:"G".into(),fixtures:vec![a],..Default::default()});
    for (target,scene) in [("Grand master",0),("Scene level",s1),("Group master",0),("Selected intensity",0)]{
        let mut d=Desk::new(show.clone());d.sel=[a].into_iter().collect();
        let group=d.show.groups[0].id;
        d.show.midi=vec![serde_json::from_value(json!({"status":176,"key":9,"target":target,"scene":scene,"group":group})).unwrap()];
        assert!(!d.dirty);d.handle_midi_message(midi::Message::Control(0xb0,9,40),None);
        assert!(d.dirty,"{target} must mark the show dirty");
    }
}

/// I-3: a multi-function light flagged for a laser module loses only its laser channels;
/// a moving head whose "Sparkle" wheel is not a spark machine is untouched (pan/tilt never forced to 0).
#[test]
fn pyro_lock_zeroes_only_hazard_channels_of_multi_function_lights(){
    let lib=catalog::Catalog::installed().unwrap();
    let mode=|brand:&str,model:&str|{let i=lib.entries.iter().position(|e|e.brand==brand&&e.model==model).unwrap();lib.modes(i).unwrap().remove(0)};
    let gig=mode("Chauvet","GigBAR 2");let vary=mode("JB-Lighting","Varyscan P7");
    let laser_ch:Vec<usize>=gig.labels.iter().enumerate().filter(|(_,l)|l.contains("Laser")).map(|(i,_)|i).collect();
    assert_eq!(laser_ch.len(),2);
    let mut show=Show::default();
    show.profiles.push(gig.clone());let g=show.patch(show.profiles.len()-1,"Bar",1,1,1,false).unwrap()[0];
    show.profiles.push(vary.clone());let v=show.patch(show.profiles.len()-1,"Spot",1,100,1,false).unwrap()[0];
    let mut d=Desk::new(show);let ctx=egui::Context::default();assert!(d.pyro_locked);
    for id in [g,v]{d.show.programmer.insert(id,Program{dim:1.,pan:40.,tilt:20.,rgb:[255,0,0],..Default::default()});
        let n=d.show.profiles[d.show.fixture(id).unwrap().profile].channels.len();
        for i in 0..n{d.show.fixtures.iter_mut().find(|f|f.id==id).unwrap().channels.insert(i,77);}}
    tick_at(&mut d,&ctx,1.0);
    let gb=patched_bytes(&d,g);
    for (i,b) in gb.iter().enumerate(){if laser_ch.contains(&i){assert_eq!(*b,0,"GigBAR laser channel {i}")}else{assert_eq!(*b,77,"GigBAR channel {i} ({}) must pass",gig.labels[i])}}
    assert!(patched_bytes(&d,v).iter().all(|b|*b==77),"Varyscan untouched (pan/tilt included)");
    assert!(d.live[&g].dim>0.9&&d.live[&v].dim>0.9,"preview keeps the lights");
    assert!(!model::hazard_text("Sparkle")&&!model::hazard_text("beamZ SparkleWall")&&model::hazard_text("Sparkular"));
}
/// m-4: unlocking fires nothing: each pyro fixture stays at zero until its level has been zero once.
#[test]
fn unlocking_fires_nothing_until_the_level_has_been_zero(){
    let mut show=Show::default();show.profiles.push(template("DMX flame machine (1"));
    let f=show.patch(show.profiles.len()-1,"Flame",1,1,1,false).unwrap()[0];
    let mut d=Desk::new(show);let ctx=egui::Context::default();
    d.show.programmer.insert(f,Program{dim:1.,..Default::default()});d.parked.insert((1,0),255);
    tick_at(&mut d,&ctx,1.0);assert_eq!(d.levels[&1][0],0);
    d.run_command_line("pyro unlock").unwrap();
    tick_at(&mut d,&ctx,1.1);assert_eq!(d.levels[&1][0],0,"unlock with the flame up must not fire");assert_eq!(d.live[&f].dim,0.);
    d.parked.clear();tick_at(&mut d,&ctx,1.2);assert_eq!(d.levels[&1][0],0,"programmer still at 100%");
    d.show.programmer.insert(f,Program{dim:0.,..Default::default()});tick_at(&mut d,&ctx,1.3);
    d.show.programmer.insert(f,Program{dim:1.,..Default::default()});tick_at(&mut d,&ctx,1.4);
    assert_eq!(d.levels[&1][0],255,"after being at zero once, the flame follows its level");
}
/// m-3: freeze never holds a flame on, in normal and Blind output.
#[test]
fn freeze_never_holds_a_flame_on(){
    for blind in [false,true]{
        let mut show=Show::default();show.profiles.push(template("DMX flame machine (1"));
        let f=show.patch(show.profiles.len()-1,"Flame",1,1,1,false).unwrap()[0];
        let empty=show.id();show.scenes.push(Scene{id:empty,name:"Empty".into(),level:1.,..Default::default()});
        let mut d=Desk::new(show);let ctx=egui::Context::default();d.set_pyro_locked(false);tick_at(&mut d,&ctx,0.5);
        d.show.programmer.insert(f,Program{dim:1.,..Default::default()});tick_at(&mut d,&ctx,1.0);
        assert_eq!(d.levels[&1][0],255);
        if blind{d.set_blind(true);tick_at(&mut d,&ctx,1.05);}
        d.freeze_pad=true;tick_at(&mut d,&ctx,1.1);tick_at(&mut d,&ctx,1.6);
        // Drop the live flame without ending the freeze: in Blind a scene switch clears the live programmer.
        if blind{d.switch_scene(empty,false,Some(0.));}else{d.show.programmer.clear();}
        assert!(d.freeze.is_some());
        tick_at(&mut d,&ctx,1.7);tick_at(&mut d,&ctx,2.5);
        assert_eq!(d.levels[&1][0],0,"blind={blind}: freeze held the flame on");
    }
}
/// m-3: Apply mid scene-fade in Blind continues DMX from what DMX showed (no jump to the preview's start).
#[test]
fn apply_blind_mid_fade_continues_from_dmx(){
    let (mut d,a,b,[s1,..])=blind_rig();let ctx=egui::Context::default();
    d.sel=[b].into_iter().collect();d.edit_lamps(|p|p.dim=1.);tick_at(&mut d,&ctx,1.0);
    d.set_blind(true);d.sel=[a].into_iter().collect();d.edit_lamps(|p|p.dim=1.);
    d.switch_scene(s1,false,Some(2.0));tick_at(&mut d,&ctx,1.5);
    let before=dimmer(&d,a);assert!(before<70,"DMX A mid fade {before}");
    d.apply_blind();tick_at(&mut d,&ctx,1.55);
    let after=dimmer(&d,a);assert!(after<=before as u16 as u8+90,"Apply jumped A from {before} to {after}");
    tick_at(&mut d,&ctx,3.5);assert_eq!(dimmer(&d,a),255);
}
/// m-6: Apply while freeze is held changes nothing on DMX until the freeze is released.
#[test]
fn apply_blind_under_freeze_waits_for_release(){
    let (mut d,a,_,_)=blind_rig();let ctx=egui::Context::default();
    tick_at(&mut d,&ctx,1.0);
    d.set_blind(true);d.sel=[a].into_iter().collect();d.edit_lamps(|p|p.dim=1.);
    d.freeze_pad=true;tick_at(&mut d,&ctx,1.1);tick_at(&mut d,&ctx,1.5);
    d.apply_blind();
    for k in 1..=10{tick_at(&mut d,&ctx,1.5+k as f64*0.1);assert_eq!(dimmer(&d,a),0,"Apply under freeze changed DMX");}
    d.freeze_pad=false;tick_at(&mut d,&ctx,2.6);tick_at(&mut d,&ctx,3.5);
    assert_eq!(dimmer(&d,a),255,"released: the applied look arrives");
}
fn udp_listener(port:u16)->std::net::UdpSocket{
    let s=std::net::UdpSocket::bind(("127.0.0.1",port)).unwrap_or_else(|e|panic!("bind 127.0.0.1:{port}: {e}"));
    s.set_read_timeout(Some(std::time::Duration::from_millis(60))).unwrap();s
}
/// Packets already queued, plus any arriving within a short window (bounded: the sender never goes quiet).
fn drain(s:&std::net::UdpSocket)->Vec<Vec<u8>>{
    let until=std::time::Instant::now()+std::time::Duration::from_millis(40);
    let mut out=vec![];let mut buf=[0u8;1024];
    while std::time::Instant::now()<until{if let Ok(n)=s.recv(&mut buf){out.push(buf[..n].to_vec());}else{break}}
    out
}
/// I-2: when the UI stops ticking (a blocking dialog), the sender zeroes pyro channels of a stale frame.
#[test]
fn stale_frames_drop_pyro_channels_in_the_sender(){
    let rx=udp_listener(6454);
    let mut show=Show::default();show.profiles.push(template("DMX flame machine (1"));
    let f=show.patch(show.profiles.len()-1,"Flame",1,1,1,false).unwrap()[0];
    let w=show.patch(3,"Lamp",1,10,1,false).unwrap()[0];
    let mut d=Desk::new(show);let ctx=egui::Context::default();d.set_pyro_locked(false);tick_at(&mut d,&ctx,0.2);
    d.show.programmer.insert(f,Program{dim:1.,..Default::default()});d.show.programmer.insert(w,Program{dim:0.8,..Default::default()});
    tick_at(&mut d,&ctx,0.5);tick_at(&mut d,&ctx,1.0);
    d.output.protocol=output::Protocol::ArtNet;d.output.dest="127.0.0.1".into();d.output.start().unwrap();
    tick_at(&mut d,&ctx,1.05);std::thread::sleep(std::time::Duration::from_millis(80));
    let live=drain(&rx);let last=live.last().expect("Art-Net packets");assert_eq!((last[18],last[18+9]),(255,204));
    std::thread::sleep(std::time::Duration::from_millis(400)); // UI blocked: no tick
    let _=drain(&rx);std::thread::sleep(std::time::Duration::from_millis(60));
    let stale=drain(&rx);let last=stale.last().expect("still sending");
    assert_eq!((last[18],last[18+9]),(0,204),"stale frame: flame cut, lamp kept");
    tick_at(&mut d,&ctx,1.6);std::thread::sleep(std::time::Duration::from_millis(50));let fresh=drain(&rx);
    assert_eq!(fresh.last().unwrap()[18],255,"fresh frames carry the flame again");
    d.output.stop();
}
/// I-4: stopping sACN sends ordinary zero frames before the Stream_Terminated ones.
#[test]
fn sacn_stop_sends_zero_frames_before_terminating(){
    let rx=udp_listener(5568);
    let mut o=output::Output::default();o.protocol=output::Protocol::Sacn;o.dest="127.0.0.1".into();o.start().unwrap();
    let mut frames=output::Frames::new();frames.insert(1,[0;512]);frames.get_mut(&1).unwrap()[0]=180;
    o.tick(&frames,&[]).unwrap();std::thread::sleep(std::time::Duration::from_millis(80));
    o.stop();std::thread::sleep(std::time::Duration::from_millis(40));
    let pk:Vec<(u8,u8)>=drain(&rx).iter().filter(|p|p.len()==638&&u16::from_be_bytes([p[113],p[114]])==1).map(|p|(p[112],p[126])).collect();
    let last_live=pk.iter().rposition(|x|x.1==180).expect("live frames");
    let tail=&pk[last_live+1..];
    assert_eq!(tail,&[(0,0),(0,0),(0,0),(0x40,0),(0x40,0),(0x40,0)],"tail {tail:?}");
}
