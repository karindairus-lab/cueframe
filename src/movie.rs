//! Isolated replay: no Desk::tick, network output, autosave or audio devices.
use crate::{
    desk::Desk,
    physics::HZ,
    render::gpu::{flip_rgba_rows, Exposure, GpuStage, PassTimings, GPU_PASS_COUNT, GPU_PASS_NAMES},
};
use eframe::glow::{self, HasContext};
use std::{
    ffi::{c_char, c_void, CString},
    fs,
    path::PathBuf,
    sync::Arc,
    time::Instant,
};

extern "C" {
    fn lumora_gl_open(w: i32, h: i32) -> *mut c_void;
    fn lumora_gl_proc(s: *const c_char) -> *const c_void;
    fn lumora_gl_close(ctx: *mut c_void);
    fn lumora_begin_realtime_activity() -> *mut c_void;
    fn lumora_end_realtime_activity(token: *mut c_void);
    fn lumora_movie_start(path: *const c_char, w: i32, h: i32) -> *mut c_void;
    fn lumora_movie_frame(m: *mut c_void, data: *const u8, frame: i32, fps: i32) -> i32;
    fn lumora_movie_close(m: *mut c_void, count: i32, fps: i32) -> i32;
}
struct RealtimeActivity(*mut c_void);
impl RealtimeActivity {
    fn begin() -> Self {
        Self(unsafe { lumora_begin_realtime_activity() })
    }
}
impl Drop for RealtimeActivity {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { lumora_end_realtime_activity(self.0) };
            self.0 = std::ptr::null_mut();
        }
    }
}
const BENCH_RING: usize = 3;
struct BenchRing {
    gl: Arc<glow::Context>,
    queries: Option<[glow::Query; BENCH_RING]>,
    fences: [Option<glow::Fence>; BENCH_RING],
    used: [bool; BENCH_RING],
    slot: usize,
}
impl BenchRing {
    fn new(gl: Arc<glow::Context>) -> Result<Self, String> {
        let timer_ok =
            gl.version().major >= 4 || gl.supported_extensions().contains("GL_ARB_timer_query");
        let queries = if timer_ok {
            let mut qs = [None; BENCH_RING];
            for q in &mut qs {
                *q = Some(unsafe { gl.create_query()? });
            }
            Some(qs.map(Option::unwrap))
        } else {
            None
        };
        Ok(Self {
            gl,
            queries,
            fences: [None; BENCH_RING],
            used: [false; BENCH_RING],
            slot: 0,
        })
    }
    unsafe fn harvest_slot(&mut self, slot: usize, wait_fence: bool, gpu_ms: &mut Vec<f64>) {
        if !self.used[slot] {
            return;
        }
        self.used[slot] = false;
        if let Some(fence) = self.fences[slot].take() {
            if wait_fence {
                loop {
                    let status = self.gl.client_wait_sync(
                        fence,
                        glow::SYNC_FLUSH_COMMANDS_BIT,
                        100_000_000,
                    );
                    if status == glow::ALREADY_SIGNALED
                        || status == glow::CONDITION_SATISFIED
                        || status == glow::WAIT_FAILED
                    {
                        break;
                    }
                }
            }
            self.gl.delete_sync(fence);
        }
        if let Some(qs) = &self.queries {
            let ns = self.gl.get_query_parameter_u32(qs[slot], glow::QUERY_RESULT);
            gpu_ms.push(ns as f64 / 1e6);
        }
    }
    unsafe fn prepare_slot(&mut self, gpu_ms: &mut Vec<f64>) {
        let s = self.slot;
        self.harvest_slot(s, true, gpu_ms);
    }
    unsafe fn begin_gpu(&self) {
        if let Some(qs) = &self.queries {
            self.gl.begin_query(glow::TIME_ELAPSED, qs[self.slot]);
        }
    }
    unsafe fn end_gpu_and_flush(&mut self) {
        if self.queries.is_some() {
            self.gl.end_query(glow::TIME_ELAPSED);
        }
        if let Some(old) = self.fences[self.slot].take() {
            self.gl.delete_sync(old);
        }
        self.fences[self.slot] = self
            .gl
            .fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0)
            .ok();
        self.used[self.slot] = true;
        self.gl.flush();
        self.slot = (self.slot + 1) % BENCH_RING;
    }
    unsafe fn finish_all(&mut self, gpu_ms: &mut Vec<f64>) {
        self.gl.finish();
        for step in 0..BENCH_RING {
            let s = (self.slot + step) % BENCH_RING;
            self.harvest_slot(s, false, gpu_ms);
        }
    }
}
impl Drop for BenchRing {
    fn drop(&mut self) {
        unsafe {
            for f in &mut self.fences {
                if let Some(fence) = f.take() {
                    self.gl.delete_sync(fence);
                }
            }
            if let Some(qs) = self.queries.take() {
                for q in qs {
                    self.gl.delete_query(q);
                }
            }
        }
    }
}
struct Context(*mut c_void);
impl Drop for Context {
    fn drop(&mut self) {
        unsafe { lumora_gl_close(self.0) }
    }
}
struct Writer(*mut c_void);
impl Drop for Writer {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                lumora_movie_close(self.0, 0, 1);
            }
        }
    }
}

fn number(args: &[String], i: usize, default: u32, min: u32, max: u32) -> Result<u32, String> {
    let n = args
        .get(i)
        .map_or(Ok(default), |s| s.parse::<u32>())
        .map_err(|_| "Expected a whole number")?;
    if !(min..=max).contains(&n) {
        return Err(format!("Expected {min}..{max}"));
    }
    Ok(n)
}
use crate::output::{DmxInput, Frames};
use std::io::{self, BufReader, BufWriter, Read, Write};
const MAGIC: &[u8; 8] = b"LUMDMX01";

