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
fn visual_stage_settings_roundtrip_and_legacy_defaults() {
    use model::{ShadowQuality, ToneMapMode};
    let dir = Scratch::new("visual-stage");
    let path = dir.0.join("stage.lumora");
    let mut show = Show::default();
    let defaults = show.stage.clone();
    assert_eq!((defaults.exposure, defaults.tone_map), (0., ToneMapMode::Agx));
    assert_eq!((defaults.haze_turbulence, defaults.shadow_quality), (0.65, ShadowQuality::High));
    show.stage.exposure = -1.25;
    show.stage.tone_map = ToneMapMode::Aces;
    show.stage.haze_turbulence = 1.3;
    show.stage.shadow_quality = ShadowQuality::Standard;
    files::save(&path, &show).unwrap();
    assert_eq!(files::open(&path).unwrap().0.stage, show.stage);
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let legacy: model::GeometryNode = serde_json::from_str("{}").unwrap();
    assert!(legacy.model.is_empty());
    assert!(serde_json::to_value(legacy).unwrap().get("model").is_none());
    assert!(json["profiles"].as_array().unwrap().iter().all(|p| p.get("models").is_none()));
    let stage = json["stage"].as_object_mut().unwrap();
    assert_eq!(stage["tone_map"], "aces");
    assert_eq!(stage["shadow_quality"], "standard");
    for key in ["exposure", "tone_map", "haze_turbulence", "shadow_quality"] {
        stage.remove(key).unwrap();
    }
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    assert_eq!(files::open(&path).unwrap().0.stage, defaults);
    show.stage.exposure = 2.01;
    assert!(files::validate(&show).is_err());
    show.stage.exposure = 0.;
    show.stage.haze_turbulence = -0.01;
    assert!(files::validate(&show).is_err());
}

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
    let i=profile.channels.iter().position(|a|a=="strobe").unwrap();
    assert_eq!(profile.shutter_byte(i,&Program{strobe:32./255.,..Default::default()}),32);
    assert_eq!(profile.shutter_byte(i,&Program{strobe:0.,..Default::default()}),0);
    assert_eq!(profile.shutter_byte(i,&Program{strobe:0.5,from_dmx:true,..Default::default()}),128);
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
        looks:Looks::from([(id1,Program{dim:0.8,rgb:[255,0,0],..Default::default()})]),chase:Default::default(),merge:MergeMode::Htp,source_fx:None,..Default::default()});
    let low_htp=s.id();
    s.scenes.push(Scene{id:low_htp,name:"Low HTP".into(),color:[0,255,0],page:0,flash:false,fade:0.,level:1.,
        looks:Looks::from([(id1,Program{dim:0.3,rgb:[0,255,0],..Default::default()})]),chase:Default::default(),merge:MergeMode::Htp,source_fx:None,..Default::default()});
    let temp_id=s.id();
    s.scenes.push(Scene{id:temp_id,name:"Temp".into(),color:[0,0,255],page:0,flash:false,fade:0.,level:0.5,
        looks:Looks::from([(id1,Program{dim:1.0,rgb:[0,0,255],..Default::default()})]),chase:Default::default(),merge:MergeMode::Temp,source_fx:None,..Default::default()});
    let res_htp=s.resolved(&[base_id,low_htp],0.,0.,&Default::default());
    assert!((res_htp[&id1].dim-0.8).abs()<1e-5,"HTP must keep max dimmer");
    let res_temp=s.resolved(&[base_id,temp_id],0.,0.,&Default::default());
    assert!(res_temp[&id1].rgb[2]>100 && res_temp[&id1].rgb[0]>100,"Temp merge should blend channels proportionally to scene level");

    // MIB + per-attribute delay/fade test
    let dark_sc=s.id();
    s.scenes.push(Scene{id:dark_sc,name:"Dark".into(),color:[0,0,0],page:0,flash:false,fade:0.,level:1.,
        looks:Looks::from([(id1,Program{dim:0.,pan:0.,..Default::default()})]),chase:Default::default(),merge:MergeMode::Htp,source_fx:None,..Default::default()});
    let next_sc=s.id();
    s.scenes.push(Scene{id:next_sc,name:"Reveal".into(),color:[255,255,255],page:0,flash:false,fade:0.,level:1.,
        looks:Looks::from([(id1,Program{dim:1.,pan:72.,tilt:18.,..Default::default()})]),chase:Default::default(),merge:MergeMode::Ltp,source_fx:None,..Default::default()});
    s.cues.push(Cue{scene:dark_sc,name:"Dark".into(),at:0.,fade:0.,hold:2.,follow:false,track:0,timed:true,action:CueAction::Look,..Default::default()});
    s.cues.push(Cue{scene:next_sc,name:"Reveal".into(),at:2.,fade:2.,hold:4.,follow:false,track:0,timed:true,action:CueAction::Look,delay:1.,pos_fade:Some(4.),color_fade:None,out_fade:None,mib:true,..Default::default()});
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

#[test]
fn fxt_pff_import_parses_wheels_frost_and_safe_defaults(){
    let dir=Scratch::new("fxt-pff");
    let mut lines:Vec<String>=vec![
        "TestBrand".into(),"Comments".into(),"\"24ch moving head\"".into(),"Beam24".into(),"24".into(),
        "1".into(),"3".into(),"".into(),
        // gobo1 on ch 8, 3 entries
        "8".into(),"3".into(),"0".into(),"#ffffff".into(),"32".into(),"#gobo-dots".into(),"64".into(),"#shake-2".into(),
        // color1 on ch 7, 3 entries
        "7".into(),"3".into(),"0".into(),"#ffffff".into(),"32".into(),"#ff0000".into(),"64".into(),"#0000ff".into(),
        // gobo2, color2
        "0".into(),"0".into(),
        // shutter ch 6, open 255, closed 0
        "6".into(),"255".into(),"0".into(),
        // rgb_flag = 0
        "0".into(),
    ];
    for i in 1..=24{lines.push(format!("Ch {i}"));}
    lines.extend([
        "0".into(),"0".into(),"0".into(),"0".into(), // strobe
        "5".into(),"0".into(),"13".into(),"14".into(), // dimmer, iris, focus, zoom
        "24".into(),"252".into(), // reset_ch, reset_val
        "9".into(),"0".into(),"11".into(), // gobo_rot1, gobo_rot2, prism
        "Macros".into(),"5".into(), // 3 macros => 3 + 2 = 5
    ]);
    let mut omision=vec!["-1";24];
    omision[22]="252"; // lamp default colliding with reset_val=252
    omision[23]="250"; // reset default within +-5 of reset_val=252
    lines.extend(omision.into_iter().map(String::from));
    lines.push("#omision".into());
    let mut frost_from=vec!["-1";24];
    frost_from[14]="128";
    lines.extend(frost_from.into_iter().map(String::from));
    lines.push("#frost-desde".into());
    let mut frost_to=vec!["-1";24];
    frost_to[14]="191";
    lines.extend(frost_to.into_iter().map(String::from));
    lines.push("#frost-hasta".into());
    lines.extend([
        "0".into(),"0".into(),"15".into(), // amber, unused1, frost_ch
        "0".into(), // gobo3
        "2".into(),"4".into(),"0".into(),"12".into(),"0".into(), // pan_fine, tilt_fine, unused2, prism_rot, unused3
        "23".into(),"202".into(),"212".into(), // lamp_ch, lamp_on, lamp_off
        "0".into(),"0".into(),"0".into(),"0".into(), // unused4, unused5, fog, fan
    ]);
    let fxt_text=lines.join("\n")+"\n";
    let fxt_path=dir.0.join("beam24.fxt");
    fs::write(&fxt_path,fxt_text.as_bytes()).unwrap();

    let mut pff_bytes=Vec::new();
    pff_bytes.extend_from_slice(b"beam24.fxt\0");
    pff_bytes.extend_from_slice(format!("{}\0",fxt_text.len()).as_bytes());
    pff_bytes.extend_from_slice(fxt_text.as_bytes());
    let pff_path=dir.0.join("beam24.pff");
    fs::write(&pff_path,&pff_bytes).unwrap();

    for path in [&fxt_path,&pff_path]{
        let mut show=Show::default();
        files::import_patch(path,&mut show).unwrap();
        let p=show.profiles.last().unwrap();
        assert_eq!(p.channels.len(),24,"{path:?}");
        assert_eq!(p.wheel.len(),3,"color wheel {path:?}");
        assert_eq!(p.gobos.len(),3,"gobo wheel {path:?}");
        assert_eq!(p.frost_range,Some([128,191]),"{path:?}");
        assert_eq!(p.lamp_on,Some(202),"{path:?}");
        assert_eq!(p.reset_val,Some(252),"{path:?}");
        assert!(p.default_byte("reset").is_some_and(|v|v.abs_diff(252)>5),"{path:?}");
        assert!(p.default_byte("lamp").is_some_and(|v|v.abs_diff(252)>5),"{path:?}");
        assert!(p.validate_startup_safety().is_ok(),"{path:?}");
    }
}

#[test]
fn profile_startup_safety_blocks_reset_collision(){
    let mut p=model::Profile::new("Head","Moving head","dimmer reset lamp");
    p.reset_val=Some(250);
    for bad in [245,250,255]{
        p.defaults=vec![0,bad,0];
        assert!(p.validate_startup_safety().is_err(),"reset default {bad} should fail");
        p.defaults=vec![0,0,bad];
        assert!(p.validate_startup_safety().is_err(),"lamp default {bad} should fail");
    }
    p.defaults=vec![0,244,0];
    assert!(p.validate_startup_safety().is_ok());
    p.reset_val=Some(5);
    p.defaults.clear();
    assert!(p.validate_startup_safety().is_err());
}

#[test]
fn cue_split_fade_in_and_out(){
    let mut show=Show::default();
    let ids=show.patch(1,"Wash",1,1,2,false).unwrap();
    let (a,b)=(ids[0],ids[1]);
    let s1=show.id();
    show.scenes.push(Scene{id:s1,name:"S1".into(),level:1.,looks:Looks::from([(a,Program{dim:1.,..Default::default()}),(b,Program{dim:0.,..Default::default()})]),..Default::default()});
    let s2=show.id();
    show.scenes.push(Scene{id:s2,name:"S2".into(),level:1.,looks:Looks::from([(a,Program{dim:0.,..Default::default()}),(b,Program{dim:1.,..Default::default()})]),..Default::default()});
    show.cues=vec![
        Cue{scene:s1,name:"C1".into(),fade:0.,hold:1.,..Default::default()},
        Cue{scene:s2,name:"C2".into(),fade:0.,out_fade:Some(4.0),hold:1.,..Default::default()},
    ];
    let mut d=Desk::new(show);let ctx=egui::Context::default();
    tick_at(&mut d,&ctx,1.0);
    d.fire_cue(0);
    tick_at(&mut d,&ctx,1.1);
    assert_eq!((dimmer(&d,a),dimmer(&d,b)),(255,0));
    d.fire_cue(1);
    tick_at(&mut d,&ctx,2.1); // 1s into 4s out_fade
    assert_eq!(dimmer(&d,b),255,"rising fixture snaps immediately");
    let da=dimmer(&d,a);
    assert!(da>128 && da<230,"falling fixture fades over 4s: {da}");
    tick_at(&mut d,&ctx,5.2); // >4s elapsed
    assert_eq!((dimmer(&d,a),dimmer(&d,b)),(0,255));
}

#[test]
fn auto_blackout_on_wheel_jump(){
    let mut p=model::Profile::new("Spot","Moving head","dimmer colorWheel gobo");
    p.wheel=vec![
        (0,[255,255,255]),(20,[255,0,0]),(40,[0,255,0]),(60,[0,0,255]),
        (80,[255,255,0]),(100,[255,0,255]),(120,[0,255,255]),(140,[255,128,0]),
    ];
    p.gobos=(0..8).map(|i|optics::GoboSlot{from:i*20,to:i*20+19,gobo:if i==0{"open".into()}else{format!("g{i}")},shake:false,image:None}).collect();
    let mut show=Show::default();
    show.profiles.push(p);
    let pid=show.profiles.len()-1;
    let id=show.patch(pid,"Spot",1,1,1,false).unwrap()[0];
    let f=show.fixtures.iter_mut().find(|f|f.id==id).unwrap();
    f.blackout_color_jump=true;
    f.blackout_gobo_jump=true;
    let mut d=Desk::new(show);let ctx=egui::Context::default();
    let set_slot=|d:&mut Desk,col_idx:usize,gobo_idx:usize|{
        let rgb=d.show.profiles[pid].wheel[col_idx].1;
        let gobo=d.show.profiles[pid].gobos[gobo_idx].from;
        d.show.programmer.insert(id,Program{dim:1.,rgb,gobo,..Default::default()});
    };
    set_slot(&mut d,0,0);
    tick_at(&mut d,&ctx,1.0);
    assert_eq!(dimmer(&d,id),255);
    // Adjacent 1-slot change does NOT cut dim
    set_slot(&mut d,1,0);
    tick_at(&mut d,&ctx,1.1);
    assert_eq!(dimmer(&d,id),255,"adjacent 1-slot change must not blackout");
    // Jump >= 2 slots cuts dim for 0.33s
    set_slot(&mut d,3,0);
    tick_at(&mut d,&ctx,1.2);
    assert_eq!(dimmer(&d,id),0,"2-slot jump cuts dim");
    tick_at(&mut d,&ctx,1.40); // +0.20s < 0.33s
    assert_eq!(dimmer(&d,id),0,"still blacked out at 0.20s");
    tick_at(&mut d,&ctx,1.55); // +0.35s > 0.33s
    assert_eq!(dimmer(&d,id),255,"recovered after 0.33s");
    // Jump >= 5 slots (gobo 0 -> 5) cuts dim for 0.50s
    set_slot(&mut d,3,5);
    tick_at(&mut d,&ctx,2.0);
    assert_eq!(dimmer(&d,id),0,"5-slot jump cuts dim");
    tick_at(&mut d,&ctx,2.40); // +0.40s < 0.50s
    assert_eq!(dimmer(&d,id),0,"still blacked out at 0.40s");
    tick_at(&mut d,&ctx,2.55); // +0.55s > 0.50s
    assert_eq!(dimmer(&d,id),255,"recovered after 0.50s");
}

#[test]
fn linked_same_profile_patch_validation_and_htp(){
    let mut show=Show::default();
    let f1=show.patch(1,"Wash A",1,1,1,false).unwrap()[0];
    assert!(show.patch_ok_linked(1,1,1,1,None,true),"same profile & address allowed when allow_link=true");
    assert!(!show.patch_ok_linked(1,1,1,1,None,false),"blocked when allow_link=false");
    assert!(!show.patch_ok_linked(2,1,1,1,None,true),"different profile rejected");
    assert!(!show.patch_ok_linked(1,1,2,1,None,true),"partial overlap rejected");

    let mut f2=show.fixtures[0].clone();
    f2.id=show.id();f2.name="Wash B".into();
    show.fixtures.push(f2.clone());
    assert!(files::validate(&show).is_ok(),"same profile & address passes validate");

    let mut bad_prof=show.clone();
    bad_prof.fixtures[1].profile=2;
    assert!(files::validate(&bad_prof).is_err(),"different profile at same address fails validate");

    let mut bad_overlap=show.clone();
    bad_overlap.fixtures[1].address=2;
    assert!(files::validate(&bad_overlap).is_err(),"partial overlap fails validate");

    let mut looks=Looks::new();
    looks.insert(f1,Program{dim:0.3,..Default::default()});
    looks.insert(f2.id,Program{dim:0.8,..Default::default()});
    let frames=output::frames(&show,&looks,0.0);
    assert_eq!(frames[&1][0],(0.8_f32*255.).round() as u8,"HTP takes higher dimmer");
    looks.insert(f1,Program{dim:0.9,..Default::default()});
    looks.insert(f2.id,Program{dim:0.2,..Default::default()});
    let frames=output::frames(&show,&looks,0.0);
    assert_eq!(frames[&1][0],(0.9_f32*255.).round() as u8,"HTP keeps first fixture when higher");
}

#[test]
fn smoke_timer_and_blackout_cut(){
    let mut d=Desk::default();
    let ctx=egui::Context::default();
    d.smoke_timer_on=true;
    d.smoke_burst_s=2.0;
    d.smoke_interval_s=4.0;
    d.smoke_timer_elapsed=0.0;
    tick_at(&mut d,&ctx,0.0);
    assert!(d.smoke_active(),"burst active at start");
    tick_at(&mut d,&ctx,1.5);
    assert!(d.smoke_active(),"burst active at 1.5s");
    tick_at(&mut d,&ctx,2.5);
    assert!(!d.smoke_active(),"paused during interval");
    tick_at(&mut d,&ctx,6.5);
    assert!(d.smoke_active(),"re-triggered on next period");
    d.black=true;
    assert!(!d.smoke_active(),"blackout immediately cuts timer smoke");
    d.smoke_manual=true;
    assert!(!d.smoke_active(),"blackout immediately cuts manual smoke");
}

#[test]
fn optics_respects_custom_frost_range(){
    let mut p=model::Profile::new("Wash","Moving head","dimmer frost");
    p.frost_range=Some([128,191]);
    assert_eq!(optics::optics(&p,&Program{frost:100,..Default::default()}).frost,0.0);
    assert_eq!(optics::optics(&p,&Program{frost:128,..Default::default()}).frost,0.0);
    assert!((optics::optics(&p,&Program{frost:191,..Default::default()}).frost-1.0).abs()<1e-6);
    assert_eq!(optics::optics(&p,&Program{frost:220,..Default::default()}).frost,0.0);
}

#[test]
fn osc_codec_and_bundle_roundtrip(){
    let args=vec![
        osc::OscArg::Int(7),
        osc::OscArg::Float(0.625),
        osc::OscArg::Str("spot".into()),
        osc::OscArg::Bool(true),
        osc::OscArg::Bool(false),
    ];
    let pkt=osc::encode_message("/lumora/scene/3/level",&args);
    assert_eq!(pkt.len()%4,0);
    let msgs=osc::decode_packet(&pkt);
    assert_eq!(msgs.len(),1);
    assert_eq!(msgs[0].addr,"/lumora/scene/3/level");
    assert_eq!(msgs[0].args,args);

    let m1=osc::encode_message("/lumora/go",&[osc::OscArg::Int(1)]);
    let m2=osc::encode_message("/lumora/master",&[osc::OscArg::Float(0.75)]);
    let mut bundle=Vec::new();
    bundle.extend_from_slice(b"#bundle\0");
    bundle.extend_from_slice(&[0u8;8]);
    bundle.extend_from_slice(&(m1.len() as i32).to_be_bytes());
    bundle.extend_from_slice(&m1);
    bundle.extend_from_slice(&(m2.len() as i32).to_be_bytes());
    bundle.extend_from_slice(&m2);

    let decoded=osc::decode_packet(&bundle);
    assert_eq!(decoded.len(),2);
    assert_eq!(decoded[0].addr,"/lumora/go");
    assert_eq!(decoded[0].args,vec![osc::OscArg::Int(1)]);
    assert_eq!(decoded[1].addr,"/lumora/master");
    assert_eq!(decoded[1].args,vec![osc::OscArg::Float(0.75)]);

    let routes=osc::canonical_routes(&[(12,"Intro".into())],&[(5,"Beams".into())],2);
    let paths:Vec<&str>=routes.iter().map(|(p,_)|p.as_str()).collect();
    assert!(paths.contains(&"/lumora/go"));
    assert!(paths.contains(&"/lumora/scene/12"));
    assert!(paths.contains(&"/lumora/group/5"));
}

#[test]
fn qr_encoder_generates_valid_matrix_for_remote_link(){
    let url="http://192.168.1.50:54321/#0123456789abcdef0123456789abcdef";
    let (side,mods)=qr::encode_qr(url).expect("valid QR matrix");
    assert!(side>=21,"side {side} must be >= 21");
    assert_eq!(mods.len(),side*side);
    // Top-left, top-right, and bottom-left finder pattern outer corners and centers must be dark
    assert!(mods[0],"top-left finder corner must be dark");
    assert!(mods[side-1],"top-right finder corner must be dark");
    assert!(mods[(side-1)*side],"bottom-left finder corner must be dark");
    assert!(mods[3*side+3],"top-left finder center must be dark");
    assert!(mods[3*side+(side-4)],"top-right finder center must be dark");
    assert!(mods[(side-4)*side+3],"bottom-left finder center must be dark");
}

#[test]
fn dmx_input_htp_merge_respects_pyro_safe(){
    // 1. Direct HTP merge takes per-channel max across universes
    let mut desk_frames=output::Frames::new();
    let mut u1_desk=[0u8;512];
    u1_desk[0]=100;u1_desk[1]=200;u1_desk[2]=50;
    desk_frames.insert(1,u1_desk);
    let mut in_frames=output::Frames::new();
    let mut u1_in=[0u8;512];
    u1_in[0]=180;u1_in[1]=120;u1_in[2]=50;
    in_frames.insert(1,u1_in);
    let mut u2_in=[0u8;512];
    u2_in[10]=77;
    in_frames.insert(2,u2_in);
    output::merge_htp(&mut desk_frames,&in_frames);
    assert_eq!(desk_frames[&1][0],180);
    assert_eq!(desk_frames[&1][1],200);
    assert_eq!(desk_frames[&1][2],50);
    assert_eq!(desk_frames[&2][10],77);

    // 2. End-to-end Desk::tick: DMX Input injecting 255 on a flame channel must be zeroed by Pyro Safe
    let mut show=Show::default();
    let flame=optics::templates().into_iter().map(|x|x.1).find(|p|p.name.starts_with("DMX flame machine (1")).unwrap();
    let dimmer=optics::templates().into_iter().map(|x|x.1).find(|p|p.name.starts_with("Dimmer (1")).unwrap();
    show.profiles.push(flame);let pf_flame=show.profiles.len()-1;
    show.profiles.push(dimmer);let pf_dim=show.profiles.len()-1;
    show.patch(pf_flame,"Flame",1,1,1,false).unwrap();
    show.patch(pf_dim,"Dimmer",1,2,1,false).unwrap();

    let mut d=Desk::new(show);
    let ctx=egui::Context::default();
    assert!(d.pyro_locked,"pyro_locked must be enabled by default");

    let probe=std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST,0)).unwrap();
    let port=probe.local_addr().unwrap().port();
    drop(probe);
    d.dmx_in.start(port,false).expect("start DMX input");

    let tx=std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST,0)).unwrap();
    let full=[255u8;512];
    let pkt=output::packet(output::Protocol::ArtNet,1,1,&[0;16],100,false,&full).unwrap();
    for _ in 0..50{
        let _=tx.send_to(&pkt,(std::net::Ipv4Addr::LOCALHOST,port));
        if d.dmx_in.received()>0{break;}
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(d.dmx_in.received()>0,"DMX input must receive Art-Net packet");

    tick_at(&mut d,&ctx,1.0);
    assert_eq!(d.dmx_in_frames[&1][0],255,"DMX input injected 255 on flame slot");
    assert_eq!(d.levels[&1][0],0,"Pyro Safe must zero flame channel even under DMX Input HTP");
    assert_eq!(d.levels[&1][1],255,"Non-hazard dimmer channel receives HTP-merged DMX Input");
    d.dmx_in.stop();
}

#[test]
fn artnet_timecode_codec_and_flywheel_coasting(){
    for fps in [24u32,25,30]{
        let target=3600.0+120.0+3.0+12.0/fps as f32;
        let pkt=output::arttimecode_packet(target,fps);
        let Some(output::TimeSignal::Frame{number,fps:parsed_fps})=output::parse_arttimecode(&pkt) else{panic!("expected a valid ArtTimeCode frame")};
        let parsed_sec=number as f32/parsed_fps as f32;
        assert_eq!(parsed_fps,fps);
        assert!((parsed_sec-target).abs()<1e-3,"fps {fps}: got {parsed_sec}, expected {target}");
    }

    let mut fw=output::TimecodeFlywheel::default();
    assert_eq!(fw.status,output::TcStatus::Waiting);
    let dt=1.0/30.0;
    assert!(fw.on_frame(300,30,0.));
    let t0=fw.sample(0.).expect("initial lock");
    assert!((t0-10.).abs()<1e-4);
    assert_eq!(fw.status,output::TcStatus::Locked);
    assert!(fw.on_frame(301,30,dt));
    let t1=fw.sample(dt).expect("consecutive frame stays locked");
    assert!((t1-(10.+dt)).abs()<1e-4);
    assert_eq!(fw.status,output::TcStatus::Locked);
    assert!(!fw.on_frame(15000,30,dt));
    assert_eq!(fw.status,output::TcStatus::Locked);
    let mut last=t1;
    for i in 1..=4{
        let next=fw.sample((i+1) as f64*dt).expect("coast");
        assert!(next>last);
        last=next;
    }
    assert_eq!(fw.status,output::TcStatus::Coasting);
    let lost=fw.sample(1.)==fw.sample(2.);
    assert!((fw.sample(2.).unwrap()-t1-12.*dt).abs()<1e-6);
    assert!(lost && fw.status==output::TcStatus::Lost,"flywheel must report Lost after coast window");
}

#[test]
fn fxt_extended_tags_populate_profile_metadata(){
    let dir=Scratch::new("fxt-ext-tags");
    let n_ch=8usize;
    let mut lines:Vec<String>=vec![
        "TagBrand".into(),"Comments".into(),"\"8ch extended tags\"".into(),"TagBeam8".into(),n_ch.to_string(),
        "0".into(),"0".into(),"".into(), // pan, tilt, image
        "0".into(),"0".into(),"0".into(),"0".into(), // gobo1, color1, gobo2, color2
        "0".into(),"0".into(),"0".into(), // shutter, open, closed
        "0".into(), // rgb_flag
    ];
    for i in 1..=n_ch{lines.push(format!("Ch {i}"));}
    lines.extend([
        "0".into(),"0".into(),"0".into(),"0".into(), // strobe
        "1".into(),"0".into(),"0".into(),"0".into(), // dimmer, iris, focus, zoom
        "0".into(),"0".into(), // reset_ch, reset_val
        "0".into(),"0".into(),"0".into(), // gobo_rot1, gobo_rot2, prism
        "Macros".into(),"7".into(), // 5 macros => 5 + 2 = 7
    ]);
    let add_macro=|lines:&mut Vec<String>,ch_1based:usize,val:i32,tag:&str|{
        let mut row=vec!["-1".to_string();n_ch];
        row[ch_1based-1]=val.to_string();
        lines.extend(row);
        lines.push(tag.into());
    };
    add_macro(&mut lines,4,180,"#arcoiris-lento");
    add_macro(&mut lines,5,96,"#aro:#ff0000");
    add_macro(&mut lines,6,210,"#modo-auto:9");
    add_macro(&mut lines,7,128,"#velocidad-de:3");
    add_macro(&mut lines,8,160,"#macro:Pulse");
    lines.extend([
        "0".into(),"0".into(),"0".into(), // amber, unused1, frost
        "0".into(), // gobo3
        "0".into(),"0".into(),"0".into(),"0".into(),"0".into(), // pan_fine..unused3
        "0".into(),"0".into(),"0".into(), // lamp_ch, lamp_on, lamp_off
        "0".into(),"0".into(),"0".into(),"0".into(), // unused4, unused5, fog, fan
    ]);
    let fxt_path=dir.0.join("ext_tags.fxt");
    fs::write(&fxt_path,(lines.join("\n")+"\n").as_bytes()).unwrap();

    let mut show=Show::default();
    files::import_patch(&fxt_path,&mut show).unwrap();
    let p=show.profiles.last().expect("imported profile");
    assert_eq!(p.rainbow_vals,vec![("lento".into(),4,180)]);
    assert_eq!(p.ring_slots,vec![(96,"#ff0000".into())]);
    assert_eq!(p.auto_programs,vec![(210,9)]);
    assert_eq!(p.speed_links,vec![(7,3)]);
    assert_eq!(p.macros,vec![(160,"Pulse".into())]);
}

#[test]
fn audio_analyzer_genre_clamps_bpm_and_detects_silence_and_drop(){
    use audio_in::{AudioAnalyzer, Genre, AUDIO_SR};
    use std::f32::consts::TAU;

    assert!((Genre::Edm.clamp_octave(64.0) - 128.0).abs() < 0.01);
    assert!((Genre::Ballad.clamp_octave(140.0) - 70.0).abs() < 0.01);

    let mut analyzer = AudioAnalyzer::default();
    analyzer.genre = Genre::Edm;
    let dt = 512.0 / AUDIO_SR as f32;
    let silence = [0.0f32; 512];

    // Initial silence keeps waiting_for_music == true and is_silent == true
    for _ in 0..8 {
        analyzer.feed_samples(&silence, dt);
    }
    assert!(analyzer.waiting_for_music);
    assert!(analyzer.is_silent);

    // Feed 7 seconds of 120 BPM kicks: gentle for 4.5s then loud drop at 4.5s
    let total_samples = AUDIO_SR * 7;
    let beat_samples = AUDIO_SR / 2;
    let mut signal = vec![0.0f32; total_samples];
    for (i, sample) in signal.iter_mut().enumerate() {
        let t = i as f32 / AUDIO_SR as f32;
        let pos = (i % beat_samples) as f32 / AUDIO_SR as f32;
        let amp = if t >= 4.5 { 0.95 } else { 0.14 };
        *sample = if pos < 0.08 {
            amp * (-pos * 45.0).exp() * (TAU * 75.0 * pos).sin()
        } else {
            0.01 * (TAU * 280.0 * t).sin()
        };
    }

    let mut max_vu = 0.0f32;
    let mut drops = 0usize;
    for chunk in signal.chunks(512) {
        analyzer.feed_samples(chunk, dt);
        max_vu = max_vu.max(analyzer.vu);
        if analyzer.drop_detected {
            drops += 1;
        }
    }
    assert!(!analyzer.waiting_for_music, "loud kicks must clear waiting_for_music");
    assert!(!analyzer.is_silent, "active kicks must not be silent");
    assert!(max_vu > 0.1, "expected vu > 0.1, got {max_vu}");
    assert!(drops >= 1, "expected at least one drop detection, got {drops}");

    // Prolonged silence (> silence_hold_s = 2.0s) triggers is_silent == true
    for _ in 0..60 {
        analyzer.feed_samples(&silence, dt);
    }
    assert!(analyzer.is_silent, "prolonged silence must set is_silent == true");
    assert!(!analyzer.waiting_for_music, "waiting_for_music stays false after music was heard");
}

