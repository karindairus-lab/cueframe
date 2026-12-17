mod brand;
mod i18n;
mod model;
mod concert;
mod legacy;
mod playback;
mod stage_tools;
mod rig_topology;
mod catalog;
mod client;
mod music;
mod audio_in;
mod ltc;
mod visual_sync;
mod auto_show;
mod auto_director;
mod remote;
mod osc;
mod qr;
mod midi;
mod render;
mod optics;
mod output;
mod rdm;
mod dmx_decode;
mod physics;
mod files;
mod zip_io;
mod xml_io;
mod interchange;
mod gdtf_export;
mod hdr_export;
mod pdf_plot;
mod mvr_export;
mod mvr_xchange;
mod style;
mod ui_kit;
mod mode;
mod desk;
mod fixture_editor;
mod workspace;
mod layout_view;
mod shell;
mod position_pad;
mod position_presets;
mod console;
mod venue_rig;
mod favorites;
mod offscreen;
mod rehearsal;
#[cfg(target_os="macos")]
mod movie;
use desk::{Desk,save_image};
use eframe::egui::{self,ViewportCommand};
use std::{path::PathBuf,sync::{Arc,Mutex}};

#[cfg(target_os="macos")]
mod macos_open {
    use std::ffi::{CStr, OsStr, c_char};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::Mutex;

    static WAKE_CTX: Mutex<Option<eframe::egui::Context>> = Mutex::new(None);

    unsafe extern "C" {
        fn lumora_macos_install_open_handler(wake_fn: extern "C" fn());
        fn lumora_macos_take_open_path() -> *mut c_char;
        fn lumora_macos_free_cstr(s: *mut c_char);
    }

    extern "C" fn wake_ui() {
        if let Ok(guard) = WAKE_CTX.lock() {
            if let Some(ctx) = guard.as_ref() {
                ctx.request_repaint();
            }
        }
    }

    pub fn install() {
        unsafe { lumora_macos_install_open_handler(wake_ui); }
    }

    pub fn set_ctx(ctx: eframe::egui::Context) {
        if let Ok(mut guard) = WAKE_CTX.lock() {
            *guard = Some(ctx);
        }
    }

    pub fn drain(desk: &mut crate::desk::Desk) {
        loop {
            let ptr = unsafe { lumora_macos_take_open_path() };
            if ptr.is_null() {
                break;
            }
            let bytes = unsafe { CStr::from_ptr(ptr).to_bytes().to_vec() };
            unsafe { lumora_macos_free_cstr(ptr); }
            let path = PathBuf::from(OsStr::from_bytes(&bytes));
            desk.open_external_path(path);
        }
    }
}