fn record(args: &[String]) -> Result<(), String> {
    if !(5..=7).contains(&args.len()) {
        return Err("--record-dmx SHOW NEW_LOG seconds artnet|sacn [IPv4 sync_universe]".into());
    }
    let length = std::time::Duration::from_secs(number(args, 3, 10, 1, 14400)? as u64);
    let sacn = match args[4].as_str() {
        "artnet" => false,
        "sacn" => true,
        _ => return Err("Expected artnet or sacn".into()),
    };
    let d = Desk::open_document(std::path::Path::new(&args[1]))?;
    let patch = d
        .show
        .fixtures
        .iter()
        .map(|f| f.universe)
        .collect::<std::collections::BTreeSet<_>>();
    let mut input = DmxInput::default();
    if let Some(ip) = args.get(5) {
        input.interface = ip.clone();
    }
    input.sync_universe = number(args, 6, 0, 0, 63999)? as u16;
    let start = Instant::now();
    input
        .listen(if sacn { 5568 } else { 6454 }, sacn, patch.clone())
        .map_err(|e| e.to_string())?;
    let mut write = || -> io::Result<usize> {
        let mut out = BufWriter::new(fs::File::create_new(&args[2])?);
        out.write_all(MAGIC)?;
        let mut count = 0;
        loop {
            let done = start.elapsed() >= length;
            let (_, events) = input.drain();
            if input.dropped != 0 {
                return Err(io::Error::other("DMX recording queue overflow"));
            }
            for (at, u, data) in events {
                if !patch.contains(&u) || at.duration_since(start) > length {
                    continue;
                }
                out.write_all(&(at.duration_since(start).as_micros() as u64).to_le_bytes())?;
                out.write_all(&u.to_le_bytes())?;
                out.write_all(&[data.is_some() as u8])?;
                if let Some(b) = data {
                    out.write_all(&b)?;
                }
                count += 1;
            }
            if done {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        out.write_all(&u64::MAX.to_le_bytes())?;
        out.flush()?;
        Ok(count)
    };
    let count = (write)().map_err(|e| e.to_string())?;
    if count == 0 {
        return Err("No patched DMX events captured".into());
    }
    println!("{count} DMX changes ({})", args[4]);
    Ok(())
}

struct Replay<R> {
    reader: R,
    next: u64,
    frames: Frames,
}
impl<R: Read> Replay<R> {
    fn open(mut reader: R) -> io::Result<Self> {
        let mut magic = [0; 8];
        reader.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(io::Error::other("Invalid DMX log"));
        }
        let mut at = [0; 8];
        reader.read_exact(&mut at)?;
        Ok(Self {
            reader,
            next: u64::from_le_bytes(at),
            frames: Frames::new(),
        })
    }
    fn at(&mut self, tick: u64) -> io::Result<&Frames> {
        while self.next <= tick * 1_000_000 / HZ as u64 {
            let mut header = [0; 3];
            self.reader.read_exact(&mut header)?;
            let u = u16::from_le_bytes([header[0], header[1]]);
            if !(1..=63999).contains(&u) {
                return Err(io::Error::other("Invalid DMX universe"));
            }
            match header[2] {
                0 => {
                    self.frames.remove(&u);
                }
                1 => {
                    let mut frame = [0; 512];
                    self.reader.read_exact(&mut frame)?;
                    self.frames.insert(u, frame);
                }
                _ => return Err(io::Error::other("Invalid DMX event")),
            }
            let mut at = [0; 8];
            self.reader.read_exact(&mut at)?;
            let t = u64::from_le_bytes(at);
            if t < self.next {
                return Err(io::Error::other("Non-monotonic log"));
            }
            self.next = t;
        }
        Ok(&self.frames)
    }
}

#[test]
fn replay_respects_time_loss_and_truncation() {
    let mut bytes = MAGIC.to_vec();
    bytes.extend(10000u64.to_le_bytes());
    bytes.extend([1, 0, 1]);
    bytes.extend([42; 512]);
    bytes.extend(20000u64.to_le_bytes());
    bytes.extend([1, 0, 0]);
    bytes.extend(u64::MAX.to_le_bytes());
    let mut replay = Replay::open(&bytes[..]).unwrap();
    assert!(replay.at(2).unwrap().is_empty());
    assert_eq!(replay.at(3).unwrap()[&1][0], 42);
    assert!(replay.at(5).unwrap().is_empty());
    assert!(Replay::open(&bytes[..100]).unwrap().at(3).is_err());
}

pub fn run() -> Result<(), String> {
    render(std::env::args().skip(1).collect(), None)
}
pub fn export(
    show: crate::model::Show,
    camera: crate::render::Camera,
    path: PathBuf,
    settings: [u32; 3],
) -> Result<(), String> {
    let [seconds, fps, samples] = settings;
    let name = path
        .into_os_string()
        .into_string()
        .map_err(|_| "Invalid movie path")?;
    let mut d = Desk::new(show);
    d.camera = camera;
    render(
        vec![
            "--render".into(),
            String::new(),
            name,
            seconds.to_string(),
            fps.to_string(),
            "1920".into(),
            "1080".into(),
            samples.to_string(),
        ],
        Some(d),
    )
}
// The replay clock stays monotonic even when two camera samples share one motor tick.
fn camera_bin<R:Read>(
    d:&mut Desk, timeline:&mut crate::rehearsal::Timeline, log:&mut Option<Replay<R>>,
    next:&mut u64, begin:f64,end:f64
)->Result<(crate::model::Looks,crate::optics::Phases,f32),String>{
    let mut looks=crate::model::Looks::new();
    let mut phases=crate::optics::Phases::new();
    let mut haze=0.;
    let mid=(begin+end)*0.5;
    for index in begin.floor() as u64..end.ceil() as u64 {
        while *next<=index{
            let frames=log.as_mut().map(|l|l.at(*next)).transpose().map_err(|e|e.to_string())?;
            timeline.step(d,*next,frames);
            *next+=1;
        }
        let a=(begin-index as f64).max(0.);
        let b=(end-index as f64).min(1.);
        let weight=((b-a)/(end-begin)) as f32;
        let center=index==mid.floor() as u64;
        if center{phases.clone_from(&d.phases);haze=d.show.stage.haze;}
        for f in &d.show.fixtures{
            let mut p=d.live[&f.id];
            d.physics.camera_sample(&d.show.profiles[f.profile],f.id,&mut p,a,b);
            let sum=looks.entry(f.id).or_insert(crate::model::Program{dim:0.,..p});
            let flux=p.dim*weight;
            let total=sum.dim+flux;
            // Use the light-weighted unwrapped position. Closed periods cannot smear a flash.
            if total>0.{
                p.pan=sum.pan+(p.pan-sum.pan)*flux/total;
                p.tilt=sum.tilt+(p.tilt-sum.tilt)*flux/total;
            }
            if center && flux>0. || sum.dim==0.{*sum=p;}
            sum.pan=p.pan;
            sum.tilt=p.tilt;
            sum.dim=total;
        }
    }
    Ok((looks,phases,haze))
}

fn open_context(w: i32, h: i32) -> Result<(Context, Arc<glow::Context>), String> {
    let raw = unsafe { lumora_gl_open(w, h) };
    if raw.is_null() {
        return Err("No accelerated CGL context available.".into());
    }
    let context = Context(raw);
    let gl = Arc::new(unsafe {
        glow::Context::from_loader_function(|sym| {
            // glow 0.16 selects the EXT spelling when query buffers are absent on macOS.
            let core=if sym=="glGetQueryObjectuivEXT" {"glGetQueryObjectuiv"}else{sym};
            let name = CString::new(core).unwrap();
            lumora_gl_proc(name.as_ptr())
        })
    });
    eprintln!("{} · {w} × {h}", unsafe {
        gl.get_parameter_string(glow::RENDERER)
    });
    Ok((context, gl))
}

fn render_hdr(args: &[String]) -> Result<(), String> {
    if args.len() != 6 {
        return Err("Usage: --render-hdr SHOW OUT.exr|OUT.hdr time_s width height".into());
    }
    let path = PathBuf::from(&args[2]);
    if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("exr") || x.eq_ignore_ascii_case("hdr")) {
        return Err("Choose an .exr or .hdr file.".into());
    }
    if path.try_exists().map_err(|e| e.to_string())? {
        return Err("Destination already exists. Choose a new file.".into());
    }
    let time = args[3].parse::<f64>().ok().filter(|t| (0.0..=14400.0).contains(t))
        .ok_or("Expected a time between 0 and 14400 seconds.")?;
    let w = number(args, 4, 0, 1, 4096)? as usize;
    let h = number(args, 5, 0, 1, 4096)? as usize;
    let mut d = Desk::open_document(std::path::Path::new(&args[1]))?;
    d.grid = false;
    let mut timeline = crate::rehearsal::Timeline::new(&d, true);
    for tick in 0..=(time * HZ).floor() as u64 {
        timeline.step(&mut d, tick, None);
    }
    d.time = time as f32;
    if d.show.stage.objects.iter().any(|o| o.surface.video_sync_playhead) {
        let mut media = crate::render::MediaCache::default();
        let mut analyzer = crate::visual_sync::VisualAnalyzer::new();
        let _ = crate::render::sample_active_led_visual(
            &d.show,
            d.time,
            Some(d.time),
            None,
            &mut media,
            &mut analyzer,
            Some(&mut d.live_cells),
        );
    }
    let (_context, gl) = open_context(w as i32, h as i32)?;
    let mut stage = GpuStage::new(gl)?;
    let rgba = stage.read_hdr_linear_f32(&d.gpu_frame_for(w, h, false), false)?;
    crate::files::save_hdr(&path, w, h, &rgba)?;
    println!("Linear HDR · {time} s · {w} × {h} · {}", path.display());
    Ok(())
}