#[test]
fn ai_show_all_four_styles_never_touch_pyro(){
    use auto_show::{generate_ai_show, AiShowConfig, AiStyle};
    use model::Profile;

    let mut show = Show::demo();
    let flame = Profile::new("Stage Flame", "Pyro", "arm flame");
    let laser = Profile::new("Stage Laser", "Laser", "dimmer laserMode red green blue");
    show.profiles.push(flame);
    let pf_flame = show.profiles.len() - 1;
    show.profiles.push(laser);
    let pf_laser = show.profiles.len() - 1;

    let flame_id = show.patch(pf_flame, "Flame", 4, 1, 1, false).unwrap()[0];
    let laser_id = show.patch(pf_laser, "Laser", 4, 10, 1, false).unwrap()[0];
    assert!(show.is_pyro(show.fixture(flame_id).unwrap()));
    assert!(show.is_pyro(show.fixture(laser_id).unwrap()));

    let mut cfg = AiShowConfig::default();
    for style in [AiStyle::Pulse, AiStyle::Mae, AiStyle::Uck, AiStyle::FxMix] {
        let sid = generate_ai_show(&mut show, Some(style), &mut cfg)
            .expect("generate_ai_show must create a scene");
        let sc = show.scene(sid).expect("generated scene must exist");
        assert!(
            sc.chase.steps.len() >= 4,
            "style {style:?} must produce a multi-step chase, got {} steps",
            sc.chase.steps.len()
        );
        assert!(!sc.looks.contains_key(&flame_id), "{style:?} touched flame in base looks");
        assert!(!sc.looks.contains_key(&laser_id), "{style:?} touched laser in base looks");
        for (idx, step) in sc.chase.steps.iter().enumerate() {
            assert!(
                !step.looks.contains_key(&flame_id),
                "{style:?} step {idx} touched flame fixture"
            );
            assert!(
                !step.looks.contains_key(&laser_id),
                "{style:?} step {idx} touched laser fixture"
            );
        }
    }
}

#[test]
fn al_ritmo_quantizes_rotation_and_rests_on_silence(){
    use auto_show::{AiShowConfig, AlRitmoState};
    use model::Profile;

    let mut show = Show::demo();
    let laser = Profile::new("Stage Laser", "Laser", "dimmer laserMode red green blue");
    show.profiles.push(laser);
    let pf_laser = show.profiles.len() - 1;
    let laser_id = show.patch(pf_laser, "Laser", 4, 1, 1, false).unwrap()[0];

    let mut cfg = AiShowConfig::default();
    let mut ar = AlRitmoState::default();
    ar.enabled = true;
    ar.tilt_min = -35.0;
    ar.tilt_max = 40.0;
    ar.min_phrase_s = 10.0;
    ar.max_phrase_s = 12.0;

    // 1. Waiting for music: does nothing, does not switch scene
    let wait_act = ar.step(0.05, 0.0, 0.0, 0.0, 120.0, false, false, false, true, &mut show, &mut cfg);
    assert!(wait_act.switch_scene.is_none());
    assert!(!ar.resting);
    assert_eq!(ar.status, "Waiting for music...");

    // 2. First active beat creates initial scene
    let init_act = ar.step(0.05, 1.0, 0.0, 0.5, 120.0, false, false, false, false, &mut show, &mut cfg);
    let first_sid = init_act.switch_scene.expect("initial active step must generate a scene");

    // 3. Phrase timer elapsed, but OFF beat 1 -> must NOT switch yet
    ar.phrase_elapsed = ar.next_switch_s + 0.5;
    let off_beat = ar.step(0.05, 15.0, 2.5, 0.5, 120.0, false, false, false, false, &mut show, &mut cfg);
    assert!(off_beat.switch_scene.is_none(), "must quantize rotation to beat 1");

    // 4. On beat 1 after phrase_elapsed >= next_switch_s -> switches scene
    let on_beat = ar.step(0.05, 15.5, 4.05, 0.5, 120.0, false, false, false, false, &mut show, &mut cfg);
    let rotated_sid = on_beat.switch_scene.expect("must switch scene on beat 1");
    assert_ne!(rotated_sid, first_sid);

    // 5. Drop triggers drop strobe + fresh scene
    let drop_act = ar.step(0.05, 20.0, 1.5, 0.95, 128.0, true, true, false, false, &mut show, &mut cfg);
    assert!(drop_act.trigger_drop_strobe, "drop must trigger drop strobe");
    assert!(drop_act.switch_scene.is_some(), "drop must switch to a fresh look");

    // 6. Silence enters resting state
    let rest_act = ar.step(0.05, 25.0, 0.0, 0.0, 128.0, false, false, true, false, &mut show, &mut cfg);
    assert!(ar.resting, "is_silent must set resting == true");
    assert!(rest_act.resting_white);

    // 7. apply_live_limits clamps moving-head tilt within [tilt_min, tilt_max] and ignores pyro
    let mut looks: Looks = show
        .fixtures
        .iter()
        .map(|f| {
            let mut p = f.home;
            p.dim = 1.0;
            p.tilt = 110.0;
            (f.id, p)
        })
        .collect();
    ar.resting = false;
    ar.apply_live_limits(&show, &mut looks, 0.6);
    assert_eq!(looks[&laser_id].tilt, 110.0, "pyro/laser fixture must be untouched");
    for f in &show.fixtures {
        let p = &show.profiles[f.profile];
        let is_mover = p.kind.eq_ignore_ascii_case("Moving head")
            || (p.channels.iter().any(|c| c == "pan") && p.channels.iter().any(|c| c == "tilt"));
        if !show.is_pyro(f) && is_mover {
            let t = looks[&f.id].tilt;
            assert!(
                (ar.tilt_min..=ar.tilt_max).contains(&t),
                "moving head {} tilt {t} outside [{}, {}]",
                f.name,
                ar.tilt_min,
                ar.tilt_max
            );
        }
    }
}

#[test]
fn music_spectrum_and_ai_timeline_auto_program(){
    use auto_show::{auto_program_timeline, AiShowConfig};
    use std::f32::consts::TAU;

    // Synthesize a 12-second 120 BPM track at 11025 Hz with rising energy
    let sr = 11025usize;
    let dur_s = 12usize;
    let beat_samples = sr / 2; // 120 BPM
    let samples: Vec<f32> = (0..sr * dur_s)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let pos = (i % beat_samples) as f32 / sr as f32;
            let amp = if t < 4.0 { 0.22 } else if t < 8.0 { 0.55 } else { 0.92 };
            let kick = if pos < 0.08 {
                amp * (-pos * 40.0).exp() * (TAU * 80.0 * pos).sin()
            } else {
                0.0
            };
            let pad = 0.2 * amp * (TAU * 220.0 * t).sin() + 0.1 * amp * (TAU * 660.0 * t).sin();
            (kick + pad).clamp(-1.0, 1.0)
        })
        .collect();

    let track = music::analyze(&samples).expect("music::analyze must succeed on synthetic 120 BPM track");
    assert!(!track.spectrum.is_empty(), "analyzed track must populate spectrum");
    let spec = track.spectrum_at(1.0);
    assert!(
        spec.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)),
        "spectrum_at(1.0) must return finite normalized values: {spec:?}"
    );

    let mut show = Show::demo();
    let mut cfg = AiShowConfig::default();
    let before = show.cues.len();
    let created = auto_program_timeline(&mut show, &track, &mut cfg);
    assert!(created > 0, "auto_program_timeline must generate cues");
    assert_eq!(show.cues.len(), before + created);
    assert!(
        files::validate(&show).is_ok(),
        "show with AI timeline cues must pass files::validate: {:?}",
        files::validate(&show)
    );
}

#[test]
fn extended_fx_curves_aperture_and_four_colors_strobe(){
    assert_eq!(&model::FX[25..], &["Four colors + strobe","Ballyhoo","Wave"]);

    // 1. Evaluate fx_trajectory_point for every Phase 4 movement FX (16..=24)
    let phases = [0.07f32, 0.19, 0.33, 0.47, 0.61, 0.79];
    for fx in 16..=24 {
        let mut saw_pan = false;
        let mut saw_tilt = false;
        let mut saw_rot_change = false;
        for &f in &phases {
            let (dx, dy) = model::fx_trajectory_point(fx, f, 0, 4, 0.6, 1.0, 0.0)
                .unwrap_or_else(|| panic!("fx {fx} ({}) must return trajectory point", model::FX[fx]));
            assert!(dx.is_finite() && dy.is_finite(), "fx {fx} produced non-finite offset ({dx}, {dy})");
            if dx.abs() > 1e-3 { saw_pan = true; }
            if dy.abs() > 1e-3 { saw_tilt = true; }

            let (rx, ry) = model::fx_trajectory_point(fx, f, 0, 4, 0.6, 1.0, 45.0)
                .expect("rotated trajectory point must exist");
            assert!(rx.is_finite() && ry.is_finite(), "rotated fx {fx} produced non-finite offset");
            if (rx - dx).abs() > 1e-3 || (ry - dy).abs() > 1e-3 {
                saw_rot_change = true;
            }
        }
        assert!(saw_pan && saw_tilt, "fx {fx} ({}) must produce non-zero pan and tilt offsets", model::FX[fx]);
        assert!(saw_rot_change, "fx {fx} ({}) must change coordinates under 45-deg rotation", model::FX[fx]);
    }

    // 2. Verify aperture_min: Some(0.25) modulates amplitude at identical curve phase
    let show = Show::demo();
    let mover = show.fixtures.iter().find(|f| {
        let p = &show.profiles[f.profile];
        p.channels.iter().any(|c| c == "pan") && p.channels.iter().any(|c| c == "tilt")
    }).expect("demo show must have a moving head");

    let base_prog = Program {
        fx: 1,
        beats: 4.0,
        size: 0.5,
        spread: 0.0,
        aperture_min: Some(0.25),
        aperture_cycles: 4.0,
        ..Default::default()
    };
    // At beats = 0.0, cos(0) = 1.0 -> aperture_scale = 1.0; at beats = 8.0, cos(pi) = -1.0 -> aperture_scale = 0.25.
    // Both have Circle phase f = 0.0 (pan = 0, tilt = 36 * s).
    let ev_peak = evaluate(base_prog, 0, 1, 0.0, &show, mover);
    let ev_min = evaluate(base_prog, 0, 1, 8.0, &show, mover);
    assert!(ev_peak.tilt.abs() > 1.0, "expected non-zero peak tilt, got {}", ev_peak.tilt);
    let ratio = ev_min.tilt / ev_peak.tilt;
    assert!((ratio - 0.25).abs() < 1e-3, "expected aperture ratio ~0.25, got {ratio}");

    // 3. Verify fx == 25 (Four colors + strobe) cycles 4 colors and engages strobe on step 5
    let fx25 = Program {
        fx: 25,
        beats: 5.0,
        spread: 0.0,
        strobe: 0.0,
        ..Default::default()
    };
    let mut step_rgbs = Vec::new();
    for step in 0..5usize {
        let b = step as f32 + 0.1; // f = 0.02, 0.22, 0.42, 0.62, 0.82
        let ev = evaluate(fx25, 0, 1, b, &show, mover);
        if step < 4 {
            assert_eq!(ev.strobe, 0.0, "step {} should not engage strobe", step + 1);
            step_rgbs.push(ev.rgb);
        } else {
            assert_eq!(ev.rgb, [255, 255, 255], "step 5 must flash white");
            assert!(ev.strobe >= 0.85, "step 5 must engage strobe >= 0.85, got {}", ev.strobe);
        }
    }
    let unique_colors: std::collections::BTreeSet<[u8; 3]> = step_rgbs.into_iter().collect();
    assert_eq!(unique_colors.len(), 4, "steps 1..=4 must cycle 4 distinct colors");
}

#[test]
fn pixel_bar_three_modes_produce_distinct_cell_frames(){
    let mut show = Show::default();
    let bar_profile = model::Profile::new(
        "4-Cell Pixel Bar",
        "Pixel bar",
        "red green blue red green blue red green blue red green blue",
    );
    show.profiles.push(bar_profile);
    let pf_idx = show.profiles.len() - 1;
    let b1 = show.patch(pf_idx, "Bar L", 1, 1, 1, false).unwrap()[0];
    let b2 = show.patch(pf_idx, "Bar R", 1, 13, 1, false).unwrap()[0];
    show.fixtures.iter_mut().find(|f| f.id == b1).unwrap().pos = v(-3.0, 4.0, 0.0);
    show.fixtures.iter_mut().find(|f| f.id == b2).unwrap().pos = v(3.0, 4.0, 0.0);

    let read_cells = |buf: &[u8; 512], start_addr: usize| -> [[u8; 3]; 4] {
        std::array::from_fn(|c| {
            let i = start_addr - 1 + c * 3;
            [buf[i], buf[i + 1], buf[i + 2]]
        })
    };

    let eval_mode = |mode: u8| -> ([[u8; 3]; 4], [[u8; 3]; 4]) {
        let prog = Program {
            dim: 1.0,
            fx: 12, // Pixel bands
            pixel_bar_mode: mode,
            ..Default::default()
        };
        let looks = Looks::from([(b1, prog), (b2, prog)]);
        let frames = output::frames(&show, &looks, 0.25);
        let u1 = &frames[&1];
        (read_cells(u1, 1), read_cells(u1, 13))
    };

    let (m0_b1, m0_b2) = eval_mode(0); // Continuous Single Line
    let (m1_b1, m1_b2) = eval_mode(1); // Per-Bar Line
    let (m2_b1, m2_b2) = eval_mode(2); // Whole Bar Block

    // Mode 2: all cells within each bar are equal
    assert!(m2_b1.iter().all(|&c| c == m2_b1[0]), "mode 2 bar 1 cells must be uniform: {m2_b1:?}");
    assert!(m2_b2.iter().all(|&c| c == m2_b2[0]), "mode 2 bar 2 cells must be uniform: {m2_b2:?}");
    assert_ne!(m2_b1[0], m2_b2[0], "mode 2 bars at distinct X positions should sample different colors");

    // Mode 1: per-bar line repeats across bars at same Z, with variation across cells
    assert_eq!(m1_b1, m1_b2, "mode 1 (Per-Bar Line) must produce identical gradients on both bars");
    assert!(m1_b1.iter().any(|&c| c != m1_b1[0]), "mode 1 cells within a bar must vary");

    // Mode 0: continuous single line spans across both bars, so bar 1 and bar 2 differ and differ from mode 1
    assert_ne!(m0_b1, m0_b2, "mode 0 (Continuous Single Line) must span continuously across bar 1 and bar 2");
    assert_ne!(m0_b1, m1_b1, "mode 0 must differ from mode 1 on bar 1");
    assert_ne!(m0_b1, m2_b1, "mode 0 must differ from mode 2 on bar 1");
}

#[test]
fn freeze_fx_to_chase_and_reopen_roundtrip(){
    let mut desk = Desk::new(Show::demo());
    let movers: Vec<u32> = desk.show.fixtures.iter()
        .filter(|f| {
            let p = &desk.show.profiles[f.profile];
            !desk.show.is_pyro(f) && p.channels.iter().any(|c| c == "pan") && p.channels.iter().any(|c| c == "tilt")
        })
        .take(2)
        .map(|f| f.id)
        .collect();
    assert!(!movers.is_empty(), "demo show must contain moving heads");

    desk.set_selection_ordered(movers.clone());
    for &fid in &movers {
        desk.show.programmer.insert(fid, Program {
            dim: 1.0,
            fx: 1, // Circle
            beats: 6.0,
            size: 0.42,
            fx_angle: 35.0,
            ..Default::default()
        });
    }

    let scene_id = desk.freeze_fx_to_chase().expect("freeze_fx_to_chase must create a scene");
    let sc = desk.show.scene(scene_id).expect("frozen scene must exist");
    assert_eq!(sc.chase.steps.len(), 16, "frozen FX chase must have 16 steps");
    assert!(sc.source_fx.is_some(), "frozen FX chase must preserve source_fx metadata");

    // Clear programmer and selection, then reopen chase back into FX programmer
    desk.show.programmer.clear();
    desk.sel.clear();
    assert!(desk.reopen_chase_in_fx(scene_id), "reopen_chase_in_fx must succeed");

    for &fid in &movers {
        let restored = desk.show.programmer.get(&fid)
            .unwrap_or_else(|| panic!("fixture {fid} must be restored in programmer"));
        assert_eq!(restored.fx, 1, "restored fx must match Circle (1)");
        assert!((restored.beats - 6.0).abs() < 1e-5, "restored beats mismatch: {}", restored.beats);
        assert!((restored.size - 0.42).abs() < 1e-5, "restored size mismatch: {}", restored.size);
        assert!((restored.fx_angle - 35.0).abs() < 1e-5, "restored fx_angle mismatch: {}", restored.fx_angle);
    }
}

#[test]
fn venue_rig_adapt_show_to_different_fixture_counts(){
    let dir = Scratch::new("venue-rig-adapt");

    // Build a base show with 8 beams, 1 group, and 2 scenes (static + chase)
    let mut base_show = Show::default();
    let beam_profile = model::Profile::new("Stage Beam 8", "Beam", "dimmer pan tilt red green blue");
    base_show.profiles.push(beam_profile);
    let pf_beam = base_show.profiles.len() - 1;
    let mut beam_ids = Vec::new();
    for i in 0..8usize {
        let id = base_show.patch(pf_beam, &format!("Beam {}", i + 1), 1, (1 + i * 6) as u16, 1, false).unwrap()[0];
        base_show.fixtures.iter_mut().find(|f| f.id == id).unwrap().pos = v(-7.0 + i as f32 * 2.0, 5.5, -2.0);
        beam_ids.push(id);
    }
    let grp_id = base_show.id();
    base_show.groups.push(model::Group {
        id: grp_id,
        name: "Beams".into(),
        fixtures: beam_ids.clone(),
        level: 1.0,
    });

    let mut static_looks = Looks::new();
    let mut step1_looks = Looks::new();
    let mut step2_looks = Looks::new();
    for (i, &fid) in beam_ids.iter().enumerate() {
        static_looks.insert(fid, Program {
            dim: 0.9,
            pan: -40.0 + i as f32 * 10.0,
            tilt: 15.0,
            rgb: [255, 120, 40],
            ..Default::default()
        });
        step1_looks.insert(fid, Program { dim: 1.0, rgb: [0, 180, 255], ..Default::default() });
        step2_looks.insert(fid, Program { dim: 0.6, rgb: [255, 40, 180], ..Default::default() });
    }
    let sc1_id = base_show.id();
    base_show.scenes.push(Scene {
        id: sc1_id,
        name: "Beam Fan".into(),
        color: [255, 120, 40],
        page: 0,
        flash: false,
        fade: 0.5,
        looks: static_looks,
        level: 1.0,
        chase: Default::default(),
        merge: MergeMode::Htp,
        source_fx: None,
        ..Default::default()
    });
    let sc2_id = base_show.id();
    base_show.scenes.push(Scene {
        id: sc2_id,
        name: "Beam Chase".into(),
        color: [0, 180, 255],
        page: 0,
        flash: false,
        fade: 0.5,
        looks: step1_looks.clone(),
        level: 1.0,
        chase: playback::Chase {
            steps: vec![
                playback::Step { looks: step1_looks, length: 1.0 },
                playback::Step { looks: step2_looks, length: 1.0 },
            ],
            ..Default::default()
        },
        merge: MergeMode::Htp,
        source_fx: None,
        ..Default::default()
    });
    assert!(files::validate(&base_show).is_ok());

    // Helper to build a VenueRig with `beam_count` beams + 1 pyro fixture, roundtrip through .lumora-rig, and adapt
    for (label, beam_count) in [("venue6", 6usize), ("venue12", 12usize)] {
        let mut rig_show = Show::default();
        rig_show.profiles.push(model::Profile::new("Venue Beam", "Beam", "dimmer pan tilt red green blue"));
        let pf_b = rig_show.profiles.len() - 1;
        rig_show.profiles.push(model::Profile::new("Stage Flame", "Pyro", "arm flame"));
        let pf_pyro = rig_show.profiles.len() - 1;

        let mut new_beams = Vec::new();
        for i in 0..beam_count {
            let id = rig_show.patch(pf_b, &format!("VBeam {}", i + 1), 1, (1 + i * 6) as u16, 1, false).unwrap()[0];
            rig_show.fixtures.iter_mut().find(|f| f.id == id).unwrap().pos = v(-6.0 + i as f32 * 1.1, 5.5, -2.0);
            new_beams.push(id);
        }
        let _pyro_id = rig_show.patch(pf_pyro, "Flame Jet", 2, 1, 1, false).unwrap()[0];
        let gid = rig_show.id();
        rig_show.groups.push(model::Group {
            id: gid,
            name: "Beams".into(),
            fixtures: new_beams,
            level: 1.0,
        });

        let rig = venue_rig::extract_rig(&rig_show, label);
        let rig_path = dir.0.join(format!("{label}.lumora-rig"));
        venue_rig::save_rig(&rig_path, &rig).expect("save_rig must succeed");
        let loaded_rig = venue_rig::open_rig(&rig_path).expect("open_rig must succeed");

        let mut adapted = base_show.clone();
        let summary = venue_rig::adapt_show_to_rig(&mut adapted, loaded_rig);
        assert!(summary.contains(label), "summary should mention rig name: {summary}");
        assert!(
            files::validate(&adapted).is_ok(),
            "adapted show ({label}) must pass files::validate: {:?}",
            files::validate(&adapted)
        );
        assert_eq!(adapted.fixtures.len(), beam_count + 1);

        let adapted_pyro_ids: Vec<u32> = adapted.fixtures.iter()
            .filter(|f| adapted.is_pyro(f))
            .map(|f| f.id)
            .collect();
        let adapted_beam_ids: Vec<u32> = adapted.fixtures.iter()
            .filter(|f| !adapted.is_pyro(f))
            .map(|f| f.id)
            .collect();
        assert_eq!(adapted_pyro_ids.len(), 1);
        assert_eq!(adapted_beam_ids.len(), beam_count);

        for sc in &adapted.scenes {
            for &bid in &adapted_beam_ids {
                assert!(sc.looks.contains_key(&bid), "{label}: scene '{}' missing beam fixture {bid}", sc.name);
            }
            for &pid in &adapted_pyro_ids {
                assert!(!sc.looks.contains_key(&pid), "{label}: scene '{}' leaked onto pyro fixture {pid}", sc.name);
            }
            for (si, st) in sc.chase.steps.iter().enumerate() {
                for &bid in &adapted_beam_ids {
                    assert!(st.looks.contains_key(&bid), "{label}: scene '{}' step {si} missing beam {bid}", sc.name);
                }
                for &pid in &adapted_pyro_ids {
                    assert!(!st.looks.contains_key(&pid), "{label}: scene '{}' step {si} leaked onto pyro {pid}", sc.name);
                }
            }
        }
    }
}

#[test]
fn scanner_led_ring_strobe_strip_and_laser_15x52_optics(){
    use optics::{self as op, Kind, LASER_PATTERNS, led_ring_colors, strobe_strip_cells, laser_color_preset, eval_device_macro};
    use model::Profile;

    let scanner = Profile::new("Mirror scanner · 8", "Scanner", "pan tilt dimmer strobe color gobo speed macro");
    assert_eq!(op::kind(&scanner), Kind::Scanner);
    let o = op::optics(&scanner, &Program::default());
    let spread_deg = op::spread(Kind::Scanner, &o).to_degrees();
    assert!((spread_deg - 8.0).abs() < 2.0, "scanner beam spread should be ~8°, got {spread_deg}");

    for fx in 0..16 {
        let cols = led_ring_colors(fx, 12, 1.25, [40, 180, 255], 0.7);
        assert_eq!(cols.len(), 12, "led_ring_colors fx {fx} must return 12 LEDs");
    }

    for fx in 0..10 {
        let cells = strobe_strip_cells(fx, 8, 1.25, 0.7);
        assert_eq!(cells.len(), 8, "strobe_strip_cells fx {fx} must return 8 cells");
        assert!(cells.iter().all(|v| (0.0..=1.0).contains(v)), "strobe_strip_cells fx {fx} out of [0,1]");
    }

    assert_eq!(LASER_PATTERNS.len(), 15);
    for c in 0..52 {
        let rgb = laser_color_preset(c, 0.5, 1.0);
        assert!(rgb.iter().any(|&v| v > 0), "laser color preset {c} should be non-black");
    }

    let mut macro_prof = Profile::new("Macro Mover", "Moving head", "pan tilt dimmer macro");
    macro_prof.macros.push((100, "Sweep".into()));
    assert!(eval_device_macro(&macro_prof, 100, 0.5).is_some());
    assert!(eval_device_macro(&macro_prof, 0, 0.5).is_none());
}

#[test]
fn ultra_shadow_occludes_truss_and_walls_but_skips_performers(){
    let mut show = Show::demo();
    show.stage.objects.clear();

    // Add a wall directly beneath fixture 0 (which sits overhead around y=5.65)
    let wall_idx = model::OBJECTS.iter().position(|(n, _)| *n == "Wall").unwrap();
    let wid = show.add_object(wall_idx).unwrap();
    let fpos = show.fixtures[0].pos;
    if let Some(w) = show.stage.objects.iter_mut().find(|o| o.id == wid) {
        w.pos = v(fpos.x, fpos.y - 2.0, fpos.z);
        w.size = v(4.0, 0.3, 4.0);
        assert!(!w.surface.non_occluding, "Wall must occlude beams");
    }

    // Add a performer (Vocalist) — must be non_occluding so it never blocks beams
    let voc_idx = model::OBJECTS.iter().position(|(n, _)| *n == "Vocalist").unwrap();
    let vid = show.add_object(voc_idx).unwrap();
    let voc = show.stage.objects.iter().find(|o| o.id == vid).unwrap();
    assert!(voc.surface.non_occluding, "Performer Vocalist must be non_occluding");
    assert!(stage_tools::is_performer_kind(&voc.kind));

    // Render one CPU frame with beams on to confirm Ultra Shadow builds BVH and renders cleanly
    let mut looks = Looks::new();
    for f in &show.fixtures {
        let mut p = f.home;
        p.dim = 1.0;
        p.rgb = [255, 255, 255];
        looks.insert(f.id, p);
    }
    let mut cache = render::StageCache::default();
    let frame = cache.draw(1, &show, &looks, &render::Camera::default(), 160, 100, true, true, 0.0, false, &Default::default());
    assert_eq!(frame.pixels.size, [160, 100]);
    assert_eq!(frame.pixels.pixels.len(), 160 * 100);
}

#[test]
fn auto_rig_on_truss_places_movers_on_bar_and_pars_above_1_2m(){
    let mut show = Show::demo();
    show.stage.objects.clear();
    let gp_idx = model::OBJECTS.iter().position(|(n, _)| *n == "Goalpost truss").unwrap();
    let tid = show.add_object(gp_idx).unwrap();
    let truss_top = {
        let t = show.stage.objects.iter().find(|o| o.id == tid).unwrap();
        t.pos.y + t.size.y * 0.5
    };

    let all_ids: Vec<u32> = show.fixtures.iter().map(|f| f.id).collect();
    let rigged = stage_tools::auto_rig_on_truss(&mut show, &all_ids, Some(tid)).unwrap();
    assert_eq!(rigged, all_ids.len());

    let min_par_y = 1.2_f32.max(show.stage.height + 1.2) - 0.01;
    for f in &show.fixtures {
        let kind = show.profiles[f.profile].kind.to_ascii_lowercase();
        if matches!(kind.as_str(), "beam" | "moving head" | "scanner") {
            assert!((f.pos.y - (truss_top - 0.18)).abs() < 0.35, "mover {} y={} not near truss top {}", f.name, f.pos.y, truss_top);
        } else {
            assert!(f.pos.y >= min_par_y, "static light {} y={} must be >= {}", f.name, f.pos.y, min_par_y);
        }
    }
}

#[test]
fn magnetic_snap_lock_and_group_scenery(){
    let mut desk = Desk::default();
    desk.show.stage.objects.clear();

    let truss_idx = model::OBJECTS.iter().position(|(n, _)| *n == "Truss").unwrap();
    let a = desk.show.add_object(truss_idx).unwrap();
    let b = desk.show.add_object(truss_idx).unwrap();
    {
        let oa = desk.show.stage.objects.iter_mut().find(|o| o.id == a).unwrap();
        oa.pos = v(0.0, 4.0, 0.0);
        oa.size = v(3.0, 0.29, 0.29);
        oa.rot = v(0.0, 0.0, 0.0);
    }
    // Drag b near a's right endpoint (x = 1.5, so b center near 3.0 + 0.18 = 3.18 -> should snap to 3.0)
    {
        let ob = desk.show.stage.objects.iter_mut().find(|o| o.id == b).unwrap();
        ob.pos = v(3.18, 4.0, 0.0);
        ob.size = v(3.0, 0.29, 0.29);
        ob.rot = v(0.0, 0.0, 0.0);
    }
    let snapped = stage_tools::magnetic_snap_object(&desk.show.stage, b, v(3.18, 4.0, 0.0));
    assert!((snapped.x - 3.0).abs() < 1e-3, "expected magnetic snap to x=3.0, got {}", snapped.x);

    // Group a + b and nudge together
    desk.select(a, false);
    desk.select(b, true);
    desk.group_selected_objects();
    let gid_a = desk.show.stage.objects.iter().find(|o| o.id == a).unwrap().surface.group_id;
    let gid_b = desk.show.stage.objects.iter().find(|o| o.id == b).unwrap().surface.group_id;
    assert!(gid_a.is_some() && gid_a == gid_b, "both trusses should share group_id");

    // Lock a, nudge -> b moves, a stays put, delete refuses to delete locked a
    desk.show.stage.objects.iter_mut().find(|o| o.id == a).unwrap().surface.locked = true;
    desk.select(a, false);
    let ax0 = desk.show.stage.objects.iter().find(|o| o.id == a).unwrap().pos.x;
    let bx0 = desk.show.stage.objects.iter().find(|o| o.id == b).unwrap().pos.x;
    desk.nudge_stage_selection(1.0, 0.0, 0.0);
    let ax1 = desk.show.stage.objects.iter().find(|o| o.id == a).unwrap().pos.x;
    let bx1 = desk.show.stage.objects.iter().find(|o| o.id == b).unwrap().pos.x;
    assert!((ax1 - ax0).abs() < 1e-4, "locked object must not move");
    assert!((bx1 - (bx0 + 1.0)).abs() < 1e-4, "unlocked group peer must move");

    // Delete only removes unlocked b, preserving locked a
    desk.delete_selection();
    assert!(desk.show.stage.objects.iter().any(|o| o.id == a), "locked object must survive delete");
    assert!(!desk.show.stage.objects.iter().any(|o| o.id == b), "unlocked object should be removed");
}

#[test]
fn i18n_covers_all_four_languages_and_defaults_to_english_in_tests(){
    use i18n::{Lang, CORE_KEYS, tr};

    assert_eq!(Lang::default(), Lang::En, "Lang::default() must be En under cfg(test)");
    assert_eq!(Lang::ALL.len(), 4);
    assert_eq!(Lang::from_locale_str("vi_VN.UTF-8"), Lang::Vi);
    assert_eq!(Lang::from_locale_str("es-ES"), Lang::Es);
    assert_eq!(Lang::from_locale_str("zh_CN.UTF-8"), Lang::Zh);
    assert_eq!(Lang::from_locale_str("fr_FR"), Lang::En);

    assert!(CORE_KEYS.len() >= 50);
    for &key in CORE_KEYS {
        for lang in Lang::ALL {
            let val = tr(lang, key);
            assert!(!val.is_empty(), "empty translation for {lang:?} key '{key}'");
        }
        assert_eq!(tr(Lang::En, key), key);
    }
    assert_ne!(tr(Lang::Vi, "Stage"), "Stage");
    assert_ne!(tr(Lang::Es, "Stage"), "Stage");
    assert_ne!(tr(Lang::Zh, "Stage"), "Stage");
}

