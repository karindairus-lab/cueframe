include!("../src/main.rs");

#[test]
#[ignore = "timing comparison on the same machine"]
fn stage_frame_timing() {
    use std::time::Instant;
    let mut desk = Desk::new(model::Show::demo());
    let ctx = egui::Context::default();
    desk.live = desk.source();
    let fixture = desk.show.fixtures[0].id;
    let pan = desk.live[&fixture].pan;
    for orbit in [false, true] {
        let mut times = Vec::new();
        for frame in 0..56 {
            desk.time = frame as f32 / 40.;
            desk.live.get_mut(&fixture).unwrap().pan = pan + 4. * desk.time.sin();
            if orbit { desk.camera.orbit(0.6, 0.); }
            let start = Instant::now();
            desk.texture(&ctx, 960, 600);
            let _ = ctx.tex_manager().write().take_delta();
            if frame >= 8 { times.push(start.elapsed().as_secs_f64() * 1000.); }
        }
        times.sort_by(f64::total_cmp);
        println!("24 fixtures, 960x600, orbit={orbit}, {} frames, median {:.2} ms, p95 {:.2} ms",
                 times.len(), times[times.len()/2], times[times.len()*95/100]);
        assert!(desk.stage_frame.is_some());
    }
}

#[test]
#[ignore = "timing comparison on the same machine"]
fn heavy_cue_frame_timing() {
    use std::time::Instant;
    let mut show = model::Show::demo();
    let templates = crate::optics::templates();
    let beam_p = templates.iter().map(|p| &p.1).find(|p| p.name.starts_with("Moving beam 7R")).unwrap().clone();
    show.profiles.push(beam_p);
    let beam_idx = show.profiles.len() - 1;
    let mut fx_indices = Vec::new();
    for name in ["RGB animation laser", "DMX fog machine", "CO2 jet", "DMX confetti", "Cold spark", "DMX flame machine (1"] {
        let p = templates.iter().map(|p| &p.1).find(|p| p.name.starts_with(name)).unwrap().clone();
        show.profiles.push(p);
        fx_indices.push(show.profiles.len() - 1);
    }
    let extra_beams = show.patch(beam_idx, "Heavy Beam", 3, 1, 12, false).unwrap();
    let extra_washes = show.patch(0, "Heavy Wash", 4, 1, 12, false).unwrap();
    for (i, id) in extra_beams.iter().enumerate() {
        let f = show.fixtures.iter_mut().find(|f| f.id == *id).unwrap();
        f.pos = model::v(-5.5 + i as f32 * 1.0, 6.2, -1.5);
        f.home = model::Program { rgb: [80, 200, 255], dim: 0.9, gobo: 66, prism: 200, prism_rays: Some(8), prism_rot: 140, gobo_rot: 180, frost: 60, ..Default::default() };
    }
    for (i, id) in extra_washes.iter().enumerate() {
        let f = show.fixtures.iter_mut().find(|f| f.id == *id).unwrap();
        f.pos = model::v(-5.5 + i as f32 * 1.0, 6.2, 1.5);
        f.home = model::Program { rgb: [240, 80, 220], dim: 0.85, fx: 1, beats: 4.0, size: 0.4, ..Default::default() };
    }
    for (n, idx) in fx_indices.into_iter().enumerate() {
        let id = show.patch(idx, "FX", 9, 1 + n as u16 * 16, 1, true).unwrap()[0];
        let f = show.fixtures.iter_mut().find(|f| f.id == id).unwrap();
        f.pos = model::v(-5.0 + n as f32 * 2.0, show.stage.height + 0.15, 1.0);
        f.home.dim = 1.0;
    }
    let audience_idx = model::OBJECTS.iter().position(|o| o.0 == "Audience").unwrap();
    let aud_id = show.add_object(audience_idx).unwrap();
    show.stage.objects.iter_mut().find(|o| o.id == aud_id).unwrap().surface.audience = 200;

    let mut desk = Desk::new(show);
    let ctx = egui::Context::default();
    for orbit in [false, true] {
        let mut times = Vec::new();
        for frame in 0..48 {
            desk.time = frame as f32 / 40.;
            desk.beat = desk.time * 2.;
            desk.live = desk.show.fixtures.iter().enumerate().map(|(i, f)| {
                let mut p = f.home;
                p.dim = 0.85;
                p.pan += 12. * (desk.time * 2. + i as f32 * 0.3).sin();
                (f.id, p)
            }).collect();
            for (id, p) in &desk.live {
                let pf = &desk.show.profiles[desk.show.fixture(*id).unwrap().profile];
                let o = crate::optics::optics(pf, p);
                desk.phases.entry(*id).or_default().advance(o, 0.025, true);
            }
            desk.spinning = true;
            if orbit { desk.camera.orbit(0.6, 0.); }
            let start = Instant::now();
            desk.texture_with_options(&ctx, 960, 600, orbit);
            let _ = ctx.tex_manager().write().take_delta();
            if frame >= 8 { times.push(start.elapsed().as_secs_f64() * 1000.); }
        }
        times.sort_by(f64::total_cmp);
        println!("HEAVY CUE ({} fixtures, 8-facet gobo prisms + 200 audience + 6 FX), 960x600, orbit={orbit}, {} frames, median {:.2} ms, p95 {:.2} ms",
                 desk.show.fixtures.len(), times.len(), times[times.len()/2], times[times.len()*95/100]);
        assert!(desk.stage_frame.is_some());
    }
}