fn render(args: Vec<String>, snapshot: Option<Desk>) -> Result<(), String> {
    if args[0] == "--render-hdr" {
        return render_hdr(&args);
    }
    if args[0] == "--trace" {
        return trace(&args);
    }
    if args[0] == "--record-dmx" {
        return record(&args);
    }
    let stress = args[0] == "--stress";
    let profile_passes = args[0] == "--profile-passes";
    let bench = args[0] == "--benchmark" || stress || profile_passes;
    if args.len() < 3 || args.len() > 11 || (bench && args.len() > 8) {
        return Err("Usage: --render SHOW OUT.mov|NEW_FOLDER [seconds fps width height samples shutter_degrees scene DMX_LOG] or --benchmark|--stress|--profile-passes SHOW lights [seconds fps width height quality_0_to_3]".into());
    }
    let seconds = number(&args, 3, 5, 1, 14400)?;
    let fps = number(&args, 4, 25, 1, 120)?;
    let w = number(&args, 5, 1920, 16, 4096)? as i32;
    let h = number(&args, 6, 1080, 16, 4096)? as i32;
    let samples = if bench {
        1
    } else {
        number(&args, 7, 1, 1, 32)? as usize
    };
    let (rw, rh) = if bench && args.len() > 7 {
        crate::render::preview_size(w as usize, h as usize, number(&args, 7, 3, 0, 3)? as usize)
    } else {
        (w as usize, h as usize)
    };
    if bench {
        println!("Internal HDR {rw} × {rh}");
    }
    let shutter = number(&args, 8, 180, 1, 360)?;
    let scene = number(&args, 9, 0, 0, 8192)?;
    if w % 2 != 0 || h % 2 != 0 {
        return Err("Choose even pixel dimensions.".into());
    }
    let mut d = match snapshot {
        Some(d) => d,
        None => Desk::open_document(std::path::Path::new(&args[1]))?,
    };
    d.grid = false;
    let mut replay = args
        .get(10)
        .map(|path| fs::File::open(path).and_then(|f| Replay::open(BufReader::new(f))))
        .transpose()
        .map_err(|e| e.to_string())?;
    let path = PathBuf::from(&args[2]);
    let mov = !bench
        && path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("mov"));
    if bench {
        let n = number(&args, 2, 1, 1, d.show.fixtures.len() as u32)? as usize;
        d.show.fixtures.truncate(n);
        if stress {
            for o in &mut d.show.stage.objects {
                if crate::stage_tools::is_performer_kind(&o.kind) {
                    o.surface.non_occluding = false;
                }
            }
        }
        d.show.on_air.clear();
        d.show.master = 1.;
        for (i, f) in d.show.fixtures.iter().enumerate() {
            let mut p = f.home;
            p.fx = 1;
            p.size = 0.5;
            p.fx_slot = Some(i as f32 / n as f32);
            p.dim = 1.;
            p.strobe = 0.;
            p.rgb = [255; 3];
            if stress {
                p.prism = 190;
                p.prism_rays = Some(5);
                p.prism_rot = 110;
                p.gobo = 28;
                if i % 4 == 0 {
                    p.frost = 255;
                    p.zoom = 1.;
                    p.prism = 0;
                }
            }
            d.show.programmer.insert(f.id, p);
        }
    } else if path.try_exists().map_err(|e| e.to_string())? {
        return Err("Destination already exists. Choose a new file or directory.".into());
    }
    if scene > 0 {
        let id = d
            .show
            .scenes
            .get(scene as usize - 1)
            .ok_or("Unknown scene")?
            .id;
        d.switch_scene(id, true, Some(0.));
    }
    let mut timeline = crate::rehearsal::Timeline::new(&d, !bench && scene == 0);
    let (_context, gl) = open_context(w, h)?;
    let mut stage = GpuStage::new(gl.clone())?;
    let mut exposure = if !bench {
        Some(Exposure::new(gl.clone(), w, h, samples)?)
    } else {
        None
    };
    let mut movie = Writer(std::ptr::null_mut());
    let temp = path.with_extension(format!("{}.partial.mov", std::process::id()));
    if mov {
        let dest = CString::new(temp.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
        movie.0 = unsafe { lumora_movie_start(dest.as_ptr(), w, h) };
        if movie.0.is_null() {
            return Err("Could not start ProRes writer.".into());
        }
    } else if !bench {
        fs::create_dir(&path).map_err(|e| e.to_string())?;
    }
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let mut tick = 0u64;
    let _realtime_activity = if bench {
        Some(RealtimeActivity::begin())
    } else {
        None
    };
    let mut bench_ring = if bench && !profile_passes {
        Some(BenchRing::new(gl.clone())?)
    } else {
        None
    };
    struct CpuSubTimingGuard;
    impl Drop for CpuSubTimingGuard {
        fn drop(&mut self) {
            crate::render::set_cpu_sub_timing(false);
        }
    }
    let _cpu_timing_guard = if profile_passes {
        crate::render::set_cpu_sub_timing(true);
        Some(CpuSubTimingGuard)
    } else {
        None
    };
    let mut pass_timings = if profile_passes {
        Some(PassTimings::new(gl.clone())?)
    } else {
        None
    };
    let mut gpu_ms=vec![];
    let mut times = vec![];
    let mut visible = usize::MAX;
    let total = seconds * fps;
    let mut cpu = vec![];
    let mut draw = vec![];
    let mut tiles = 0usize;
    let mut late_ticks = 0u64;
    let mut shadow_updates = 0usize;
    let epoch = Instant::now();
    let mut sync_media = crate::render::MediaCache::default();
    let mut sync_analyzer = crate::visual_sync::VisualAnalyzer::new();
    for frame in 0..total {
        let start = Instant::now();
        let mut gpu_wait_ms = 0.0f64;
        if let Some(pt) = pass_timings.as_mut() {
            let w0 = Instant::now();
            pt.begin_frame(frame as usize);
            gpu_wait_ms = w0.elapsed().as_secs_f64() * 1000.0;
        } else if let Some(ring) = bench_ring.as_mut() {
            unsafe { ring.prepare_slot(&mut gpu_ms); }
        }
        let cpu_start = Instant::now();
        let mut sim_ticks_ms = 0.0f64;
        let mut prep_total_ms = 0.0f64;
        let mut sub_timings = crate::render::CpuSubTimings::default();
        let mut gl_submit_ms = 0.0f64;
        for sample in 0..samples {
            let start_tick=frame as f64*HZ/fps as f64;
            let width=HZ*shutter as f64/(fps as f64*360.*samples as f64);
            let begin=start_tick+sample as f64*width;
            let end=start_tick+(sample+1) as f64*width;
            let input=if bench {
                let due=(frame+1) as f64/fps as f64;
                let t_sim0 = Instant::now();
                while tick < ((frame+1) as u64*HZ as u64/fps as u64) {
                    timeline.step(&mut d,tick,None);
                    if seconds>=600 && epoch.elapsed().as_secs_f64()>due{late_ticks+=1;}
                    tick+=1;
                }
                sim_ticks_ms += t_sim0.elapsed().as_secs_f64() * 1000.0;
                let t_prep0 = Instant::now();
                let frame_in = d.gpu_frame(rw,rh);
                prep_total_ms += t_prep0.elapsed().as_secs_f64() * 1000.0;
                if profile_passes {
                    sub_timings = crate::render::take_cpu_sub_timing();
                }
                frame_in
            } else {
                let (mut looks,mut phases,mut haze)=camera_bin(&mut d,&mut timeline,&mut replay,&mut tick,begin,end)?;
                std::mem::swap(&mut d.live,&mut looks);
                std::mem::swap(&mut d.phases,&mut phases);
                std::mem::swap(&mut d.show.stage.haze,&mut haze);
                let render_time = ((begin+end)/(2.*HZ)) as f32;
                let time=std::mem::replace(&mut d.time, render_time);
                if d.show.stage.objects.iter().any(|o| o.surface.video_sync_playhead) {
                    let _ = crate::render::sample_active_led_visual(
                        &d.show,
                        render_time,
                        Some(render_time),
                        None,
                        &mut sync_media,
                        &mut sync_analyzer,
                        Some(&mut d.live_cells),
                    );
                }
                let frame=d.gpu_frame_for(rw,rh,false);
                d.time=time;
                d.live=looks;
                d.phases=phases;
                d.show.stage.haze=haze;
                frame
            };
            if let Some(e) = &mut exposure {
                e.sample = sample;
            }
            visible = visible.min(input.beams.len());
            if bench {
                let updates = input.beams.iter().filter(|b| !b.shadow.is_empty()).count();
                tiles = tiles.max(updates);
                shadow_updates += input.beams.iter().filter(|b|b.shadow_updated).count();
                if let Some(ring) = bench_ring.as_ref() {
                    unsafe { ring.begin_gpu(); }
                }
                if !profile_passes {
                    cpu.push(cpu_start.elapsed().as_secs_f64() * 1000.);
                }
            }
            let t_sub0 = Instant::now();
            stage.paint_sample(0, 0, w, h, &input, exposure.as_ref(), pass_timings.as_mut());
            if profile_passes {
                gl_submit_ms += t_sub0.elapsed().as_secs_f64() * 1000.0;
            }
        }
        unsafe {
            if profile_passes {
                let t_end0 = Instant::now();
                if let Some(pt) = pass_timings.as_mut() {
                    pt.end_frame();
                    gl_submit_ms += t_end0.elapsed().as_secs_f64() * 1000.0;
                    let prep_other_ms = (prep_total_ms
                        - sub_timings.led_art_ms
                        - sub_timings.fixtures_tess_ms
                        - sub_timings.raycast_shadow_ms)
                        .max(0.0);
                    let cpu_total_ms = sim_ticks_ms + prep_total_ms + gl_submit_ms;
                    let frame_wall_ms = start.elapsed().as_secs_f64() * 1000.0;
                    pt.gpu_wait_ms.push(gpu_wait_ms);
                    pt.cpu_sim_ticks_ms.push(sim_ticks_ms);
                    pt.cpu_led_art_ms.push(sub_timings.led_art_ms);
                    pt.cpu_fixtures_tess_ms.push(sub_timings.fixtures_tess_ms);
                    pt.cpu_raycast_shadow_ms.push(sub_timings.raycast_shadow_ms);
                    pt.cpu_prep_other_ms.push(prep_other_ms);
                    pt.cpu_gl_submit_ms.push(gl_submit_ms);
                    pt.cpu_total_ms.push(cpu_total_ms);
                    pt.frame_wall_ms.push(frame_wall_ms);
                }
                if frame == 0 || frame + 1 == total || frame % 60 == 0 {
                    let error = gl.get_error();
                    if error != glow::NO_ERROR {
                        return Err(format!("OpenGL error {error:x} at frame {frame}"));
                    }
                }
            } else if let Some(ring) = bench_ring.as_mut() {
                ring.end_gpu_and_flush();
                let ms = start.elapsed().as_secs_f64() * 1000.;
                times.push(ms);
                draw.push((ms - cpu.last().unwrap()).max(0.0));
                if frame == 0 || frame + 1 == total || frame % 60 == 0 {
                    let error = gl.get_error();
                    if error != glow::NO_ERROR {
                        return Err(format!("OpenGL error {error:x} at frame {frame}"));
                    }
                }
            } else {
                gl.read_pixels(
                    0,
                    0,
                    w,
                    h,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut rgba)),
                );
                let error = gl.get_error();
                if error != glow::NO_ERROR {
                    return Err(format!("OpenGL error {error:x} at frame {frame}"));
                }
            }
        }
        if bench && seconds >= 600 {
            let due = std::time::Duration::from_secs_f64((frame + 1) as f64 / fps as f64);
            std::thread::sleep(due.saturating_sub(epoch.elapsed()));
        }
        if !bench {
            flip_rgba_rows(&mut rgba, w as usize);
            if mov {
                if unsafe { lumora_movie_frame(movie.0, rgba.as_ptr(), frame as i32, fps as i32) }
                    == 0
                {
                    return Err(format!("Movie encoding failed at frame {frame}"));
                }
            } else {
                image::save_buffer(
                    path.join(format!("frame-{frame:06}.png")),
                    &rgba,
                    w as u32,
                    h as u32,
                    image::ColorType::Rgba8,
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }
    if mov {
        let writer = std::mem::replace(&mut movie.0, std::ptr::null_mut());
        if unsafe { lumora_movie_close(writer, total as i32, fps as i32) } == 0 {
            return Err("Movie finalization failed.".into());
        }
        fs::hard_link(&temp, &path)
            .map_err(|e| format!("{e}. Output retained at {}", temp.display()))?;
        fs::remove_file(temp).map_err(|e| e.to_string())?;
    }
    if let Some(mut pt) = pass_timings {
        pt.finish();
        let error = unsafe { gl.get_error() };
        if error != glow::NO_ERROR {
            return Err(format!("OpenGL error {error:x} at finish"));
        }
        let elapsed_s = epoch.elapsed().as_secs_f64();
        let budget_ms = 1000.0 / fps as f64;
        let q_arg = number(&args, 7, 3, 0, 3)?;
        println!(
            "PROFILE_PASSES fixtures={} seconds={} fps={} output={}x{} hdr={}x{} quality={} budget_ms={:.3}",
            d.show.fixtures.len(),
            seconds,
            fps,
            w,
            h,
            rw,
            rh,
            q_arg,
            budget_ms
        );
        let over_wall = pt
            .frame_wall_ms
            .iter()
            .filter(|&&ms| ms > budget_ms)
            .count();
        let over_gpu = pt.gpu_sum_ms.iter().filter(|&&ms| ms > budget_ms).count();
        println!(
            "SUMMARY frames={} elapsed_s={:.2} eff_fps={:.2} over_budget_wall={}/{} over_budget_gpu={}/{} max_shadow_tiles={} shadow_updates={} ticks={} late_ticks={}",
            pt.frame_wall_ms.len(),
            elapsed_s,
            pt.frame_wall_ms.len() as f64 / elapsed_s.max(1e-6),
            over_wall,
            pt.frame_wall_ms.len(),
            over_gpu,
            pt.gpu_sum_ms.len(),
            tiles,
            shadow_updates,
            tick,
            if seconds >= 600 {
                late_ticks.to_string()
            } else {
                "unpaced".into()
            }
        );

        let stats = |vals: &[f64]| -> (f64, f64, f64, f64) {
            if vals.is_empty() {
                return (0.0, 0.0, 0.0, 0.0);
            }
            let mut s = vals.to_vec();
            s.sort_by(f64::total_cmp);
            let n = s.len();
            let mean = s.iter().sum::<f64>() / n as f64;
            (s[n / 2], s[n * 95 / 100], s[n * 99 / 100], mean)
        };

        println!("--- GPU PASSES (4x11 GL_TIME_ELAPSED ring, zero inter-pass glFinish) ---");
        if pt.timer_supported && !pt.gpu_sum_ms.is_empty() {
            let (sum_p50, sum_p95, sum_p99, sum_mean) = stats(&pt.gpu_sum_ms);
            println!(
                "{:<16} {:>9} {:>9} {:>9} {:>9} {:>8}",
                "pass", "p50_ms", "p95_ms", "p99_ms", "mean_ms", "share%"
            );
            for i in 0..GPU_PASS_COUNT {
                let (p50, p95, p99, mean) = stats(&pt.gpu_ms[i]);
                let share = if sum_mean > 0.0 {
                    100.0 * mean / sum_mean
                } else {
                    0.0
                };
                println!(
                    "{:<16} {:>9.3} {:>9.3} {:>9.3} {:>9.3} {:>7.1}%",
                    GPU_PASS_NAMES[i], p50, p95, p99, mean, share
                );
            }
            println!(
                "{:<16} {:>9.3} {:>9.3} {:>9.3} {:>9.3} {:>7.1}%",
                "gpu_sum", sum_p50, sum_p95, sum_p99, sum_mean, 100.0
            );
        } else {
            println!("GPU timer unavailable");
        }

        println!("--- CPU SUB-TIMERS & FRAME WALL ---");
        println!(
            "{:<22} {:>9} {:>9} {:>9} {:>9}",
            "stage", "p50_ms", "p95_ms", "p99_ms", "mean_ms"
        );
        let cpu_rows: [(&str, &[f64]); 9] = [
            ("sim_ticks", &pt.cpu_sim_ticks_ms),
            ("led_art", &pt.cpu_led_art_ms),
            ("fixtures_tess", &pt.cpu_fixtures_tess_ms),
            ("raycast_shadow", &pt.cpu_raycast_shadow_ms),
            ("prep_other", &pt.cpu_prep_other_ms),
            ("gl_submit", &pt.cpu_gl_submit_ms),
            ("cpu_total", &pt.cpu_total_ms),
            ("gpu_backpressure_wait", &pt.gpu_wait_ms),
            ("frame_wall", &pt.frame_wall_ms),
        ];
        for (name, data) in cpu_rows {
            let (p50, p95, p99, mean) = stats(data);
            println!(
                "{:<22} {:>9.3} {:>9.3} {:>9.3} {:>9.3}",
                name, p50, p95, p99, mean
            );
        }

        let print_buckets = |label: &str, bucket_frames: usize| {
            let total_n = pt.frame_wall_ms.len();
            if total_n == 0 || bucket_frames == 0 {
                return;
            }
            println!("--- {label} ---");
            println!(
                "{:<14} {:>6} {:>15} {:>15} {:>15} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8}",
                "bucket",
                "frames",
                "wall p50/p95",
                "cpu p50/p95",
                "gpu p50/p95",
                "gnd_p95",
                "msh_p95",
                "art_p95",
                "hze_p95",
                "pol_p95",
                "blm_p95",
                "rsl_p95"
            );
            let mut start_i = 0usize;
            let mut b_idx = 0usize;
            while start_i < total_n {
                let end_i = (start_i + bucket_frames).min(total_n);
                let (wp50, wp95, _, _) = stats(&pt.frame_wall_ms[start_i..end_i]);
                let (cp50, cp95, _, _) = stats(&pt.cpu_total_ms[start_i..end_i]);
                let (gp50, gp95, _, _) = if end_i <= pt.gpu_sum_ms.len() {
                    stats(&pt.gpu_sum_ms[start_i..end_i])
                } else {
                    (0.0, 0.0, 0.0, 0.0)
                };
                let pass_p95 = |p: usize| -> f64 {
                    if end_i <= pt.gpu_ms[p].len() {
                        stats(&pt.gpu_ms[p][start_i..end_i]).1
                    } else {
                        0.0
                    }
                };
                let s0 = start_i as f64 / fps as f64;
                let s1 = end_i as f64 / fps as f64;
                println!(
                    "{:<14} {:>6} {:>7.3}/{:<7.3} {:>7.3}/{:<7.3} {:>7.3}/{:<7.3} {:>8.3} {:>8.3} {:>8.3} {:>8.3} {:>8.3} {:>8.3} {:>8.3}",
                    format!("#{b_idx} {s0:.0}..{s1:.0}s"),
                    end_i - start_i,
                    wp50,
                    wp95,
                    cp50,
                    cp95,
                    gp50,
                    gp95,
                    pass_p95(2),
                    pass_p95(3),
                    pass_p95(4),
                    pass_p95(6),
                    pass_p95(7),
                    pass_p95(9),
                    pass_p95(10)
                );
                start_i = end_i;
                b_idx += 1;
            }
        };
        print_buckets("PER-MINUTE BUCKETS", (fps * 60) as usize);
        if seconds <= 60 && seconds >= 30 {
            print_buckets("PER-15S SUB-BUCKETS (DRIFT CHECK)", (fps * 15) as usize);
        }
    } else if let Some(mut ring) = bench_ring {
        unsafe {
            ring.finish_all(&mut gpu_ms);
            let error = gl.get_error();
            if error != glow::NO_ERROR {
                return Err(format!("OpenGL error {error:x} at finish"));
            }
        }
        cpu.sort_by(f64::total_cmp);
        times.sort_by(f64::total_cmp);
        let n = times.len();
        draw.sort_by(f64::total_cmp);
        if !gpu_ms.is_empty() && gpu_ms.iter().all(|&v| v > 0. && v < 4294.) {
            gpu_ms.sort_by(f64::total_cmp);
            println!("GPU timer p95 {:.3} ms", gpu_ms[gpu_ms.len() * 95 / 100]);
        } else {
            println!("GPU timer unavailable");
        }
        let late = times.iter().filter(|&&ms| ms > 1000. / fps as f64).count();
        println!("Submit + GPU wait p95 {:.3} ms · {late}/{n} frames over budget · max {tiles} shadow tiles · {tick} ticks",draw[n*95/100]);
        println!("Shadow updates {shadow_updates} · ticks completed after frame deadline {}",
            if seconds>=600 {late_ticks.to_string()}else{"unpaced".into()});
        println!("Elapsed {:.2} s", epoch.elapsed().as_secs_f64());
        println!(
            "CPU p95 {:.3} ms · frame p50 {:.3} p95 {:.3} p99 {:.3} ms",
            cpu[n * 95 / 100],
            times[n / 2],
            times[n * 95 / 100],
            times[n * 99 / 100]
        );
    }
    println!(
        "{total} frames · {fps} fps · {} fixtures · min {visible} beams",
        d.show.fixtures.len()
    );
    Ok(())
}

fn trace(args: &[String]) -> Result<(), String> {
    if !(4..=5).contains(&args.len()) {
        return Err("--trace SHOW NEW.csv seconds [DMX_LOG]".into());
    }
    let count = number(args, 3, 1, 1, 14400)? as u64 * HZ as u64;
    let mut desk = Desk::open_document(std::path::Path::new(&args[1]))?;
    let mut timeline = crate::rehearsal::Timeline::new(&desk, true);
    let mut log = args
        .get(4)
        .map(|p| fs::File::open(p).and_then(|f| Replay::open(BufReader::new(f))))
        .transpose()
        .map_err(|e| e.to_string())?;
    let mut write = || -> io::Result<()> {
        let mut csv = BufWriter::new(fs::File::create_new(&args[2])?);
        writeln!(
            csv,
            "type,seconds,fixture,pan_deg,tilt_deg,dim,shutter_open"
        )?;
        for tick in 0..count {
            let frame = match &mut log {
                Some(log) => Some(log.at(tick)?),
                None => None,
            };
            timeline.step(&mut desk, tick, frame);
            for &(t, id, on) in &desk.physics.edges {
                writeln!(csv, "edge,{t:.9},{id},,,,{}", u8::from(on))?;
            }
            for (id, p) in &desk.live {
                writeln!(
                    csv,
                    "state,{:.9},{id},{:.6},{:.6},{:.7},",
                    (tick+1) as f64 / HZ,
                    p.pan,
                    p.tilt,
                    p.dim
                )?;
            }
        }
        csv.flush()
    };
    write().map_err(|e| e.to_string())
}

#[cfg(test)]
fn emissive_patch(frame: &mut crate::render::gpu::GpuFrameInput, x: f32, color: [f32; 3]) {
    for [dx, dy] in [[-1., -1.], [1., -1.], [1., 1.], [-1., -1.], [1., 1.], [-1., 1.]] {
        frame.dynamic_verts.push(crate::render::gpu::GpuVertex {
            pos: [x + 0.3 * dx, 2.5 + 0.3 * dy, 0.], normal: [0., 0., 1.], color, mat: 3.,
        });
    }
}

#[cfg(test)]
fn read_display(gl: &glow::Context, w: usize, h: usize) -> Vec<u8> {
    let mut rgba = vec![0; w * h * 4];
    unsafe {
        gl.read_pixels(0, 0, w as i32, h as i32, glow::RGBA, glow::UNSIGNED_BYTE,
            glow::PixelPackData::Slice(Some(&mut rgba)));
        assert_eq!(gl.get_error(), glow::NO_ERROR, "display {w} × {h}");
    }
    rgba
}

#[cfg(test)]
fn open_test_context(w: i32, h: i32) -> Option<(Context, Arc<glow::Context>)> {
    match open_context(w, h) {
        Ok(ctx) => Some(ctx),
        Err(err) if std::env::var_os("CI").is_some() => {
            eprintln!("skipping GPU test in headless CI: {err}");
            None
        }
        Err(err) => panic!("{err}"),
    }
}

#[test]
fn agx_and_aces_tone_mapping_and_exposure_render_cleanly_while_hdr_stays_linear() {
    use crate::model::{v, Show, ToneMapMode::{Agx, Aces}};
    let (w, h) = (320, 180);
    let mut desk = Desk::new(Show::default());
    desk.camera.eye_at(v(0., 2.5, 6.));
    desk.grid = false;
    let Some((_context, gl)) = open_test_context(w, h) else { return; };
    let mut stage = GpuStage::new(gl.clone()).unwrap();
    let mut reference = None;
    let mut render = |mode, ev, bloom| {
        desk.show.stage.tone_map = mode;
        desk.show.stage.exposure = ev;
        desk.bloom_strength = bloom;
        let mut input = desk.gpu_frame_for(w as usize, h as usize, false);
        let f = Arc::get_mut(&mut input).unwrap();
        assert_eq!((f.tone_map, f.exposure), (mode, ev));
        emissive_patch(f, 0., [0.015, 0.14, 1.]);
        emissive_patch(f, -1.5, [1., 0.012, 0.03]);
        emissive_patch(f, 1.5, [1.; 3]);
        stage.paint(0, 0, w, h, f);
        let pixels = read_display(&gl, w as usize, h as usize);
        let hdr = stage.read_hdr_linear_f32(f, false).unwrap();
        let patch = |x| {
            let [u, _] = f.pj.screen(v(x, 2.5, 0.)).unwrap();
            ((h / 2 * w + (w as f32 * u) as i32) * 4) as usize
        };
        let (red, center, white) = (patch(-1.5), patch(0.), patch(1.5));
        assert!(hdr.iter().all(|x| x.is_finite()) && hdr[center + 2] > 4.);
        assert!(hdr[red] > 4. && hdr[white..white + 3].iter().all(|&v| v > 4.));
        if let Some(first) = &reference {
            assert!(&hdr == first, "display controls leaked into linear HDR");
        } else {
            reference = Some(hdr);
        }
        let rgb = [pixels[center], pixels[center + 1], pixels[center + 2]];
        assert!(pixels[red] > pixels[red + 1].max(pixels[red + 2]));
        assert!(pixels[white].abs_diff(pixels[white + 2]) <= 2, "neutral white at EV {ev}");
        if mode == Agx {
            assert!(rgb[2].saturating_sub(rgb[0].max(rgb[1])) > 12, "cobalt {rgb:?} at EV {ev}");
        }
        let energy: u64 = pixels.chunks_exact(4).map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2])).sum();
        (energy, rgb)
    };
    for mode in [Agx, Aces] {
        assert!(render(mode, 1., 0.42).0 > render(mode, -1., 0.42).0);
    }
    assert_ne!(render(Agx, 0., 0.).1, render(Aces, 0., 0.).1);
}