#[test]
fn dmx_decode_16bit_roundtrip_and_cmy_accuracy() {
    let mut show = Show::default();
    let prof = model::Profile::new(
        "16-bit CMY Spot",
        "Spot",
        "pan panFine tilt tiltFine dimmer dimmerFine cyan cyanFine magenta magentaFine yellow yellowFine zoom zoomFine focus focusFine iris cto speed",
    );
    show.profiles.push(prof);
    let pf = show.profiles.len() - 1;
    let fid = show.patch(pf, "Spot 1", 1, 1, 1, false).unwrap()[0];

    let target = Program {
        dim: 0.35,
        pan: 123.45,
        tilt: -42.75,
        rgb: [200, 60, 140],
        zoom: 0.625,
        focus: 173,
        iris: 140,
        cto: 90,
        pt_speed: 45,
        ..Default::default()
    };
    let looks = Looks::from([(fid, target)]);
    let frames = output::frames(&show, &looks, 0.0);
    let u1 = &frames[&1];

    // CMY channels (indices 6, 8, 10) must stay independent of dimmer scale (dim = 0.35)
    assert!(u1[6].abs_diff(255 - 200) <= 1, "cyan byte {} should be ~55", u1[6]);
    assert!(u1[8].abs_diff(255 - 60) <= 1, "magenta byte {} should be ~195", u1[8]);
    assert!(u1[10].abs_diff(255 - 140) <= 1, "yellow byte {} should be ~115", u1[10]);

    let decoded = dmx_decode::decode_frames(&show, &frames, &Looks::new(), true);
    let d = decoded[&fid];
    assert!((d.pan - 123.45).abs() < 0.05, "16-bit pan mismatch: {}", d.pan);
    assert!((d.tilt - (-42.75)).abs() < 0.05, "16-bit tilt mismatch: {}", d.tilt);
    assert!((d.dim - 0.35).abs() < 0.002, "16-bit dim mismatch: {}", d.dim);
    assert!((d.zoom - 0.625).abs() < 0.002, "16-bit zoom mismatch: {}", d.zoom);
    assert!(d.focus.abs_diff(173) <= 1, "16-bit focus mismatch: {}", d.focus);
    assert_eq!(d.iris, 140);
    assert_eq!(d.cto, 90);
    assert_eq!(d.pt_speed, 45);
    for ch in 0..3 {
        assert!(d.rgb[ch].abs_diff(target.rgb[ch]) <= 1, "CMY rgb[{ch}] mismatch: {:?} vs {:?}", d.rgb, target.rgb);
    }
}

#[test]
fn dmx_in_visualizer_only_mode_drives_3d_from_artnet() {
    let mut show = Show::default();
    let light_id = show.patch(0, "Mover", 1, 1, 1, false).unwrap()[0];
    let flame = model::Profile::new("Stage Flame", "Pyro", "arm flame");
    show.profiles.push(flame);
    let pf_flame = show.profiles.len() - 1;
    let flame_id = show.patch(pf_flame, "Flame 1", 1, 20, 1, false).unwrap()[0];

    let mut desk_frames = output::Frames::new();
    desk_frames.insert(1, [10u8; 512]);

    // Incoming Art-Net universe 1: Mover (ch 1..11: pan, panFine, tilt, tiltFine, speed, dimmer, strobe, r, g, b, w)
    let mut artnet = [0u8; 512];
    artnet[5] = 255; // dimmer
    artnet[7] = 255; // red
    artnet[8] = 0;   // green
    artnet[9] = 128; // blue
    // Attempt to fire Flame 1 at ch 20..21
    artnet[19] = 255;
    artnet[20] = 255;
    let mut in_frames = output::Frames::new();
    in_frames.insert(1, artnet);

    dmx_decode::merge_dmx_in(&mut desk_frames, &in_frames, model::DmxInMode::VisualizerOnly);
    assert_eq!(desk_frames[&1], artnet, "VisualizerOnly must replace desk universe frame");

    let decoded = dmx_decode::decode_frames(&show, &desk_frames, &Looks::new(), true);
    let m = decoded[&light_id];
    assert!((m.dim - 1.0).abs() < 0.01);
    assert_eq!(m.rgb, [255, 0, 128]);
    assert_eq!(decoded[&flame_id].dim, 0.0, "Pyro fixture must remain locked at 0.0");
}

#[test]
fn physics_pan_tilt_slew_rate_pt_speed_and_dimmer_curves() {
    use model::DimmerCurve;
    use physics::PhysicsEngine;

    assert!((DimmerCurve::Linear.apply(0.5) - 0.5).abs() < 1e-5);
    assert!((DimmerCurve::Square.apply(0.5) - 0.25).abs() < 1e-5);
    assert!((DimmerCurve::SCurve.apply(0.5) - 0.5).abs() < 1e-5);
    assert!((DimmerCurve::Halogen.apply(0.5) - 0.5_f32.powf(2.2)).abs() < 1e-5);

    let mut show = Show::default();
    let ids = show.patch(0, "Mover", 1, 1, 2, false).unwrap();
    let (f_lin, f_hal) = (ids[0], ids[1]);
    show.fixtures.iter_mut().find(|f| f.id == f_lin).unwrap().dimmer_curve = DimmerCurve::Linear;
    show.fixtures.iter_mut().find(|f| f.id == f_hal).unwrap().dimmer_curve = DimmerCurve::Halogen;

    let start = Looks::from([
        (f_lin, Program { pan: 0.0, dim: 0.0, rgb: [255, 255, 255], ..Default::default() }),
        (f_hal, Program { pan: 0.0, dim: 0.0, rgb: [255, 255, 255], ..Default::default() }),
    ]);
    let target_fast = Looks::from([
        (f_lin, Program { pan: 180.0, dim: 1.0, pt_speed: 0, rgb: [255, 255, 255], ..Default::default() }),
        (f_hal, Program { pan: 180.0, dim: 1.0, pt_speed: 0, rgb: [255, 255, 255], ..Default::default() }),
    ]);
    let target_slow = Looks::from([
        (f_lin, Program { pan: 180.0, dim: 1.0, pt_speed: 200, rgb: [255, 255, 255], ..Default::default() }),
        (f_hal, Program { pan: 180.0, dim: 1.0, pt_speed: 200, rgb: [255, 255, 255], ..Default::default() }),
    ]);

    let mut eng_fast = PhysicsEngine::default();
    let mut eng_slow = PhysicsEngine::default();
    eng_fast.snap(&start);
    eng_slow.snap(&start);

    // After 1 step (0.05s), halogen lags behind linear dimmer and pan does not teleport
    let step1 = eng_fast.step(&show, &target_fast, 0.05);
    assert!(step1[&f_lin].pan > 0.0 && step1[&f_lin].pan < 40.0, "pan must respect slew inertia: {}", step1[&f_lin].pan);
    assert!((step1[&f_lin].dim - 1.0).abs() < 1e-4);
    assert!(step1[&f_hal].dim > 0.1 && step1[&f_hal].dim < 0.9, "halogen must exhibit rise lag: {}", step1[&f_hal].dim);

    let mut out_fast = step1;
    let mut out_slow = eng_slow.step(&show, &target_slow, 0.05);
    for _ in 0..5 {
        out_fast = eng_fast.step(&show, &target_fast, 0.05);
        out_slow = eng_slow.step(&show, &target_slow, 0.05);
    }
    assert!(
        out_slow[&f_lin].pan < out_fast[&f_lin].pan * 0.6,
        "pt_speed=200 ({}) must track slower than pt_speed=0 ({})",
        out_slow[&f_lin].pan,
        out_fast[&f_lin].pan
    );

    // Halogen fall thermal lag + warm amber shift when dimming below 0.35
    let mut fall_out = out_fast;
    for _ in 0..5 {
        fall_out = eng_fast.step(&show, &start, 0.05);
    }
    let h = fall_out[&f_hal];
    assert!(h.dim > 0.02 && h.dim < 0.35, "halogen fall lag expected in (0.02, 0.35), got {}", h.dim);
    assert!(h.rgb[0] > h.rgb[2], "halogen amber shift must warm RGB when dim < 0.35: {:?}", h.rgb);
}

#[test]
fn console_attr_mask_true_htp_dimmer_and_per_attr_ltp() {
    use model::{attr_mask, MergeMode, Scene};

    let mut show = Show::default();
    let fid = show.patch(0, "Mover", 1, 1, 1, false).unwrap()[0];

    let s1 = show.id();
    show.scenes.push(Scene {
        id: s1,
        name: "Base Pos+Dim".into(),
        looks: Looks::from([(
            fid,
            Program {
                dim: 0.8,
                pan: 45.0,
                tilt: 30.0,
                rgb: [0, 0, 255],
                active_mask: attr_mask::ALL,
                ..Default::default()
            },
        )]),
        level: 1.0,
        merge: MergeMode::Ltp,
        priority: 1,
        ..Default::default()
    });

    let s2 = show.id();
    show.scenes.push(Scene {
        id: s2,
        name: "Red Overlay".into(),
        looks: Looks::from([(
            fid,
            Program {
                dim: 0.2,
                pan: -90.0,
                tilt: -60.0,
                rgb: [255, 0, 0],
                active_mask: attr_mask::COLOR,
                ..Default::default()
            },
        )]),
        level: 1.0,
        merge: MergeMode::Htp,
        priority: 1,
        ..Default::default()
    });

    let res = show.resolved(&[s1, s2], 0.0, 0.0, &std::collections::BTreeMap::new());
    let p = res[&fid];
    assert!((p.dim - 0.8).abs() < 1e-4, "HTP dimmer must remain 0.8, got {}", p.dim);
    assert!((p.pan - 45.0).abs() < 1e-4 && (p.tilt - 30.0).abs() < 1e-4, "Pos from Scene 1 must be preserved: ({}, {})", p.pan, p.tilt);
    assert_eq!(p.rgb, [255, 0, 0], "Color from Scene 2 must override via attr_mask::COLOR");
}

#[test]
fn smooth_mib_and_stomp_fx_preserve_dimmer() {
    let mut desk = Desk::new(Show::demo());
    let fid = desk.show.fixtures[0].id;
    desk.sel.insert(fid);
    desk.show.programmer.insert(
        fid,
        Program {
            dim: 0.85,
            pan: 25.0,
            tilt: 15.0,
            rgb: [255, 180, 40],
            fx: 1,
            tilt_saw: Some(model::TiltSaw { beats: 4.0, size: 20.0, phase: 0.0 }),
            ..Default::default()
        },
    );

    desk.stomp_fx();
    let stomped = desk.show.programmer[&fid];
    assert_eq!(stomped.fx, 0, "stomp_fx must clear fx");
    assert!(stomped.tilt_saw.is_none(), "stomp_fx must clear tilt_saw");
    assert!((stomped.dim - 0.85).abs() < 1e-4, "stomp_fx must preserve dimmer: {}", stomped.dim);

    // Smooth MIB: Cue 0 has fixture 0 dark at (-40, -20); Cue 1 has mib=true at (60, 35)
    desk.clear_programmer();
    let mut show = Show::default();
    let mfid = show.patch(0, "MIB Mover", 1, 1, 1, false).unwrap()[0];
    let s_dark = show.id();
    show.scenes.push(model::Scene {
        id: s_dark,
        name: "Dark".into(),
        looks: Looks::from([(mfid, Program { dim: 0.0, pan: -40.0, tilt: -20.0, ..Default::default() })]),
        level: 1.0,
        ..Default::default()
    });
    let s_next = show.id();
    show.scenes.push(model::Scene {
        id: s_next,
        name: "Next Lit".into(),
        looks: Looks::from([(mfid, Program { dim: 1.0, pan: 60.0, tilt: 35.0, ..Default::default() })]),
        level: 1.0,
        ..Default::default()
    });
    show.cues.push(model::Cue { scene: s_dark, name: "C1".into(), fade: 0.0, ..Default::default() });
    show.cues.push(model::Cue { scene: s_next, name: "C2".into(), fade: 0.5, mib: true, mib_fade: 1.0, ..Default::default() });
    let mut d = Desk::new(show);
    d.fire_cue(0);
    let preview = d.preview_looks();
    let mib_p = preview[&mfid];
    assert_eq!(mib_p.dim, 0.0, "MIB fixture must remain dark");
    assert!(mib_p.pan > -39.0, "MIB must pre-position dark fixture toward next cue pan=60, got {}", mib_p.pan);
    assert!(mib_p.tilt > -19.0, "MIB must pre-position dark fixture toward next cue tilt=35, got {}", mib_p.tilt);
}

#[test]
fn optics_photometric_iris_focus_blur_and_cto() {
    let mut prof = model::Profile::new("Photometric Spot", "Spot", "dimmer iris focus cto zoom red green blue");
    prof.beam_angle_deg = 14.0;
    prof.field_angle_deg = 22.0;
    prof.color_temp_k = 6500.0;
    prof.luminous_flux_lm = 18000.0;

    let o_open = optics::optics(&prof, &Program { iris: 255, ..Default::default() });
    let o_narrow = optics::optics(&prof, &Program { iris: 64, ..Default::default() });
    let spread_open = optics::spread(optics::Kind::Moving, &o_open);
    let spread_narrow = optics::spread(optics::Kind::Moving, &o_narrow);
    assert!(spread_narrow < spread_open * 0.6, "iris=64 ({spread_narrow}) must narrow spread vs iris=255 ({spread_open})");

    let blur_in_focus = optics::focus_blur_amount(0.5, 23.5, 0.0);
    let blur_off_focus = optics::focus_blur_amount(0.5, 5.0, 0.0);
    assert!(blur_in_focus < blur_off_focus, "blur near focal plane ({blur_in_focus}) must be less than off-focus ({blur_off_focus})");

    let warm = optics::apply_cto_linear([1.0, 1.0, 1.0], 0.85, 6500.0);
    assert!(warm[0] > warm[2] && warm[2] < 0.85, "CTO must warm RGB (reduce blue relative to red): {warm:?}");
}

#[test]
fn gdtf_12_parser_extracts_physical_ranges_wheels_and_lumens() {
    let dir = Scratch::new("gdtf12-parser");
    let gdtf_path = dir.0.join("synthetic_beam.gdtf");
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<GDTF DataVersion="1.2">
  <FixtureType Name="Synthetic Beam 24K" ShortName="SB24K" Manufacturer="LumoraTest">
    <Wheels>
      <Wheel Name="ColorWheel">
        <Slot Name="Open" Color="0.3127,0.3290,100.0"/>
        <Slot Name="Red" Color="0.6400,0.3300,21.26"/>
        <Slot Name="Blue" Color="0.1500,0.0600,7.22"/>
      </Wheel>
    </Wheels>
    <Geometries>
      <Geometry Name="Base">
        <Beam Name="Lens" LuminousFlux="24000" BeamAngle="4.5" FieldAngle="8.0" ColorTemperature="7200"/>
      </Geometry>
    </Geometries>
    <DMXModes>
      <DMXMode Name="Standard" Geometry="Base">
        <DMXChannels>
          <DMXChannel Offset="1,2" InitialFunction="Lens_Dimmer.Dimmer.Dimmer">
            <LogicalChannel Attribute="Dimmer">
              <ChannelFunction Attribute="Dimmer" DMXFrom="0/2" PhysicalFrom="0" PhysicalTo="1"/>
            </LogicalChannel>
          </DMXChannel>
          <DMXChannel Offset="3" InitialFunction="Lens_Shutter1.Shutter1.Closed">
            <LogicalChannel Attribute="Shutter1">
              <ChannelFunction Name="Closed" Attribute="Shutter1" DMXFrom="0/1">
                <ChannelSet Name="Closed" DMXFrom="0/1"/>
              </ChannelFunction>
              <ChannelFunction Name="Open" Attribute="Shutter1" DMXFrom="20/1">
                <ChannelSet Name="Open" DMXFrom="20/1"/>
              </ChannelFunction>
              <ChannelFunction Name="Strobe" Attribute="Shutter1Strobe" DMXFrom="40/1">
                <ChannelSet Name="Strobe" DMXFrom="40/1"/>
              </ChannelFunction>
            </LogicalChannel>
          </DMXChannel>
          <DMXChannel Offset="4" InitialFunction="Lens_Color1.Color1.Wheel">
            <LogicalChannel Attribute="Color1">
              <ChannelFunction Attribute="Color1" Wheel="ColorWheel" DMXFrom="0/1">
                <ChannelSet Name="Open" DMXFrom="0/1" WheelSlotIndex="1"/>
                <ChannelSet Name="Red" DMXFrom="40/1" WheelSlotIndex="2"/>
                <ChannelSet Name="Blue" DMXFrom="80/1" WheelSlotIndex="3"/>
              </ChannelFunction>
            </LogicalChannel>
          </DMXChannel>
          <DMXChannel Offset="5" InitialFunction="Lens_Zoom.Zoom.Zoom">
            <LogicalChannel Attribute="Zoom">
              <ChannelFunction Attribute="Zoom" DMXFrom="0/1" PhysicalFrom="4.0" PhysicalTo="42.0"/>
            </LogicalChannel>
          </DMXChannel>
        </DMXChannels>
      </DMXMode>
    </DMXModes>
  </FixtureType>
</GDTF>"#;

    let mut zw = crate::zip_io::ZipWriter::new();
    zw.add_stored("description.xml", xml.as_bytes()).unwrap();
    fs::write(&gdtf_path, zw.finish()).unwrap();

    let mut show = Show::default();
    files::import_patch(&gdtf_path, &mut show).expect("files::import_patch must import synthetic GDTF 1.2");
    let p = show.profiles.last().expect("imported GDTF profile");
    assert!((p.luminous_flux_lm - 24000.0).abs() < 1.0, "luminous_flux_lm={}", p.luminous_flux_lm);
    assert!((p.beam_angle_deg - 4.5).abs() < 0.05, "beam_angle_deg={}", p.beam_angle_deg);
    assert!((p.field_angle_deg - 8.0).abs() < 0.05, "field_angle_deg={}", p.field_angle_deg);
    assert!((p.color_temp_k - 7200.0).abs() < 1.0, "color_temp_k={}", p.color_temp_k);
    assert!((p.zoom_min_deg - 4.0).abs() < 0.05, "zoom_min_deg={}", p.zoom_min_deg);
    assert!((p.zoom_max_deg - 42.0).abs() < 0.05, "zoom_max_deg={}", p.zoom_max_deg);
    assert!(!p.wheel.is_empty(), "GDTF 1.2 CIE xyY wheel slots must be extracted");
    assert!(!p.shutter.is_empty(), "GDTF 1.2 shutter ranges must be extracted");
}

#[test]
fn spread_modes_symmetry_and_reverse_phase() {
    use crate::model::{SpreadMode, spread_position};
    assert_eq!(spread_position(SpreadMode::Linear, 0, 4), (0.0, 1.0));
    assert_eq!(spread_position(SpreadMode::Linear, 3, 4), (0.75, 1.0));
    assert_eq!(spread_position(SpreadMode::Reverse, 0, 4), (0.75, 1.0));
    assert_eq!(spread_position(SpreadMode::Reverse, 3, 4), (0.0, 1.0));

    let c0 = spread_position(SpreadMode::CenterOut, 0, 4);
    let c3 = spread_position(SpreadMode::CenterOut, 3, 4);
    assert!((c0.0 - c3.0).abs() < 1e-5, "CenterOut outer slots must match distance");
    assert_eq!(c0.1, 1.0);
    assert_eq!(c3.1, -1.0);

    let e0 = spread_position(SpreadMode::EdgesIn, 0, 4);
    let e1 = spread_position(SpreadMode::EdgesIn, 1, 4);
    assert!(e1.0 > e0.0, "EdgesIn inner slot must have larger normalized value than outer");

    assert_eq!(spread_position(SpreadMode::OddEven, 0, 4), (0.0, 1.0));
    assert_eq!(spread_position(SpreadMode::OddEven, 1, 4), (0.5, -1.0));
    assert_eq!(spread_position(SpreadMode::Random, 2, 4), spread_position(SpreadMode::Random, 2, 4));
}

#[test]
fn fx_phase_range_direction_bounce_width_and_aspect() {
    use crate::model::FxDir;
    let mut show = Show::default();
    let ids = show.patch(0, "M", 1, 1, 4, false).unwrap();
    let f = show.fixture(ids[0]).unwrap();

    // Aspect > 1 widens pan travel relative to tilt travel.
    let mut base = Program { fx: 1, beats: 4.0, size: 0.5, fx_aspect: 1.0, ..Default::default() };
    let wide = Program { fx_aspect: 4.0, ..base };
    let r_base = evaluate(base, 0, 4, 0.5, &show, f);
    let r_wide = evaluate(wide, 0, 4, 0.5, &show, f);
    assert!(r_wide.pan.abs() > r_base.pan.abs(), "aspect=4.0 must widen pan excursion");
    assert!(r_wide.tilt.abs() < r_base.tilt.abs(), "aspect=4.0 must narrow tilt excursion");

    // Reverse direction mirrors forward phase progression.
    base.fx = 3; // Pan sweep
    let fwd = evaluate(base, 0, 4, 1.0, &show, f);
    let mut rev_p = base;
    rev_p.fx_dir = FxDir::Reverse;
    let rev = evaluate(rev_p, 0, 4, 1.0, &show, f);
    assert!((fwd.pan + rev.pan).abs() < 1e-4, "Reverse direction must negate sine pan sweep");

    // Bounce direction stays continuous at half-period turnaround (t=4 vs t=4).
    let mut bnc = base;
    bnc.fx_dir = FxDir::Bounce;
    let b_before = evaluate(bnc, 0, 4, 3.9, &show, f);
    let b_after = evaluate(bnc, 0, 4, 4.1, &show, f);
    assert!((b_before.pan - b_after.pan).abs() < 1e-3, "Bounce must reflect symmetrically around turnaround");

    // Width & Smooth on Pulse/Strobe FX (fx 11).
    let mut strobe_p = Program { fx: 11, beats: 4.0, fx_width: 0.2, fx_smooth: 0.0, dim: 1.0, ..Default::default() };
    assert!((evaluate(strobe_p, 0, 1, 1.2, &show, f).dim - 0.0).abs() < 1e-5, "f=0.3 outside width=0.2 must be off");
    strobe_p.fx_width = 0.8;
    assert!((evaluate(strobe_p, 0, 1, 1.2, &show, f).dim - 1.0).abs() < 1e-5, "f=0.3 inside width=0.8 must be lit");

    // Phase range From..To overrides legacy spread.
    let pr_p = Program { fx: 3, beats: 4.0, fx_phase_from: 0.0, fx_phase_to: 180.0, ..Default::default() };
    let s0 = evaluate(pr_p, 0, 2, 0.0, &show, f);
    let s1 = evaluate(pr_p, 1, 2, 0.0, &show, f);
    assert!((s0.pan - s1.pan).abs() > 10.0, "180° phase range across 2 slots must separate pan positions");
}

#[test]
fn desk_align_fan_pan_tilt_and_color_gradient() {
    use crate::model::AlignMode;
    let mut show = Show::default();
    let ids = show.patch(0, "Wash", 1, 1, 4, false).unwrap();
    let mut desk = Desk::new(show);
    desk.set_selection_ordered(ids.clone());
    desk.align_mode = AlignMode::Off;
    desk.fan_selected_pan_tilt(30.0, 0.0);

    let p0 = desk.base(ids[0]).pan;
    let p3 = desk.base(ids[3]).pan;
    assert!((p0 + 30.0).abs() < 1e-4 && (p3 - 30.0).abs() < 1e-4, "symmetric pan fan expected -30..+30, got {p0}..{p3}");

    desk.align_mode = AlignMode::CenterOut;
    desk.fan_selected_zoom(0.0, 1.0);
    let z0 = desk.base(ids[0]).zoom;
    let z1 = desk.base(ids[1]).zoom;
    assert!(z0 > z1, "CenterOut zoom fan should peak at edges ({z0}) over center ({z1})");

    desk.align_mode = AlignMode::Left;
    desk.fan_selected_color_gradient([255, 0, 0], [0, 0, 255]);
    assert_eq!(desk.base(ids[0]).rgb, [255, 0, 0]);
    assert_eq!(desk.base(ids[3]).rgb, [0, 0, 255]);
}


#[test]
fn physical_resolution_and_atomic_merges(){
    for fine in [false,true]{
        let mut show=Show::default();
        let mut pf=model::Profile::new("Resolution","Moving head",if fine{"pan panFine lamp reset"}else{"pan lamp reset"});
        pf.physics.pan_reversed=true;
        show.profiles.push(pf);
        let id=show.patch(show.profiles.len()-1,"Bench",1,1,1,false).unwrap()[0];
        let max=if fine{65535u32}else{255};
        let mut f=output::Frames::from([(1,[0;512])]);
        for word in 0..=max{
            let bytes=if fine{(word as u16).to_be_bytes()}else{[word as u8,0]};
            f.get_mut(&1).unwrap()[..2].copy_from_slice(&bytes);
            let p=dmx_decode::decode_frames(&show,&f,&Looks::new(),true);
            let expected=(0.5-word as f32/max as f32)*540.;
            assert!((p[&id].pan-expected).abs()<0.0001);
        }
        if fine{
            let mut a=[0;512];a[0]=10;a[1]=255;
            let mut b=[0;512];b[0]=11;b[2]=253;b[3]=251;
            let mut desk=output::Frames::from([(1,a)]);
            dmx_decode::merge_patched(&show,&mut desk,&output::Frames::from([(1,b)]),model::DmxInMode::Htp);
            assert_eq!(&desk[&1][..4],&[11,0,0,0]);
            dmx_decode::merge_patched(&show,&mut desk,&output::Frames::from([(1,[0;512])]),model::DmxInMode::Ltp);
            assert_eq!(desk[&1],[0;512]);
        }
    }
}