struct Window{desk:Desk,shot:Option<PathBuf>,frames:u32,result:Arc<Mutex<Option<Result<(),String>>>>}
impl eframe::App for Window{
    fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
        #[cfg(target_os="macos")]
        macos_open::drain(&mut self.desk);
        self.desk.ui(ctx);
        if let Some(path)=&self.shot{
            self.frames+=1;
            if let Some(img)=ctx.input(|i|i.events.iter().find_map(|e|match e{egui::Event::Screenshot{image,..}=>Some(image.clone()),_=>None})){
                let result=save_image(path,&img);*self.result.lock().unwrap()=Some(result);self.desk.allow_close=true;ctx.send_viewport_cmd(ViewportCommand::Close);return
            }
            if self.frames>=120 && (self.frames-120)%30==0{ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));}
            ctx.request_repaint();
        }
    }
}
static SELECT:std::sync::OnceLock<String>=std::sync::OnceLock::new();
static LIBRARY:std::sync::OnceLock<String>=std::sync::OnceLock::new();
static SCENE_ARG:std::sync::OnceLock<String>=std::sync::OnceLock::new();
fn run(shot:Option<PathBuf>,show:Option<PathBuf>,tab:Option<String>,size:[usize;2])->Result<(),String>{
    let checked=shot.is_some();let result=Arc::new(Mutex::new(None));let shared=result.clone();
    let mut view=egui::ViewportBuilder::default().with_title("Lumora").with_inner_size(size.map(|n|n as f32)).with_min_inner_size([640.,460.]).with_icon(brand::window_icon());
    if checked{view=view.with_active(false);
        #[cfg(target_os="windows")]
        {view=view.with_window_level(egui::WindowLevel::AlwaysOnBottom);}
    }
    let mut opts=eframe::NativeOptions{viewport:view,vsync:!checked,persist_window:false,..Default::default()};
    #[cfg(target_os="macos")]
    if checked{opts.event_loop_builder=Some(Box::new(|builder|{use winit::platform::macos::EventLoopBuilderExtMacOS;builder.with_activate_ignoring_other_apps(false);}));}
    let mut desk=Desk::default();
    if let Some(path)=show{desk=Desk::open_document(&path)?;}
    if let Some(name)=tab{match mode::screen_from_name(&name){Some(screen)=>desk.go_to(screen),None=>return Err(format!("Unknown tab {name}"))}}
    if let Some(name)=SELECT.get(){match desk.show.fixtures.iter().find(|f|f.name.eq_ignore_ascii_case(name)){Some(f)=>{desk.sel=[f.id].into_iter().collect();desk.inspector=0},None=>return Err(format!("No fixture named {name}"))}}
    if let Some(scene_q)=SCENE_ARG.get(){
        let sid=if let Ok(n)=scene_q.parse::<usize>(){desk.show.scenes.get(n.saturating_sub(1)).map(|s|s.id)}
            else{let ql=scene_q.to_ascii_lowercase();desk.show.scenes.iter().find(|s|s.name.eq_ignore_ascii_case(scene_q)||s.name.to_ascii_lowercase().contains(&ql)).map(|s|s.id)};
        if let Some(id)=sid{desk.switch_scene(id,true,Some(0.));}else{return Err(format!("Unknown scene {scene_q}"))}
    }
    if let Some(query)=LIBRARY.get(){let lib=catalog::Catalog::installed()?;
        let hits=lib.search(query,None,None);if let Some(&i)=hits.first(){desk.library_pick=Some(i);desk.library_modes=lib.modes(i)?;desk.library_mode=Some(desk.library_modes.len()-1);}
        desk.library_query=query.clone();desk.library=Some(lib);desk.library_open=true;}
    if let Some(path)=shot.as_deref(){if offscreen::no_display(){eprintln!("No display is available; drawing the same egui workspace offscreen.");return offscreen::capture(path,desk,size)}}
    #[cfg(target_os="macos")]
    macos_open::install();
    eframe::run_native("Lumora",opts,Box::new(move|cc|{
        style::setup(&cc.egui_ctx);
        if let Some(gl)=&cc.gl{desk.init_gpu(gl.clone());}
        #[cfg(target_os="macos")]
        {
            macos_open::set_ctx(cc.egui_ctx.clone());
            macos_open::install();
            macos_open::drain(&mut desk);
        }
        Ok(Box::new(Window{desk,shot,frames:0,result:shared}))
    })).map_err(|e|e.to_string())?;
    if checked{return result.lock().unwrap().take().unwrap_or_else(||Err("The window closed before the picture was available.".into()))}
    Ok(())
}
/// Reads `WxH` for `--size`, raised to the 640×460 minimum window.
fn parse_size(s:&str)->Option<[usize;2]>{let (w,h)=s.trim().split_once(['x','X'])?;Some([w.trim().parse::<usize>().ok()?.max(640),h.trim().parse::<usize>().ok()?.max(460)])}
fn main(){
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--export-acceptance-pack")) {
        let Some(dir) = args.next().filter(|d| !d.is_empty() && !d.to_string_lossy().starts_with("--") && args.next().is_none()) else {
            eprintln!("Usage: lumora --export-acceptance-pack <out_dir>");
            std::process::exit(2);
        };
        let dir = PathBuf::from(dir);
        match files::export_acceptance_pack(&dir) {
            Ok(paths) => {
                println!("Wrote {} acceptance files to {}", paths.len(), files::public_label(&dir.to_string_lossy()));
                for path in paths {
                    println!("  {}", path.file_name().unwrap_or_default().to_string_lossy());
                }
            }
            Err(e) => {
                eprintln!("Acceptance export failed for {}: {}", files::public_label(&dir.to_string_lossy()), files::public_label(&e));
                std::process::exit(1);
            }
        }
        return;
    }
    #[cfg(target_os="macos")]
    if matches!(std::env::args_os().nth(1).as_deref().and_then(|v|v.to_str()),Some("--render"|"--render-hdr"|"--benchmark"|"--stress"|"--profile-passes"|"--record-dmx"|"--trace")){
        if let Err(e)=movie::run(){eprintln!("{e}");std::process::exit(1);}
        return
    }
    let mut args=std::env::args_os().skip(1);let mut shot=None;let mut show=None;let mut tab=None;let mut icon=None;let mut icon_small=None;let mut size=[1240,790];
    while let Some(a)=args.next(){if a=="--screenshot"{shot=args.next().map(PathBuf::from);if shot.is_none(){eprintln!("Choose a PNG destination.");std::process::exit(2)}}else if a=="--icon"{icon=args.next().map(PathBuf::from);if icon.is_none(){eprintln!("Choose a PNG destination.");std::process::exit(2)}}else if a=="--icon-small"{icon_small=args.next().map(PathBuf::from);if icon_small.is_none(){eprintln!("Choose a PNG destination.");std::process::exit(2)}}else if a=="--size"{size=match args.next().and_then(|t|parse_size(&t.to_string_lossy())){Some(s)=>s,None=>{eprintln!("Give the window size as WxH, for example 1240x790.");std::process::exit(2)}}}else if a=="--tab"{tab=args.next().map(|t|t.to_string_lossy().into_owned());}else if a=="--library"{let _=LIBRARY.set(args.next().map(|t|t.to_string_lossy().into_owned()).unwrap_or_default());}else if a=="--select"{let _=SELECT.set(args.next().map(|t|t.to_string_lossy().into_owned()).unwrap_or_default());}else if a=="--scene"{let _=SCENE_ARG.set(args.next().map(|t|t.to_string_lossy().into_owned()).unwrap_or_default());}else if a.to_string_lossy().starts_with("-psn_"){}else{show=Some(PathBuf::from(a));}}
    // `--icon-small` draws the two-beam mark that the packager uses for the 16 and 32 px icon sizes.
    let done=if icon.is_some()||icon_small.is_some(){
        icon.map_or(Ok(()),|path|brand::app_icon_png(&path,false)).and_then(|()|icon_small.map_or(Ok(()),|path|brand::app_icon_png(&path,true)))
    }else{run(shot,show,tab,size)};
    if let Err(e)=done{eprintln!("{e}");std::process::exit(1)}
}

#[cfg(test)]
mod checks;
#[cfg(test)]
mod ui_checks;