#[test]
fn four_level_kawase_bloom_runs_cleanly_at_varied_resolutions() {
    use crate::model::{v, Show};
    let mut desk = Desk::new(Show::default());
    desk.grid = false;
    desk.camera.eye_at(v(0., 2.5, 6.));
    let Some((_context, gl)) = open_test_context(1920, 1080) else { return; };
    let mut stage = GpuStage::new(gl.clone()).unwrap();
    for (w, h) in [(1, 1), (3, 7), (15, 17), (321, 179), (1920, 1080), (1919, 1079), (1, 1)] {
        let mut input = desk.gpu_frame(w, h);
        let f = Arc::get_mut(&mut input).unwrap();
        emissive_patch(f, 0., [1.; 3]);
        f.bloom_strength = 1.;
        stage.paint(0, 0, w as i32, h as i32, f);
        assert_eq!(stage.hdr_size(), Some((w, h)));
        let lit = read_display(&gl, w, h);
        assert!(lit.chunks_exact(4).all(|p| p[3] == 255));
        if w == 1920 {
            f.bloom_strength = 0.;
            stage.paint(0, 0, w as i32, h as i32, f);
            let dark = read_display(&gl, w, h);
            // The patch ends 58 pixels from centre. Only the broad halo reaches this sample.
            let edge = 4 * (w * (h / 2) + w / 2 + 80);
            assert!(lit[edge].saturating_sub(dark[edge]) > 2, "missing wide halo");
            f.bloom_strength = 1.;
            f.dynamic_verts.clear();
            stage.paint(0, 0, w as i32, h as i32, f);
            let cleared = read_display(&gl, w, h);
            assert_eq!(cleared[edge], dark[edge], "bloom leaked from the previous frame");
        }
    }

    // Movie shutter accumulation must not wrap a bright light onto the opposite border.
    let mut frame = desk.gpu_frame(320, 180);
    let f = Arc::get_mut(&mut frame).unwrap();
    emissive_patch(f, -4.95, [1.; 3]);
    f.bloom_strength = 1.;
    stage.paint(0, 0, 320, 180, f);
    let preview = read_display(&gl, 320, 180);
    let mut exposure = Exposure::new(gl.clone(), 320, 180, 2).unwrap();
    for sample in 0..2 {
        exposure.sample = sample;
        stage.paint_sample(0, 0, 320, 180, f, Some(&exposure), None);
    }
    let movie = read_display(&gl, 320, 180);
    let border = (90 * 320 + 319) * 4;
    assert!(preview[border].abs_diff(movie[border]) <= 1, "movie glow crossed border");
}