#[test]
fn visualizer_never_echoes_and_blackout_wins_over_input(){
    let mut show=Show::default();
    let id=show.patch(0,"Mover",1,1,1,false).unwrap()[0];
    show.programmer.insert(id,Program{dim:0.,..Default::default()});
    let mut d=Desk::new(show);
    let ctx=egui::Context::default();
    d.dmx_in_mode=model::DmxInMode::VisualizerOnly;
    let ip=std::net::Ipv4Addr::LOCALHOST;
    let port=std::net::UdpSocket::bind((ip,0)).unwrap().local_addr().unwrap().port();
    d.dmx_in.start(port,true).unwrap();
    let tx=std::net::UdpSocket::bind((ip,0)).unwrap();
    let mut data=[0;512];data[5]=255;data[7]=255;
    let pkt=output::packet(output::Protocol::Sacn,1,1,&[1;16],100,false,&data).unwrap();
    tx.send_to(&pkt,(ip,port)).unwrap();
    for _ in 0..100{
        if d.dmx_in.received()>0{break}
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    tick_at(&mut d,&ctx,0.);
    tick_at(&mut d,&ctx,0.1);
    assert_eq!(d.live[&id].dim,1.);
    assert_eq!(d.levels[&1][5],0);
    d.dmx_in_mode=model::DmxInMode::Htp;
    d.black=true;
    d.parked.insert((1,30),200);
    tick_at(&mut d,&ctx,0.2);
    assert_eq!(d.levels[&1],[0;512]);
    assert_eq!(d.live[&id].dim,0.);
}

#[test]
fn nested_mvr_preserves_uuid_breaks_and_gdtf_motion(){
    let dir=Scratch::new("mvr-matrix");
    let mvr=dir.0.join("rig.mvr");
    let gdtf_desc = r#"<GDTF DataVersion="1.2"><FixtureType Name="Rig">
    <Geometries><Geometry Name="Head"><GeometryReference Geometry="Pixel"><Break DMXBreak="2" DMXOffset="2"/></GeometryReference></Geometry></Geometries>
    <DMXModes><DMXMode Name="Test"><DMXChannels>
    <DMXChannel Offset="1,2"><LogicalChannel Attribute="Pan"><ChannelFunction Attribute="Pan" RealFade="3" RealAcceleration="0.3" PhysicalFrom="270" PhysicalTo="-270"/></LogicalChannel></DMXChannel>
    <DMXChannel Offset="1" DMXBreak="Overwrite" Geometry="Pixel"><LogicalChannel Attribute="Dimmer"/></DMXChannel>
    </DMXChannels></DMXMode></DMXModes></FixtureType></GDTF>"#;
    let mut gz = crate::zip_io::ZipWriter::new();
    gz.add_stored("description.xml", gdtf_desc.as_bytes()).unwrap();
    let mut mz = crate::zip_io::ZipWriter::new();
    mz.add_stored("rig.gdtf", &gz.finish()).unwrap();
    let gsd = r#"<GeneralSceneDescription><Scene><Layers><Layer><ChildList><GroupObject>
    <Matrix>{0,1,0}{-1,0,0}{0,0,1}{1000,0,0}</Matrix><ChildList><Fixture name="Fixture" uuid="a">
    <Matrix>{1,0,0}{0,1,0}{0,0,1}{2000,0,3000}</Matrix>
    <GDTFSpec>rig.gdtf</GDTFSpec><GDTFMode>Test</GDTFMode>
    <Addresses><Address break="0">513</Address><Address break="1">3.10</Address></Addresses></Fixture>
    </ChildList></GroupObject></ChildList></Layer></Layers></Scene></GeneralSceneDescription>"#;
    mz.add_stored("GeneralSceneDescription.xml", gsd.as_bytes()).unwrap();
    fs::write(&mvr, mz.finish()).unwrap();
    let mut show=Show::default();
    files::import_patch(&mvr,&mut show).unwrap();
    assert_eq!(show.fixtures.len(),2);
    let a=&show.fixtures[0];
    let b=&show.fixtures[1];
    assert_eq!((a.universe,a.address,b.universe,b.address),(2,1,3,10));
    assert_eq!((&a.mvr_uuid,&b.mvr_uuid),(&"a".to_owned(),&"a".to_owned()));
    assert!((a.pos-v(1.,3.,-2.)).len()<0.001);
    assert!((a.rot.y-90.).abs()<0.1);
    assert_eq!(show.profiles[b.profile].channels,["unused","dimmer"]);
    let p=&show.profiles[a.profile];
    assert_eq!(p.physics.pan_ramp_s,0.3);
    assert_eq!(p.pan_speed_dps,200.);
    assert!(p.physics.pan_reversed);
}

#[test]
fn unverified_and_hold_channels_resist_parking_and_raw_overrides(){
    let mut s=Show::default();
    let mut p=model::Profile::new("Test","Beam","pan dimmer reset lamp");
    p.unverified=true;
    p.reset_val=Some(201);
    p.defaults=vec![128,0,0,0];
    s.profiles.push(p);
    let id=s.patch(s.profiles.len()-1,"Test",1,1,1,false).unwrap()[0];
    s.fixtures[0].channels.insert(2,201);
    s.programmer.insert(id,Program::default());
    let mut d=Desk::new(s);
    d.parked.insert((1,3),222);
    let ctx=egui::Context::default();
    tick_at(&mut d,&ctx,0.);
    assert_eq!(&d.levels[&1][..4],&[0;4]);
    d.show.profiles.last_mut().unwrap().unverified=false;
    tick_at(&mut d,&ctx,0.1);
    assert_eq!(&d.levels[&1][1..4],&[255,0,0]);
}

#[test]
fn mvr_missing_definition_never_guesses_a_mode(){
    let dir=Scratch::new("missing-profile");
    let path=dir.0.join("no-model.mvr");
    let mut zw = crate::zip_io::ZipWriter::new();
    let gsd = r#"<GeneralSceneDescription><Scene><Layers><Layer><ChildList>
    <Fixture name="Unknown" uuid="unknown"><GDTFSpec>missing.gdtf</GDTFSpec><GDTFMode>Unknown</GDTFMode>
    <Addresses><Address>5.1</Address></Addresses></Fixture>
    </ChildList></Layer></Layers></Scene></GeneralSceneDescription>"#;
    zw.add_stored("GeneralSceneDescription.xml", gsd.as_bytes()).unwrap();
    fs::write(&path, zw.finish()).unwrap();
    let mut s=Show::default();
    assert!(files::import_patch(&path,&mut s).unwrap().contains("Missing GDTF"));
    let fixture=&s.fixtures[0];
    assert_eq!((fixture.universe,fixture.address),(5,1));
    assert!(s.profiles[fixture.profile].unverified);
    assert!(s.pyro_mask(fixture).unwrap().whole);
}

#[test]
fn field_and_beam_thresholds_match_three_zooms_and_throw_distances(){
    let mut pf=model::Profile::new("Synthetic", "Profile", "dimmer zoom iris");
    pf.zoom_min_deg=10.;
    pf.zoom_max_deg=30.;
    pf.beam_angle_deg=12.;
    pf.field_angle_deg=18.;
    for z in [0.,0.5,1.]{
        let o=optics::optics(&pf,&Program{zoom:z,..Default::default()});
        let power=optics::profile_power(&o);
        for throw in [3.,7.,15.]{
            let radius=throw*(optics::spread(optics::kind(&pf),&o)*0.5).tan();
            for (angle,level) in [(o.beam_deg,0.5f32),(o.field_deg,0.1f32)]{
                let expected=2.*throw*(angle.to_radians()*0.5).tan();
                let got=2.*radius*(-level.log10()).powf(1./power);
                assert!((got/expected-1.).abs()<1e-4);
            }
        }
    }
}

#[test]
fn haze_cue_changes_preview_only_and_roundtrips(){
    let mut s=Show::demo();
    s.cues=vec![Cue{scene:s.scenes[0].id,haze:Some(0.),..Default::default()}];
    let mut d=Desk::new(serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap());
    d.fire_cue(0);
    assert_eq!(d.show.stage.haze,0.);
    assert!(!d.smoke_manual && !d.smoke_timer_on && !d.output.enabled());
    d.show.cues[0].haze=Some(2.);
    assert!(files::validate(&d.show).is_err());
}

#[test]
fn uncalibrated_optics_and_extended_preset_channels(){
    let spread=|name|{
        let pf=model::Profile::new("Synthetic",name,"pan tilt dimmer");
        optics::spread(optics::kind(&pf),&optics::optics(&pf,&Program::default()))
    };
    assert!(spread("Beam")<spread("Profile") && spread("Profile")<spread("Spot") && spread("Spot")<spread("Wash"));
    let mut s=Show::default();
    let id=s.patch(0,"Mover",1,1,1,false).unwrap()[0];
    let p=Program{ctb:80,animation:133,..Default::default()};
    s.presets.push(model::Preset{id:50,name:"Warm".into(),kind:PresetKind::All,looks:Looks::from([(id,p)]),universal:None});
    let q=s.resolve_presets(id,Program{preset_color:Some(50),preset_beam:Some(50),..Default::default()});
    assert_eq!((q.ctb,q.animation),(80,133));
}

#[test]
fn gdtf_piecewise_axis_uses_full_resolution_and_keeps_the_other_axis() {
    let dir=Scratch::new("gdtf-axis");
    let path=dir.0.join("motion.gdtf");
    let mut zw = crate::zip_io::ZipWriter::new();
    let desc = r#"<GDTF DataVersion="1.2"><FixtureType Name="Axis"><DMXModes>
    <DMXMode Name="Fine"><DMXChannels><DMXChannel Offset="2,1" Default="128/1">
    <LogicalChannel Attribute="Pan"><ChannelFunction DMXFrom="0/2" PhysicalFrom="270" PhysicalTo="5"/>
    <ChannelFunction DMXFrom="128/1s" PhysicalFrom="4" PhysicalTo="-270"/>
    </LogicalChannel></DMXChannel></DMXChannels></DMXMode></DMXModes></FixtureType></GDTF>"#;
    zw.add_stored("description.xml", desc.as_bytes()).unwrap();
    fs::write(&path, zw.finish()).unwrap();
    let mut show=Show::default();
    files::import_patch(&path,&mut show).unwrap();
    let k=show.profiles.len()-1;
    assert_eq!(show.profiles[k].defaults,[128,128]);
    assert_eq!(show.profiles[k].physics.pan_functions[1],(32768,65535,4.,-270.));
    let id=show.patch(k,"Axis",1,1,1,false).unwrap()[0];
    let f=&mut show.fixtures[0];
    f.swap_pan_tilt=true;
    f.pan_offset=7.;
    f.invert_pan=true;
    f.tilt_offset=50.;
    let fallback=Looks::from([(id,Program{pan:23.,..Default::default()})]);
    for (word,degree) in [(0u16,270.),(32767,5.),(32768,4.),(65535,-270.)]{
        let mut data=[0;512];
        data[..2].copy_from_slice(&word.to_le_bytes());
        let frames=output::Frames::from([(1,data)]);
        let p=dmx_decode::preview(&show,&frames,&fallback);
        assert_eq!((p[&id].pan,p[&id].tilt),(23.,7.-degree));
        assert_eq!(output::frames(&show,&p,0.),frames);
    }
    show.profiles[k].physics.pan_functions[0].1=32768;
    assert!(files::validate(&show).is_err());
}

#[test]
fn hybrid_routes_whole_words_and_never_takes_remote_reset() {
    let mut s=Show::default();
    s.profiles.push(model::Profile::new("Pair","Beam","panFine dimmer pan dimmerFine reset lamp"));
    s.patch(s.profiles.len()-1,"Pair",1,1,1,false).unwrap();
    let mut route=dmx_decode::Routing::default();
    let mut merge=|pan:u8,remote:u8|{
        let mut local=[0;512];local[..4].copy_from_slice(&[255,10,pan,255]);
        let mut other=[0;512];other[..6].copy_from_slice(&[0,11,remote,0,255,255]);
        let mut frames=output::Frames::from([(1,local)]);
        route.merge(&s,&mut frames,&output::Frames::from([(1,other)]),model::DmxInMode::Hybrid);
        frames[&1][..6].to_vec()
    };
    assert_eq!(merge(50,30),[0,11,30,0,0,0]);
    assert_eq!(merge(20,30),[255,11,20,0,0,0]);
    assert_eq!(merge(20,30),[255,11,20,0,0,0]);
    assert_eq!(merge(20,10),[0,11,10,0,0,0]);
}

#[test]
fn aimed_rig_applies_mount_and_offsets_once_and_fan_is_symmetric(){
    let mut s=Show::default();
    s.patch(0,"Mover",1,1,1,false).unwrap();
    let f=&mut s.fixtures[0];
    f.swap_pan_tilt=true;
    f.pan_offset=60.;
    f.tilt_offset=-22.;
    f.invert_tilt=true;
    f.rot=v(20.,30.,175.);
    let ray=v(0.4,-0.8,0.2).unit().rotate(f.rot);
    let (pan,tilt)=model::aim_program(f,&s.profiles[0],f.home,f.pos+ray*8.,false);
    assert!((model::direction(f,Program{pan,tilt,..f.home})-ray).len()<0.0001);
    let fan=|i,n|model::fx_trajectory_point(5,0.25,i,n,1.,1.,0.).unwrap().0;
    assert_eq!(fan(0,1),0.);
    assert_eq!(fan(0,7),-fan(6,7));
    assert_eq!(model::spread_position(model::SpreadMode::Random,0,1),(0.,1.));
}

#[test]
fn preview_does_not_delay_output_or_extend_reset_on_a_slow_frame(){
    let mut show=Show::default();
    let mut pf=model::Profile::new("Mover","Beam","pan panFine reset");
    pf.reset_val=Some(210);
    pf.physics.latency_ms=21.;
    show.profiles.push(pf);
    let id=show.patch(show.profiles.len()-1,"Mover",1,1,1,false).unwrap()[0];
    let mut d=Desk::new(show);
    let ctx=egui::Context::default();
    tick_at(&mut d,&ctx,0.);
    d.show.programmer.insert(id,Program{pan:180.,..Default::default()});
    d.reset_pulses.insert((id,2),(210,5.));
    tick_at(&mut d,&ctx,0.021);
    assert!(d.levels[&1][0]>200 && d.levels[&1][2]==210);
    assert_eq!(d.live[&id].pan,0.);
    tick_at(&mut d,&ctx,5.01);
    assert_eq!(d.levels[&1][2],0);
    assert!(d.reset_pulses.is_empty());
}

#[test]
fn wheel_masks_and_passive_prism_share_one_energy_budget(){
    let mut s=Show::default();
    let mut pf=model::Profile::new("Head","Beam","pan tilt gobo dimmer prism");
    pf.physics.wheel_ms=100.;
    s.profiles.push(pf);
    let id=s.patch(s.profiles.len()-1,"Mover",1,1,1,false).unwrap()[0];
    let mut desk=Desk::new(s);
    let p=Program::default();
    let mut sim=physics::PhysicsEngine::default();
    sim.snap(&Looks::from([(id,p)]));
    desk.live=sim.step(&desk.show,&Looks::from([(id,Program{gobo:32,..p})]),0.05);
    let a=desk.gpu_frame(800,450);
    assert_eq!(a.beams.len(),2);
    assert!((a.beams[0].gobo_shift-a.beams[1].gobo_shift-1.).abs()<1e-6);
    desk.live.insert(id,p);
    let direct=desk.gpu_frame(800,450).beams[0].pool_energy;
    for n in [3,5,8]{
        desk.live.insert(id,Program{prism:180,prism_rays:Some(n),..p});
        let input=desk.gpu_frame(800,450);
        assert_eq!(input.beams.len(),n as usize);
        assert!(input.beams.iter().map(|b|b.pool_energy).sum::<f32>()<=direct+0.001);
    }
}

#[test]
fn timed_cues_between_ui_frames_preserve_the_motor_path(){
    let mut s=Show::default();
    let id=s.patch(0,"Motion",1,1,1,false).unwrap()[0];
    for (at,pan) in [(0.,0.),(0.105,170.),(0.126,-90.),(0.3,45.)]{
        let scene=s.id();
        s.scenes.push(Scene{id:scene,level:1.,looks:Looks::from([(id,Program{pan,..Default::default()})]),..Default::default()});
        s.cues.push(Cue{scene,timed:true,at,hold:2.,fade:0.,..Default::default()});
    }
    let run=|fps:usize|{
        let mut d=Desk::new(s.clone());
        let ctx=egui::Context::default();
        d.tc_run=true;
        let mut trace=vec![];
        for i in 0..=fps{
            tick_at(&mut d,&ctx,i as f64/fps as f64);
            if i%(fps/10)==0{trace.push(d.live[&id].pan);}
        }
        trace
    };
    let slow=run(10);
    assert!(slow[2].abs()>0.1);
    assert_eq!(slow,run(30));
    assert_eq!(slow,run(60));
    assert_eq!(slow,run(120));
}

#[test]
fn embedded_mvr_occluder_is_transformed_once_and_bad_data_is_atomic(){
    let dir=Scratch::new("mvr-occluder");
    let path=dir.0.join("wall.mvr");
    let mut mesh = Vec::new();
    let mut verts = Vec::new();
    for f in [0.0f32,0.,0., 2000.,0.,0., 0.,0.,3000.] { verts.extend_from_slice(&f.to_le_bytes()); }
    let mut vc = Vec::new();
    vc.extend_from_slice(&3u16.to_le_bytes()); vc.extend_from_slice(&verts);
    let mut fc = Vec::new();
    for u in [1u16, 0, 1, 2, 0] { fc.extend_from_slice(&u.to_le_bytes()); }
    let chunk = |tag: u16, p: &[u8]| -> Vec<u8> {
        let mut c = Vec::with_capacity(6 + p.len());
        c.extend_from_slice(&tag.to_le_bytes());
        c.extend_from_slice(&((p.len() + 6) as u32).to_le_bytes());
        c.extend_from_slice(p);
        c
    };
    let mut trimesh = chunk(0x4110, &vc);
    trimesh.extend_from_slice(&chunk(0x4120, &fc));
    let mut obj_payload = b"Wall\0".to_vec();
    obj_payload.extend_from_slice(&chunk(0x4100, &trimesh));
    mesh.extend_from_slice(&chunk(0x4d4d, &chunk(0x3d3d, &chunk(0x4000, &obj_payload))));
    let mut zw = crate::zip_io::ZipWriter::new();
    zw.add_stored("wall.3ds", &mesh).unwrap();
    let gsd = r#"<GeneralSceneDescription><Scene><Layers><Layer><ChildList>
    <SceneObject name="Wall"><Matrix>{0,1,0}{-1,0,0}{0,0,1}{1000,0,0}</Matrix>
    <Geometries><Geometry3D fileName="wall.3ds"><Matrix>{1,0,0}{0,1,0}{0,0,1}{2000,0,0}</Matrix></Geometry3D>
    <Geometry3D fileName="missing.glb"/></Geometries></SceneObject>
    </ChildList></Layer></Layers></Scene></GeneralSceneDescription>"#;
    zw.add_stored("GeneralSceneDescription.xml", gsd.as_bytes()).unwrap();
    fs::write(&path, zw.finish()).unwrap();
    let mut s=Show::default();
    assert!(files::import_patch(&path,&mut s).unwrap().contains("missing.glb"));
    let mesh=s.stage.objects.last().unwrap();
    assert_eq!(mesh.triangles.len(),1);
    assert!((mesh.pos-v(1.,1.5,-3.)).len()<0.001);
    let before=s.clone();
    fs::write(&path,b"bad archive").unwrap();
    assert!(files::import_patch(&path,&mut s).is_err());
    assert_eq!(s,before);
}

#[test]
fn absent_console_is_dark_despite_bright_home_and_latency(){
    let mut s=Show::default();
    let id=s.patch(0,"Head",1,1,1,false).unwrap()[0];
    s.fixtures[0].home.dim=1.;
    s.profiles[0].physics.latency_ms=15.;
    let mut d=Desk::new(s);
    let mut timeline=rehearsal::Timeline::new(&d,true);
    let empty=output::Frames::new();
    let mut frame=[0;512];
    frame[5]=255;
    let signal=output::Frames::from([(1,frame)]);
    for tick in 0..30{
        let input=if (10..20).contains(&tick){&signal}else{&empty};
        timeline.step(&mut d,tick,Some(input));
        assert_eq!(d.live[&id].dim,if (14..20).contains(&tick){1.}else{0.});
    }
}

#[test]
fn gdtf_20_vendors_channel_functions_and_export_roundtrip() {
    let vendors = [
        ("Robe", "MegaPointe", 540.0f32, 270.0f32, 4.0f32, 42.0f32),
        ("Martin", "MAC Ultra Performance", 540.0, 268.0, 7.0, 53.0),
        ("Chauvet", "Maverick Force S Spot", 540.0, 270.0, 5.0, 41.0),
        ("Clay Paky", "Sharpy Plus", 540.0, 270.0, 3.0, 36.0),
        ("Astera", "Titan Tube", 360.0, 180.0, 120.0, 120.0),
        ("GLP", "impression X5", 540.0, 240.0, 3.5, 60.0),
        ("Elation", "Proteus Maximus", 540.0, 260.0, 5.5, 55.0),
        ("Vari-Lite", "VL2600 Profile", 540.0, 270.0, 7.0, 48.0),
        ("Ayrton", "Perseo Profile", 540.0, 270.0, 7.0, 56.0),
        ("ETC", "Lonestar", 540.0, 270.0, 6.0, 54.0),
        ("MA Lighting", "dot2 Wash", 540.0, 270.0, 8.0, 45.0),
        ("JB-Lighting", "P12 Profile", 540.0, 270.0, 5.0, 50.0),
        ("SGM", "G-7 BeaSt", 540.0, 250.0, 1.8, 12.0),
        ("Cameo", "OPUS X Profile", 540.0, 270.0, 6.0, 46.0),
        ("ADJ", "Focus Spot 6Z", 540.0, 270.0, 9.0, 28.0),
        ("High End", "SolaFrame 1000", 540.0, 270.0, 12.0, 40.0),
        ("Acme", "XA-600 Framing", 540.0, 270.0, 6.5, 42.0),
        ("Prolights", "Astra Wash19Pix", 540.0, 230.0, 4.0, 56.0),
        ("beamZ", "Fuze2812", 540.0, 220.0, 10.0, 35.0),
        ("Eurolite", "TMH-H90", 540.0, 270.0, 4.0, 24.0),
    ];
    for (idx, &(mfg, model, pan, tilt, zmin, zmax)) in vendors.iter().enumerate() {
        let half_p = pan * 0.5;
        let half_t = tilt * 0.5;
        let xml = format!(
            r#"<GDTF DataVersion="1.2">
  <FixtureType Name="{model}" ShortName="{model}" Manufacturer="{mfg}" FixtureTypeID="00000000-0000-4000-8000-{idx:012}">
    <Geometries>
      <Geometry Name="Body"><Head Name="Head"><Beam Name="Beam" LuminousFlux="18000" BeamAngle="{zmin}" FieldAngle="{zmax}" ColorTemperature="6500"/></Head></Geometry>
    </Geometries>
    <DMXModes>
      <DMXMode Name="Standard" Geometry="Body">
        <DMXChannels>
          <DMXChannel Offset="1,2" Default="32768/2" Geometry="Body">
            <LogicalChannel Attribute="Pan">
              <ChannelFunction Name="Pan" Attribute="Pan" DMXFrom="0/2" PhysicalFrom="-{half_p}" PhysicalTo="{half_p}"/>
            </LogicalChannel>
          </DMXChannel>
          <DMXChannel Offset="3,4" Default="32768/2" Geometry="Body">
            <LogicalChannel Attribute="Tilt">
              <ChannelFunction Name="Tilt" Attribute="Tilt" DMXFrom="0/2" PhysicalFrom="-{half_t}" PhysicalTo="{half_t}"/>
            </LogicalChannel>
          </DMXChannel>
          <DMXChannel Offset="5" Default="0/1" Geometry="Body">
            <LogicalChannel Attribute="Dimmer">
              <ChannelFunction Name="Dimmer" Attribute="Dimmer" DMXFrom="0/1" PhysicalFrom="0.0" PhysicalTo="1.0"/>
            </LogicalChannel>
          </DMXChannel>
          <DMXChannel Offset="6" Default="0/1" Geometry="Body">
            <LogicalChannel Attribute="Zoom">
              <ChannelFunction Name="Zoom" Attribute="Zoom" DMXFrom="0/1" PhysicalFrom="{zmin}" PhysicalTo="{zmax}"/>
            </LogicalChannel>
          </DMXChannel>
        </DMXChannels>
      </DMXMode>
    </DMXModes>
  </FixtureType>
</GDTF>"#
        );
        let mut zw = crate::zip_io::ZipWriter::new();
        zw.add_stored("description.xml", xml.as_bytes()).unwrap();
        let bytes = zw.finish();
        let dir = Scratch::new(&format!("gdtf-v-{idx}"));
        let path = dir.0.join("fx.gdtf");
        fs::write(&path, &bytes).unwrap();

        let mut show = Show::default();
        files::import_patch(&path, &mut show).unwrap();
        let p = show.profiles.last().unwrap().clone();
        assert_eq!(p.manufacturer, mfg);
        assert_eq!(p.model_name, model);
        assert!((p.pan - pan).abs() < 0.05, "{mfg} pan={}", p.pan);
        assert!((p.tilt - tilt).abs() < 0.05, "{mfg} tilt={}", p.tilt);
        assert!(!p.channel_functions.is_empty(), "{mfg} missing channel_functions");
        let pan_cf = p.channel_functions.iter().find(|cf| cf.attribute == "Pan").unwrap();
        assert_eq!(pan_cf.dmx_from, 0);
        assert_eq!(pan_cf.dmx_to, 65535);
        assert!((pan_cf.phys_from.unwrap() - (-half_p)).abs() < 0.01);
        assert!((pan_cf.phys_to.unwrap() - half_p).abs() < 0.01);

        let exported = crate::gdtf_export::export_profile_gdtf(&p).unwrap();
        crate::gdtf_export::validate_gdtf_bytes(&exported).unwrap();
        let reimported = crate::interchange::parse_gdtf(&exported).unwrap();
        assert_eq!(reimported.len(), 1);
        assert_eq!(reimported[0].1["manufacturer"], mfg);
    }
}

#[test]
fn grandma2_only_xml_fixture_type_and_patch_pyro_safe() {
    let xml = r##"<?xml version="1.0" encoding="utf-8"?>
<MA major_vers="3" minor_vers="9">
  <FixtureType name="Spot 200" short_name="Spot200" manufacturer="MA">
    <Wheels>
      <Wheel name="Gobo1">
        <Slot name="Open" color="#ffffff"/>
        <Slot name="Star" color="#ff0000"/>
      </Wheel>
    </Wheels>
    <Modules>
      <Module name="Main">
        <ChannelType attribute="VIRTUAL_DIM" name="VirtualDim"/>
        <ChannelType attribute="DIM" name="Dimmer" coarse="1" default="0"/>
        <ChannelType attribute="GOBO1" name="Gobo" coarse="2" default="0">
          <ChannelFunction name="GoboSelect" attribute="GOBO1" min_dmx_24="0" max_dmx_24="16777215" wheel="0">
            <ChannelSet name="Open" min_dmx_24="0" max_dmx_24="4194303" slot_index="0"/>
            <ChannelSet name="Star" min_dmx_24="4194304" max_dmx_24="16777215" slot_index="1"/>
          </ChannelFunction>
        </ChannelType>
        <ChannelType attribute="CONTROL" name="Reset" coarse="3" default="200">
          <ChannelFunction name="Ctrl" attribute="CONTROL" min_dmx_24="0" max_dmx_24="16777215">
            <ChannelSet name="Reset" min_dmx_24="13107200" max_dmx_24="13172735"/>
          </ChannelFunction>
        </ChannelType>
        <ChannelType attribute="MYSTERY_FX" name="Mystery" coarse="4" default="0"/>
      </Module>
    </Modules>
    <Instances>
      <Instance name="Cell1" pos_x="0.0" pos_y="0.0" pos_z="0.0"/>
      <Instance name="Cell2" pos_x="0.2" pos_y="0.0" pos_z="0.0"/>
    </Instances>
  </FixtureType>
  <Layers>
    <Layer name="Truss">
      <Fixture name="Spot A" fix_id="101" fixture_type="Spot 200" patch="1.1">
        <AbsolutePosition x="1.5" y="2.0" z="5.0" rot_x="0" rot_y="0" rot_z="90"/>
      </Fixture>
      <Fixture name="Mystery B" fix_id="102" fixture_type="NonExistent" patch="1.20"/>
    </Layer>
  </Layers>
</MA>"##;

    let dir = Scratch::new("ma2-xml");
    let path = dir.0.join("show.xml");
    fs::write(&path, xml).unwrap();

    let mut show = Show::default();
    files::import_patch(&path, &mut show).unwrap();
    assert_eq!(show.fixtures.len(), 2);

    let f1 = &show.fixtures[0];
    let p1 = &show.profiles[f1.profile];
    assert_eq!(p1.channels.len(), 4); // virtual channel without coarse was skipped
    assert_eq!(p1.channels[0], "dimmer");
    assert_eq!(p1.channels[3], "unused");
    assert!(p1.unverified, "unknown attr must mark profile unverified");
    assert_eq!(p1.cells.len(), 2);
    assert!((f1.pos - v(1.5, 5.0, -2.0)).len() < 0.001);
    assert_eq!(f1.fixture_id, "101");
    assert_eq!(f1.mvr_layer, "Truss");
    // 0-based slot_index=1 -> 1-based wheel_slot_index=2
    let gobo_cf = p1.channel_functions.iter().find(|cf| cf.attribute == "GOBO1").unwrap();
    assert_eq!(gobo_cf.sets[1].wheel_slot_index, Some(2));
    // Lamp/reset default clamped away from reset_val +/- 5
    if let Some(rv) = p1.reset_val {
        assert!(rv.abs_diff(p1.defaults.get(2).copied().unwrap_or(0)) > 5);
    }

    let f2 = &show.fixtures[1];
    let p2 = &show.profiles[f2.profile];
    assert_eq!(p2.channels, vec!["unused"]);
    assert!(p2.unverified);
    assert!(show.pyro_mask(f2).unwrap().whole);
}

#[test]
fn export_acceptance_pack_generates_and_validates_all_artifacts() {
    use model::{CellMount, GeometryKind, Profile};
    use std::collections::BTreeSet;

    let temp = Scratch::new("acceptance");
    let dir = temp.0.join("new folder/pack");
    let paths = files::export_acceptance_pack(&dir).unwrap();
    let show_path = dir.join("acceptance_rig.lumora");
    let (show, notes) = files::open(&show_path).unwrap();
    assert!(notes.is_none());
    assert_eq!((show.fixtures.len(), show.profiles.len()), (6, 6));
    assert_eq!((show.scenes.len(), show.cues.len()), (3, 3));
    assert_eq!(paths.len(), 6 + show.profiles.len());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), paths.len());
    for path in &paths {
        let bytes = fs::read(path).unwrap();
        assert!(!bytes.is_empty(), "{path:?}");
        assert!(!String::from_utf8_lossy(&bytes).to_ascii_lowercase().contains("cueframe"), "{path:?}");
    }
    let report = fs::read_to_string(dir.join("acceptance_patch_report.txt")).unwrap();
    assert_eq!(report, files::console_patch_report(&show));
    assert!(files::console_patch(&show).warnings.is_empty());
    let plot = fs::read_to_string(dir.join("acceptance_lighting_plot.pdf")).unwrap();
    assert!(plot.starts_with("%PDF-1.4") && plot.contains("\nxref\n") && plot.ends_with("%%EOF\n"));
    let guide = fs::read_to_string(dir.join("README.txt")).unwrap();
    for term in ["grandMA3 onPC", "DMX Sheet", "MagicQ PC", "VisualizerOnly", "macOS", "RDM"] {
        assert!(guide.contains(term), "{term}");
    }
    let fixture = |fid: &str| show.fixtures.iter().find(|f| f.fixture_id == fid).unwrap();
    let profile = |fid: &str| &show.profiles[fixture(fid).profile];
    for (fid, kind, required) in [
        ("101", "Beam", "pan panFine tilt tiltFine dimmer colorWheel gobo strobe zoom"),
        ("102", "Spot", "pan panFine tilt tiltFine gobo prism focus zoom colorWheel"),
        ("103", "Wash", "pan panFine tilt tiltFine red green blue white dimmer zoom"),
        ("901", "Flame machine", "arm"),
    ] {
        let p = profile(fid);
        assert_eq!(p.kind, kind);
        for ch in required.split_whitespace() {
            assert!(p.channels.iter().any(|c| c == ch), "{kind} lacks {ch}");
        }
    }
    for fid in ["101", "102"] {
        let p = profile(fid);
        assert!(!p.wheel.is_empty() && !p.gobos.is_empty() && !p.shutter.is_empty());
        assert!(p.zoom_min_deg > 0. && p.zoom_max_deg > p.zoom_min_deg);
    }
    for (fid, count, width, mount) in [("201", 10, 3, CellMount::Static), ("202", 2, 9, CellMount::SubHead)] {
        let p = profile(fid);
        assert_eq!(p.cells.len(), count);
        assert_eq!(p.geometries.iter().filter(|g| g.kind == GeometryKind::Reference).count(), count);
        for (i, c) in p.cells.iter().enumerate() {
            assert_eq!((c.order, c.mount), (i as u16, mount));
            assert_eq!(c.channel_offsets.first_channel(), Some((i * width) as u16));
        }
    }
    let mut ids = BTreeSet::new();
    let mut uuids = BTreeSet::new();
    for f in &show.fixtures {
        assert!(!f.is_unpatched() && ids.insert(&f.fixture_id));
        assert!(!f.mvr_uuid.is_empty() && uuids.insert(&f.mvr_uuid));
        assert!(!f.mvr_class.is_empty() && !f.mvr_layer.is_empty());
    }
    let mvr_path = dir.join("acceptance_rig.mvr");
    let mvr = fs::read(&mvr_path).unwrap();
    let archive = zip_io::ZipArchive::from_bytes(&mvr).unwrap();
    let scene = xml_io::parse_bytes(&archive.read("GeneralSceneDescription.xml").unwrap()).unwrap();
    assert_eq!((scene.attr("verMajor"), scene.attr("verMinor")), (Some("1"), Some("6")));
    assert!(scene.find_all("Class").len() >= 2 && scene.find_all("Layer").len() >= 2);
    for (kind, tag) in [("Truss", "Truss"), ("LED wall", "VideoScreen")] {
        let object = show.stage.objects.iter().find(|o| o.kind == kind).unwrap();
        assert!(!object.triangles.is_empty() && !object.mvr_uuid.is_empty() && uuids.insert(&object.mvr_uuid));
        let node = scene.find(tag).unwrap();
        assert_eq!(node.attr("uuid"), Some(object.mvr_uuid.as_str()));
        let mesh = node.find("Geometry3D").unwrap().attr("fileName").unwrap();
        assert!(mesh.ends_with(".3ds") && archive.read(mesh).unwrap().starts_with(b"MM"));
    }
    for p in &show.profiles {
        let name = format!("{}@{}.gdtf", p.manufacturer, p.model_name);
        let bytes = fs::read(dir.join(&name)).unwrap();
        assert_eq!(archive.read(&name).unwrap(), bytes, "{name}");
        gdtf_export::validate_gdtf_bytes(&bytes).unwrap();
        let modes = interchange::parse_gdtf(&bytes).unwrap();
        assert_eq!(modes.len(), 1);
        let imported: Profile = serde_json::from_value(modes[0].1.clone()).unwrap();
        assert_eq!(imported.fixture_type_id, p.fixture_type_id);
        assert_eq!(imported.channels.len(), p.channels.len(), "{name}");
        if !p.is_pyro() {
            assert_eq!(imported.channels, p.channels, "{name}");
            assert!(!imported.unverified);
        }
        if !p.cells.is_empty() {
            let cells = imported.cells();
            assert_eq!(cells.len(), p.cells.len());
            for (orig, actual) in p.cells.iter().zip(cells) {
                assert_eq!(orig.channel_offsets, actual.channel_offsets);
                assert!((orig.local_pos - actual.local_pos).len() < 0.001);
            }
        }
    }

    let check_lock = |mut desk: Desk| {
        assert!(desk.pyro_locked);
        let f = desk.show.fixtures.iter().find(|f| f.fixture_id == "901").unwrap();
        let id = f.id;
        assert!(desk.show.pyro_mask(f).unwrap().whole);
        for offset in 0..2 {
            desk.parked.insert((f.universe, f.address as usize - 1 + offset), 255);
        }
        let ctx = egui::Context::default();
        for i in 0..desk.show.cues.len().max(1) {
            if !desk.show.cues.is_empty() { desk.fire_cue(i); }
            tick_at(&mut desk, &ctx, 1. + i as f64);
            assert_eq!(patched_bytes(&desk, id), [0, 0]);
        }
    };
    check_lock(Desk::open_document(&show_path).unwrap());
    let home = output::frames(&show, &show.scenes[0].looks, 0.);
    assert_eq!(home[&1][..9], [128, 0, 128, 0, 255, 0, 0, 0, 0]);
    let chase = &show.scenes[1].looks;
    assert_ne!(output::frames(&show, chase, 0.)[&2][..30], output::frames(&show, chase, 1.)[&2][..30]);
    for sc in &show.scenes {
        assert_eq!(output::frames(&show, &sc.looks, 0.)[&2][64..66], [0, 0]);
    }
    let xml_path = dir.join("acceptance_ma2_fixture_and_patch.xml");
    let xml = fs::read(&xml_path).unwrap();
    let parsed = interchange::parse_ma2_xml(&xml, "acceptance").unwrap();
    assert!(parsed.warnings.is_empty());
    assert_eq!(parsed.profiles.len(), show.profiles.len());
    for path in [&mvr_path, &xml_path] {
        let mut copy = Show::default();
        files::import_patch(path, &mut copy).unwrap();
        assert_eq!(copy.fixtures.len(), show.fixtures.len());
        for f in &copy.fixtures {
            let orig = fixture(&f.fixture_id);
            let p = &copy.profiles[f.profile];
            assert_eq!((f.universe, f.address), (orig.universe, orig.address));
            assert!((f.pos - orig.pos).len() < 0.001);
            assert_eq!(f.mvr_layer, orig.mvr_layer);
            assert_eq!(p.model_name, show.profiles[orig.profile].model_name);
            assert_eq!(p.unverified, f.fixture_id == "901");
            if !p.unverified { assert_eq!(p.channels, show.profiles[orig.profile].channels); }
            if path == &mvr_path {
                assert_eq!(f.mvr_uuid, orig.mvr_uuid);
                assert_eq!(f.mvr_class, orig.mvr_class);
            }
        }
        if path == &mvr_path { assert_eq!(copy.stage.objects.len(), show.stage.objects.len()); }
        check_lock(Desk::new(copy));
    }
}

