use super::*;
use crate::model::{v, Cue, CueAction, Looks, Program, Show};
use eframe::egui;
use std::{path::{Path,PathBuf}, fs};
use serde_json::json;

pub(super) struct Scratch(pub(super) PathBuf);
impl Scratch {
    pub(super) fn new(label:&str)->Self{
        let suffix=getrandom::u64().unwrap();
        let dir=std::env::temp_dir().join(format!("cueframe-{label}-{suffix:x}"));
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
        let path=dir.0.join(format!("{case}.cueframe"));
        desk.do_file(desk::FileAction::Save,path.clone()).unwrap();
        let file:serde_json::Value=serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let actual=["width","depth","height","rig","haze"].map(|key|file["stage"][key].as_f64().unwrap());
        let [w,d,h,r]=names.map(value);
        assert_eq!(actual,[w,d,h,r,haze]);
        println!("Cueframe saved stage {case} (width, depth, deck, rig, haze): {actual:?}");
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
    desk.show.tracks.push("Accent".into());for (track,scene) in [(0,a),(1,b)]{desk.show.cues.push(Cue{track,scene,name:"Cue".into(),at:track as f32,timed:true,action:CueAction::Look,fade:0.,hold:1.,follow:true});}
    desk.release();desk.fire_cue(0);desk.fire_cue(1);let look=desk.source();
    assert_eq!(look[&ids[0]].rgb,[25,120,230]);assert_eq!(look[&ids[1]].rgb,[255,40,30]);
    let buf=output::frames(&desk.show,&look,0.);assert_eq!(buf[&1][5],204);assert_eq!(&buf[&1][7..10],&[25,120,230]);assert_eq!(buf[&1][16],102);
    let path=dir.0.join("night.cueframe");desk.do_file(desk::FileAction::Save,path.clone()).unwrap();let reopened=Desk::open_document(&path).unwrap();assert_eq!(reopened.show,desk.show);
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
    let dest=dir.0.join("Tour.cueframe");desk.do_file(desk::FileAction::Save,dest.clone()).unwrap();assert_eq!(Desk::open_document(&dest).unwrap().show,desk.show);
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
    let path=dir.0.join("patch.cueframe");files::save(&path,&s).unwrap();
    let reopened=Desk::open_document(&path).unwrap();assert_eq!(reopened.show,s);
    assert_eq!(output::frames(&reopened.show,&Looks::new(),0.),output::frames(&s,&Looks::new(),0.));
}

#[test]
fn navigation_and_shortcuts_work_via_the_window(){
    use egui::{Event,Key,Pos2,Rect,Vec2,PointerButton,Modifiers};
    let mut desk=Desk::default();let ctx=egui::Context::default();style::setup(&ctx);
    fn run(d:&mut Desk,c:&egui::Context,t:f64,events:Vec<Event>)->egui::FullOutput{
        c.run(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(1240.,790.))),time:Some(t),events,focused:true,..Default::default()},|ctx|d.ui(ctx))
    }
    let mut time=0.;let mut screen=run(&mut desk,&ctx,time,vec![]);
    for index in [3,6,0,1,4,7,5,2]{let name=desk::TABS[index];let at=screen.shapes.iter().find_map(|s|{
        if let egui::Shape::Text(t)=&s.shape {if t.galley.text()==name&&t.pos.y<53.{return Some(t.pos+t.galley.size()/2.)}}None
    }).unwrap_or_else(||panic!("Missing navigation for {name}"));time+=0.15;
        run(&mut desk,&ctx,time,vec![Event::PointerMoved(at),Event::PointerButton{pos:at,button:PointerButton::Primary,pressed:true,modifiers:Modifiers::NONE}]);time+=0.15;
        screen=run(&mut desk,&ctx,time,vec![Event::PointerButton{pos:at,button:PointerButton::Primary,pressed:false,modifiers:Modifiers::NONE}]);assert_eq!(desk.tab,index,"{name}");
    }
    let press=|key|Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers:Modifiers::NONE};
    run(&mut desk,&ctx,time+0.1,vec![press(Key::Space)]);assert!(desk.black);assert!(desk.live.values().all(|p|p.dim==0.));
    run(&mut desk,&ctx,time+0.2,vec![press(Key::Escape)]);assert!(desk.show.on_air.is_empty());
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
    let saved=dir.0.join("show.cueframe");files::save(&saved,&show).unwrap();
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
    if std::env::var_os("CUEFRAME_SHOTS").is_some(){desk::save_image(&Path::new(env!("CARGO_MANIFEST_DIR")).join("shots/effects.png"),&img.pixels).unwrap();}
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
    if std::env::var_os("CUEFRAME_SHOTS").is_some(){desk::save_image(&Path::new(env!("CARGO_MANIFEST_DIR")).join("shots/models.png"),&img.pixels).unwrap();}
}