#[test]
fn glossy_deck_reflects_emissive_mesh_in_dense_preview() {
    use crate::model::{v, Show};
    let mut desk = Desk::new(Show::default());
    desk.show.stage.haze = 0.;
    desk.show.stage.platform = true;
    desk.show.stage.height = 1.;
    desk.camera.eye_at(v(0., 5., 6.));
    let mut input = desk.gpu_frame(320, 180);
    let f = Arc::get_mut(&mut input).unwrap();
    f.fixture_count = 200;
    emissive_patch(f, 0., [1., 0., 0.]);
    let Some((_context, gl)) = open_test_context(320, 180) else { return; };
    let mut stage = GpuStage::new(gl).unwrap();
    let [u, v] = f.pj.screen(v(0., 2. * f.refl_plane_y - 2.5, 0.)).unwrap();
    let offset = 4 * ((180. * v) as usize * 320 + (320. * u) as usize);
    let mut reflected_red = |gloss| {
        f.floor_gloss = gloss;
        let hdr = stage.read_hdr_linear_f32(f, true).unwrap();
        hdr[offset] - hdr[offset + 1]
    };
    assert!(reflected_red(0.9) > reflected_red(0.) + 0.1);
}

#[test]
fn imag_bounce_tracks_camera_colour_without_feedback() {
    use crate::{model::{v, Show}, stage_tools::{place, Content}};
    let mut show = Show::default();
    show.stage.platform = false;
    show.stage.haze = 0.;
    show.stage.floor_gloss = 0.;
    let mut wall = place(1, "LED wall", v(4., 2., 0.1), &show.stage, 0);
    wall.pos = v(0., 2., -2.);
    wall.surface.content = Content::Imag;
    wall.surface.imag_cam_pos = [20., 2.5, 0.45];
    wall.surface.imag_cam_target = [20., 2.5, 0.];
    show.stage.objects.push(wall);
    let mut frame = Desk::new(show).gpu_frame(320, 180);
    let f = Arc::get_mut(&mut frame).unwrap();
    assert_eq!(f.imag_light_mask, 1);
    f.arts.clear(); // Hide the screen itself. The main view can see only bounced light.
    let Some((_context, gl)) = open_test_context(320, 180) else { return; };
    let mut stage = GpuStage::new(gl).unwrap();
    let mut render = |color| {
        f.dynamic_verts.clear();
        emissive_patch(f, 20., color);
        stage.read_hdr_linear_f32(f, false).unwrap()
    };
    let red = render([1., 0., 0.]);
    let blue = render([0., 0., 1.]);
    assert!(red.chunks_exact(4).zip(blue.chunks_exact(4))
        .any(|(r, b)| r[0] > b[0] + 0.005 && b[2] > r[2] + 0.005));
    assert!(red == render([1., 0., 0.]));
}