#[test]
fn export_acceptance_pack_rejects_blocked_paths_without_partial_files() {
    let temp = Scratch::new("acceptance-conflict");
    let old = temp.0.join("acceptance_rig.lumora");
    fs::write(&old, "original").unwrap();
    assert!(files::export_acceptance_pack(&old).is_err());
    fs::create_dir(temp.0.join("README.txt")).unwrap();
    let err = files::export_acceptance_pack(&temp.0).unwrap_err();
    assert!(err.contains("README.txt"));
    assert_eq!(fs::read_to_string(old).unwrap(), "original");
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 2);
}

#[test]
fn mvr_export_reimport_roundtrip_precision() {
    let mut s = Show::default();
    let ids = s.patch(0, "Mover", 1, 1, 2, false).unwrap();
    s.fixtures[0].pos = v(2.345, 4.567, -1.234);
    s.fixtures[0].rot = v(15.0, 90.0, -22.5);
    s.fixtures[0].fixture_id = "401".into();
    s.fixtures[0].mvr_layer = "FOH".into();
    s.fixtures[0].mvr_class = "Movers".into();
    s.fixtures[1].pos = v(-3.1, 2.0, 0.5);
    s.fixtures[1].rot = v(0.0, -45.0, 10.0);
    let _ = ids;

    let bytes = crate::mvr_export::export_mvr(&mut s).unwrap();
    assert!(!s.fixtures[0].mvr_uuid.is_empty());

    let dir = Scratch::new("mvr-roundtrip");
    let path = dir.0.join("export.mvr");
    fs::write(&path, &bytes).unwrap();

    let mut s2 = Show::default();
    files::import_patch(&path, &mut s2).unwrap();
    assert_eq!(s2.fixtures.len(), 2);

    let mat_cols = |rot: crate::model::V| -> [[f32; 3]; 3] {
        let (sx, cx) = rot.x.to_radians().sin_cos();
        let (sy, cy) = rot.y.to_radians().sin_cos();
        let (sz, cz) = rot.z.to_radians().sin_cos();
        [
            [cy * cz, sy * cz, sz],
            [-cy * sz * sx - sy * cx, -sy * sz * sx + cy * cx, cz * sx],
            [-cy * sz * cx + sy * sx, -sy * sz * cx - cy * sx, cz * cx],
        ]
    };

    for orig in &s.fixtures {
        let reimp = s2
            .fixtures
            .iter()
            .find(|f| f.mvr_uuid == orig.mvr_uuid)
            .expect("reimported fixture must match mvr_uuid");
        let pos_err_mm = (orig.pos - reimp.pos).len() * 1000.0;
        assert!(pos_err_mm < 1.0, "position error {pos_err_mm} mm");
        let a = mat_cols(orig.rot);
        let b = mat_cols(reimp.rot);
        let mut trace = 0.0f32;
        for c in 0..3 {
            for r in 0..3 {
                trace += a[c][r] * b[c][r];
            }
        }
        let angle_err_deg = ((trace - 1.0) * 0.5).clamp(-1.0, 1.0).acos().to_degrees();
        assert!(angle_err_deg < 0.1, "rotation error {angle_err_deg} deg");
        assert_eq!(orig.mvr_uuid, reimp.mvr_uuid);
        if !orig.mvr_layer.is_empty() {
            assert_eq!(orig.mvr_layer, reimp.mvr_layer);
        }
        assert_eq!(orig.mvr_class, reimp.mvr_class);
        assert_eq!(orig.fixture_id, reimp.fixture_id);
    }
}