#[test]
#[ignore = "requires the reference Untitled.json and click.wav in LUMORA_REVIEW"]
fn review_saved_show() {
    use std::{fs, path::Path, time::{Duration,Instant}};
    let scratch=PathBuf::from(std::env::var_os("LUMORA_REVIEW").unwrap());
    let images=Path::new(env!("CARGO_MANIFEST_DIR")).join("../checks/show-comparison");
    fs::create_dir_all(&images).unwrap();
    let input=scratch.join("Untitled.json");
    let original=fs::read(&input).unwrap();
    let mut d=Desk::default();
    d.do_file(desk::FileAction::Open,input.clone()).unwrap();
    assert!(d.dirty && d.import_report && d.path.is_none());
    assert_eq!((d.show.fixtures.len(),d.show.groups.len(),d.show.scenes.len()),(16,2,3));
    assert_eq!((d.show.stage.width,d.show.stage.depth,d.show.stage.objects.len()),(18.,14.,6));
    assert_eq!(d.show.stage.objects.iter().filter(|o|o.kind=="Audience").map(|o|o.surface.audience as usize).sum::<usize>(),200);
    let speakers:Vec<_>=d.show.stage.objects.iter().filter(|o|o.kind=="Line array").map(|o|(o.surface.modules,o.surface.splay)).collect();
    assert_eq!(speakers,[(8,3.),(8,3.)]);let led=d.show.stage.objects.iter().find_map(|o|o.surface.led).unwrap();
    assert_eq!((led.cols,led.rows),(29,15));
    assert_eq!(led.resolution(),[3718,1923]);
    println!("Matched saved stage: 18 x 14 m, 16 fixtures, 2 fixture groups, 3 scenes and 6 objects. Two 100-person audience blocks. Both K1 arrays: 8 cabinets, 3 degrees. LED: 29 x 15 cabinets.");
    println!("Import report: {:?}",d.import_notes);
    d.import_report=false;
    let output=checks::Scratch::new("session");
    let saved=output.0.join("Untitled.lumora");d.do_file(desk::FileAction::Save,saved.clone()).unwrap();
    assert_eq!(d.path.as_ref(),Some(&saved));
    assert!(Desk::open_document(&saved).unwrap().show==d.show,"Saved and reopened shows must match");
    assert_eq!(fs::read(&input).unwrap(),original);
    println!("Saved a Lumora copy, reopened it and compared the complete show. The imported JSON is byte-identical.");
    d=Desk::open_document(&saved).unwrap();d.sel.clear();
    offscreen::capture(&images.join("live.png"),d,[1920,1018]).unwrap();
    let mut stage=Desk::open_document(&saved).unwrap();stage.sel.clear();stage.go_to(mode::Screen::Stage);stage.tool=1;stage.inspector=1;
    offscreen::capture(&images.join("stage.png"),stage,[1920,1018]).unwrap();
    let mut d=Desk::open_document(&saved).unwrap();
    let ctx=egui::Context::default();
    style::setup(&ctx);
    let press=|key|egui::Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::NONE};
    let frame=|d:&mut Desk,time,events|{
        let window=egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1240.,790.));
        let _=ctx.run(egui::RawInput{screen_rect:Some(window),time:Some(time),events,focused:true,..Default::default()},|ctx|d.ui(ctx));
    };
    frame(&mut d,0.,vec![]);
    let idle=d.levels.clone();
    frame(&mut d,0.1,vec![press(egui::Key::Num3)]);
    frame(&mut d,0.35,vec![]);
    assert_eq!(d.show.on_air,[d.show.scenes[2].id]);
    assert_ne!(idle,d.levels);
    frame(&mut d,0.4,vec![press(egui::Key::Space)]);
    assert!(d.black && d.live.values().all(|p|p.dim==0.));
    for f in &d.show.fixtures{
        let dimmer=d.show.profiles[f.profile].channels.iter().position(|c|c=="dimmer").unwrap();
        assert_eq!(d.levels[&f.universe][usize::from(f.address)-1+dimmer],0);
    }
    println!("The Live shortcut started the saved chase. Blackout set all 16 patched dimmers to zero in the output monitor.");
    d.do_file(desk::FileAction::Music,scratch.join("click.wav")).unwrap();
    let deadline=Instant::now()+Duration::from_secs(30);
    while d.track_job.is_some() && Instant::now()<deadline {
        let _=ctx.run(egui::RawInput::default(),|ctx|d.tick(ctx));
        std::thread::sleep(Duration::from_millis(10));
    }
    let track=d.show.music.as_ref().expect("Audio import should finish");let times=track.assign(&[None;4],false,2,false);
    println!("Decoded 20 s click WAV: {:.6} BPM, first {:.6} s, two-bar cues {times:?}.",track.bpm,track.first);
    assert!((track.bpm-119.999047).abs()<0.02);
    assert_eq!(times,[Some(2.),Some(6.),Some(10.),Some(14.)]);
    files::save(&saved,&d.show).unwrap();assert_eq!(Desk::open_document(&saved).unwrap().show.music,d.show.music);
}

#[test]
#[ignore = "requires access to the local Art-Net and sACN UDP ports"]
fn review_network_on_loopback() {
    use std::{net::UdpSocket,time::Duration};
    for (protocol,port) in [(output::Protocol::ArtNet,6454),(output::Protocol::Sacn,5568)] {
        let listener=UdpSocket::bind(("127.0.0.1",port)).expect("Loopback receiver must bind to verify packet delivery");
        listener.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut sender=output::Output::default();sender.protocol=protocol;sender.dest="127.0.0.1".into();sender.start().unwrap();
        let mut frames=output::Frames::new();frames.insert(2,[73;512]);sender.tick(&frames,&[]).unwrap();
        let mut data=[0;1024];let size=listener.recv(&mut data).unwrap();sender.stop();
        let offset=if protocol==output::Protocol::ArtNet{18}else{126};assert_eq!(&data[offset..size],&[73;512]);println!("{protocol:?} loopback: received {size} bytes, all 512 levels match.");
    }
}