#[test]
fn shadow_quality_high_uses_64x64_and_respects_budget() {
    use crate::model::{v, Profile, Program, ShadowQuality::{High, Standard}, Show};
    let mut show = Show::default();
    show.profiles.push(Profile::new("Test beam", "Beam", "dimmer"));
    show.patch(show.profiles.len() - 1, "Test", 1, 1, 41, false).unwrap();
    for f in &mut show.fixtures { f.home = Program::default(); }
    let last = show.fixtures.pop().unwrap();
    let mut wall = crate::stage_tools::place(100, "Wall", v(12., 0.1, 4.), &show.stage, 0);
    wall.pos = v(0., 3., -1.);
    show.stage.objects.push(wall);
    let mut d = Desk::new(show);
    let Some((_context, gl)) = open_test_context(320, 180) else { return; };
    let mut stage = GpuStage::new(gl).unwrap();
    for (count, quality, preview, side, limit) in [
        (40, High, true, 64, 16), (40, Standard, true, 32, 8),
        (40, High, true, 64, 16), (41, High, true, 32, 8),
        (41, High, false, 64, 16), (41, Standard, false, 32, 8),
    ] {
        if d.show.fixtures.len() < count { d.show.fixtures.push(last.clone()); }
        d.show.stage.shadow_quality = quality;
        let frame = d.gpu_frame_for(320, 180, preview);
        assert_eq!(frame.shadow_size, side);
        assert_eq!(frame.beams.len(), count);
        let tiles: Vec<_> = frame.beams.iter().filter(|b| !b.shadow.is_empty()).collect();
        assert_eq!(tiles.len(), limit);
        assert!(tiles.iter().all(|b| b.shadow.len() == side * side && b.shadow[0] < 3.));
        let hdr = stage.read_hdr_linear_f32(&frame, preview).unwrap();
        assert!(hdr.iter().all(|c| c.is_finite()));
    }
}