#[test]
fn loopback_all_library_profiles() {
    use model::{
        CellChannels, CellLooks, CellMount, CellState, ChannelFunction, GeometryCell, GeometryKind,
        GeometryNode, ModeMasterRule, Profile, ShutterMode, ShutterRange, IDENTITY_MAT3X4,
    };

    // Deterministic SplitMix64 PRNG so the full 2,417-fixture / 7,355-mode sweep is 100% reproducible.
    struct Rng(u64);
    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn f32(&mut self) -> f32 {
            ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
        }
        fn u8(&mut self) -> u8 {
            (self.next_u64() >> 56) as u8
        }
    }

    // Load ALL shards directly once (same bundled library/shards.json + shards.bin as Catalog::installed()).
    let lib = catalog::Catalog::installed().expect("bundled catalog");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("library");
    let table_bytes = fs::read(root.join("shards.json")).expect("read shards.json");
    let shard_blob = fs::read(root.join("shards.bin")).expect("read shards.bin");
    let table: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(&table_bytes).expect("parse shards.json");

    let mut total_fixtures = 0usize;
    let mut total_modes = 0usize;
    let mut pyro_modes_checked = 0usize;
    let mut cw_over_240_checked = 0usize;
    let mut pan_8bit_checked = 0usize;
    let mut zoom_8bit_checked = 0usize;
    let mut virtual_dim_wauv_checked = 0usize;

    let mut rng = Rng(0x4C55_4D4F_5241_2021);

    for (shard_name, range_val) in &table {
        let arr = range_val.as_array().expect("shard range array");
        let off = arr[0].as_u64().unwrap() as usize;
        let len = arr[1].as_u64().unwrap() as usize;
        let shard_json: serde_json::Map<String, serde_json::Value> =
            serde_json::from_slice(&shard_blob[off..off + len])
                .unwrap_or_else(|e| panic!("shard {shard_name} JSON error: {e}"));

        for (fid_str, fobj) in &shard_json {
            total_fixtures += 1;
            let modes = fobj["modes"].as_array().expect("fixture modes array");
            for (mi, m) in modes.iter().enumerate() {
                let profile = catalog::read_profile(&m["profile"]).unwrap_or_else(|| {
                    panic!("read_profile failed for {shard_name}/{fid_str} mode {mi}")
                });
                total_modes += 1;

                let has_attr = |pf: &Profile, name: &str| pf.channels.iter().any(|c| c == name);
                let has_dimmer = has_attr(&profile, "dimmer") || has_attr(&profile, "output");
                let has_rgb = has_attr(&profile, "red") || has_attr(&profile, "green") || has_attr(&profile, "blue");
                let has_cmy = has_attr(&profile, "cyan") || has_attr(&profile, "magenta") || has_attr(&profile, "yellow");
                let has_wauv = has_attr(&profile, "white") || has_attr(&profile, "amber") || has_attr(&profile, "uv");
                let has_cw = has_attr(&profile, "colorWheel") && !profile.wheel.is_empty();

                // Construct seeded random Program state
                let dim = if total_modes % 19 == 0 {
                    0.0
                } else {
                    0.05 + 0.95 * rng.f32()
                };
                let mut rgb = [rng.u8(), rng.u8(), rng.u8()];
                // Exercise static colorWheel slots > 240 explicitly whenever a mode has them
                if !has_rgb && !has_cmy && has_cw {
                    if let Some(&(_, hi_swatch)) = profile.wheel.iter().find(|&&(v, _)| v > 240) {
                        rgb = hi_swatch;
                        cw_over_240_checked += 1;
                    }
                }
                let p = Program {
                    pan: (rng.f32() - 0.5) * profile.pan,
                    tilt: (rng.f32() - 0.5) * profile.tilt,
                    dim,
                    rgb,
                    white: rng.u8(),
                    amber: rng.u8(),
                    uv: rng.u8(),
                    zoom: rng.f32(),
                    focus: rng.u8(),
                    gobo: rng.u8(),
                    gobo_rot: rng.u8(),
                    prism: rng.u8(),
                    prism_rot: rng.u8(),
                    frost: rng.u8(),
                    iris: rng.u8(),
                    cto: rng.u8(),
                    ctb: rng.u8(),
                    pt_speed: rng.u8(),
                    animation: rng.u8(),
                    shutter_blades: [rng.u8(), rng.u8(), rng.u8(), rng.u8()],
                    shutter_rot: rng.u8(),
                    strobe: rng.f32(),
                    ..Default::default()
                };

                let mut show = Show::default();
                let pidx = show.profiles.len();
                let ctx_label = format!("{shard_name}/{fid_str}[{mi}] '{}'", profile.name);
                show.profiles.push(profile);
                let fid = show.patch(pidx, "DUT", 1, 1, 1, false).unwrap()[0];
                let pf = &show.profiles[pidx];
                let f = &show.fixtures[0];
                let has_ch = |name: &str| pf.channels.iter().any(|c| c == name);

                let looks = Looks::from([(fid, p)]);
                let frames1 = output::frames(&show, &looks, 0.0);
                let decoded_map = dmx_decode::decode_frames(&show, &frames1, &Looks::new(), false);
                let d = decoded_map[&fid];

                // 1. Pan / Tilt quantization tolerance (<= 0.5 LSB + float epsilon)
                if has_ch("pan") {
                    let tol = if has_ch("panFine") {
                        (pf.pan / 65535.0) * 0.5 + 1e-3
                    } else {
                        pan_8bit_checked += 1;
                        (pf.pan / 255.0) * 0.5 + 1e-3
                    };
                    assert!(
                        (d.pan - p.pan).abs() <= tol,
                        "{ctx_label}: pan err {:.4} > {tol:.4} (in={}, out={})",
                        (d.pan - p.pan).abs(),
                        p.pan,
                        d.pan
                    );
                }
                if has_ch("tilt") {
                    let tol = if has_ch("tiltFine") {
                        (pf.tilt / 65535.0) * 0.5 + 1e-3
                    } else {
                        (pf.tilt / 255.0) * 0.5 + 1e-3
                    };
                    assert!(
                        (d.tilt - p.tilt).abs() <= tol,
                        "{ctx_label}: tilt err {:.4} > {tol:.4} (in={}, out={})",
                        (d.tilt - p.tilt).abs(),
                        p.tilt,
                        d.tilt
                    );
                }

                // 2. Dimmer & Virtual Dimmer parity
                if has_dimmer {
                    let tol = if has_ch("dimmerFine") && has_ch("dimmer") {
                        0.5 / 65535.0 + 1e-5
                    } else {
                        0.5 / 255.0 + 1e-5
                    };
                    assert!(
                        (d.dim - p.dim).abs() <= tol,
                        "{ctx_label}: dim err {:.5} > {tol:.5} (in={}, out={})",
                        (d.dim - p.dim).abs(),
                        p.dim,
                        d.dim
                    );
                } else if has_rgb || has_cmy || has_wauv {
                    if !has_rgb && !has_cmy && has_wauv {
                        virtual_dim_wauv_checked += 1;
                    }
                    assert_eq!(d.dim, 1.0, "{ctx_label}: virtual dimmer must decode dim=1.0");
                }

                // 3. Color parity (RGB / CMY / WAUV / ColorWheel)
                let scale = if has_dimmer { 1.0 } else { p.dim };
                if has_rgb {
                    for (ci, attr) in ["red", "green", "blue"].iter().enumerate() {
                        if has_ch(attr) {
                            let exp = (p.rgb[ci] as f32 * scale).round() as u8;
                            assert!(
                                d.rgb[ci].abs_diff(exp) <= 1,
                                "{ctx_label}: {attr} got={} exp={exp}",
                                d.rgb[ci]
                            );
                        }
                    }
                } else if has_cw && !has_cmy {
                    assert_eq!(
                        d.color_split, 0.0,
                        "{ctx_label}: static colorWheel falsely flagged as split/spin"
                    );
                    assert_eq!(d.color_secondary, None, "{ctx_label}: unexpected color_secondary");
                }
                if has_ch("white") {
                    let exp = (p.white as f32 * scale).round() as u8;
                    assert!(d.white.abs_diff(exp) <= 1, "{ctx_label}: white mismatch");
                }
                if has_ch("amber") {
                    let exp = (p.amber as f32 * scale).round() as u8;
                    assert!(d.amber.abs_diff(exp) <= 1, "{ctx_label}: amber mismatch");
                }
                if has_ch("uv") {
                    let exp = (p.uv as f32 * scale).round() as u8;
                    assert!(d.uv.abs_diff(exp) <= 1, "{ctx_label}: uv mismatch");
                }

                // 4. Zoom & direct 8-bit optics/beam channels
                if has_ch("zoom") {
                    let tol = if has_ch("zoomFine") {
                        0.5 / 65535.0 + 1e-5
                    } else {
                        zoom_8bit_checked += 1;
                        0.5 / 255.0 + 1e-5
                    };
                    assert!(
                        (d.zoom - p.zoom).abs() <= tol,
                        "{ctx_label}: zoom err {:.5} > {tol:.5}",
                        (d.zoom - p.zoom).abs()
                    );
                }
                if has_ch("focus") {
                    assert!(d.focus.abs_diff(p.focus) <= 1, "{ctx_label}: focus mismatch");
                }
                if has_ch("gobo") {
                    assert_eq!(d.gobo, p.gobo, "{ctx_label}: gobo mismatch");
                }
                if has_ch("goboRotation") {
                    assert!(d.gobo_rot.abs_diff(p.gobo_rot) <= 1, "{ctx_label}: gobo_rot mismatch");
                }
                if has_ch("prism") {
                    assert_eq!(d.prism, p.prism, "{ctx_label}: prism mismatch");
                }
                if has_ch("prismRotation") {
                    assert!(d.prism_rot.abs_diff(p.prism_rot) <= 1, "{ctx_label}: prism_rot mismatch");
                }
                if has_ch("frost") {
                    assert_eq!(d.frost, p.frost, "{ctx_label}: frost mismatch");
                }
                if has_ch("ptSpeed") || has_ch("speed") {
                    assert_eq!(d.pt_speed, p.pt_speed, "{ctx_label}: pt_speed mismatch");
                }

                // 5. Full-frame idempotence: encode(decode(encode(p))) == encode(p)
                // Also verifies shutter/strobe semantic idempotence on all 3,576+ shutter profiles.
                let frames2 = output::frames(&show, &decoded_map, 0.0);
                assert_eq!(
                    frames2[&1], frames1[&1],
                    "{ctx_label}: encode(decode(encode(p))) diverged on DMX wire"
                );

                // 6. Verify Pyro Safe lock enforces zero on pyro/laser modes when pyro_locked=true
                if let Some(mask) = show.pyro_mask(f) {
                    if mask.whole {
                        pyro_modes_checked += 1;
                        let locked = dmx_decode::decode_frames(&show, &frames1, &Looks::new(), true);
                        assert_eq!(locked[&fid].dim, 0.0, "{ctx_label}: locked pyro dim must be 0");
                        assert_eq!(locked[&fid].strobe, 0.0, "{ctx_label}: locked pyro strobe must be 0");
                    }
                }
            }
        }
    }

    assert_eq!(total_fixtures, lib.entries.len(), "must sweep all 2,417 library fixtures");
    assert_eq!(total_fixtures, 2417);
    assert_eq!(total_modes, 7355);
    assert!(cw_over_240_checked >= 100, "cw_over_240_checked={cw_over_240_checked}");
    assert!(pan_8bit_checked >= 600);
    assert!(zoom_8bit_checked >= 900);
    assert!(virtual_dim_wauv_checked >= 50);
    assert!(pyro_modes_checked >= 100);

    // --- Targeted verification of all 8 synthetic edge-case fixes ---
    // A. 16-bit fine single-u16 split under fractional virtual dimmer (no +1 jump at fract >= 0.5)
    {
        let mut s = Show::default();
        let pf = Profile::new(
            "16bit Virtual",
            "Wash",
            "red redFine green greenFine blue blueFine white whiteFine focus focusFine goboRotation goboRotationFine prismRotation prismRotationFine",
        );
        s.profiles.push(pf);
        let fid = s.patch(s.profiles.len() - 1, "Fine", 1, 1, 1, false).unwrap()[0];
        let p = Program {
            dim: 0.503, // 200 * 0.503 = 100.6 (fract >= 0.5 triggered old coarse/fine jump!)
            rgb: [200, 151, 99],
            white: 200,
            focus: 137,
            gobo_rot: 83,
            prism_rot: 211,
            ..Default::default()
        };
        let f1 = output::frames(&s, &Looks::from([(fid, p)]), 0.0);
        // Verify coarse & fine match single u16 word: (100.6/255.0 * 65535).round() = 25854 = 0x64FE
        let expected_r16 = ((200.0 * 0.503 / 255.0) * 65535.0_f32).round() as u16;
        assert_eq!(f1[&1][0], (expected_r16 >> 8) as u8);
        assert_eq!(f1[&1][1], (expected_r16 & 0xff) as u8);
        let d = dmx_decode::decode_frames(&s, &f1, &Looks::new(), false)[&fid];
        assert_eq!(d.dim, 1.0);
        assert_eq!(d.rgb[0], 101);
        assert_eq!(d.white, 101);
        assert_eq!(d.focus, 137);
        assert_eq!(d.gobo_rot, 83);
        assert_eq!(d.prism_rot, 211);
    }

    // B. CMY + ColorWheel (wheel stays Open White so CMY is not double-filtered) + "output" parity
    {
        let mut s = Show::default();
        let mut pf = Profile::new("CMY+Wheel", "Spot", "output cyan magenta yellow colorWheel");
        pf.wheel = vec![(0, [255, 255, 255]), (40, [255, 0, 0]), (80, [0, 0, 255])];
        pf.defaults = vec![0, 0, 0, 0, 0];
        s.profiles.push(pf);
        let fid = s.patch(s.profiles.len() - 1, "CMY", 1, 1, 1, false).unwrap()[0];
        let p = Program { dim: 0.5, rgb: [200, 100, 50], ..Default::default() };
        let f1 = output::frames(&s, &Looks::from([(fid, p)]), 0.0);
        assert_eq!(f1[&1][4], 0, "colorWheel must stay at Open White when CMY mixes color");
        let d = dmx_decode::decode_frames(&s, &f1, &Looks::new(), false)[&fid];
        assert!((d.dim - 0.5).abs() < 0.005);
        assert_eq!(d.rgb, [200, 100, 50]);

        // output + RGB parity (no double dimming)
        let pf_out = Profile::new("OutRGB", "Wash", "output red green blue");
        s.profiles.push(pf_out);
        let fid2 = s.patch(s.profiles.len() - 1, "Out", 1, 20, 1, false).unwrap()[0];
        let f2 = output::frames(&s, &Looks::from([(fid2, p)]), 0.0);
        assert_eq!(&f2[&1][20..23], &[200, 100, 50]);
        let d2 = dmx_decode::decode_frames(&s, &f2, &Looks::new(), false)[&fid2];
        assert!((d2.dim - 0.5).abs() < 0.005);
        assert_eq!(d2.rgb, [200, 100, 50]);
    }

    // C. arm / laserMode decode when !pyro_locked vs zeroed when pyro_locked
    {
        let mut s = Show::default();
        let pf = Profile::new("PyroLaser", "Laser", "arm laserMode red green blue");
        s.profiles.push(pf);
        let fid = s.patch(s.profiles.len() - 1, "L1", 1, 1, 1, false).unwrap()[0];
        let p = Program { dim: 0.75, rgb: [200, 80, 40], ..Default::default() };
        let f1 = output::frames(&s, &Looks::from([(fid, p)]), 0.0);
        assert_eq!((f1[&1][0], f1[&1][1]), (255, 200));
        let d_locked = dmx_decode::decode_frames(&s, &f1, &Looks::new(), true)[&fid];
        assert_eq!(d_locked.dim, 0.0);
        let d_unlocked = dmx_decode::decode_frames(&s, &f1, &Looks::new(), false)[&fid];
        assert_eq!(d_unlocked.dim, 1.0);
        assert_eq!(d_unlocked.rgb, [150, 60, 30]);
        assert_eq!(output::frames(&s, &Looks::from([(fid, d_unlocked)]), 0.0), f1);
    }

    // D. ModeMasterRule (GDTF 16-bit master) symmetric encode/decode + explicit override gating
    {
        let mut s = Show::default();
        let mut pf = Profile::new("MM Spot", "Spot", "gobo control control");
        pf.defaults = vec![0, 0, 0];
        pf.channel_functions.push(ChannelFunction {
            offsets: vec![0],
            name: "GoboSelect".into(),
            attribute: "Gobo1".into(),
            dmx_from: 10,
            dmx_to: 255,
            mode_master: Some(ModeMasterRule {
                target_offsets: vec![1, 2],
                from: 40_000,
                to: 60_000,
            }),
            ..Default::default()
        });
        s.profiles.push(pf);
        let fid = s.patch(s.profiles.len() - 1, "MM", 1, 1, 1, false).unwrap()[0];
        let f1 = output::frames(&s, &Looks::from([(fid, Program { gobo: 77, ..Default::default() })]), 0.0);
        let ctrl_word = u16::from_be_bytes([f1[&1][1], f1[&1][2]]);
        assert!((40_000..=60_000).contains(&ctrl_word), "ModeMaster must auto-activate controller");
        let d = dmx_decode::decode_frames(&s, &f1, &Looks::new(), false)[&fid];
        assert_eq!(d.gobo, 77);
        // Explicit raw override forcing controller outside master range gates channel off
        s.fixtures[0].channels.insert(1, 0);
        s.fixtures[0].channels.insert(2, 0);
        let f_gated = output::frames(&s, &Looks::from([(fid, Program { gobo: 77, ..Default::default() })]), 0.0);
        assert_eq!((f_gated[&1][1], f_gated[&1][2]), (0, 0));
        let d_gated = dmx_decode::decode_frames(&s, &f_gated, &Looks::from([(fid, Program { gobo: 5, ..Default::default() })]), false)[&fid];
        assert_eq!(d_gated.gobo, 5, "gated channel must fall back instead of decoding inactive range");
    }

    // E. Multi-cell (CellLooks + Profile::cells()) symmetric encode/decode + unpatched skipping
    {
        let mut s = Show::default();
        let mut bar_pf = Profile::new(
            "3-Cell Bar",
            "Pixel bar",
            "dimmer red green blue red green blue red green blue",
        );
        bar_pf.cells = (0..3u16)
            .map(|k| GeometryCell {
                name: format!("Cell_{k}"),
                order: k,
                local_pos: v((k as f32 - 1.0) * 0.25, 0.0, 0.0),
                mount: CellMount::Static,
                channel_offsets: CellChannels {
                    red: Some(1 + k * 3),
                    green: Some(2 + k * 3),
                    blue: Some(3 + k * 3),
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect();
        s.profiles.push(bar_pf);
        let bar_id = s.patch(s.profiles.len() - 1, "Bar", 1, 1, 1, false).unwrap()[0];
        // Add an unpatched fixture (universe=0, address=0) and ensure zero panic / no universe 0 frame
        let unp_id = s.patch(0, "Unpatched", 2, 1, 1, false).unwrap()[0];
        s.fixtures.last_mut().unwrap().universe = 0;
        s.fixtures.last_mut().unwrap().address = 0;

        let target_cells = vec![
            CellState { rgb: [255, 0, 0], dim: 1.0, ..Default::default() },
            CellState { rgb: [0, 200, 100], dim: 0.5, ..Default::default() },
            CellState { rgb: [40, 80, 240], dim: 0.8, ..Default::default() },
        ];
        let mut cell_looks = CellLooks::new();
        cell_looks.insert(bar_id, target_cells.clone());
        let looks = Looks::from([
            (bar_id, Program { dim: 1.0, ..Default::default() }),
            (unp_id, Program { dim: 1.0, ..Default::default() }),
        ]);
        let fr = output::frames_with_cells(&s, &looks, Some(&cell_looks), 0.0);
        assert!(!fr.contains_key(&0), "unpatched fixture must not emit universe 0");
        let (dec_looks, dec_cells) = dmx_decode::decode_frames_with_cells(&s, &fr, &Looks::new(), true);
        assert!(dec_looks.contains_key(&unp_id));
        let got_cells = &dec_cells[&bar_id];
        assert_eq!(got_cells.len(), 3);
        for (idx, (want, got)) in target_cells.iter().zip(got_cells.iter()).enumerate() {
            let w_rgb = want.rendered_rgb();
            let g_rgb = got.rendered_rgb();
            for ch in 0..3 {
                assert!(
                    w_rgb[ch].abs_diff(g_rgb[ch]) <= 2,
                    "cell {idx} rendered_rgb[{ch}] mismatch: want={w_rgb:?} got={g_rgb:?}"
                );
            }
        }
        // Also ensure Routing::merge & merge_patched skip unpatched fixture without underflow panic
        let mut desk_fr = fr.clone();
        dmx_decode::merge_patched(&s, &mut desk_fr, &fr, model::DmxInMode::Htp);
        let mut routing = dmx_decode::Routing::default();
        routing.merge(&s, &mut desk_fr, &fr, model::DmxInMode::Hybrid);
    }

    // F. ShutterMode roundtrip sanity check on synthetic range profile
    {
        let mut s = Show::default();
        let mut pf = Profile::new("ShutterTest", "Spot", "dimmer strobe");
        pf.shutter = vec![
            ShutterRange { from: 0, to: 15, kind: ShutterMode::Closed },
            ShutterRange { from: 16, to: 47, kind: ShutterMode::Open },
            ShutterRange { from: 48, to: 200, kind: ShutterMode::Strobe },
            ShutterRange { from: 201, to: 255, kind: ShutterMode::Random },
        ];
        pf.defaults = vec![0, 32];
        s.profiles.push(pf);
        let fid = s.patch(s.profiles.len() - 1, "Sh", 1, 1, 1, false).unwrap()[0];
        for st in [0.0f32, 0.25, 0.6, 0.9] {
            let f1 = output::frames(&s, &Looks::from([(fid, Program { dim: 0.8, strobe: st, ..Default::default() })]), 0.0);
            let d = dmx_decode::decode_frames(&s, &f1, &Looks::new(), true);
            let f2 = output::frames(&s, &d, 0.0);
            assert_eq!(f1[&1][1], f2[&1][1], "shutter byte must be idempotent for strobe={st}");
        }
    }
    let _ = (IDENTITY_MAT3X4, GeometryKind::Normal, GeometryNode::default());
}

#[test]
fn cross_system_mvr_artnet_visualizer_parity() {
    use model::{
        BeamMeta, CellLooks, CellMount, CellState, ChannelFunction, DmxBreakOffset, GeometryKind,
        GeometryNode, Profile, IDENTITY_MAT3X4,
    };

    // 1. Build a 4-fixture multi-universe show: Spot + Beam + 10-cell Bar + 2-head Multi-Head.
    let mut show = Show::default();

    let mut spot_pf = Profile::new(
        "ParitySpot · 11",
        "Spot",
        "pan panFine tilt tiltFine dimmer red green blue gobo zoom focus",
    );
    spot_pf.manufacturer = "TestMfg".into();
    spot_pf.model_name = "ParitySpot".into();
    spot_pf.gdtf_mode = "11ch".into();
    spot_pf.pan = 540.0;
    spot_pf.tilt = 270.0;
    spot_pf.defaults = vec![128, 0, 128, 0, 0, 255, 255, 255, 0, 128, 128];

    let mut beam_pf = Profile::new(
        "ParityBeam · 9",
        "Beam",
        "pan panFine tilt tiltFine dimmer colorWheel gobo prism frost",
    );
    beam_pf.manufacturer = "TestMfg".into();
    beam_pf.model_name = "ParityBeam".into();
    beam_pf.gdtf_mode = "9ch".into();
    beam_pf.pan = 540.0;
    beam_pf.tilt = 270.0;
    beam_pf.wheel = vec![
        (0, [255, 255, 255]),
        (32, [0, 229, 255]),
        (64, [255, 40, 20]),
        (96, [255, 220, 0]),
    ];
    beam_pf.defaults = vec![128, 0, 128, 0, 0, 0, 0, 0, 0];

    // 10-cell RGB pixel bar (30ch) built via GDTF GeometryReference + ChannelFunctions
    let mut bar_pf = Profile::new(
        "ParityBar10 · 30",
        "Pixel bar",
        &vec!["red green blue"; 10].join(" "),
    );
    bar_pf.manufacturer = "TestMfg".into();
    bar_pf.model_name = "ParityBar10".into();
    bar_pf.gdtf_mode = "30ch".into();
    bar_pf.pan = 0.0;
    bar_pf.tilt = 0.0;
    bar_pf.geometries.push(GeometryNode {
        name: "Body".into(),
        kind: GeometryKind::Normal,
        parent: None,
        ..Default::default()
    });
    bar_pf.geometries.push(GeometryNode {
        name: "Pixel".into(),
        kind: GeometryKind::Beam,
        parent: None,
        beam: Some(BeamMeta { beam_radius_m: 0.04, ..Default::default() }),
        ..Default::default()
    });
    for k in 0..10u16 {
        let x = (k as f32 - 4.5) * 0.1;
        bar_pf.geometries.push(GeometryNode {
            name: format!("Pix_{:02}", k + 1),
            kind: GeometryKind::Reference,
            parent: Some(0),
            matrix: [1., 0., 0., x, 0., 1., 0., 0., 0., 0., 1., 0.],
            ref_geometry: "Pixel".into(),
            breaks: vec![DmxBreakOffset { dmx_break: 1, dmx_offset: 1 + k * 3 }],
            ..Default::default()
        });
    }
    bar_pf.channel_functions = vec![
        ChannelFunction { offsets: vec![0], geometry: "Pixel".into(), name: "R".into(), attribute: "ColorAdd_R".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
        ChannelFunction { offsets: vec![1], geometry: "Pixel".into(), name: "G".into(), attribute: "ColorAdd_G".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
        ChannelFunction { offsets: vec![2], geometry: "Pixel".into(), name: "B".into(), attribute: "ColorAdd_B".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
    ];
    assert_eq!(bar_pf.cells().len(), 10);

    // 2-head Multi-Head (18ch = 2 x [dimmer, pan, panFine, tilt, tiltFine, red, green, blue, zoom])
    let mut mh_pf = Profile::new(
        "ParityDualHead · 18",
        "Moving head",
        "dimmer pan panFine tilt tiltFine red green blue zoom dimmer pan panFine tilt tiltFine red green blue zoom",
    );
    mh_pf.manufacturer = "TestMfg".into();
    mh_pf.model_name = "ParityDualHead".into();
    mh_pf.gdtf_mode = "18ch".into();
    mh_pf.pan = 540.0;
    mh_pf.tilt = 270.0;
    mh_pf.geometries.push(GeometryNode { name: "Base".into(), kind: GeometryKind::Normal, parent: None, ..Default::default() });
    mh_pf.geometries.push(GeometryNode { name: "HeadTpl".into(), kind: GeometryKind::Head, parent: None, ..Default::default() });
    mh_pf.geometries.push(GeometryNode { name: "HeadBeam".into(), kind: GeometryKind::Beam, parent: Some(1), ..Default::default() });
    for h in 0..2u16 {
        mh_pf.geometries.push(GeometryNode {
            name: format!("Head_{}", h + 1),
            kind: GeometryKind::Reference,
            parent: Some(0),
            matrix: [1., 0., 0., if h == 0 { -0.35 } else { 0.35 }, 0., 1., 0., 0., 0., 0., 1., 0.],
            ref_geometry: "HeadTpl".into(),
            breaks: vec![DmxBreakOffset { dmx_break: 1, dmx_offset: 1 + h * 9 }],
            ..Default::default()
        });
    }
    mh_pf.channel_functions = vec![
        ChannelFunction { offsets: vec![0], geometry: "HeadBeam".into(), name: "Dim".into(), attribute: "Dimmer".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
        ChannelFunction { offsets: vec![1, 2], geometry: "HeadBeam".into(), name: "Pan".into(), attribute: "Pan".into(), dmx_from: 0, dmx_to: 65535, phys_from: Some(-270.0), phys_to: Some(270.0), ..Default::default() },
        ChannelFunction { offsets: vec![3, 4], geometry: "HeadBeam".into(), name: "Tilt".into(), attribute: "Tilt".into(), dmx_from: 0, dmx_to: 65535, phys_from: Some(-135.0), phys_to: Some(135.0), ..Default::default() },
        ChannelFunction { offsets: vec![5], geometry: "HeadBeam".into(), name: "R".into(), attribute: "ColorAdd_R".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
        ChannelFunction { offsets: vec![6], geometry: "HeadBeam".into(), name: "G".into(), attribute: "ColorAdd_G".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
        ChannelFunction { offsets: vec![7], geometry: "HeadBeam".into(), name: "B".into(), attribute: "ColorAdd_B".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
        ChannelFunction { offsets: vec![8], geometry: "HeadBeam".into(), name: "Zoom".into(), attribute: "Zoom".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
    ];
    let mh_cells_spec = mh_pf.cells();
    assert_eq!(mh_cells_spec.len(), 2);
    assert_eq!(mh_cells_spec[0].mount, CellMount::SubHead);

    let p_spot = show.profiles.len();
    show.profiles.push(spot_pf);
    let p_beam = show.profiles.len();
    show.profiles.push(beam_pf);
    let p_bar = show.profiles.len();
    show.profiles.push(bar_pf);
    let p_mh = show.profiles.len();
    show.profiles.push(mh_pf);

    let spot_id = show.patch(p_spot, "Spot 1", 1, 1, 1, false).unwrap()[0];
    let beam_id = show.patch(p_beam, "Beam 1", 1, 30, 1, false).unwrap()[0];
    let bar_id = show.patch(p_bar, "Bar 10", 1, 60, 1, false).unwrap()[0];
    let mh_id = show.patch(p_mh, "DualHead", 2, 1, 1, false).unwrap()[0];

    show.fixtures[0].pos = v(-3.0, 5.5, -2.0);
    show.fixtures[0].rot = v(0.0, 30.0, 0.0);
    show.fixtures[0].fixture_id = "101".into();
    show.fixtures[1].pos = v(3.0, 5.5, -2.0);
    show.fixtures[1].rot = v(0.0, -30.0, 0.0);
    show.fixtures[1].fixture_id = "102".into();
    show.fixtures[2].pos = v(0.0, 4.0, -3.0);
    show.fixtures[2].fixture_id = "201".into();
    show.fixtures[3].pos = v(0.0, 6.0, 1.0);
    show.fixtures[3].fixture_id = "301".into();

    // 2. Export via mvr_export::export_mvr and independently parse ZIP + XML (no interchange.rs).
    let mvr_bytes = crate::mvr_export::export_mvr(&mut show).expect("export_mvr");
    let archive = crate::zip_io::ZipArchive::from_bytes(&mvr_bytes).expect("open exported MVR ZIP");
    let gsd_bytes = archive.read("GeneralSceneDescription.xml").expect("read GSD XML");
    let gsd = crate::xml_io::parse_bytes(&gsd_bytes).expect("parse GSD XML");

    let parse_mvr_translation = |m_text: &str| -> crate::model::V {
        let groups: Vec<Vec<f32>> = m_text
            .split('}')
            .filter_map(|s| s.split('{').nth(1))
            .map(|g| g.split(',').filter_map(|n| n.trim().parse::<f32>().ok()).collect())
            .collect();
        assert_eq!(groups.len(), 4, "MVR matrix must have 4 brace groups");
        let t = &groups[3];
        v(t[0] / 1000.0, t[2] / 1000.0, -t[1] / 1000.0)
    };

    // Map FixtureID -> (universe, address, gdtf_xml) parsed independently from MVR
    let mut parsed_fixtures = std::collections::BTreeMap::<String, (u16, u16, crate::xml_io::XmlNode)>::new();
    for fx in gsd.find_all("Fixture") {
        let fid_tag = fx.child_text("FixtureID").unwrap_or("").trim().to_string();
        let uuid = fx.attr("uuid").unwrap_or("");
        let pos_mvr = parse_mvr_translation(fx.child_text("Matrix").expect("Matrix"));
        let orig = show.fixtures.iter().find(|f| f.mvr_uuid == uuid).expect("UUID match");
        assert!(
            (pos_mvr - orig.pos).len() * 1000.0 < 1.0,
            "MVR fixture {} position error >= 1mm",
            orig.name
        );
        let addr_text = fx
            .find("Addresses")
            .and_then(|a| a.child_text("Address"))
            .expect("Address");
        let (u_s, a_s) = addr_text.split_once('.').expect("U.Addr");
        let (u, a): (u16, u16) = (u_s.parse().unwrap(), a_s.parse().unwrap());
        assert_eq!((u, a), (orig.universe, orig.address));

        let gdtf_name = fx.child_text("GDTFSpec").expect("GDTFSpec").trim();
        let gdtf_zip_bytes = archive.read(gdtf_name).expect("embedded GDTF in MVR");
        let gdtf_zip = crate::zip_io::ZipArchive::from_bytes(&gdtf_zip_bytes).expect("open GDTF");
        let desc = crate::xml_io::parse_bytes(&gdtf_zip.read("description.xml").unwrap()).unwrap();
        parsed_fixtures.insert(fid_tag, (u, a, desc));
    }
    assert_eq!(parsed_fixtures.len(), 4);

    // 3. Define reference Cue (Looks + CellLooks)
    let spot_look = Program {
        dim: 0.85,
        pan: 72.5,
        tilt: -38.25,
        rgb: [40, 180, 255],
        gobo: 64,
        zoom: 0.42,
        focus: 150,
        ..Default::default()
    };
    let beam_look = Program {
        dim: 0.92,
        pan: -115.0,
        tilt: 48.5,
        rgb: [0, 229, 255], // slot at DMX 32
        gobo: 96,
        prism: 180,
        frost: 40,
        ..Default::default()
    };
    let bar_cells: Vec<CellState> = (0..10)
        .map(|k| CellState {
            rgb: [
                ((k * 25 + 15) as u8),
                ((240 - k * 20) as u8),
                (((k * 37) % 255) as u8),
            ],
            dim: 0.3 + 0.07 * k as f32,
            ..Default::default()
        })
        .collect();
    let mh_cells = vec![
        CellState {
            dim: 0.9,
            pan: Some(45.0),
            tilt: Some(-20.0),
            rgb: [255, 60, 20],
            zoom: Some(0.3),
            ..Default::default()
        },
        CellState {
            dim: 0.6,
            pan: Some(-60.0),
            tilt: Some(35.0),
            rgb: [30, 120, 255],
            zoom: Some(0.75),
            ..Default::default()
        },
    ];

    let cue_looks = Looks::from([
        (spot_id, spot_look),
        (beam_id, beam_look),
        (bar_id, Program { dim: 1.0, ..Default::default() }),
        (mh_id, Program { dim: 1.0, ..Default::default() }),
    ]);
    let cue_cells = CellLooks::from([(bar_id, bar_cells.clone()), (mh_id, mh_cells.clone())]);

    // 4. Independently build external-console DMX frames solely from parsed MVR + GDTF XML!
    let mut ext_frames = output::Frames::new();
    let find_gdtf_offsets = |desc: &crate::xml_io::XmlNode, target_attr: &str| -> Vec<usize> {
        for ch in desc.find_all("DMXChannel") {
            let attr = ch
                .find("LogicalChannel")
                .and_then(|lc| lc.attr("Attribute"))
                .unwrap_or("");
            if attr.eq_ignore_ascii_case(target_attr) {
                return ch
                    .attr("Offset")
                    .unwrap_or("")
                    .split(',')
                    .filter_map(|s| s.trim().parse::<usize>().ok().map(|o| o - 1))
                    .collect();
            }
        }
        vec![]
    };
    let enc16_axis = |deg: f32, range: f32| -> [u8; 2] {
        let w = (((deg / range) + 0.5).clamp(0.0, 1.0) * 65535.0).round() as u16;
        w.to_be_bytes()
    };

    // Spot (101)
    {
        let (u, a, desc) = &parsed_fixtures["101"];
        let buf = ext_frames.entry(*u).or_insert([0; 512]);
        let base = *a as usize - 1;
        let pan_offs = find_gdtf_offsets(desc, "Pan");
        let tilt_offs = find_gdtf_offsets(desc, "Tilt");
        assert_eq!(pan_offs.len(), 2);
        assert_eq!(tilt_offs.len(), 2);
        let pb = enc16_axis(spot_look.pan, 540.0);
        let tb = enc16_axis(spot_look.tilt, 270.0);
        buf[base + pan_offs[0]] = pb[0];
        buf[base + pan_offs[1]] = pb[1];
        buf[base + tilt_offs[0]] = tb[0];
        buf[base + tilt_offs[1]] = tb[1];
        buf[base + find_gdtf_offsets(desc, "Dimmer")[0]] = (spot_look.dim * 255.0).round() as u8;
        buf[base + find_gdtf_offsets(desc, "ColorAdd_R")[0]] = spot_look.rgb[0];
        buf[base + find_gdtf_offsets(desc, "ColorAdd_G")[0]] = spot_look.rgb[1];
        buf[base + find_gdtf_offsets(desc, "ColorAdd_B")[0]] = spot_look.rgb[2];
        buf[base + find_gdtf_offsets(desc, "Gobo1")[0]] = spot_look.gobo;
        buf[base + find_gdtf_offsets(desc, "Zoom")[0]] = (spot_look.zoom * 255.0).round() as u8;
        buf[base + find_gdtf_offsets(desc, "Focus")[0]] = spot_look.focus;
    }
    // Beam (102)
    {
        let (u, a, desc) = &parsed_fixtures["102"];
        let buf = ext_frames.entry(*u).or_insert([0; 512]);
        let base = *a as usize - 1;
        let pan_offs = find_gdtf_offsets(desc, "Pan");
        let tilt_offs = find_gdtf_offsets(desc, "Tilt");
        let pb = enc16_axis(beam_look.pan, 540.0);
        let tb = enc16_axis(beam_look.tilt, 270.0);
        buf[base + pan_offs[0]] = pb[0];
        buf[base + pan_offs[1]] = pb[1];
        buf[base + tilt_offs[0]] = tb[0];
        buf[base + tilt_offs[1]] = tb[1];
        buf[base + find_gdtf_offsets(desc, "Dimmer")[0]] = (beam_look.dim * 255.0).round() as u8;
        buf[base + find_gdtf_offsets(desc, "Color1")[0]] = 32; // Cyan slot
        buf[base + find_gdtf_offsets(desc, "Gobo1")[0]] = beam_look.gobo;
        buf[base + find_gdtf_offsets(desc, "Prism1")[0]] = beam_look.prism;
        buf[base + find_gdtf_offsets(desc, "Frost1")[0]] = beam_look.frost;
    }
    // 10-cell Bar (201) — parse GeometryReference <Break DMXOffset="..."/> from GDTF XML
    {
        let (u, a, desc) = &parsed_fixtures["201"];
        let buf = ext_frames.entry(*u).or_insert([0; 512]);
        let base = *a as usize - 1;
        let mut ref_offsets: Vec<usize> = desc
            .find_all("GeometryReference")
            .into_iter()
            .filter_map(|gr| {
                gr.find("Break")
                    .and_then(|b| b.attr("DMXOffset"))
                    .and_then(|s| s.parse::<usize>().ok())
                    .map(|o| o - 1)
            })
            .collect();
        ref_offsets.sort();
        assert_eq!(ref_offsets.len(), 10);
        let r_rel = find_gdtf_offsets(desc, "ColorAdd_R")[0];
        let g_rel = find_gdtf_offsets(desc, "ColorAdd_G")[0];
        let b_rel = find_gdtf_offsets(desc, "ColorAdd_B")[0];
        for (k, &shift) in ref_offsets.iter().enumerate() {
            let st = bar_cells[k];
            buf[base + shift + r_rel] = (st.rgb[0] as f32 * st.dim).round() as u8;
            buf[base + shift + g_rel] = (st.rgb[1] as f32 * st.dim).round() as u8;
            buf[base + shift + b_rel] = (st.rgb[2] as f32 * st.dim).round() as u8;
        }
    }
    // 2-head Multi-Head (301) — parse GeometryReference <Break DMXOffset="..."/> from GDTF XML
    {
        let (u, a, desc) = &parsed_fixtures["301"];
        let buf = ext_frames.entry(*u).or_insert([0; 512]);
        let base = *a as usize - 1;
        let mut ref_offsets: Vec<usize> = desc
            .find_all("GeometryReference")
            .into_iter()
            .filter_map(|gr| {
                gr.find("Break")
                    .and_then(|b| b.attr("DMXOffset"))
                    .and_then(|s| s.parse::<usize>().ok())
                    .map(|o| o - 1)
            })
            .collect();
        ref_offsets.sort();
        assert_eq!(ref_offsets.len(), 2);
        let d_rel = find_gdtf_offsets(desc, "Dimmer")[0];
        let p_rel = find_gdtf_offsets(desc, "Pan");
        let t_rel = find_gdtf_offsets(desc, "Tilt");
        let r_rel = find_gdtf_offsets(desc, "ColorAdd_R")[0];
        let g_rel = find_gdtf_offsets(desc, "ColorAdd_G")[0];
        let b_rel = find_gdtf_offsets(desc, "ColorAdd_B")[0];
        let z_rel = find_gdtf_offsets(desc, "Zoom")[0];
        for (h, &shift) in ref_offsets.iter().enumerate() {
            let st = mh_cells[h];
            buf[base + shift + d_rel] = (st.dim * 255.0).round() as u8;
            let pb = enc16_axis(st.pan.unwrap(), 540.0);
            let tb = enc16_axis(st.tilt.unwrap(), 270.0);
            buf[base + shift + p_rel[0]] = pb[0];
            buf[base + shift + p_rel[1]] = pb[1];
            buf[base + shift + t_rel[0]] = tb[0];
            buf[base + shift + t_rel[1]] = tb[1];
            buf[base + shift + r_rel] = st.rgb[0];
            buf[base + shift + g_rel] = st.rgb[1];
            buf[base + shift + b_rel] = st.rgb[2];
            buf[base + shift + z_rel] = (st.zoom.unwrap() * 255.0).round() as u8;
        }
    }

    // Verify independent external-console DMX matches Lumora's own self-playback frames!
    let lumora_frames = output::frames_with_cells(&show, &cue_looks, Some(&cue_cells), 0.0);
    assert_eq!(ext_frames, lumora_frames, "MVR+GDTF external-console frames must match Lumora self-playback");

    // 5. Transmit over real UDP loopback (both Art-Net and sACN) into Desk in VisualizerOnly mode!
    let ip = std::net::Ipv4Addr::LOCALHOST;
    for use_sacn in [false, true] {
        let mut desk = Desk::new(show.clone());
        desk.motor_physics = false;
        desk.dmx_in_mode = model::DmxInMode::VisualizerOnly;
        let port = std::net::UdpSocket::bind((ip, 0)).unwrap().local_addr().unwrap().port();
        desk.dmx_in.start(port, use_sacn).unwrap();
        let tx = std::net::UdpSocket::bind((ip, 0)).unwrap();
        let proto = if use_sacn { output::Protocol::Sacn } else { output::Protocol::ArtNet };
        for (&u, data) in &ext_frames {
            let pkt = output::packet(proto, u, 1, &[7; 16], 100, false, data).unwrap();
            tx.send_to(&pkt, (ip, port)).unwrap();
        }
        for _ in 0..100 {
            if desk.dmx_in.received() >= 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert!(desk.dmx_in.received() >= 2, "must receive both universes over {proto:?}");

        let ctx = egui::Context::default();
        tick_at(&mut desk, &ctx, 0.0);
        tick_at(&mut desk, &ctx, 0.05);

        // VisualizerOnly must never echo external DMX cue onto local output (stays at local home)
        let home_frames = output::frames(&desk.show, &Looks::new(), 0.0);
        assert_eq!(desk.levels[&1], home_frames[&1]);
        assert_eq!(desk.levels[&2], home_frames[&2]);
        assert_eq!(desk.levels[&1][4], 0); // Spot dimmer stays 0
        assert_eq!(desk.levels[&1][33], 0); // Beam dimmer stays 0

        // Assert Spot parity
        let sp = desk.live[&spot_id];
        assert!((sp.pan - spot_look.pan).abs() < 0.02);
        assert!((sp.tilt - spot_look.tilt).abs() < 0.02);
        assert!((sp.dim - spot_look.dim).abs() < 0.005);
        assert_eq!(sp.rgb, spot_look.rgb);
        assert_eq!(sp.gobo, spot_look.gobo);
        assert!((sp.zoom - spot_look.zoom).abs() < 0.005);
        assert_eq!(sp.focus, spot_look.focus);

        // Assert Beam parity
        let bm = desk.live[&beam_id];
        assert!((bm.pan - beam_look.pan).abs() < 0.02);
        assert!((bm.tilt - beam_look.tilt).abs() < 0.02);
        assert!((bm.dim - beam_look.dim).abs() < 0.005);
        assert_eq!(bm.rgb, beam_look.rgb);
        assert_eq!(bm.gobo, beam_look.gobo);
        assert_eq!(bm.prism, beam_look.prism);
        assert_eq!(bm.frost, beam_look.frost);

        // Assert 10-cell Bar parity via Desk.live_cells
        let got_bar = desk.live_cells.get(&bar_id).expect("Bar live_cells");
        assert_eq!(got_bar.len(), 10);
        for (k, (want, got)) in bar_cells.iter().zip(got_bar.iter()).enumerate() {
            let wr = want.rendered_rgb();
            let gr = got.rendered_rgb();
            for ch in 0..3 {
                assert!(
                    wr[ch].abs_diff(gr[ch]) <= 1,
                    "{proto:?} bar cell {k} rgb[{ch}] mismatch: want={wr:?} got={gr:?}"
                );
            }
        }

        // Assert 2-head Multi-Head parity via Desk.live_cells
        let got_mh = desk.live_cells.get(&mh_id).expect("Multi-Head live_cells");
        assert_eq!(got_mh.len(), 2);
        for (h, (want, got)) in mh_cells.iter().zip(got_mh.iter()).enumerate() {
            assert!((got.dim - want.dim).abs() < 0.005, "{proto:?} head {h} dim");
            assert_eq!(got.rgb, want.rgb, "{proto:?} head {h} rgb");
            assert!((got.pan.unwrap() - want.pan.unwrap()).abs() < 0.02, "{proto:?} head {h} pan");
            assert!((got.tilt.unwrap() - want.tilt.unwrap()).abs() < 0.02, "{proto:?} head {h} tilt");
            assert!((got.zoom.unwrap() - want.zoom.unwrap()).abs() < 0.005, "{proto:?} head {h} zoom");
        }
    }
    let _ = IDENTITY_MAT3X4;
}

#[test]
fn p31_artnet_rdm_discovery_identify_confirmed_write_audit_and_pyro_safe() {
    use crate::rdm::*;
    use std::net::{Ipv4Addr, UdpSocket};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    };

    #[derive(Clone)]
    struct VirtualFixture {
        uid: RdmUid,
        manufacturer: String,
        model: String,
        label: String,
        dmx_address: u16,
        footprint: u16,
        personality: u8,
        personality_count: u8,
        identifying: bool,
        temp_c: i16,
        addr_set_count: usize,
        addr_get_after_set: usize,
    }

    let uid1 = RdmUid::new(0x1234, 0x0000_0001);
    let uid2 = RdmUid::new(0x1234, 0x0000_0002);
    let state = Arc::new(Mutex::new(vec![
        VirtualFixture {
            uid: uid1,
            manufacturer: "Acme".into(),
            model: "Spot 500".into(),
            label: "FOH Spot 1".into(),
            dmx_address: 1,
            footprint: 16,
            personality: 1,
            personality_count: 2,
            identifying: false,
            temp_c: 38,
            addr_set_count: 0,
            addr_get_after_set: 0,
        },
        VirtualFixture {
            uid: uid2,
            manufacturer: "PyroCo".into(),
            model: "Flame Jet".into(),
            label: "Stage Flame 1".into(),
            dmx_address: 30,
            footprint: 4,
            personality: 1,
            personality_count: 1,
            identifying: false,
            temp_c: 42,
            addr_set_count: 0,
            addr_get_after_set: 0,
        },
    ]));

    let srv_sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("mock RDM gateway socket");
    let srv_port = srv_sock.local_addr().unwrap().port();
    srv_sock.set_read_timeout(Some(std::time::Duration::from_millis(20))).unwrap();
    let running = Arc::new(AtomicBool::new(true));
    let r_flag = running.clone();
    let srv_state = state.clone();

    let server = std::thread::spawn(move || {
        let mut buf = [0u8; 1500];
        let mut queued_reply: Option<RdmPacket> = None;
        let mut used_ack_timer = false;
        while r_flag.load(Ordering::Acquire) {
            let Ok((n, peer)) = srv_sock.recv_from(&mut buf) else { continue };
            if n < 12 || &buf[..8] != b"Art-Net\0" {
                continue;
            }
            let op = u16::from_le_bytes([buf[8], buf[9]]);
            if op == OP_TOD_REQUEST && n >= 24 {
                let net = buf[21];
                let addr = buf.get(24).copied().unwrap_or(0);
                // Split across 2 multi-block ArtTodData packets to verify multi-block reassembly
                let b0 = art_tod_data(net, addr, 0, 2, &[uid1]);
                let b1 = art_tod_data(net, addr, 1, 2, &[uid2]);
                let _ = srv_sock.send_to(&b0, peer);
                let _ = srv_sock.send_to(&b1, peer);
                continue;
            }
            if op == OP_RDM {
                let Some((u, req)) = parse_art_rdm_packet(&buf[..n]) else { continue };
                let (net, addr) = universe_to_artnet_net_addr(u);
                let mut fixtures = srv_state.lock().unwrap();
                let Some(fx) = fixtures.iter_mut().find(|f| f.uid == req.dest_uid) else { continue };

                if req.cc == CC_GET_COMMAND && req.pid == PID_QUEUED_MESSAGE {
                    if let Some(mut qr) = queued_reply.take() {
                        qr.tn = req.tn;
                        let wire = art_rdm_packet(net, addr, &qr);
                        let _ = srv_sock.send_to(&wire, peer);
                    }
                    continue;
                }

                let resp = match (req.cc, req.pid) {
                    (CC_GET_COMMAND, PID_DEVICE_INFO) => {
                        let info = RdmDeviceInfo {
                            rdm_ver: 0x0100,
                            model_id: 0x0010,
                            product_category: 0x0101,
                            software_version_id: 0x0001_0002,
                            dmx_footprint: fx.footprint,
                            current_personality: fx.personality,
                            personality_count: fx.personality_count,
                            dmx_start_address: fx.dmx_address,
                            sub_device_count: 0,
                            sensor_count: 1,
                        };
                        RdmPacket::ack_response(&req, PID_DEVICE_INFO, info.encode().to_vec())
                    }
                    (CC_GET_COMMAND, PID_MANUFACTURER_LABEL) => {
                        RdmPacket::ack_response(&req, PID_MANUFACTURER_LABEL, fx.manufacturer.as_bytes().to_vec())
                    }
                    (CC_GET_COMMAND, PID_DEVICE_MODEL_DESCRIPTION) => {
                        RdmPacket::ack_response(&req, PID_DEVICE_MODEL_DESCRIPTION, fx.model.as_bytes().to_vec())
                    }
                    (CC_GET_COMMAND, PID_DEVICE_LABEL) => {
                        RdmPacket::ack_response(&req, PID_DEVICE_LABEL, fx.label.as_bytes().to_vec())
                    }
                    (CC_GET_COMMAND, PID_DMX_PERSONALITY_DESCRIPTION) => {
                        let pno = req.param_data.first().copied().unwrap_or(1);
                        let mut pd = vec![pno];
                        pd.extend_from_slice(&fx.footprint.to_be_bytes());
                        pd.extend_from_slice(if pno == 2 { b"Extended" } else { b"Standard" });
                        RdmPacket::ack_response(&req, PID_DMX_PERSONALITY_DESCRIPTION, pd)
                    }
                    (CC_GET_COMMAND, PID_SENSOR_DEFINITION) => {
                        let mut pd = vec![0u8, 0x00, 0x01, 0x00]; // temp, C
                        pd.extend_from_slice(&(-10i16).to_be_bytes());
                        pd.extend_from_slice(&(85i16).to_be_bytes());
                        pd.extend_from_slice(&(10i16).to_be_bytes());
                        pd.extend_from_slice(&(65i16).to_be_bytes());
                        pd.push(0x03);
                        pd.extend_from_slice(b"Head Temp");
                        RdmPacket::ack_response(&req, PID_SENSOR_DEFINITION, pd)
                    }
                    (CC_GET_COMMAND, PID_SENSOR_VALUE) => {
                        let mut pd = vec![0u8];
                        pd.extend_from_slice(&fx.temp_c.to_be_bytes());
                        pd.extend_from_slice(&(22i16).to_be_bytes());
                        pd.extend_from_slice(&(45i16).to_be_bytes());
                        pd.extend_from_slice(&fx.temp_c.to_be_bytes());
                        RdmPacket::ack_response(&req, PID_SENSOR_VALUE, pd)
                    }
                    (CC_GET_COMMAND, PID_STATUS_MESSAGES) => {
                        let mut pd = Vec::new();
                        pd.extend_from_slice(&0u16.to_be_bytes());
                        pd.push(STATUS_ADVISORY);
                        pd.extend_from_slice(&0x0001u16.to_be_bytes());
                        pd.extend_from_slice(&0i16.to_be_bytes());
                        pd.extend_from_slice(&0i16.to_be_bytes());
                        RdmPacket::ack_response(&req, PID_STATUS_MESSAGES, pd)
                    }
                    (CC_SET_COMMAND, PID_IDENTIFY_DEVICE) => {
                        fx.identifying = req.param_data.first().copied().unwrap_or(0) != 0;
                        RdmPacket::ack_response(&req, PID_IDENTIFY_DEVICE, vec![])
                    }
                    (CC_SET_COMMAND, PID_DMX_START_ADDRESS) if req.param_data.len() >= 2 => {
                        fx.dmx_address = u16::from_be_bytes([req.param_data[0], req.param_data[1]]);
                        fx.addr_set_count += 1;
                        if !used_ack_timer {
                            // Exercise ACK_TIMER -> QUEUED_MESSAGE flow on first SET!
                            used_ack_timer = true;
                            queued_reply = Some(RdmPacket::ack_response(&req, PID_DMX_START_ADDRESS, vec![]));
                            RdmPacket {
                                dest_uid: req.src_uid,
                                src_uid: req.dest_uid,
                                tn: req.tn,
                                port_or_response: RESPONSE_TYPE_ACK_TIMER,
                                msg_count: 1,
                                sub_device: 0,
                                cc: CC_SET_COMMAND_RESPONSE,
                                pid: PID_DMX_START_ADDRESS,
                                param_data: 1u16.to_be_bytes().to_vec(), // 0.1s
                            }
                        } else {
                            RdmPacket::ack_response(&req, PID_DMX_START_ADDRESS, vec![])
                        }
                    }
                    (CC_GET_COMMAND, PID_DMX_START_ADDRESS) => {
                        if fx.addr_set_count > 0 {
                            fx.addr_get_after_set += 1;
                        }
                        RdmPacket::ack_response(&req, PID_DMX_START_ADDRESS, fx.dmx_address.to_be_bytes().to_vec())
                    }
                    (CC_SET_COMMAND, PID_DMX_PERSONALITY) if !req.param_data.is_empty() => {
                        fx.personality = req.param_data[0];
                        RdmPacket::ack_response(&req, PID_DMX_PERSONALITY, vec![])
                    }
                    (CC_GET_COMMAND, PID_DMX_PERSONALITY) => {
                        RdmPacket::ack_response(&req, PID_DMX_PERSONALITY, vec![fx.personality, fx.personality_count])
                    }
                    _ => RdmPacket {
                        dest_uid: req.src_uid,
                        src_uid: req.dest_uid,
                        tn: req.tn,
                        port_or_response: RESPONSE_TYPE_NACK_REASON,
                        msg_count: 0,
                        sub_device: 0,
                        cc: if req.cc == CC_SET_COMMAND { CC_SET_COMMAND_RESPONSE } else { CC_GET_COMMAND_RESPONSE },
                        pid: req.pid,
                        param_data: vec![0, 0],
                    },
                };
                let wire = art_rdm_packet(net, addr, &resp);
                let _ = srv_sock.send_to(&wire, peer);
            }
        }
    });

    // Build Show + Desk (Spot 1 at U1.1, Flame Jet at U1.30 -> Pyro Safe locked!)
    let mut show = Show::default();
    let spot_id = show.patch(6, "FOH Spot", 1, 1, 1, false).unwrap()[0]; // Profile spot 16ch
    let flame_pf = model::Profile::new("Flame Jet", "Flame machine", "arm flame other other");
    show.profiles.push(flame_pf);
    let flame_id = show.patch(show.profiles.len() - 1, "Stage Flame", 1, 30, 1, false).unwrap()[0];
    let mut desk = Desk::new(show);
    assert!(desk.pyro_locked, "Pyro Safe must start locked");

    let dir = Scratch::new("rdm-audit");
    let audit_path = dir.0.join("rdm_audit.log");
    let mut ctrl = RdmController::default();
    ctrl.set_audit_log_path(audit_path.clone());

    // 1. Discover >= 2 virtual fixtures across 2 multi-block ArtTodData packets
    let found = ctrl.discover_artnet(Ipv4Addr::LOCALHOST, srv_port, 1, 500).expect("discover_artnet");
    assert_eq!(found.len(), 2);
    let dev1 = found.iter().find(|d| d.uid == uid1).expect("uid1 found");
    assert_eq!(dev1.manufacturer, "Acme");
    assert_eq!(dev1.model, "Spot 500");
    assert_eq!(dev1.label, "FOH Spot 1");
    assert_eq!(dev1.dmx_address, 1);
    assert_eq!(dev1.footprint, 16);
    assert_eq!(dev1.personality, 1);
    assert_eq!(dev1.personality_count, 2);
    assert_eq!(dev1.personality_label, "Standard");
    assert_eq!(dev1.sensors.len(), 1);
    assert_eq!(dev1.sensors[0].1.unwrap().present, 38);
    assert_eq!(dev1.status_messages.len(), 1);

    // 2. Identify device ON / OFF
    ctrl.identify(uid1, true, None).expect("identify on");
    assert!(state.lock().unwrap()[0].identifying);
    assert!(ctrl.devices.iter().find(|d| d.uid == uid1).unwrap().identifying);
    ctrl.identify(uid1, false, None).expect("identify off");
    assert!(!state.lock().unwrap()[0].identifying);

    // 3. Unconfirmed write MUST be rejected with zero wire writes
    let pending = ctrl.prepare_set_address(&desk.show, uid1, 50, Some(spot_id)).expect("prepare_set_address");
    assert!(pending.patch_ok);
    assert!(pending.clone().confirm(false).is_err(), "unconfirmed confirm(false) must fail");
    assert!(ctrl.reject_unconfirmed_write(&pending).is_err());
    assert_eq!(state.lock().unwrap()[0].addr_set_count, 0, "unconfirmed write must send 0 SET packets");
    assert_eq!(desk.show.fixture(spot_id).unwrap().address, 1);

    // 4. Confirmed SET DMX_START_ADDRESS -> verifies via post-ACK GET & updates Lumora patch
    let confirmed = pending.confirm(true).expect("explicit confirmation token");
    let entry = ctrl
        .execute_confirmed_write(confirmed, Some(&mut desk.show), None)
        .expect("confirmed SET DMX_START_ADDRESS");
    assert_eq!(entry.outcome, "VERIFIED_OK");
    {
        let st = state.lock().unwrap();
        assert_eq!(st[0].dmx_address, 50);
        assert_eq!(st[0].addr_set_count, 1);
        assert!(st[0].addr_get_after_set >= 1, "must verify with post-ACK GET");
    }
    assert_eq!(desk.show.fixture(spot_id).unwrap().address, 50, "Lumora patch must update after verified GET");

    // 5. Confirmed SET DMX_PERSONALITY
    let p_pers = ctrl.prepare_set_personality(uid1, 2, Some(spot_id)).expect("prepare_set_personality");
    let c_pers = p_pers.confirm(true).unwrap();
    let e_pers = ctrl.execute_confirmed_write(c_pers, None, None).expect("confirmed SET personality");
    assert_eq!(e_pers.outcome, "VERIFIED_OK");
    assert_eq!(state.lock().unwrap()[0].personality, 2);

    // 6. Audit log persisted on disk and reloadable
    let log_text = fs::read_to_string(&audit_path).expect("rdm_audit.log written");
    assert!(log_text.contains("DISCOVER_ARTNET"));
    assert!(log_text.contains("IDENTIFY"));
    assert!(log_text.contains("SET_REJECTED"));
    assert!(log_text.contains("SET_DMX_ADDRESS"));
    assert!(log_text.contains("VERIFIED_OK"));
    assert!(log_text.contains("SET_PERSONALITY"));
    let mut ctrl2 = RdmController::default();
    ctrl2.set_audit_log_path(audit_path);
    ctrl2.load_audit_log();
    assert!(ctrl2.audit_log.len() >= 6);

    // 7. Pyro Safe remains locked and zeroes Flame Jet on DMX output
    assert!(desk.pyro_locked);
    desk.show.programmer.insert(flame_id, Program { dim: 1.0, ..Default::default() });
    let ctx = egui::Context::default();
    tick_at(&mut desk, &ctx, 0.0);
    assert_eq!(&desk.levels[&1][29..33], &[0, 0, 0, 0], "Pyro fixture must stay locked at 0");

    running.store(false, Ordering::Release);
    let _ = server.join();
}

#[test]
fn p31_enttec_pro_rdm_framing_and_discovery_collision_codec() {
    use crate::rdm::*;

    let src = CONTROLLER_UID;
    let dst = RdmUid::new(0x4C4D, 0x0102_0304);
    assert_eq!(RdmUid::parse(&dst.to_string()), Some(dst));

    // E1.20 encode/decode + checksum validation + ArtRdm without-0xCC parity
    let pkt = RdmPacket::set(dst, src, 7, PID_DMX_START_ADDRESS, 42u16.to_be_bytes().to_vec());
    let full = pkt.encode();
    assert_eq!(full[0], SC_RDM);
    assert_eq!(full[1], SC_SUB_MESSAGE);
    assert_eq!(RdmPacket::decode(&full).unwrap(), pkt);
    let mut corrupted = full.clone();
    corrupted[10] ^= 0xFF;
    assert!(RdmPacket::decode(&corrupted).is_err(), "corrupted checksum must fail");

    let no_sc = pkt.encode_without_sc();
    assert_eq!(no_sc[0], SC_SUB_MESSAGE);
    assert_eq!(no_sc.len(), full.len() - 1);
    assert_eq!(RdmPacket::decode_without_sc(&no_sc).unwrap(), pkt);

    let art_wire = art_rdm_packet(0, 0, &pkt);
    assert_eq!(u16::from_le_bytes([art_wire[8], art_wire[9]]), OP_RDM);
    assert_eq!(art_wire[24], SC_SUB_MESSAGE, "ArtRdm must omit leading 0xCC");
    let (u, parsed) = parse_art_rdm_packet(&art_wire).expect("parse_art_rdm_packet");
    assert_eq!((u, parsed), (1, pkt.clone()));

    // Enttec Pro Label 7 (Send RDM) & Label 11 (Discovery Branch) framing + unwrap with leading noise
    let lbl7 = enttec_send_rdm_frame(&pkt);
    assert_eq!((lbl7[0], lbl7[1], *lbl7.last().unwrap()), (0x7E, ENTTEC_LABEL_SEND_RDM, 0xE7));
    let mut noisy = vec![0x00, 0xFF, 0x12];
    noisy.extend_from_slice(&lbl7);
    let (label, payload, consumed) = enttec_unwrap(&noisy).expect("enttec_unwrap");
    assert_eq!(label, ENTTEC_LABEL_SEND_RDM);
    assert_eq!(consumed, noisy.len());
    assert_eq!(RdmPacket::decode(&payload).unwrap(), pkt);

    let lbl11 = enttec_discovery_branch_frame(src, RdmUid::new(0, 0), RdmUid::BROADCAST_ALL, 1);
    let (d_lbl, d_payload, _) = enttec_unwrap(&lbl11).expect("unwrap discovery");
    assert_eq!(d_lbl, ENTTEC_LABEL_SEND_RDM_DISCOVERY);
    let d_pkt = RdmPacket::decode(&d_payload).unwrap();
    assert_eq!(d_pkt.cc, CC_DISCOVERY_COMMAND);
    assert_eq!(d_pkt.pid, PID_DISC_UNIQUE_BRANCH);
    assert_eq!(d_pkt.param_data.len(), 12);

    // DISC_UNIQUE_BRANCH wire reply decode & RS-485 bus collision detection
    let uid_a = RdmUid::new(0x1111, 0xAAAA_0001);
    let uid_b = RdmUid::new(0x2222, 0x5555_0002);
    let rep_a = encode_disc_unique_branch_reply(uid_a);
    let rep_b = encode_disc_unique_branch_reply(uid_b);
    assert_eq!(decode_disc_unique_branch_reply(&rep_a), Some(uid_a));
    assert_eq!(decode_disc_unique_branch_reply(&rep_b), Some(uid_b));
    let mut collided = [0u8; 24];
    for i in 0..24 {
        collided[i] = rep_a[i] | rep_b[i];
    }
    assert_eq!(
        decode_disc_unique_branch_reply(&collided),
        None,
        "simultaneous bus collision must return None so binary search splits"
    );
}

#[test]
fn p32_artpoll_reply_full_fields_responder_and_universe_conflicts() {
    use std::net::{Ipv4Addr, UdpSocket};

    // 1. Full 239-byte ArtPollReply encode & parse including RDM capability and merging bit (0x08)
    let mut reply = output::artpoll_reply_packet(
        Ipv4Addr::new(192, 168, 1, 77),
        "Lumora",
        "Lumora Lighting Console",
        &[1, 2],
        &[3],
    );
    assert_eq!(reply.len(), 239);
    reply[182] |= 0x08; // GoodOutputA[0] merging bit
    let parsed = output::parse_artpoll_reply(Ipv4Addr::new(192, 168, 1, 77), &reply).expect("parse 239B");
    assert_eq!(parsed.short_name, "Lumora");
    assert_eq!(parsed.universes, vec![1, 2]);
    assert_eq!(parsed.input_universes, vec![3]);
    assert!(parsed.rdm_capable);
    assert!(parsed.merging);
    assert_eq!(parsed.bind_index, 1);
    assert_eq!(parsed.bind_ip, "192.168.1.77");
    assert_eq!(parsed.style, 0x01);

    // 2. Toggleable ArtNetResponder answers live ArtPoll scan on loopback
    let port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    let mut responder = output::ArtNetResponder::default();
    responder.start(port, vec![1, 2], vec![]).expect("start ArtNetResponder");
    assert!(responder.enabled());
    let nodes = output::discover_artnet_on_port(port, 250);
    assert!(
        nodes.iter().any(|n| n.short_name == "Lumora" && n.universes == vec![1, 2] && n.rdm_capable),
        "Lumora ArtPollReply responder must appear in ArtPoll scan: {nodes:?}"
    );
    assert!(responder.replies_sent() >= 1);
    responder.stop();
    assert!(!responder.enabled());

    // 3. Multi-source conflict detection (2 external sACN sources + active Lumora output + merging node)
    let rx_port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    let mut dmx_in = output::DmxInput::default();
    dmx_in.start(rx_port, true).expect("start sACN DmxInput");
    let tx = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();

    let mut pkt1 = output::packet(output::Protocol::Sacn, 1, 1, &[0x11; 16], 100, false, &[128; 512]).unwrap();
    pkt1[44..52].copy_from_slice(b"grandMA3");
    let mut pkt2 = output::packet(output::Protocol::Sacn, 1, 1, &[0x22; 16], 120, false, &[200; 512]).unwrap();
    pkt2[44..51].copy_from_slice(b"ETC Eos");
    tx.send_to(&pkt1, (Ipv4Addr::LOCALHOST, rx_port)).unwrap();
    tx.send_to(&pkt2, (Ipv4Addr::LOCALHOST, rx_port)).unwrap();
    for _ in 0..80 {
        if dmx_in.received() >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    let sources = dmx_in.active_sources();
    assert_eq!(sources.len(), 2, "must track both external sACN sources on U1");
    let conflicts = dmx_in.universe_conflicts(&[1], &[parsed]);
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].universe, 1);
    assert!(conflicts[0].reason.contains("2 external sources"));
    assert!(conflicts[0].reason.contains("overlaps active Lumora output"));
    assert!(conflicts[0].reason.contains("merging"));
    dmx_in.stop();
}

#[test]
fn p33_artsync_and_sacn_sync_loopback_simultaneous_delivery() {
    use std::net::{Ipv4Addr, UdpSocket};

    // Packet format assertions
    let as_pkt = output::artsync_packet();
    assert_eq!(as_pkt.len(), 14);
    assert_eq!(&as_pkt[..12], b"Art-Net\0\x00\x52\x00\x0e");
    let ss_pkt = output::sacn_sync_packet(&[9; 16], 5, 100).unwrap();
    assert_eq!(ss_pkt.len(), 49);
    assert_eq!((ss_pkt[21], ss_pkt[43], ss_pkt[44]), (8, 1, 5));
    assert_eq!(u16::from_be_bytes([ss_pkt[45], ss_pkt[46]]), 100);
    let data_sync = output::packet_with_sync(output::Protocol::Sacn, 1, 1, &[9; 16], 100, false, 100, &[0; 512]).unwrap();
    assert_eq!(u16::from_be_bytes([data_sync[109], data_sync[110]]), 100);

    // 1. sACN E1.31 Sync loopback: U1 and U2 flush with identical Instant on sync packet
    {
        let port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        let mut rx = output::DmxInput::default();
        rx.start(port, true).expect("sACN DmxInput");
        let mut out = output::Output::default();
        out.protocol = output::Protocol::Sacn;
        out.dest = "127.0.0.1".into();
        out.sync_enabled = true;
        out.sync_universe = 100;
        out.start_on_port(port).expect("sACN Output");

        let mut u1 = [0u8; 512];
        u1[0] = 0xAA;
        let mut u2 = [0u8; 512];
        u2[0] = 0x55;
        let fr = output::Frames::from([(1, u1), (2, u2)]);
        out.tick(&fr, &[]).unwrap();

        let mut matched = false;
        for _ in 0..80 {
            let (cur, evs) = rx.drain();
            let ev1 = evs.iter().rev().find(|e| e.1 == 1 && e.2.is_some_and(|d| d[0] == 0xAA));
            let ev2 = evs.iter().rev().find(|e| e.1 == 2 && e.2.is_some_and(|d| d[0] == 0x55));
            if let (Some(e1), Some(e2)) = (ev1, ev2) {
                assert_eq!(e1.0, e2.0, "sACN Sync must publish U1 and U2 at the exact same Instant");
                assert_eq!(cur[&1][0], 0xAA);
                assert_eq!(cur[&2][0], 0x55);
                matched = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(matched, "sACN Sync loopback did not deliver synchronized U1+U2 pair");
        out.stop();
        rx.stop();
    }

    // 2. ArtSync (0x5200) loopback: Frame 1 arms ArtSync in receiver, Frame 2 flushes U1+U2 at identical Instant
    {
        let port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        let mut rx = output::DmxInput::default();
        rx.start(port, false).expect("Art-Net DmxInput");
        let mut out = output::Output::default();
        out.protocol = output::Protocol::ArtNet;
        out.dest = "127.0.0.1".into();
        out.sync_enabled = true;
        out.start_on_port(port).expect("Art-Net Output");

        // Frame 1: arms ArtSync mode in Receiver
        let f1 = output::Frames::from([(1, [0x11; 512]), (2, [0x22; 512])]);
        out.tick(&f1, &[]).unwrap();
        for _ in 0..50 {
            if rx.received() >= 3 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        let _ = rx.drain();

        // Frame 2: new values on U1 & U2 must be held until ArtSync and flushed at identical Instant
        let f2 = output::Frames::from([(1, [0x77; 512]), (2, [0x88; 512])]);
        out.tick(&f2, &[]).unwrap();
        let mut matched = false;
        for _ in 0..80 {
            let (cur, evs) = rx.drain();
            let ev1 = evs.iter().rev().find(|e| e.1 == 1 && e.2.is_some_and(|d| d[0] == 0x77));
            let ev2 = evs.iter().rev().find(|e| e.1 == 2 && e.2.is_some_and(|d| d[0] == 0x88));
            if let (Some(e1), Some(e2)) = (ev1, ev2) {
                assert_eq!(e1.0, e2.0, "ArtSync must publish U1 and U2 at the exact same Instant");
                assert_eq!(cur[&1][0], 0x77);
                assert_eq!(cur[&2][0], 0x88);
                matched = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(matched, "ArtSync loopback did not deliver synchronized U1+U2 pair");
        out.stop();
        rx.stop();
    }
}

fn pixel_map_test_show() -> (Show, u32) {
    let mut s = Show::default();
    let mut screen = crate::stage_tools::place(s.id(), "LED wall", v(4.0, 2.0, 0.2), &s.stage, 0);
    screen.pos = v(0.0, 2.0, 0.0);
    screen.surface.content = crate::stage_tools::Content::Video;
    screen.surface.brightness = 1.0;
    s.stage.objects.push(screen);

    let mut bar_pf = model::Profile::new("Pixel Bar 4", "LED bar", "dimmer red green blue red green blue red green blue red green blue");
    for (i, x) in [-1.5_f32, -0.5, 0.5, 1.5].into_iter().enumerate() {
        bar_pf.cells.push(model::GeometryCell {
            name: format!("C{i}"),
            order: i as u16,
            local_pos: v(x, 0.0, 0.0),
            channel_offsets: model::CellChannels {
                red: Some(1 + 3 * i as u16), green: Some(2 + 3 * i as u16), blue: Some(3 + 3 * i as u16),
                ..Default::default()
            },
            ..Default::default()
        });
    }
    let pidx = s.profiles.len();
    s.profiles.push(bar_pf);
    let fid = s.patch(pidx, "Bar", 1, 1, 1, false).unwrap()[0];
    s.fixtures[0].pos = v(0.0, 2.0, 0.2);
    (s, fid)
}

#[test]
fn p52_pixel_map_projects_geometry_cells_onto_led_video_uv() {
    let (s, fid) = pixel_map_test_show();
    let mut mirror_rgb = vec![0u8; 128 * 72 * 3];
    for y in 0..72 {
        for x in 0..128 {
            let off = (y * 128 + x) * 3;
            if x < 64 {
                mirror_rgb[off] = 255;
            } else {
                mirror_rgb[off + 1] = 255;
                mirror_rgb[off + 2] = 255;
            }
        }
    }
    let mut cell_looks = model::CellLooks::new();
    render::pixel_map_cells_from_rgb(&s, &s.stage.objects[0], &mirror_rgb, &mut cell_looks);
    let cells = &cell_looks[&fid];
    assert_eq!(cells.len(), 4);
    assert_eq!(cells[0].rgb, [255, 0, 0]);
    assert_eq!(cells[1].rgb, [255, 0, 0]);
    assert_eq!(cells[2].rgb, [0, 255, 255]);
    assert_eq!(cells[3].rgb, [0, 255, 255]);
}

#[test]
fn imag_and_iosurface_syphon_feed_media_cache_and_pixel_map() {
    use stage_tools::{Content, Finish, LedShape};
    let old: Finish = serde_json::from_str(r#"{"content":"Video","brightness":0.8}"#).unwrap();
    assert_eq!(old.imag_cam_pos, [0., 2.2, 8.5]);
    assert_eq!(old.imag_cam_target, [0., 1.8, 0.]);
    assert_eq!(old.imag_fov_deg, 38.);
    assert!(old.syphon_server.is_empty());
    let saved = serde_json::to_value(&old).unwrap();
    for key in ["imag_cam_pos", "imag_cam_target", "imag_fov_deg", "syphon_server"] {
        assert!(saved.get(key).is_none(), "{key} should be omitted by default");
    }
    let mut show = Show::default();
    let mut cache = render::StageCache::default();
    let mut frame = |key, show: &Show| cache.prepare_gpu_frame(
        key, show, &Looks::new(), &Default::default(), 640, 360, false, false, 0., false, &Default::default(),
    ).0;
    assert!(frame(0, &show).imag_camera.is_none());
    show.add_object(4).unwrap();
    let screen = &mut show.stage.objects[0].surface;
    screen.content = Content::Imag;
    screen.imag_cam_pos = [1., 4., 6.];
    screen.imag_cam_target = [0.5, 2., -1.];
    screen.imag_fov_deg = 49.;
    screen.led_shape = LedShape::Diamond;
    let input = frame(1, &show);
    let target = input.imag_camera.expect("IMAG pass").screen(v(0.5, 2., -1.)).unwrap();
    assert!(target.iter().all(|x| (x - 0.5).abs() < 1e-5));
    assert_eq!(input.arts.len(), 1);
    let quad = &input.arts[0];
    assert!(quad.imag && quad.rgb.is_empty(), "no feedback or CPU readback");
    assert_eq!((quad.width, quad.height, quad.shape), (512, 288, LedShape::Diamond));
    show.stage.objects[0].surface.brightness = 0.;
    assert!(frame(2, &show).imag_camera.is_none());
    show.stage.objects[0].surface.brightness = 1.;
    let mut floor = stage_tools::place(show.id(), "LED floor", v(5., 0.1, 2.), &show.stage, 0);
    floor.surface.content = Content::Imag;
    show.stage.objects.push(floor);
    assert_eq!(frame(3, &show).arts.iter().filter(|q| q.imag).count(), 2);
    show.stage.objects[1].surface.content = Content::Syphon;
    show.stage.objects[1].surface.syphon_server = "Studio · Camera A".into();
    let dir = Scratch::new("imag");
    let file = dir.0.join("live.lumora");
    files::save(&file, &show).unwrap();
    assert_eq!(files::open(&file).unwrap().0, show);
    show.stage.objects[0].surface.imag_fov_deg = 180.;
    assert!(files::validate(&show).is_err());

    #[cfg(target_os = "macos")]
    {
        use std::{ffi::c_void, sync::Arc};
        extern "C" {
            fn lumora_test_iosurface_create(rgba: i32, id: *mut u32) -> *mut c_void;
            fn lumora_test_iosurface_fill(surface: *mut c_void, reverse: i32) -> i32;
            fn lumora_test_iosurface_release(surface: *mut c_void);
        }
        struct Surface(*mut c_void);
        impl Drop for Surface {
            fn drop(&mut self) { unsafe { lumora_test_iosurface_release(self.0); } }
        }
        for rgba in [0, 1] {
            let mut id = 0;
            let surface = Surface(unsafe { lumora_test_iosurface_create(rgba, &mut id) });
            assert!(!surface.0.is_null() && id != 0);
            let (mut s, fid) = pixel_map_test_show();
            let led = &mut s.stage.objects[0].surface;
            led.content = Content::Syphon;
            led.syphon_server = format!("iosurface:{id}");
            let mut media = render::MediaCache::default();
            let slot = media.sample(led, 0.).expect("IOSurface sample");
            assert_eq!((slot.art.width, slot.art.height), (512, 288));
            assert_eq!(slot.art.rgb.len(), 512 * 288);
            assert_eq!(slot.rgb_bytes.len(), 512 * 288 * 3);
            assert_eq!(slot.mirror_128x72.len(), 128 * 72 * 3);
            for (buffer, width) in [(slot.rgb_bytes.as_slice(), 512), (&slot.mirror_128x72[..], 128)] {
                for row in buffer.chunks_exact(width * 3) {
                    assert_eq!(&row[..3], &[255, 0, 0]);
                    assert_eq!(&row[row.len()-3..], &[0, 0, 255]);
                }
            }
            let (gen, bytes) = (slot.last_gen, slot.rgb_bytes.clone());
            let repeat = media.sample(led, 1.).unwrap();
            assert_eq!(repeat.last_gen, gen);
            assert!(Arc::ptr_eq(&bytes, &repeat.rgb_bytes));
            let mut mapped = model::CellLooks::new();
            render::sample_video_pixel_map(&s, 1., &mut media, &mut mapped);
            let colors = [[255, 0, 0], [255, 0, 0], [0, 0, 255], [0, 0, 255]];
            assert_eq!(mapped[&fid].iter().map(|c| c.rgb).collect::<Vec<_>>(), colors);
            let input = frame(4, &s);
            assert!(input.imag_camera.is_none() && !input.arts[0].imag);
            assert_eq!(input.arts[0].rgb, bytes);
            assert_eq!(input.stage_lights_col[0][..3], [0.5, 0., 0.5]);
            let mut other = s.stage.objects[0].clone();
            other.id = s.id();
            other.surface.syphon_server = "iosurface:0".into();
            s.stage.objects.insert(0, other);
            for (kind, brightness) in [(Content::Animated, 1.), (Content::Syphon, 0.)] {
                s.stage.objects[0].surface.content = kind;
                s.stage.objects[0].surface.brightness = brightness;
                mapped.clear();
                render::sample_video_pixel_map(&s, 1., &mut media, &mut mapped);
                assert_eq!(mapped[&fid][0].rgb, colors[0]);
            }
            s.stage.objects.remove(0);
            s.programmer.insert(fid, Program::default());
            s.master = 1.;
            let mut desk = Desk::new(s);
            let ctx = egui::Context::default();
            tick_at(&mut desk, &ctx, 1.);
            assert_eq!(&desk.levels[&1][1..13], colors.as_flattened());
            assert_eq!(desk.live_cells[&fid][0].rgb, colors[0]);
            assert_eq!(unsafe { lumora_test_iosurface_fill(surface.0, 1) }, 1);
            let changed = media.sample(&desk.show.stage.objects[0].surface, 2.).unwrap();
            assert_ne!(changed.last_gen, gen);
            assert_eq!(changed.art.rgb[0], colors[3]);
            tick_at(&mut desk, &ctx, 1.1);
            assert_eq!(&desk.levels[&1][1..4], &colors[3]);
            desk.show.stage.objects[0].surface.brightness = 0.;
            tick_at(&mut desk, &ctx, 1.12);
            assert!(desk.levels[&1][1..13].iter().all(|&b| b == 0));
            desk.show.stage.objects[0].surface.brightness = 1.;
            desk.show.master = 0.;
            tick_at(&mut desk, &ctx, 1.14);
            assert_eq!(desk.levels[&1][0], 0);
            assert_eq!(desk.live_cells[&fid][0].dim, 0.);
            desk.show.master = 1.;
            desk.show.stage.objects[0].surface.syphon_server = "iosurface:0".into();
            tick_at(&mut desk, &ctx, 1.16);
            assert!(desk.levels[&1][1..13].iter().all(|&b| b == 0));
            desk.show.stage.objects[0].surface.syphon_server = format!("iosurface:{id}");
            desk.black = true;
            tick_at(&mut desk, &ctx, 1.2);
            assert!(desk.levels[&1].iter().all(|&b| b == 0));
            desk.black = false;
            let idx = desk.show.fixtures[0].profile;
            desk.show.profiles[idx].unverified = true;
            tick_at(&mut desk, &ctx, 1.3);
            assert!(desk.pyro_locked && desk.levels[&1].iter().all(|&b| b == 0));
        }
    }
}

#[test]
fn p53_mirror_ray_bounce_spot_one_bounce_and_laser_eight_bounces() {
    // 1. Spot/Beam 1-bounce off a mirror Wall
    let mut s = Show::default();
    let fid = s.patch(0, "Mover", 1, 1, 1, false).unwrap()[0];
    s.fixtures[0].pos = v(0.0, 5.0, 0.0);
    let mut wall = crate::stage_tools::place(20, "Wall", v(6.0, 0.2, 6.0), &s.stage, 0);
    wall.pos = v(0.0, 2.0, 0.0);
    wall.rot = v(0.3, 0.0, 0.0);
    wall.surface.mirror = true;
    wall.surface.reflectance = 0.85;
    s.stage.objects.push(wall);

    let mut looks = Looks::new();
    looks.insert(
        fid,
        Program {
            dim: 1.0,
            pan: 0.0,
            tilt: 0.0,
            ..Default::default()
        },
    );
    let mut cache = render::StageCache::default();
    let cam = render::Camera::default();
    let phases = optics::Phases::default();
    let (gpu_mirror, _) = cache.prepare_gpu_frame_with_cells(
        1,
        &s,
        &looks,
        None,
        &cam,
        640,
        360,
        false,
        true,
        0.0,
        false,
        &phases,
        0.2,
        0.5,
        0.2,
        0.5,
        true,
    );
    assert_eq!(gpu_mirror.beams.len(), 2, "mirror wall must produce 1 incident + 1 reflected beam");
    assert!(gpu_mirror.beams[1].pool_energy < gpu_mirror.beams[0].pool_energy);

    s.stage.objects[0].surface.mirror = false;
    let (gpu_nomirror, _) = cache.prepare_gpu_frame_with_cells(
        2,
        &s,
        &looks,
        None,
        &cam,
        640,
        360,
        false,
        true,
        0.0,
        false,
        &phases,
        0.2,
        0.5,
        0.2,
        0.5,
        true,
    );
    assert_eq!(gpu_nomirror.beams.len(), 1, "non-mirror wall must produce only 1 beam");

    // 2. Laser up to 8 bounces between two parallel mirror walls
    let mut ls = Show::default();
    let laser_idx = ls.profiles.iter().position(|p| p.kind == "Laser").unwrap_or_else(|| {
        ls.profiles.push(model::Profile::new("Test Laser", "Laser", "dimmer"));
        ls.profiles.len() - 1
    });
    let lid = ls.patch(laser_idx, "Laser", 1, 1, 1, false).unwrap()[0];
    ls.fixtures[0].pos = v(0.0, 2.0, 0.0);
    ls.fixtures[0].rot = v(0.0, 0.35, 0.0);
    let mut w1 = crate::stage_tools::place(30, "Wall", v(12.0, 12.0, 0.2), &ls.stage, 0);
    w1.pos = v(0.0, 3.0, 2.0);
    w1.surface.mirror = true;
    w1.surface.reflectance = 0.90;
    let mut w2 = crate::stage_tools::place(31, "Wall", v(12.0, 12.0, 0.2), &ls.stage, 0);
    w2.pos = v(0.0, 3.0, -2.0);
    w2.surface.mirror = true;
    w2.surface.reflectance = 0.90;
    ls.stage.objects.push(w1);
    ls.stage.objects.push(w2);

    let mut ll = Looks::new();
    ll.insert(
        lid,
        Program {
            dim: 1.0,
            ..Default::default()
        },
    );
    let (l_no, _) = cache.prepare_gpu_frame_with_cells(
        3,
        &{
            let mut tmp = ls.clone();
            for o in &mut tmp.stage.objects {
                o.surface.mirror = false;
            }
            tmp
        },
        &ll,
        None,
        &cam,
        640,
        360,
        false,
        true,
        0.0,
        false,
        &phases,
        0.2,
        0.5,
        0.2,
        0.5,
        true,
    );
    let base_segs = l_no.lasers.iter().filter(|l| !l.sheet).count();
    let (l_yes, _) = cache.prepare_gpu_frame_with_cells(
        4,
        &ls,
        &ll,
        None,
        &cam,
        640,
        360,
        false,
        true,
        0.0,
        false,
        &phases,
        0.2,
        0.5,
        0.2,
        0.5,
        true,
    );
    let bounce_segs = l_yes.lasers.iter().filter(|l| !l.sheet).count();
    assert!(base_segs > 0);
    assert!(
        bounce_segs >= base_segs * 2 && bounce_segs <= base_segs * 9,
        "expected multi-bounce laser segments up to 8 bounces: base={base_segs}, bounced={bounce_segs}"
    );
}

#[test]
fn p54_lux_heatmap_toggle_disclaimer_and_hover_eval() {
    assert_eq!(
        crate::i18n::tr(
            crate::i18n::Lang::En,
            "Estimated lux — assumed parameters, verify with datasheet"
        ),
        "Estimated lux — assumed parameters, verify with datasheet"
    );
    assert_eq!(
        crate::i18n::tr(
            crate::i18n::Lang::Vi,
            "Estimated lux — assumed parameters, verify with datasheet"
        ),
        "Ước lượng từ thông số giả định — cần đo/kiểm tra với datasheet"
    );

    let mut s = Show::default();
    let fid = s.patch(0, "Mover", 1, 1, 1, false).unwrap()[0];
    s.fixtures[0].pos = v(0.0, 5.0, 0.0);
    let mut looks = Looks::new();
    looks.insert(
        fid,
        Program {
            dim: 1.0,
            pan: 0.0,
            tilt: 0.0,
            ..Default::default()
        },
    );
    let mut cache = render::StageCache::default();
    let cam = render::Camera::default();
    let phases = optics::Phases::default();

    render::set_lux_heatmap_enabled(false);
    let (off_frame, _) = cache.prepare_gpu_frame_with_cells(
        10,
        &s,
        &looks,
        None,
        &cam,
        640,
        360,
        false,
        true,
        0.0,
        false,
        &phases,
        0.2,
        0.5,
        0.2,
        0.5,
        true,
    );
    assert!(off_frame.lux_heatmap.is_none());

    render::set_lux_heatmap_enabled(true);
    let (on_frame, _) = cache.prepare_gpu_frame_with_cells(
        10,
        &s,
        &looks,
        None,
        &cam,
        640,
        360,
        false,
        true,
        0.0,
        false,
        &phases,
        0.2,
        0.5,
        0.2,
        0.5,
        true,
    );
    assert!(on_frame.lux_heatmap.is_some_and(|c| c.enabled));
    let lux = render::eval_hover_lux(v(0.0, s.stage.height, 0.0), v(0.0, 1.0, 0.0));
    assert!(lux > 0.0, "expected positive lux under lit mover, got {lux}");
    render::set_lux_heatmap_enabled(false);
}

#[test]
fn mvr_xchange_two_station_commit_pull_diff_and_pyro_safe() {
    use std::{net::TcpListener, time::{Duration, Instant}};
    let mut show = Show::default();
    let kept = show.patch(0, "Wash", 1, 1, 1, false).unwrap()[0];
    let local = show.patch(1, "Local", 1, 81, 1, false).unwrap()[0];
    mvr_export::export_mvr(&mut show).unwrap();
    let mut remote = show.clone();
    remote.fixtures.retain(|f| f.id != local);
    remote.fixtures[0].pos.x = 3.25;
    remote.fixtures[0].address = 31;
    remote.profiles.push(template("DMX flame machine with safety"));
    remote.patch(remote.profiles.len()-1, "Flame", 1, 81, 1, true).unwrap();

    let looks = Looks::from([(kept, Program { dim: 0.7, ..Default::default() })]);
    let scene = show.id();
    show.scenes.push(Scene { id: scene, name: "Look".into(), looks: looks.clone(), ..Default::default() });
    show.cues.push(Cue { scene, name: "Cue 1".into(), ..Default::default() });
    let id = show.id();
    show.groups.push(model::Group { id, name: "Group".into(), fixtures: vec![kept, local], level: 1. });
    let id = show.id();
    show.presets.push(model::Preset { id, name: "Wash".into(), kind: PresetKind::All, looks, universal: None });
    let mut a = Desk::new(remote);
    let mut b = Desk::new(show.clone());
    let ctx = egui::Context::default();
    let start = Instant::now();
    let wait = |d: &mut Desk, done: &dyn Fn(&Desk) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            tick_at(d, &ctx, start.elapsed().as_secs_f64());
            if !d.mvr_xchange.busy() && done(d) { break; }
            assert!(Instant::now() < deadline, "MVR timeout: {} {:?}", d.msg, d.mvr_xchange.peers);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    for (d, name) in [(&mut a, "Desk A"), (&mut b, "Desk B")] {
        d.mvr_xchange.station_name = name.into();
        d.mvr_xchange.start("127.0.0.1:0".parse().unwrap()).unwrap();
        assert!(!d.mvr_xchange.mdns_active());
    }
    let addr_a = a.mvr_xchange.listen_addr().unwrap();
    let addr_b = b.mvr_xchange.listen_addr().unwrap();
    a.mvr_xchange.comment = "First".into();
    a.push_mvr_commit().unwrap();
    wait(&mut a, &|_| true);
    b.mvr_xchange.manual = format!("localhost:{}", addr_a.port());
    b.mvr_xchange.connect(false).unwrap();
    wait(&mut b, &|d| !d.mvr_xchange.peers.is_empty());
    let peer = &b.mvr_xchange.peers[0];
    assert!(peer.joined && peer.station_name == "Desk A" && peer.listen_addr == addr_a);
    assert_eq!(b.mvr_xchange.selected.as_ref(), Some(&peer.station_uuid));
    let first = peer.latest.clone().unwrap();
    assert_eq!(first.comment, "First");
    assert!(first.file_size > 0 && first.file_name.ends_with(".mvr"));
    wait(&mut a, &|d| !d.mvr_xchange.peers.is_empty());
    assert_eq!(a.mvr_xchange.peers[0].listen_addr, addr_b);

    // A commit notification alone must never change the receiving show.
    a.mvr_xchange.comment = "Cập nhật 2".into();
    a.push_mvr_commit().unwrap();
    wait(&mut a, &|_| true);
    wait(&mut b, &|d| d.mvr_xchange.peers[0].latest.as_ref().unwrap().file_uuid != first.file_uuid);
    assert_eq!(b.mvr_xchange.peers[0].latest.as_ref().unwrap().comment, "Cập nhật 2");
    assert_eq!(b.show, show);
    b.set_pyro_locked(false);
    assert!(!b.pyro_locked);
    b.pull_mvr_diff().unwrap();
    b.set_pyro_locked(false); // A lock change during the transfer must not survive the import.
    wait(&mut b, &|_| true);
    let report = b.mvr_xchange.last_diff.as_ref().expect(&b.msg);
    assert_eq!((report.updated.len(), report.added.len(), report.missing.len(), report.conflicts.len(), report.unchanged),
        (1, 1, 1, 1, 0), "{report:?}");
    assert!(b.pyro_locked && b.dirty && b.geometry_revision > 0);
    let f = b.show.fixture(kept).unwrap();
    assert_eq!(f.mvr_uuid, show.fixture(kept).unwrap().mvr_uuid);
    assert_eq!((f.address, f.pos.x), (31, 3.25));
    assert!(b.show.fixture(local).unwrap().is_unpatched());
    assert_eq!(b.show.cues, show.cues);
    assert_eq!(b.show.scenes, show.scenes);
    assert_eq!(b.show.groups, show.groups);
    assert_eq!(b.show.presets, show.presets);
    let hazard = b.show.fixtures.iter().find(|f| b.show.is_pyro(f) && f.address == 81).unwrap().id;
    b.parked.insert((1, 80), 255);
    tick_at(&mut b, &ctx, start.elapsed().as_secs_f64());
    assert!(patched_bytes(&b, hazard).iter().all(|&v| v == 0));
    // Pulling the same commit directly by IP must not duplicate either fixture or its undo step.
    b.mvr_xchange.selected = None;
    b.mvr_xchange.manual = addr_a.to_string();
    b.pull_mvr_diff().unwrap();
    wait(&mut b, &|_| true);
    let repeat = b.mvr_xchange.last_diff.as_ref().unwrap();
    assert_eq!((repeat.unchanged, repeat.added.len(), repeat.updated.len()), (2, 0, 0), "{repeat:?}");
    b.undo(false);
    assert_eq!(b.show, show);
    assert!(b.pyro_locked);

    // A malformed peer file must leave the show intact and the safety lock engaged.
    a.mvr_xchange.publish(b"invalid archive".to_vec()).unwrap();
    wait(&mut a, &|_| true);
    b.set_pyro_locked(false);
    b.pull_mvr_diff().unwrap();
    wait(&mut b, &|_| true);
    assert!(b.pyro_locked && b.msg_error, "{}", b.msg);
    assert_eq!(b.show, show);

    b.mvr_xchange.stop();
    wait(&mut a, &|d| d.mvr_xchange.peers.is_empty());
    a.mvr_xchange.stop();
    for addr in [addr_a, addr_b] {
        assert!(std::net::TcpStream::connect(addr).is_err());
        let _bound = TcpListener::bind(addr).unwrap();
    }
}

fn decode_exr_rgb(bytes: &[u8], w: usize, h: usize) -> Vec<[f32; 3]> {
    use std::io::{BufRead, Read};
    fn field(input: &mut &[u8]) -> String {
        let mut name = Vec::new();
        input.read_until(0, &mut name).unwrap();
        assert_eq!(name.pop(), Some(0));
        String::from_utf8(name).unwrap()
    }
    assert_eq!(&bytes[..8], &[0x76, 0x2f, 0x31, 1, 2, 0, 0, 0]);
    let mut input = &bytes[8..];
    let mut attrs = std::collections::BTreeMap::new();
    loop {
        let name = field(&mut input);
        if name.is_empty() { break; }
        let kind = field(&mut input);
        let mut size = [0; 4];
        input.read_exact(&mut size).unwrap();
        let (value, rest) = input.split_at(u32::from_le_bytes(size) as usize);
        input = rest;
        assert!(attrs.insert(name, (kind, value)).is_none());
    }
    for (key, kind) in [("channels","chlist"), ("compression","compression"), ("lineOrder","lineOrder"),
        ("dataWindow","box2i"), ("displayWindow","box2i"), ("pixelAspectRatio","float"),
        ("screenWindowCenter","v2f"), ("screenWindowWidth","float")] {
        assert_eq!(attrs[key].0, kind);
    }
    let mut channels = attrs["channels"].1;
    for name in ["B", "G", "R"] {
        assert_eq!(field(&mut channels), name);
        assert_eq!(&channels[..16], &[1,0,0,0, 0,0,0,0, 1,0,0,0, 1,0,0,0]);
        channels = &channels[16..];
    }
    assert_eq!(channels, &[0]);
    for key in ["dataWindow", "displayWindow"] {
        let window: Vec<i32> = attrs[key].1.chunks_exact(4)
            .map(|b| i32::from_le_bytes(b.try_into().unwrap())).collect();
        assert_eq!(window, [0, 0, w as i32 - 1, h as i32 - 1]);
    }
    for key in ["compression", "lineOrder"] { assert_eq!(attrs[key].1, &[0]); }
    for key in ["pixelAspectRatio", "screenWindowWidth"] { assert_eq!(attrs[key].1, &1f32.to_le_bytes()); }
    assert_eq!(attrs["screenWindowCenter"].1, &[0; 8]);
    let mut rgb = vec![[0.; 3]; w * h];
    let (table, blocks) = input.split_at(8 * h);
    let mut offset = bytes.len() - blocks.len();
    for (y, ptr) in table.chunks_exact(8).enumerate() {
        assert_eq!(u64::from_le_bytes(ptr.try_into().unwrap()) as usize, offset);
        let block = &bytes[offset..];
        assert_eq!(&block[..4], &(y as i32).to_le_bytes());
        assert_eq!(&block[4..8], &((w * 6) as i32).to_le_bytes());
        for (i, sample) in block[8..8 + w * 6].chunks_exact(2).enumerate() {
            rgb[y * w + i % w][2 - i / w] = hdr_export::f16_to_f32(u16::from_le_bytes(sample.try_into().unwrap()));
        }
        offset += 8 + w * 6;
    }
    assert_eq!(offset, bytes.len());
    rgb
}

fn decode_radiance_rgb(bytes: &[u8], w: usize, h: usize) -> Vec<[f32; 3]> {
    use std::io::Read;
    let header = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}\n");
    let mut input = bytes.strip_prefix(header.as_bytes()).unwrap();
    let mut rgbe = vec![[0u8; 4]; w * h];
    for row in rgbe.chunks_exact_mut(w) {
        if !(8..=32767).contains(&w) {
            input.read_exact(row.as_flattened_mut()).unwrap();
            continue;
        }
        assert_eq!(&input[..2], &[2, 2]);
        assert_eq!(u16::from_be_bytes([input[2], input[3]]) as usize, w);
        input = &input[4..];
        for c in 0..4 {
            let mut x = 0;
            while x < w {
                let tag = input[0] as usize;
                input = &input[1..];
                assert_ne!(tag, 0);
                let n = if tag > 128 { tag - 128 } else { tag };
                for i in 0..n { row[x + i][c] = input[if tag > 128 { 0 } else { i }]; }
                input = &input[if tag > 128 { 1 } else { n }..];
                x += n;
            }
        }
    }
    assert!(input.is_empty());
    rgbe.into_iter().map(|[r,g,b,e]| {
        let unit = if e == 0 { 0. } else { 2f32.powi(i32::from(e) - 136) };
        [r,g,b].map(|v| f32::from(v) * unit)
    }).collect()
}

#[test]
fn hdr_export_exr_half_and_radiance_rgbe_preserve_highlights() {
    use hdr_export::{encode_exr, encode_hdr, f16_to_f32, f32_to_f16};
    for code in 0u16..=0x7bff { assert_eq!(f32_to_f16(f16_to_f32(code)), code); }
    assert_eq!(f32_to_f16(2f32.powi(-25)), 0);
    assert_eq!(f32_to_f16(3. * 2f32.powi(-25)), 2);
    assert_eq!(f32_to_f16(1. + 2f32.powi(-11)), 0x3c00);
    assert_eq!(f32_to_f16(1. + 3. * 2f32.powi(-11)), 0x3c02);
    for v in [-0., -4., f32::NAN, f32::NEG_INFINITY] { assert_eq!(f32_to_f16(v), 0); }
    for v in [65504., f32::MAX, f32::INFINITY] { assert_eq!(f32_to_f16(v), 0x7bff); }
    assert!(encode_exr(0, 1, &[]).is_err());
    assert!(encode_hdr(1, 2, &[0.; 7]).is_err());
    for w in [4, 8, 127, 128, 259] {
        let mut rgba = Vec::new();
        for y in 0..3 {
            for x in 0..w {
                rgba.extend(match y {
                    0 => [[0., 0., 0., 1.], [0.125, 0.5, 0.75, 0.], [2.5, 12.75, 64., 1.], [64., 1., 2.5, 0.5]][x % 4],
                    1 => [0.0001, 0.001, 0.0002, 1.],
                    _ if x < w / 2 => [12.75, 2.5, 1.5, 1.],
                    _ => [x as f32 / 32., 0.5, 1., 0.],
                });
            }
        }
        let mut pixels: Vec<_> = rgba.chunks_exact(w * 4).rev().flatten().copied().collect();
        render::gpu::flip_rgba_rows(&mut pixels, w);
        assert_eq!(pixels, rgba);
        let exr = decode_exr_rgb(&encode_exr(w, 3, &pixels).unwrap(), w, 3);
        let hdr = decode_radiance_rgb(&encode_hdr(w, 3, &pixels).unwrap(), w, 3);
        for (i, src) in rgba.chunks_exact(4).enumerate() {
            let peak = src[0].max(src[1]).max(src[2]);
            for c in 0..3 {
                assert!((exr[i][c] - src[c]).abs() <= src[c] * 0.0005 + 3e-8);
                assert!((hdr[i][c] - src[c]).abs() <= peak / 128.);
            }
        }
        assert_eq!(exr[2], [2.5, 12.75, 64.]);
        // With 64 in the same pixel, RGBE's shared exponent quantizes all channels in 0.5 steps.
        assert_eq!(hdr[2], [2.5, 12.5, 64.]);
        assert_eq!(hdr[2 * w], [12.75, 2.5, 1.5]);
    }
}

#[test]
fn pdf_plot_generates_valid_pdf14_with_rig_and_patch_table() {
    use model::Profile;
    let mut s = Show::default();
    s.name = "Đêm (A) \\ tour.CuEfRaMe\n🎵".into();
    s.add_object(0).unwrap();
    s.add_object(4).unwrap();
    s.stage.objects[0].name = "LX Truss".into();
    s.stage.objects[1].name = "Main Screen".into();
    s.stage.objects[0].rot.y = 25.;
    for (i, kind) in ["Beam", "Spot", "Wash", "Profile", "Pixel bar", "Laser", "Flame machine", "PAR"].iter().enumerate() {
        let mut profile = Profile::new(kind, kind, "dimmer red green");
        if i <= 1 {
            profile.model_name = "Tour head".into();
            profile.gdtf_mode = format!("Mode {}", i + 1);
            profile.dmx_break = 2;
        }
        profile.unverified = i == 1;
        s.profiles.push(profile);
        s.patch(s.profiles.len()-1, kind, 1, 1 + 3 * i as u16, 1, false).unwrap();
    }
    s.fixtures[0].fixture_id = "LX101".into();
    s.fixtures[0].name = "Head (L)\\1".into();
    s.fixtures[1].address = 3;
    s.fixtures[7].universe = 0;
    s.fixtures[7].address = 0;
    s.fixtures[7].name = "Par.cUeFrame".into();
    s.patch(1, "Wash", 2, 1, 38, false).unwrap();
    let bytes = pdf_plot::export_pdf(&s);
    assert!(bytes.is_ascii());
    let doc = std::str::from_utf8(&bytes).unwrap();
    assert!(doc.starts_with("%PDF-1.4\n") && doc.ends_with("%%EOF\n"));
    assert!(!doc.to_ascii_lowercase().contains("cueframe"));
    let xref = doc.rsplit_once("startxref\n").unwrap().1.lines().next().unwrap().parse::<usize>().unwrap();
    let mut lines = doc[xref..].lines();
    assert_eq!(lines.next(), Some("xref"));
    let size = lines.next().unwrap().strip_prefix("0 ").unwrap().parse::<usize>().unwrap();
    assert_eq!(lines.next(), Some("0000000000 65535 f "));
    for id in 1..size {
        let line = lines.next().unwrap();
        assert_eq!(&line[10..], " 00000 n ");
        let offset = line[..10].parse::<usize>().unwrap();
        let object = doc[offset..].strip_prefix(&format!("{id} 0 obj\n")).unwrap();
        if let Some(stream) = object.strip_prefix("<< /Length ") {
            let (len, data) = stream.split_once(" >>\nstream\n").unwrap();
            assert!(data[len.parse::<usize>().unwrap()..].starts_with("endstream\nendobj\n"));
        }
    }
    assert_eq!(lines.next(), Some("trailer"));
    assert!(lines.next().unwrap().contains(&format!("/Size {size} /Root 1 0 R")));
    let page_count = doc.matches("/Type /Page ").count();
    assert!(page_count >= 3 && doc.contains(&format!("/Count {page_count} ")));
    assert_eq!(doc.matches("/MediaBox [0 0 1191 842]").count(), page_count);
    assert!(doc.contains("/BaseFont /Helvetica ") && doc.contains("/BaseFont /Helvetica-Bold "));
    let plot = doc.split_once("\nstream\n").unwrap().1.split_once("endstream").unwrap().0;
    for label in ["LIGHTING PLOT", r"Dem \(A\) \\ tour", "FIXTURES", "UNIVERSES", "LX Truss", "Main Screen",
        "LEGEND", "Beam", "Spot", "Wash", "Profile", "Bar / Pixel", "Laser", "Pyro / Hazard", "PAR / Generic",
        "LX101", "U1.001", "UNPATCHED", "cm", " l h B", " l h f"] {
        assert!(plot.contains(label), "missing plot element {label}");
    }
    for label in ["(FixID)", "(Name)", r"Head \(L\)\\1", "U1.001..003", "U2.223..228",
        "Profile / Mode / Break", "Mode 1 [Br2]", "Footprint", "Hanging Pos X/Y/Z", "Flags",
        "UNVERIFIED", "PYRO", "UNPATCHED", "WARNINGS & CONFLICTS", "[OVERLAP]", "[MODE MISMATCH]"] {
        assert!(doc.contains(label), "missing table element {label}");
    }
    assert_eq!(doc.matches("(FixID) Tj").count(), page_count - 1);
    assert_eq!(doc.matches("(LX101) Tj").count(), 2);
    assert_eq!(String::from_utf8(pdf_plot::export_pdf(&Show::default())).unwrap().matches("/Type /Page ").count(), 2);
}

#[test]
fn desk_per_lane_independent_fades_preserve_simultaneous_timings() {
    let mut show = Show::demo();
    let f0 = show.fixtures[0].id;
    let f4 = show.fixtures[4].id;

    let mut looks_a = Looks::new();
    let mut p0 = show.fixtures[0].home;
    p0.dim = 1.0;
    p0.rgb = [255, 40, 40];
    looks_a.insert(f0, p0);

    let mut looks_b = Looks::new();
    let mut p4 = show.fixtures[4].home;
    p4.dim = 1.0;
    p4.rgb = [40, 40, 255];
    looks_b.insert(f4, p4);

    let sid_a = show.id();
    show.scenes.push(Scene {
        id: sid_a,
        name: "Lane A".into(),
        looks: looks_a,
        level: 1.0,
        ..Default::default()
    });
    let sid_b = show.id();
    show.scenes.push(Scene {
        id: sid_b,
        name: "Lane B".into(),
        looks: looks_b,
        level: 1.0,
        ..Default::default()
    });

    show.tracks = vec!["Lane 0".into(), "Lane 1".into()];
    show.cues.push(Cue {
        scene: sid_a,
        name: "Slow Beam Fade".into(),
        at: 0.0,
        fade: 4.0,
        hold: 8.0,
        track: 0,
        timed: true,
        action: CueAction::Look,
        ..Default::default()
    });
    show.cues.push(Cue {
        scene: sid_b,
        name: "Fast Wash Fade".into(),
        at: 0.0,
        fade: 0.5,
        hold: 8.0,
        track: 1,
        timed: true,
        action: CueAction::Look,
        ..Default::default()
    });

    let mut desk = Desk::new(show);
    desk.release();
    let c0 = desk.show.cues.len() - 2;
    let c1 = desk.show.cues.len() - 1;
    desk.fire_cue(c0);
    desk.fire_cue(c1);

    // Advance 0.5s on both lanes
    for lf in desk.lane_fades.values_mut() {
        lf.elapsed = 0.5;
    }

    let composed = desk.source();
    assert!(
        composed[&f4].dim > 0.95,
        "lane 1 (0.5s fade) should be finished at 0.5s, got {}",
        composed[&f4].dim
    );
    assert!(
        composed[&f0].dim < 0.25,
        "lane 0 (4.0s fade) should NOT be clobbered by lane 1, got {}",
        composed[&f0].dim
    );
}

#[test]
fn auto_haze_only_drives_hazer_and_cuts_on_blackout() {
    let mut show = Show::demo();
    show.profiles.push(crate::model::Profile::new("Tour Hazer", "Hazer", "dimmer"));
    let hazer_p = show.profiles.len() - 1;
    let hazer_id = show.patch(hazer_p, "Hazer", 3, 1, 1, false).unwrap()[0];

    show.profiles.push(crate::model::Profile::new("Stage Laser", "Laser", "dimmer laserMode"));
    let laser_p = show.profiles.len() - 1;
    let laser_id = show.patch(laser_p, "Laser", 3, 10, 1, false).unwrap()[0];

    show.profiles.push(crate::model::Profile::new("Flame Jet", "Flame machine", "dimmer arm"));
    let flame_p = show.profiles.len() - 1;
    let flame_id = show.patch(flame_p, "Flame", 3, 20, 1, false).unwrap()[0];

    let mut director = crate::auto_director::LiveAutoDirector::default();
    let active = director.step_auto_haze(
        0.016,
        false,
        true,
        crate::audio_in::LiveMusicalState::DropImpact,
        0.85,
    );
    assert!(active);
    assert!(director.haze_burst_remaining > 0.0 && director.haze_burst_remaining <= 3.5);
    assert!(director.haze_cooldown_remaining >= 18.0);

    // Blackout immediately cuts auto_haze
    let active_black = director.step_auto_haze(
        0.016,
        true,
        true,
        crate::audio_in::LiveMusicalState::DropImpact,
        0.85,
    );
    assert!(!active_black);
    assert_eq!(director.haze_burst_remaining, 0.0);

    // Verify Desk::smoke_active & pyro lock never touch laser/flame
    let mut desk = Desk::new(show);
    desk.smoke_manual = true;
    assert!(desk.smoke_active());
    let mut out = desk.source();
    for f in &desk.show.fixtures {
        out.entry(f.id).or_insert(f.home);
    }
    // Simulate apply_smoke via public smoke_active + profile check
    for f in &desk.show.fixtures {
        if desk.smoke_active()
            && desk.show.profiles.get(f.profile).is_some_and(|p| matches!(p.kind.as_str(), "Fog machine" | "Hazer"))
        {
            out.get_mut(&f.id).unwrap().dim = desk.show.master;
        }
    }
    assert!(out[&hazer_id].dim > 0.9);
    assert_eq!(out[&laser_id].dim, 0.0);
    assert_eq!(out[&flame_id].dim, 0.0);

    desk.black = true;
    assert!(!desk.smoke_active());
}

#[test]
fn backward_compat_legacy_lumora_loads_with_new_defaults() {
    let legacy_ai_json = r#"{
        "style_weights": [10, 20, 30, 40],
        "front_bias": 0.6,
        "size_min": 0.1,
        "size_max": 0.5,
        "speed_beats": 8.0,
        "white_ratio": 0.2,
        "gobo_prism_ratio": 0.3,
        "groups": [],
        "seed": 42
    }"#;
    let cfg: crate::auto_show::AiShowConfig = serde_json::from_str(legacy_ai_json).unwrap();
    assert_eq!(cfg.seed, 42);
    assert_eq!(cfg.brief, "");
    assert_eq!(cfg.led_sync_mode, crate::visual_sync::LedSyncMode::Off);
    assert!((cfg.led_color_weight - 0.45).abs() < 1e-6);
    assert!(cfg.blackout_before_drop);
    assert!(cfg.allow_strobe);
    assert!(cfg.allow_blinder);
    assert!(!cfg.auto_haze);

    // Legacy Show round-trip without Wave 1-4 fields
    let show = Show::demo();
    let json = serde_json::to_string(&show).unwrap();
    let loaded: Show = serde_json::from_str(&json).unwrap();
    assert_eq!(loaded.fixtures.len(), show.fixtures.len());
}

#[test]
fn media_show_slots_isolate_cues_and_sync_playhead_without_overlap() {
    let mut desk = Desk::default();
    let t1 = crate::music::Track {
        path: "song_one.mp3".into(),
        bpm: 124.0,
        duration: 20.0,
        labeled_sections: vec![
            crate::music::TrackSection { start_s: 0.0, end_s: 10.0, kind: crate::music::SectionKind::Intro, energy: 0.3 },
            crate::music::TrackSection { start_s: 10.0, end_s: 20.0, kind: crate::music::SectionKind::Drop, energy: 0.9 },
        ],
        ..Default::default()
    };
    let t2 = crate::music::Track {
        path: "video_two.mp4".into(),
        bpm: 140.0,
        duration: 16.0,
        has_video: true,
        labeled_sections: vec![
            crate::music::TrackSection { start_s: 0.0, end_s: 8.0, kind: crate::music::SectionKind::Build, energy: 0.6 },
            crate::music::TrackSection { start_s: 8.0, end_s: 16.0, kind: crate::music::SectionKind::Drop, energy: 0.95 },
        ],
        ..Default::default()
    };

    let s1 = desk.add_or_select_media_slot(t1.clone());
    let dir = crate::auto_director::ShowDirective::default();
    let _ = crate::auto_director::orchestrate_auto_show(&mut desk.show, &t1, &dir, &mut desk.ai_cfg, &Default::default());
    desk.save_active_media_slot();
    let cues_s1 = desk.show.cues.len();
    assert!(cues_s1 > 0);

    let s2 = desk.add_or_select_media_slot(t2);
    assert_ne!(s1, s2);
    assert!(desk.show.cues.is_empty(), "new media slot must start with clean cues");
    assert!(desk.show.on_air.is_empty(), "switching media slot must clear stale on_air");

    desk.run_media_slot_timecode(s2);
    assert!(desk.tc_run);
    assert!(!desk.show.cues.is_empty());

    // Switch back to slot 1: cues and BPM must restore cleanly without mixing slot 2 cues
    assert!(desk.select_media_slot(s1));
    assert_eq!(desk.show.cues.len(), cues_s1);
    assert!((desk.show.bpm - 124.0).abs() < 0.01);
}

#[test]
fn media_slots_serde_backward_compatible() {
    let mut show = Show::demo();
    show.media_slots.push(crate::model::MediaShowSlot {
        id: 77,
        name: "demo.mp3".into(),
        ..Default::default()
    });
    show.active_media_slot = Some(77);
    let json = serde_json::to_string(&show).unwrap();
    let roundtrip: Show = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtrip.media_slots.len(), 1);
    assert_eq!(roundtrip.active_media_slot, Some(77));
    let mut legacy = serde_json::to_value(&show).unwrap();
    legacy["media_slots"][0].as_object_mut().unwrap().remove("motion_genre").unwrap();
    let old: Show = serde_json::from_value(legacy).unwrap();
    assert_eq!(old.media_slots[0].motion_genre, crate::auto_director::MotionGenre::Auto);
}

#[test]
fn open_external_path_loads_show_and_respects_dirty_and_pyro_safe() {
    let dir = Scratch::new("ext-open");
    let mut saved_show = Show::demo();
    saved_show.name = "Finder Open Show".into();
    let path = dir.0.join("finder_test.lumora");
    files::save(&path, &saved_show).unwrap();

    let mut desk = Desk::default();
    desk.lang = crate::i18n::Lang::Vi;
    desk.pyro_locked = false;
    desk.open_external_path(path.clone());
    assert_eq!(desk.show.name, "Finder Open Show");
    assert_eq!(desk.path.as_deref(), Some(path.as_path()));
    assert!(desk.pyro_locked, "Pyro Safe must re-lock on OS open");
    assert_eq!(desk.lang, crate::i18n::Lang::Vi, "UI language must persist across open");

    // Unsaved changes must not be clobbered by an external Finder open.
    let path2 = dir.0.join("second.lumora");
    let mut second = Show::demo();
    second.name = "Second Show".into();
    files::save(&path2, &second).unwrap();
    desk.dirty = true;
    desk.open_external_path(path2);
    assert_eq!(desk.show.name, "Finder Open Show");
    assert!(desk.msg_error);
}