#[test]
fn laser_hits_emit_caustic_spots_and_hdr_linear_readback_preserved() {
    use crate::model::{v, Looks, Profile, Program, Show};
    use crate::render::{Camera, StageCache};
    let mut show = Show::default();
    show.profiles.push(Profile::new("Test laser", "Laser", "dimmer"));
    let id = show.patch(show.profiles.len() - 1, "Laser", 1, 1, 1, false).unwrap()[0];
    show.fixtures[0].pos = v(0., 2.5, 0.);
    show.fixtures[0].rot = v(70., 0., 0.);
    show.programmer.insert(id, Program::default());
    let mut locked = Desk::new(show.clone());
    let dark = locked.gpu_frame(640, 360);
    assert!(locked.pyro_locked && dark.lasers.is_empty() && dark.sprites.is_empty());
    locked.live.insert(id, Program::default());
    locked.set_pyro_locked(true);
    let relocked = locked.gpu_frame(640, 360);
    assert!(relocked.lasers.is_empty() && relocked.sprites.is_empty());

    // Synthetic render-only looks never enter the live desk or its outputs.
    let looks = Looks::from([(id, Program::default())]);
    let mut cache = StageCache::default();
    let mut render = |key, s: &Show| cache.prepare_gpu_frame(
        key, s, &looks, &Camera::default(), 640, 360, false, true, 0., false, &Default::default(),
    ).0;
    let mut floor = render(1, &show);
    let f = Arc::get_mut(&mut floor).unwrap();
    f.sprites.retain(|s| s.kind == 0 && s.additive && s.radius < 0.1);
    assert!(!f.sprites.is_empty());
    assert!(f.sprites.iter().all(|s| (s.pos.y - show.stage.height).abs() < 0.02));
    f.lasers.clear();
    f.dynamic_verts.clear();
    let Some((_context, gl)) = open_test_context(640, 360) else { return; };
    let mut stage = GpuStage::new(gl).unwrap();
    let hdr = stage.read_hdr_linear_f32(f, false).unwrap();
    assert!(hdr.iter().all(|c| c.is_finite()));
    assert!(hdr.chunks_exact(4).any(|p| p[..3].iter().any(|&c| c > 1.0)));
    f.bloom_strength = 1.5;
    assert_eq!(stage.read_hdr_linear_f32(f, false).unwrap(), hdr);
    f.sprites.clear();
    assert!(stage.read_hdr_linear_f32(f, false).unwrap().iter().all(|&c| c <= 1.0));

    show.stage.platform = false;
    show.stage.haze = 0.;
    let ground = render(2, &show);
    assert!(ground.lasers.is_empty());
    assert!(ground.sprites.iter().any(|s| s.pos.y.abs() < 0.02));
    show.stage.haze = 0.65;
    show.fixtures[0].rot = v(0., 0., 0.);
    let mut wall = crate::stage_tools::place(100, "Wall", v(10., 8., 0.2), &show.stage, 0);
    wall.pos = v(0., 3., 2.);
    show.stage.objects.push(wall);
    for mirror in [false, true] {
        show.stage.objects[0].surface.mirror = mirror;
        show.stage.objects[0].surface.reflectance = 0.9;
        let frame = render(3 + u64::from(mirror), &show);
        assert!(frame.sprites.iter().any(|s| s.kind == 0 && s.additive && (s.pos.z - 1.9).abs() < 0.02));
        assert_eq!(frame.lasers.iter().any(|l| !l.sheet && l.b.z < l.a.z), mirror);
    }
    show.stage.objects.clear();
    show.stage.backdrop = true;
    show.fixtures[0].rot = v(25., 180., 0.);
    let backdrop = render(5, &show);
    assert!(backdrop.sprites.iter().any(|s| s.kind == 0 && (s.pos.z + 3.94).abs() < 0.02));
}

#[test]
fn zero_turbulence_stops_haze_drift_and_zero_haze_keeps_the_pool() {
    use crate::model::{v, Profile, Program, Show};
    let mut show = Show::default();
    show.profiles.push(Profile::new("Open beam", "Beam", "dimmer"));
    show.patch(show.profiles.len() - 1, "Beam", 1, 1, 1, false).unwrap();
    show.fixtures[0].pos = v(0., 6., 0.);
    show.fixtures[0].home = Program::default();
    show.stage.haze = 0.7;
    show.stage.haze_turbulence = 0.;
    let mut frame = Desk::new(show).gpu_frame_for(320, 180, false);
    let f = Arc::get_mut(&mut frame).unwrap();
    f.stage_lights_col.fill([0.; 4]);
    let Some((_context, gl)) = open_test_context(320, 180) else { return; };
    let mut stage = GpuStage::new(gl).unwrap();
    let still = stage.read_hdr_linear_f32(f, false).unwrap();
    f.time += 3.;
    assert!(still == stage.read_hdr_linear_f32(f, false).unwrap());
    f.haze_turbulence = 1.5;
    let clouds = stage.read_hdr_linear_f32(f, false).unwrap();
    f.time += 3.;
    let drift = stage.read_hdr_linear_f32(f, false).unwrap();
    assert!(clouds.iter().zip(drift).any(|(a, b)| (a - b).abs() > 0.005));
    f.haze = 0.;
    let pool = stage.read_hdr_linear_f32(f, false).unwrap();
    f.beams[0].haze_gain = 0.;
    assert!(pool == stage.read_hdr_linear_f32(f, false).unwrap());
    f.beams.clear();
    let dark = stage.read_hdr_linear_f32(f, false).unwrap();
    assert!(pool.iter().zip(dark).any(|(a, b)| a - b > 0.1));
}

#[test]
fn smoke_takes_stage_light_color_and_sparks_follow_gravity() {
    use crate::model::{v, Looks, Profile, Program, Show};
    use crate::render::{Camera, StageCache};
    let mut show = Show::default();
    let mut looks = Looks::new();
    for (i, kind) in ["CO2 jet", "Spark machine", "Flame machine", "Beam"].into_iter().enumerate() {
        show.profiles.push(Profile::new(kind, kind, "dimmer"));
        let id = show.patch(show.profiles.len() - 1, kind, 1, i as u16 + 1, 1, false).unwrap()[0];
        show.fixtures[i].pos = [v(-2., 1., 0.), v(0., 1., 0.), v(2., 1., 0.), v(-2., 6., -0.7)][i];
        looks.insert(id, Program { rgb: [45, 122, 255], ..Program::default() });
    }
    show.programmer = looks.clone();
    let mut desk = Desk::new(show.clone());
    assert!(desk.gpu_frame(640, 360).sprites.iter().all(|s| matches!(s.kind, 3 | 5 | 6)));
    let mut camera = Camera { target: v(0., 3.4, 0.), ..Camera::default() };
    camera.eye_at(v(0., 3.8, 10.));
    let mut frame = StageCache::default().prepare_gpu_frame(
        1, &show, &looks, &camera, 640, 360, false, true, 0.4, false, &Default::default(),
    ).0;
    let f = Arc::get_mut(&mut frame).unwrap();
    // Only the flame fixture on the right still uses line primitives for embers.
    assert!(f.lasers.iter().all(|l| l.a.x > 1.));
    for sign in [-1., 1.] {
        assert!(f.sprites.iter().any(|s| s.kind == 4 && s.additive && s.seed.sin() * sign > 0.5));
    }
    let Some((_context, gl)) = open_test_context(640, 360) else { return; };
    let mut stage = GpuStage::new(gl).unwrap();
    f.lasers.clear();
    f.sprites.retain(|s| s.kind == 1);
    assert!(!f.sprites.is_empty());
    f.dynamic_verts.clear();
    f.beams.clear();
    f.stage_lights_col[0] = [0., 0., 1., 1.];
    let blue = stage.read_hdr_linear_f32(f, false).unwrap();
    f.stage_lights_col[0] = [1., 0., 0., 1.];
    let red = stage.read_hdr_linear_f32(f, false).unwrap();
    assert!(blue.chunks_exact(4).zip(red.chunks_exact(4))
        .any(|(b, r)| b[2] > r[2] + 0.25 && r[0] > b[0] + 0.25));
}

#[test]
fn shutter_integral_never_misses_a_subtick_flash() {
    use crate::model::{Program,Show};
    let run=|samples:usize,start:f64,end:f64|{
        let mut show=Show::default();
        let id=show.patch(0,"Pulse",1,1,1,false).unwrap()[0];
        show.programmer.insert(id,Program{strobe:1.,..Default::default()});
        show.profiles[0].physics.duty=0.01;
        show.profiles[0].physics.strobe_hz=[10.;2];
        let mut desk=Desk::new(show);
        let mut timeline=crate::rehearsal::Timeline::new(&desk,true);
        let mut next=0;
        let mut sum=0.;
        for i in 0..samples{
            let t=|i|start+(end-start)*i as f64/samples as f64;
            let (looks,_,_)=camera_bin::<&[u8]>(&mut desk,&mut timeline,&mut None,&mut next,t(i),t(i+1)).unwrap();
            sum+=looks[&id].dim;
        }
        sum/samples as f32
    };
    for n in [1,4,32]{
        assert!((run(n,0.,4.8)-0.05).abs()<1e-5);
        assert!((run(n,0.12,0.36)-0.5).abs()<1e-5);
        assert_eq!(run(n,0.25,1.),0.);
        assert!((run(n,23.76,24.24)-0.5).abs()<1e-5);
    }
}
