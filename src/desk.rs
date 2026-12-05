use crate::{files,mode::{Mode,Screen},model::*,output::{self,Frames,Output},render::{self,Camera}};
use eframe::egui::*;
use std::{collections::{BTreeSet,VecDeque},path::{Path,PathBuf}};
use std::hash::{DefaultHasher,Hash,Hasher};
#[derive(Clone,Copy,PartialEq)]
pub enum FileAction{Open,Save,Import,Mesh,Image,Patch,Report,View,Music,Artwork,Client}
impl FileAction{
    pub fn title(self)->&'static str{match self{Self::Client=>"Export interactive stage",Self::Artwork=>"Choose stage artwork",Self::Music=>"Reference audio",Self::Open=>"Open show",Self::Save=>"Save show",Self::Import=>"Import fixture profiles or patch",Self::Mesh=>"Import an OBJ model",Self::Image=>"Import a pixel image",Self::Patch=>"Export patch CSV",Self::Report=>"Export show report",Self::View=>"Export stage image"}}
    pub fn writing(self)->bool{matches!(self,Self::Save|Self::Patch|Self::Report|Self::View|Self::Client)}
    pub fn ext(self)->&'static str{match self{Self::Save=>"lumora",Self::Patch=>"csv",Self::Report=>"txt",Self::View=>"png",Self::Client=>"html",_=>""}}
}
#[derive(Clone,Copy,PartialEq)]pub enum Replace{Empty,Demo,Concert,Open,Close}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum FxKind{Flame,Co2,Spark,Laser,Confetti,AllPyro}
impl FxKind{
    pub const ALL:[Self;6]=[Self::Flame,Self::Co2,Self::Spark,Self::Laser,Self::Confetti,Self::AllPyro];
    pub fn label(self)->&'static str{match self{Self::Flame=>"Flame",Self::Co2=>"CO2",Self::Spark=>"Spark",Self::Laser=>"Laser",Self::Confetti=>"Confetti",Self::AllPyro=>"All Pyro"}}
    pub fn matches_profile(self,kind:&str)->bool{match self{
        Self::Flame=>kind=="Flame machine",
        Self::Co2=>kind=="CO2 jet",
        Self::Spark=>kind=="Spark machine",
        Self::Laser=>kind=="Laser",
        Self::Confetti=>kind=="Confetti",
        Self::AllPyro=>matches!(kind,"Flame machine"|"CO2 jet"|"Spark machine"),
    }}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum BeatQuant{Now,Beat,Bar}
#[derive(Clone,Copy,Debug)]
pub struct FxTrigger{pub kind:FxKind,pub start_beat:f32,pub end_beat:f32,pub repeat_beats:Option<f32>,pub duty:f32,
    /// Longest a burst (or one loop cycle) may stay on, in seconds, whatever the beat does.
    pub max_secs:f32,on_since:Option<f32>,cut:Option<i64>,fired:bool}
/// Hard ceiling on one pyro/laser burst. Beat time can crawl (20 BPM × 0.25) or stall, so bursts also end on the clock.
pub const FX_MAX_BURST_S:f32=4.;
fn fx_cycle(t:&FxTrigger,beat:f32)->i64{t.repeat_beats.map_or(0,|p|((beat-t.start_beat)/p.max(0.25)).floor() as i64)}
/// The trigger's level now: the beat envelope, unless the clock has already cut this burst.
fn fx_level(t:&FxTrigger,beat:f32)->Option<(bool,f32)>{
    let r=eval_fx_trigger(t,beat)?;
    Some(if t.cut==Some(fx_cycle(t,beat)){(r.0,0.)}else{r})
}
fn eval_fx_trigger(t:&FxTrigger,beat:f32)->Option<(bool,f32)>{
    if beat<t.start_beat{return Some((true,0.))}
    if let Some(period)=t.repeat_beats{
        let cycle=((beat-t.start_beat)/period.max(0.25)).fract();
        if cycle<=t.duty{
            let u=(cycle/t.duty.max(0.05)).clamp(0.,1.);
            let env=(u/0.12).min(1.).min(((1.-u)/0.20).min(1.));
            return Some((false,env));
        }
        return Some((true,0.));
    }
    if beat>=t.end_beat{return None}
    let u=((beat-t.start_beat)/(t.end_beat-t.start_beat).max(0.05)).clamp(0.,1.);
    let env=(u/0.12).min(1.).min(((1.-u)/0.22).min(1.));
    Some((false,env))
}
pub struct Desk{
    pub import_notes:Vec<String>,pub import_report:bool,pub source_path:Option<PathBuf>,
    pub cue_lanes:std::collections::BTreeMap<usize,u32>,pub burst:Option<(f32,f32,usize,bool)>,pub cue_track:usize,pub only_empty:bool,pub new_track:String,
    pub scene_starts:std::collections::BTreeMap<u32,(f32,f32)>,pub draft_steps:Vec<crate::playback::Step>,
    pub freeze:Option<(bool,f32,Looks)>,pub freeze_pad:bool,pub strobe_pad:bool,pub strobe_rate:f32,pub strobe_mode:usize,pub strobe_white:bool,
    pub blind:bool,pub prog_fade:f32,pub speed_mult:f32,pub pyro_locked:bool,pub show_dock_tab:usize,
    prog_fade_from:Looks,prog_fade_elapsed:f32,prog_fade_dur:f32,
    /// Blind keeps DMX apart from the edited programmer: the programmer that was live when Blind began,
    /// and DMX-side snapshots for scene fades, programmer fades and freeze. Unused while Blind is off.
    live_prog:Looks,dmx_fade_from:Looks,dmx_prog_fade_from:Looks,freeze_dmx:Looks,dmx_looks:Looks,flash_live:Option<Looks>,
    pub fx_quant:BeatQuant,pub fx_beats:f32,pub fx_loop:bool,pub fx_triggers:Vec<FxTrigger>,
    pub library:Option<crate::catalog::Catalog>,pub library_query:String,pub library_modes:Vec<Profile>,pub library_open:bool,pub library_kind:Option<&'static str>,pub library_channels:u32,pub library_pick:Option<usize>,pub library_mode:Option<usize>,
    pub hall_open:bool,pub hall:[f32;3],pub led_layout_open:bool,pub led_layout_replace:bool,pub stage_snap:f32,pub transform_drag:Option<(Pos2, Vec<(u32,V,V)>)>,pub cutaway:bool,
    pub remote:Option<crate::remote::Remote>,pub midi:crate::midi::Input,pub player:crate::music::Player,pub track_job:Option<std::sync::mpsc::Receiver<Result<crate::music::Track,String>>>,pub music_sections:bool,pub every_bars:usize,pub after_save:Option<Replace>,pub floating_inspector:bool,pub flash_saved:Option<(Vec<u32>,Looks)>,pub show:Show,pub path:Option<PathBuf>,pub dirty:bool,pub screen:Screen,pub last_screen:[Screen;4],pub tab_hold:Option<bool>,pub inspector:usize,pub prog_tab:usize,pub sel:BTreeSet<u32>,pub object:Option<u32>,
    pub camera:Camera,pub grid:bool,pub beams:bool,pub labels:bool,pub tool:usize,pub big:bool,pub scene_page:usize,pub edit_scene:Option<u32>,
    pub stage_frame:Option<render::Frame>,pub tex:Option<TextureHandle>,stage_cache:render::StageCache,drawn_looks:Looks,
    pub gpu:Option<std::sync::Arc<std::sync::Mutex<render::gpu::GpuStage>>>,pub use_gpu:bool,
    pub(crate) phases:crate::optics::Phases,pub(crate) spinning:bool,pub quality:usize,stage_key:u64,last_geometry_key:u64,last_static_key:u64,last_stage_time:f32,pub(crate) force_redraw:bool,pub(crate) render_ema_ms:f32,pub(crate) drs_level:usize,pub(crate) drs_hold:u8,pub(crate) geometry_revision:u64,pub scene_time:f32,pub beat:f32,pub time:f32,last_time:f64,
    pub black:bool,pub strobe:bool,pub playing:bool,pub tc_run:bool,pub playhead:f32,pub cue:Option<usize>,pub auto_follow:bool,
    fade_from:Looks,fade_elapsed:f32,fade_len:f32,fade_delay:f32,fade_pos_len:f32,fade_col_len:f32,last_trigger:f32,pub selected_cue_scene:u32,pub snap:usize,
    pub live:Looks,pub levels:Frames,pub output:Output,pub mon_u:u16,pub mon_page:usize,
    pub parked:std::collections::BTreeMap<(u16,usize),u8>,pub park_selected:Option<usize>,
    pub preset_kind:PresetKind,pub preset_name:String,pub cmd_input:String,pub cmd_focus:bool,
    pub artnet_nodes:Vec<output::ArtNetNode>,pub artnet_scan:Option<std::sync::mpsc::Receiver<Vec<output::ArtNetNode>>>,pub usb_ports:Vec<String>,
    pub filter:String,pub patch_profile:usize,pub patch_u:u16,pub patch_a:u16,pub patch_n:usize,pub patch_name:String,pub floor:bool,pub add_object:usize,
    pub show_patch:bool,pub show_objects:bool,pub palette_name:String,pub group_name:String,pub new_page:String,pub new_scene:String,
    pub msg:String,pub msg_error:bool,pub file:Option<FileAction>,pub filename:String,pub overwrite:bool,pub confirm:Option<Replace>,pub allow_close:bool,
    undo:VecDeque<Show>,redo:Vec<Show>,grouped:bool,reset_history:bool,pub tap_times:VecDeque<f32>,
    pub status_time:f32,pub sidebar:bool,pub help:bool,pub flash_held:Option<u32>,pub selected_only:bool,
    /// Shift is part of a chord (Shift+F and so on), so it does not strobe until Shift is released.
    shift_chord:bool,
    /// Pyro fixtures just unlocked: held at zero until their level has been zero once, so unlocking fires nothing.
    unlock_hold:BTreeSet<u32>,
}
impl Default for Desk{fn default()->Self{Self::new(Show::demo())}}
impl Desk{
    pub fn open_document(path:&Path)->Result<Self,String>{
        let (show,notes)=files::open(path)?;let mut desk=Self::new(show);
        if let Some(notes)=notes{desk.source_path=Some(path.to_owned());desk.import_notes=notes;desk.import_report=true;desk.dirty=true;}
        else{desk.path=Some(path.to_owned());}
        Ok(desk)
    }
    pub fn new(mut show:Show)->Self{
        show.ensure_group_ids();show.migrate_midi_groups();
        let mut camera=Camera::default();camera.fit_growth(&Stage::default(),&show.stage);
        let sel=show.fixtures.first().map(|f|BTreeSet::from([f.id])).unwrap_or_default();let sid=show.scenes.first().map(|s|s.id).unwrap_or(0);
        Self{import_notes:vec![],import_report:false,source_path:None,cue_lanes:Default::default(),burst:None,cue_track:0,only_empty:false,new_track:String::new(),scene_starts:Default::default(),draft_steps:vec![],freeze:None,freeze_pad:false,strobe_pad:false,strobe_rate:8.,strobe_mode:0,strobe_white:false,blind:false,prog_fade:0.,speed_mult:1.,pyro_locked:true,show_dock_tab:0,prog_fade_from:Looks::new(),prog_fade_elapsed:0.,prog_fade_dur:0.,live_prog:Looks::new(),dmx_fade_from:Looks::new(),dmx_prog_fade_from:Looks::new(),freeze_dmx:Looks::new(),dmx_looks:Looks::new(),flash_live:None,fx_quant:BeatQuant::Beat,fx_beats:1.,fx_loop:false,fx_triggers:vec![],library:None,library_query:String::new(),library_modes:vec![],library_open:false,library_kind:None,library_channels:0,library_pick:None,library_mode:None,hall_open:false,hall:[20.,25.,4.],led_layout_open:false,led_layout_replace:false,stage_snap:0.05,transform_drag:None,cutaway:false,remote:None,midi:Default::default(),player:Default::default(),track_job:None,music_sections:true,every_bars:4,after_save:None,floating_inspector:false,flash_saved:None,show,path:None,dirty:false,screen:Screen::Looks,tab_hold:None,last_screen:[Screen::Stage,Screen::Looks,Screen::Perform,Screen::Output],inspector:0,prog_tab:0,sel,object:None,camera,grid:true,beams:true,labels:false,tool:0,big:false,scene_page:0,edit_scene:None,stage_frame:None,tex:None,gpu:None,use_gpu:true,stage_key:0,last_geometry_key:0,last_static_key:0,last_stage_time:-1.,force_redraw:true,render_ema_ms:8.,drs_level:0,drs_hold:0,stage_cache:Default::default(),drawn_looks:Looks::new(),phases:Default::default(),spinning:false,quality:2,geometry_revision:0,scene_time:0.,beat:0.,time:0.,last_time:-1.,black:false,strobe:false,playing:false,tc_run:false,playhead:0.,cue:None,auto_follow:true,fade_from:Looks::new(),fade_elapsed:0.,fade_len:0.,fade_delay:0.,fade_pos_len:0.,fade_col_len:0.,last_trigger:0.,selected_cue_scene:sid,snap:0,live:Looks::new(),levels:Frames::new(),output:Output::default(),mon_u:1,mon_page:0,parked:Default::default(),park_selected:None,preset_kind:PresetKind::All,preset_name:String::new(),cmd_input:String::new(),cmd_focus:false,artnet_nodes:vec![],artnet_scan:None,usb_ports:vec![],filter:String::new(),patch_profile:0,patch_u:1,patch_a:1,patch_n:1,patch_name:"Wash".into(),floor:false,add_object:0,show_patch:false,show_objects:false,palette_name:"New palette".into(),group_name:"New group".into(),new_page:"New page".into(),new_scene:"New scene".into(),msg:String::new(),msg_error:false,file:None,filename:String::new(),overwrite:false,confirm:None,allow_close:false,undo:VecDeque::new(),redo:vec![],grouped:false,reset_history:false,tap_times:VecDeque::new(),status_time:0.,sidebar:true,help:false,flash_held:None,selected_only:false,shift_chord:false,unlock_hold:BTreeSet::new()}
    }
    pub fn init_gpu(&mut self,gl:std::sync::Arc<eframe::glow::Context>){
        if let Ok(stage)=render::gpu::GpuStage::new(gl){
            self.gpu=Some(std::sync::Arc::new(std::sync::Mutex::new(stage)));
        }
    }
    pub fn gpu_frame(&mut self,w:usize,h:usize)->std::sync::Arc<render::gpu::GpuFrameInput>{
        let mut hasher=DefaultHasher::new();(self.cutaway,self.geometry_revision).hash(&mut hasher);
        let static_key=hasher.finish();
        let (input,frame)=self.stage_cache.prepare_gpu_frame(static_key,&self.show,&self.live,&self.camera,w,h,self.grid,self.beams,self.time,self.cutaway,&self.phases);
        self.drawn_looks.clone_from(&self.live);
        self.force_redraw=false;
        self.stage_frame=Some(frame);
        input
    }
    pub fn start_artnet_discovery(&mut self){
        let (tx,rx)=std::sync::mpsc::channel();
        self.artnet_scan=Some(rx);
        std::thread::spawn(move||{let _=tx.send(output::discover_artnet());});
        self.notify("Scanning for Art-Net nodes…",false);
    }
    pub fn refresh_usb_ports(&mut self){
        self.usb_ports=output::usb_serial_ports();
    }
    pub fn notify(&mut self,msg:impl Into<String>,error:bool){self.msg=msg.into();self.msg_error=error;self.status_time=self.time;}
    pub fn select(&mut self,id:u32,multi:bool){
        if self.show.fixture(id).is_some(){if !multi{self.sel.clear();}if !self.sel.insert(id)&&multi{self.sel.remove(&id);}self.object=None;self.inspector=0;}
        else if self.show.stage.objects.iter().any(|o|o.id==id){self.object=Some(id);self.sel.clear();self.inspector=1;}
    }
    pub fn base(&self,id:u32)->Program{
        self.show.programmer.get(&id).copied().or_else(||self.show.on_air.iter().rev().filter_map(|s|self.show.scene(*s)?.looks.get(&id)).copied().next()).or_else(||self.show.fixture(id).map(|f|f.home)).unwrap_or_default()
    }
    pub fn begin_prog_fade(&mut self){
        if !self.blind && self.prog_fade>0.01 {
            self.prog_fade_from=self.source();
            self.prog_fade_elapsed=0.;
            self.prog_fade_dur=self.prog_fade;
        }
    }
    /// Blind cannot change in Show mode: entering, leaving or applying it would alter a live show.
    fn blind_locked(&mut self)->bool{
        let show=self.screen.mode()==Mode::Show;
        if show{self.notify("Blind cannot change in Show mode.",true);}
        show
    }
    /// Entering Blind never changes DMX: the programmer that is live now stays live (snapshot),
    /// and later edits reach only the preview until Apply or Blind off.
    pub fn set_blind(&mut self,on:bool){
        if on==self.blind||self.blind_locked(){return}
        if on{
            self.blind=true;
            self.live_prog=self.show.programmer.clone();
            self.dmx_fade_from.clone_from(&self.fade_from);
            self.dmx_prog_fade_from.clone_from(&self.prog_fade_from);
            self.dmx_looks.clone_from(&self.live);
            if let Some((_,_,frozen))=&self.freeze{self.freeze_dmx.clone_from(frozen);}
            self.notify("Blind mode active — programmer isolated from live DMX.",false);
        }else{
            self.apply_blind();
        }
        self.force_redraw=true;
    }
    /// Sends the blind programmer live, crossfading from what DMX shows now when a programmer fade time is set.
    pub fn apply_blind(&mut self){
        if !self.blind||self.blind_locked(){return}
        if self.prog_fade>0.01{
            self.prog_fade_from=self.dmx_source();
            self.prog_fade_elapsed=0.;
            self.prog_fade_dur=self.prog_fade;
        }else{
            self.prog_fade_from.clone_from(&self.dmx_prog_fade_from);
        }
        self.fade_from=std::mem::take(&mut self.dmx_fade_from);
        // Under a held freeze, the frozen output stays the DMX look until the freeze is released.
        if let Some((_,_,frozen))=&mut self.freeze{frozen.clone_from(&self.freeze_dmx);}
        self.live_prog.clear();
        self.blind=false;
        self.force_redraw=true;
        self.notify("Applied blind programmer to live DMX.",false);
    }
    /// A live action that clears the programmer: in Blind it clears the live (DMX) programmer and keeps the blind one.
    fn clear_live_programmer(&mut self){if self.blind{self.live_prog.clear()}else{self.show.programmer.clear()}}
    /// Snapshots the current looks as the start of a scene or cue fade, for the preview and, in Blind, for DMX.
    /// Any running programmer fade is cancelled, so a stale snapshot never fades back in.
    fn start_live_fade(&mut self){
        self.fade_from=self.source();
        if self.blind{self.dmx_fade_from=self.dmx_source();}
        self.prog_fade_dur=0.;
    }
    pub fn focus_selected(&mut self){
        let mut lo=v(f32::INFINITY,f32::INFINITY,f32::INFINITY);
        let mut hi=v(f32::NEG_INFINITY,f32::NEG_INFINITY,f32::NEG_INFINITY);
        let mut any=false;
        for f in self.show.fixtures.iter().filter(|f|self.sel.contains(&f.id)){
            let pad=v(0.6,0.6,0.6);
            lo=v(lo.x.min(f.pos.x-pad.x),lo.y.min(f.pos.y-pad.y),lo.z.min(f.pos.z-pad.z));
            hi=v(hi.x.max(f.pos.x+pad.x),hi.y.max(f.pos.y+pad.y),hi.z.max(f.pos.z+pad.z));
            any=true;
        }
        if !any{
            if let Some(o)=self.object.and_then(|id|self.show.stage.objects.iter().find(|o|o.id==id)){
                let hs=v(o.size.x.abs(),o.size.y.abs(),o.size.z.abs())*0.5;
                lo=o.pos-hs;hi=o.pos+hs;any=true;
            }
        }
        if any{self.camera.focus_bounds(lo,hi,&self.show.stage);}else{self.camera.view(0,&self.show.stage);}
        self.force_redraw=true;
    }
    pub fn edit_lamps(&mut self,change:impl Fn(&mut Program)){for id in self.sel.clone(){let mut p=self.base(id);change(&mut p);self.show.programmer.insert(id,p);}self.force_redraw=true;}
    pub fn clear_programmer(&mut self){
        if self.sel.iter().any(|id|self.show.programmer.contains_key(id)){
            self.begin_prog_fade();
            for id in &self.sel{self.show.programmer.remove(id);}
            self.notify("Cleared selected fixtures from programmer.",false);
        }else if !self.show.programmer.is_empty(){
            self.begin_prog_fade();
            self.show.programmer.clear();
            self.notify("Cleared programmer.",false);
        }
        self.force_redraw=true;
    }
    pub fn home_selected(&mut self){
        self.begin_prog_fade();
        for id in self.sel.clone(){if let Some(f)=self.show.fixture(id){self.show.programmer.insert(id,f.home);}}
        self.force_redraw=true;
    }
    pub fn locate_selected(&mut self){
        self.begin_prog_fade();
        for id in self.sel.clone(){if let Some(f)=self.show.fixture(id){
            let p=Program{dim:1.,rgb:[255,255,255],pan:0.,tilt:0.,strobe:0.,..f.home};
            self.show.programmer.insert(id,p);
        }}
        self.force_redraw=true;
        if !self.sel.is_empty(){self.notify(format!("Located {} fixtures.",self.sel.len()),false);}
    }
    /// Apply a position-pad edit: resolves any active position preset before modifying Pan or Tilt
    /// independently, and distributes Relative / Mirror (Sym) / Fan / Absolute across selected fixtures.
    pub fn edit_position(&mut self,e:crate::position_pad::PositionEdit){
        use crate::position_pad::PositionMode;
        let mut ids:Vec<u32>=self.sel.iter().copied().collect();
        ids.sort_by(|&a,&b|{
            let ax=self.show.fixture(a).map_or(0.,|f|f.pos.x);
            let bx=self.show.fixture(b).map_or(0.,|f|f.pos.x);
            ax.total_cmp(&bx).then(a.cmp(&b))
        });
        let count=ids.len();
        if count==0{return}
        let lead_id=self.sel.first().copied().unwrap_or(ids[0]);
        let lead=self.show.resolve_presets(lead_id,self.base(lead_id));
        for (slot,&id) in ids.iter().enumerate(){
            let Some(f)=self.show.fixture(id)else{continue};
            let prof=&self.show.profiles[f.profile];
            let (hp,ht)=(prof.pan.max(1.)/2.,prof.tilt.max(1.)/2.);
            let mut p=self.base(id);
            let resolved=self.show.resolve_presets(id,p);
            p.pan=resolved.pan;
            p.tilt=resolved.tilt;
            p.preset_pos=None;
            if e.flip{
                let flipped=if p.pan>=0.{p.pan-180.}else{p.pan+180.};
                p.pan=flipped.clamp(-hp,hp);
                p.tilt=(-p.tilt).clamp(-ht,ht);
            }
            if e.align_pan{p.pan=lead.pan.clamp(-hp,hp);}
            if e.align_tilt{p.tilt=lead.tilt.clamp(-ht,ht);}
            let (pan_k,tilt_k)=match e.mode{
                PositionMode::Relative|PositionMode::Absolute=>(1.,1.),
                PositionMode::Mirror=>{
                    if count<=1{(1.,1.)}
                    else if count%2==1 && slot==count/2{(0.,1.)}
                    else if slot<count/2{(1.,1.)}
                    else{(-1.,1.)}
                }
                PositionMode::Fan=>{
                    if count<=1{(1.,1.)}
                    else{let f=(slot as f32/(count-1) as f32)*2.-1.;(f,f)}
                }
            };
            if let Some(v)=e.pan{p.pan=v}
            if let Some(v)=e.tilt{p.tilt=v}
            p.pan=(p.pan+e.d_pan*pan_k).clamp(-hp,hp);
            p.tilt=(p.tilt+e.d_tilt*tilt_k).clamp(-ht,ht);
            self.show.programmer.insert(id,p);
        }
        self.force_redraw=true;
    }
    /// Apply a built-in geometric position preset (Cross, Criss-Cross, Fan Out, etc.) to selected moving fixtures.
    pub fn apply_position_preset(&mut self,preset:crate::position_presets::PositionPreset,spread:f32)->usize{
        let mut ids:Vec<u32>=self.sel.iter().copied().filter(|&id|{
            self.show.fixture(id).is_some_and(|f|{
                let ch=&self.show.profiles[f.profile].channels;
                ch.iter().any(|c|c=="pan"||c=="tilt")
            })
        }).collect();
        ids.sort_by(|&a,&b|{
            let fa=self.show.fixture(a);
            let fb=self.show.fixture(b);
            let ax=fa.map_or(0.,|f|f.pos.x);
            let bx=fb.map_or(0.,|f|f.pos.x);
            let az=fa.map_or(0.,|f|f.pos.z);
            let bz=fb.map_or(0.,|f|f.pos.z);
            ax.total_cmp(&bx).then(az.total_cmp(&bz)).then(a.cmp(&b))
        });
        let count=ids.len();
        if count==0{
            self.notify("Select moving fixtures before applying a position preset.",true);
            return 0;
        }
        self.begin_prog_fade();
        let mut sum_x=0.0_f32;
        let mut min_x=f32::INFINITY;
        let mut max_x=f32::NEG_INFINITY;
        for &id in &ids{
            if let Some(f)=self.show.fixture(id){
                sum_x+=f.pos.x;
                min_x=min_x.min(f.pos.x);
                max_x=max_x.max(f.pos.x);
            }
        }
        let cx=sum_x/count as f32;
        let span_x=(max_x-min_x).max(0.0);
        for (slot,&id) in ids.iter().enumerate(){
            let Some(f)=self.show.fixture(id).cloned() else{continue};
            let prof=&self.show.profiles[f.profile];
            let mut p=self.base(id);
            let cur=self.show.resolve_presets(id,p);
            let target=preset.target_for(&f,slot,count,cx,span_x,&self.show.stage,spread);
            let pan_sign=if f.invert_pan{-1.}else{1.};
            let tilt_sign=if f.invert_tilt{-1.}else{1.};
            let (pan,tilt)=aim(f.pos,target,f.rot,prof.pan,prof.tilt,cur.pan*pan_sign,cur.tilt*tilt_sign);
            p.pan=pan*pan_sign;
            p.tilt=tilt*tilt_sign;
            p.preset_pos=None;
            self.show.programmer.insert(id,p);
        }
        self.force_redraw=true;
        self.notify(format!("Applied {} to {count} fixtures.",preset.label()),false);
        count
    }
    /// What the preview shows (before effects): scenes, the edited programmer and running fades.
    pub fn source(&self)->Looks{self.compose(&self.show.programmer,&self.fade_from,&self.prog_fade_from)}
    /// What DMX is built from: the same as source() unless Blind keeps the live programmer apart.
    pub fn dmx_source(&self)->Looks{if self.blind{self.compose(&self.live_prog,&self.dmx_fade_from,&self.dmx_prog_fade_from)}else{self.source()}}
    fn compose(&self,programmer:&Looks,fade_from:&Looks,prog_fade_from:&Looks)->Looks{
        let mut p=self.show.resolved_scenes_only(&self.show.on_air,self.time,self.beat,&self.scene_starts);
        for (&id,&l) in programmer{p.insert(id,self.show.resolve_presets(id,l));}
        let max_len=self.fade_len.max(self.fade_pos_len).max(self.fade_col_len);
        if max_len>0.||self.fade_delay>0.{
            let dt=self.fade_elapsed-self.fade_delay;
            if dt<max_len{
                let prog=|len:f32|if len<=0.{if dt>=0.{1.}else{0.}}else{(dt/len).clamp(0.,1.)};
                let (dim_t,pos_t,col_t)=(prog(self.fade_len),prog(self.fade_pos_len),prog(self.fade_col_len));
                for (id,l) in &mut p{if let Some(a)=fade_from.get(id){*l=a.blend_parts(*l,dim_t,pos_t,col_t);}}
            }
        }
        if self.prog_fade_dur>0. && self.prog_fade_elapsed<self.prog_fade_dur{
            let t=crate::playback::smooth((self.prog_fade_elapsed/self.prog_fade_dur).clamp(0.,1.));
            for (id,l) in &mut p{if let Some(a)=prog_fade_from.get(id){*l=a.blend(*l,t);}}
        }
        // Move-In-Black: pre-position dark fixtures toward the next cue when MIB is enabled.
        if let Some(next_cue)=self.cue.and_then(|i|self.show.cues.get(i+1)){
            if next_cue.mib && next_cue.action==CueAction::Look{
                if let Some(next_sc)=self.show.scene(next_cue.scene){
                    for (id,l) in &mut p{
                        if l.dim<=0.005 && !programmer.contains_key(id){
                            if let Some(&raw_next)=next_sc.looks.get(id){
                                let next_l=self.show.resolve_presets(*id,raw_next);
                                l.pan=next_l.pan;l.tilt=next_l.tilt;l.gobo=next_l.gobo;l.gobo_rot=next_l.gobo_rot;
                                l.prism=next_l.prism;l.prism_rot=next_l.prism_rot;l.prism_rays=next_l.prism_rays;
                                l.prism_spread=next_l.prism_spread;l.prism_angle=next_l.prism_angle;
                                l.frost=next_l.frost;l.zoom=next_l.zoom;l.focus=next_l.focus;
                            }
                        }
                    }
                }
            }
        }
        p
    }
    pub fn switch_scene(&mut self,id:u32,force:bool,fade:Option<f32>){
        if let Some(held)=self.flash_held{self.flash(held,false);}
        let Some(sc)=self.show.scene(id)else{return};let dur=fade.unwrap_or(sc.fade);let was=self.show.on_air.contains(&id);
        self.start_live_fade();self.clear_live_programmer();if self.show.exclusive||force{self.show.on_air.clear()}else{self.show.on_air.retain(|i|*i!=id)}
        if !was||force{self.show.on_air.push(id);self.scene_starts.insert(id,(self.time,self.beat));}
        self.cue_lanes.retain(|_,sc|self.show.on_air.contains(sc));self.fade_elapsed=0.;self.fade_delay=0.;self.fade_len=dur;self.fade_pos_len=dur;self.fade_col_len=dur;self.scene_time=0.;self.edit_scene=Some(id);
    }
    pub fn flash(&mut self,id:u32,down:bool){
        if down && self.flash_held.is_none() && self.show.scene(id).is_some(){
            if !self.show.on_air.contains(&id){self.scene_starts.insert(id,(self.time,self.beat));}
            let active=std::mem::replace(&mut self.show.on_air,vec![id]);
            self.flash_saved=Some((active,std::mem::take(&mut self.show.programmer)));
            self.flash_live=self.blind.then(||std::mem::take(&mut self.live_prog));
            self.flash_held=Some(id);self.fade_len=0.;self.fade_delay=0.;self.fade_pos_len=0.;self.fade_col_len=0.;
        }
        if !down && self.flash_held==Some(id){if let Some((active,prog))=self.flash_saved.take(){self.show.on_air=active;self.show.programmer=prog}
            // In Blind the live programmer comes back to DMX; one stashed before Blind began was live then.
            match self.flash_live.take(){Some(l) if self.blind=>self.live_prog=l,None if self.blind=>self.live_prog=self.show.programmer.clone(),_=>{}}
            self.flash_held=None;self.fade_len=0.;self.fade_delay=0.;self.fade_pos_len=0.;self.fade_col_len=0.;}
    }
    pub fn release(&mut self){self.freeze=None;self.strobe_pad=false;self.burst=None;self.fx_triggers.clear();self.cue_lanes.clear();self.clear_live_programmer();self.prog_fade_dur=0.;self.flash_live=None;self.show.on_air.clear();self.fade_len=0.;self.fade_delay=0.;self.fade_pos_len=0.;self.fade_col_len=0.;self.strobe=false;self.flash_held=None;self.flash_saved=None;self.playing=false;self.tc_run=false;self.cue=None}
    pub fn trigger_fx(&mut self,kind:FxKind){
        if self.pyro_locked{
            self.notify("Pyro safety lock is active — unlock Pyro Safe to fire effects.",true);
            return;
        }
        if self.fx_loop && self.fx_triggers.iter().any(|t|t.kind==kind&&t.repeat_beats.is_some()){
            self.fx_triggers.retain(|t|!(t.kind==kind&&t.repeat_beats.is_some()));
            self.force_redraw=true;
            self.notify(format!("Stopped {} loop.",kind.label()),false);
            return;
        }
        let fract=self.beat.rem_euclid(1.);
        let start_beat=match self.fx_quant{
            BeatQuant::Now=>self.beat,
            BeatQuant::Beat=>if fract<0.04{self.beat}else{self.beat.floor()+1.0},
            BeatQuant::Bar=>{
                let bar_pos=self.beat.rem_euclid(4.);
                if bar_pos<0.04{self.beat}else{(self.beat/4.0).floor()*4.0+4.0}
            }
        };
        let dur=if self.fx_beats.is_finite(){self.fx_beats.clamp(0.25,16.)}else{1.};
        let repeat_beats=self.fx_loop.then_some(if self.fx_quant==BeatQuant::Bar{4.0_f32.max(dur)}else{dur.max(1.0)});
        let beats_per_s=self.show.bpm.max(1.)*self.speed()/60.;
        let on_beats=repeat_beats.map_or(dur,|p|p*0.75);
        let max_secs=(on_beats/beats_per_s).min(FX_MAX_BURST_S);
        self.fx_triggers.push(FxTrigger{kind,start_beat,end_beat:start_beat+dur,repeat_beats,duty:0.75,max_secs,on_since:None,cut:None,fired:false});
        self.force_redraw=true;
        if self.fx_quant==BeatQuant::Now||start_beat<=self.beat+0.05{
            self.notify(format!("Fired {} on beat!",kind.label()),false);
        }else{
            self.notify(format!("Armed {} for next {}.",kind.label(),if self.fx_quant==BeatQuant::Bar{"bar"}else{"beat"}),false);
        }
    }
    pub fn fx_state(&self,kind:FxKind)->(bool,bool){
        let (mut armed,mut firing)=(false,false);
        for t in &self.fx_triggers{
            if t.kind!=kind{continue}
            if let Some((is_armed,lvl))=fx_level(t,self.beat){
                armed|=is_armed;
                firing|=lvl>0.01;
            }
        }
        (armed,firing)
    }
    pub fn sync_downbeat(&mut self){self.beat=(self.beat/4.0).round()*4.0;self.notify("Beat 1 synced.",false);}
    pub fn clear_fx_triggers(&mut self){self.fx_triggers.clear();self.force_redraw=true;}
    /// Engaging the lock also drops every running or armed pyro/laser trigger, so unlocking never resumes an old loop.
    pub fn set_pyro_locked(&mut self,on:bool){
        if on{self.fx_triggers.clear();self.unlock_hold.clear();}
        else if self.pyro_locked{self.unlock_hold=self.pyro_masks().into_keys().collect();}
        self.pyro_locked=on;
        self.force_redraw=true;
    }
    /// The FX speed master as used: finite and within 0.25–4×.
    pub fn speed(&self)->f32{if self.speed_mult.is_finite(){self.speed_mult.clamp(0.25,4.)}else{1.}}
    /// Pyro/laser fixtures by the one classifier in the model, with the absolute (universe, slot)
    /// channels the lock holds for each.
    fn pyro_masks(&self)->std::collections::BTreeMap<u32,(bool,Vec<(u16,usize)>)>{
        self.show.fixtures.iter().filter_map(|f|{
            let m=self.show.pyro_mask(f)?;let a=(f.address as usize).saturating_sub(1);
            Some((f.id,(m.whole,m.channels.iter().map(|i|a+i).filter(|c|*c<512).map(|c|(f.universe,c)).collect())))
        }).collect()
    }
    pub fn record(&mut self){
        let mut looks=self.source();if self.selected_only{looks.retain(|id,_|self.sel.contains(id))}
        if looks.is_empty(){self.notify("Select or patch fixtures before recording a scene.",true);return}
        let first=self.sel.first().and_then(|i|looks.get(i)).or_else(||looks.values().next()).copied().unwrap_or_default();
        let id=self.show.id();let name=if self.new_scene.trim().is_empty()||self.new_scene=="New scene"{format!("Scene {:02}",self.show.scenes.len()+1)}else{self.new_scene.clone()};
        self.show.scenes.push(crate::model::Scene{id,name:name.clone(),color:first.rgb,page:self.scene_page,flash:false,fade:0.5,looks,level:1.,chase:Default::default(),merge:Default::default()});
        self.selected_cue_scene=id;
        // In Blind the new scene is stored but not put live.
        if self.blind{self.edit_scene=Some(id);self.notify(format!("Recorded {name} in Blind (not live)."),false);return}
        self.switch_scene(id,true,Some(0.));self.notify(format!("Recorded {name}."),false);
    }
    pub fn fire_cue(&mut self,i:usize){
        let Some(c)=self.show.cues.get(i).cloned()else{return};
        if let Some(held)=self.flash_held{self.flash(held,false);}
        match c.action{
            CueAction::Strobe{duration,rate,mode,white}=>self.burst=Some((self.time+duration,rate,mode,white)),
            CueAction::Blackout{all:true}=>{self.start_live_fade();self.cue_lanes.clear();self.show.on_air.clear();self.clear_live_programmer();self.fade_elapsed=0.;self.fade_delay=c.delay.max(0.);self.fade_len=c.fade.max(0.);self.fade_pos_len=self.fade_len;self.fade_col_len=self.fade_len;},
            action=>{
                let was_empty=self.cue_lanes.is_empty();self.start_live_fade();self.clear_live_programmer();
                if was_empty{self.show.on_air.clear();}
                if let Some(prev)=self.cue_lanes.remove(&c.track){if !self.cue_lanes.values().any(|id|*id==prev){self.show.on_air.retain(|id|*id!=prev);}}
                if action==CueAction::Look && self.show.scene(c.scene).is_some(){
                    self.cue_lanes.insert(c.track,c.scene);self.show.on_air.retain(|id|*id!=c.scene);self.show.on_air.push(c.scene);
                    self.scene_starts.insert(c.scene,(self.time,self.beat));self.edit_scene=Some(c.scene);self.scene_time=0.;
                }
                self.fade_elapsed=0.;self.fade_delay=c.delay.max(0.);self.fade_len=c.fade.max(0.);
                self.fade_pos_len=c.pos_fade.unwrap_or(c.fade).max(0.);self.fade_col_len=c.color_fade.unwrap_or(c.fade).max(0.);
            }
        }
        self.cue=Some(i);self.last_trigger=self.time;
    }
    pub fn go(&mut self,back:bool){let n=self.show.cues.len();if n==0{return}let i=match self.cue{Some(i) if back=>i.saturating_sub(1),Some(i)=>(i+1).min(n-1),None=>0};self.fire_cue(i);}
    pub fn tap(&mut self){if self.tap_times.back().is_some_and(|t|self.time-*t>2.){self.tap_times.clear()}self.tap_times.push_back(self.time);if self.tap_times.len()>6{self.tap_times.pop_front();}if self.tap_times.len()>1{let sec=self.time-self.tap_times[0];if sec>0.15{self.show.bpm=(60.*(self.tap_times.len()-1) as f32/sec).clamp(20.,400.).round();}}}
    fn finalize_evaluated(&self,out:&mut Looks){
        let mut counts=[0usize;16];
        for p in out.values(){if p.fx<16{counts[p.fx]+=1}}
        let mut slots=[0usize;16];
        for f in &self.show.fixtures{
            if let Some(l)=out.get_mut(&f.id){
                let k=l.fx.min(15);
                *l=evaluate(*l,slots[k],counts[k],self.beat,&self.show,f);
                slots[k]+=1;
                l.dim*=self.show.master;
            }
        }
        for g in &self.show.groups{
            if g.level<0.9999{
                let gl=g.level.clamp(0.,1.);
                for id in &g.fixtures{if let Some(l)=out.get_mut(id){l.dim*=gl;}}
            }
        }
        if !self.fx_triggers.is_empty(){
            let beat_now=self.beat;
            let active_fx:Vec<(FxKind,f32)>=self.fx_triggers.iter().filter_map(|t|{
                fx_level(t,beat_now).and_then(|(_,lvl)|(lvl>0.001).then_some((t.kind,lvl)))
            }).collect();
            for f in &self.show.fixtures{
                let Some(pf)=self.show.profiles.get(f.profile) else{continue};
                if !pf.is_effect(){continue}
                let lvl=active_fx.iter().filter(|(k,_)|k.matches_profile(&pf.kind)).map(|(_,l)|*l).fold(0f32,f32::max);
                if lvl>0.001{
                    if let Some(l)=out.get_mut(&f.id){l.dim=l.dim.max(lvl*self.show.master);}
                }
            }
        }
    }
    fn apply_post_fx(&self,out:&mut Looks){
        let lit:Vec<_>=self.show.fixtures.iter().filter_map(|f|out.get(&f.id).filter(|p|p.dim>0.).map(|_|f.id)).collect();
        let (_,rate,mode,white)=self.burst.unwrap_or((0.,self.strobe_rate,self.strobe_mode,self.strobe_white));
        if self.strobe{for (i,id) in lit.iter().enumerate(){if let Some(l)=out.get_mut(id){if !crate::playback::strobe_lit(mode,self.time,rate,i,lit.len()){l.dim=0.;}if white{l.rgb=[255;3];}}}}
        if self.black{for l in out.values_mut(){l.dim=0.;}}
    }
    pub fn tick(&mut self,ctx:&Context){
        let now=ctx.input(|i|i.time);let dt=if self.last_time<0.{0.}else{(now-self.last_time).max(0.) as f32};self.last_time=now;self.time+=dt;self.scene_time+=dt;self.beat+=dt*(self.show.bpm*self.speed())/60.;self.fade_elapsed+=dt;self.prog_fade_elapsed+=dt;
        if self.tc_run{let prev=self.playhead;self.playhead+=dt;
            let mut due:Vec<(usize,f32)>=self.show.cues.iter().enumerate().filter(|(_,c)|c.timed&&(c.at>prev||prev==0.)&&c.at<=self.playhead).map(|(i,c)|(i,c.at)).collect();due.sort_by(|a,b|a.1.total_cmp(&b.1));for (i,_) in due{self.fire_cue(i);}
            if !self.show.cues.is_empty()&&self.show.music.is_none()&&self.playhead>=self.show.cues.iter().map(|c|c.at+c.hold.max(c.fade)).fold(0.,f32::max){self.tc_run=false}
        }else if self.playing{if let Some(i)=self.cue{if let Some(c)=self.show.cues.get(i){if self.time-self.last_trigger>=c.hold.max(c.fade).max(0.05) && (self.auto_follow||c.follow){if i+1<self.show.cues.len(){self.fire_cue(i+1)}else{self.playing=false}}}}}
        if let Some(result)=self.track_job.as_ref().and_then(|rx|rx.try_recv().ok()){self.track_job=None;match result{Ok(track)=>{self.show.bpm=track.bpm;self.show.music=Some(track);self.dirty=true;self.notify("Reference audio analysed.",false)},Err(e)=>self.notify(e,true)}}
        if self.tc_run{if let Some(track)=&self.show.music{if self.playhead>=track.duration{self.tc_run=false;}else if !self.player.active(){if let Err(e)=self.player.start(&track.path,self.playhead){self.tc_run=false;self.notify(e,true)}}}}
        if !self.tc_run && self.player.active(){self.player.stop();}
        self.process_midi();
        if let Some(rx)=&self.artnet_scan{
            if let Ok(nodes)=rx.try_recv(){
                let n=nodes.len();self.artnet_nodes=nodes;self.artnet_scan=None;
                self.notify(if n==0{"No Art-Net nodes replied.".into()}else{format!("Found {n} Art-Net node(s).")},false);
            }
        }
        if let Some(remote)=&self.remote{
            let acts:Vec<_>=remote.actions.try_iter().collect();for act in acts{use crate::remote::Action;match act{Action::Go=>self.go(false),Action::Back=>self.go(true),Action::Release=>self.release(),Action::Blackout=>self.black=!self.black,Action::Master{value}=>self.show.master=value,Action::Scene{id}=>self.switch_scene(id,false,None)}}
            if let Some(remote)=&self.remote{let scenes:Vec<_>=self.show.scenes.iter().filter(|s|s.page==self.scene_page).map(|s|(s.id,&s.name,s.color,self.show.on_air.contains(&s.id))).collect();
                if let Ok(data)=serde_json::to_vec(&serde_json::json!({"name":self.show.name,"black":self.black,"master":self.show.master,"scenes":scenes})){remote.publish(data);}}
        }
        let (beat_now,time_now)=(self.beat,self.time);
        if self.pyro_locked{self.fx_triggers.clear();}
        // A burst ends when its beat envelope ends or when it has been on for max_secs, whichever is first.
        self.fx_triggers.retain_mut(|t|{
            let Some((_,lvl))=eval_fx_trigger(t,beat_now)else{return false};
            let cycle=fx_cycle(t,beat_now);
            if lvl>0.001 && t.cut!=Some(cycle){
                t.fired=true;
                let since=*t.on_since.get_or_insert(time_now);
                if time_now-since>=t.max_secs{if t.repeat_beats.is_none(){return false}t.cut=Some(cycle);t.on_since=None;}
            }else{
                t.on_since=None;
                if t.repeat_beats.is_none()&&t.fired{return false}
            }
            true
        });
        let pyro=self.pyro_masks();
        let whole=|id:&u32|pyro.get(id).is_some_and(|m|m.0);
        let mut out=self.source();
        self.finalize_evaluated(&mut out);
        if self.burst.is_some_and(|(until,_,_,_)|self.time>=until){self.burst=None;}
        // Only a key pressed while Shift is down makes a chord; keys already held (Tab freeze, a flash key) do not.
        let (shift,chord)=ctx.input(|i|(i.modifiers.shift,i.events.iter().any(|e|matches!(e,Event::Key{key,pressed:true,repeat:false,..} if *key!=Key::Tab))));
        if !shift{self.shift_chord=false}else if chord{self.shift_chord=true}
        self.strobe=self.burst.is_some()||self.strobe_pad||self.screen==Screen::Perform&&!self.shift_chord&&ctx.input(|i|i.focused&&i.modifiers.shift&&!i.pointer.any_down())&&!ctx.wants_keyboard_input();

        let previous=self.freeze.as_ref().is_some_and(|f|f.0);
        let held=self.freeze_pad||(self.screen==Screen::Perform&&ctx.input(|i|i.focused&&i.key_down(Key::Tab))&&!ctx.wants_keyboard_input());
        if held!=previous{
            // A new freeze holds what each side shows now: the preview look, and in Blind the DMX look.
            if self.freeze.is_none(){self.freeze_dmx=if self.blind{self.dmx_looks.clone()}else{self.live.clone()};}
            let last=self.freeze.take().map(|f|f.2).unwrap_or_else(||self.live.clone());self.freeze=Some((held,self.time,last));
        }
        let freeze_advance=self.freeze.as_ref().map(|(on,start,_)|{let elapsed=self.time-*start;if *on{1.-crate::playback::smooth(elapsed/0.3)}else{crate::playback::smooth(elapsed/0.5)}});
        if let Some((on,start,frozen))=&mut self.freeze{
            let elapsed=self.time-*start;let advance=freeze_advance.unwrap_or(1.);
            for (id,p) in &mut out{if whole(id){continue}let old=frozen.entry(*id).or_insert(*p);*old=old.blend(*p,advance);*p=*old;}
            if !*on && elapsed>=0.5{self.freeze=None;}
        }
        self.apply_post_fx(&mut out);

        let dmx_source=if self.blind{
            let mut dmx_out=self.dmx_source();
            self.finalize_evaluated(&mut dmx_out);
            if let Some(advance)=freeze_advance{
                for (id,p) in &mut dmx_out{if whole(id){continue}let old=self.freeze_dmx.entry(*id).or_insert(*p);*old=old.blend(*p,advance);*p=*old;}
            }
            self.apply_post_fx(&mut dmx_out);
            self.dmx_looks.clone_from(&dmx_out);
            Some(dmx_out)
        }else{
            if let Some((_,_,frozen))=&self.freeze{self.freeze_dmx.clone_from(frozen);}
            None
        };

        self.levels=output::frames(&self.show,dmx_source.as_ref().unwrap_or(&out),self.beat);
        for (&(u,ch),&val) in &self.parked{if ch<512{let frame=self.levels.entry(u).or_insert([0;512]);frame[ch]=val;}}
        // After unlock, a pyro fixture stays held until its level has been zero once: a whole machine by its
        // look level and any parked/overridden channel, a laser module of a multi-function light by its bytes.
        if !self.unlock_hold.is_empty(){
            let mut hold=std::mem::take(&mut self.unlock_hold);
            let looks=dmx_source.as_ref().unwrap_or(&out);
            hold.retain(|id|{
                let Some((whole,chs))=pyro.get(id)else{return false};
                let f=self.show.fixture(*id);
                let byte=|&(u,c):&(u16,usize)|self.levels.get(&u).map_or(0,|b|b[c]);
                let forced=|&(u,c):&(u16,usize)|self.parked.contains_key(&(u,c))||f.is_some_and(|f|f.universe==u&&f.channels.contains_key(&(c+1-f.address as usize)));
                let zero=if *whole{looks.get(id).is_none_or(|l|l.dim<=0.004)&&chs.iter().filter(|c|forced(c)).all(|c|byte(c)==0)}else{chs.iter().all(|c|byte(c)==0)};
                !zero
            });
            self.unlock_hold=hold;
        }
        // The pyro lock: the last step before frames leave.
        for (id,(is_whole,chs)) in &pyro{
            if !(self.pyro_locked||self.unlock_hold.contains(id)){continue}
            for &(u,c) in chs{if let Some(b)=self.levels.get_mut(&u){b[c]=0;}}
            if *is_whole{if let Some(l)=out.get_mut(id){l.dim=0.;}}
        }
        let hazard:Vec<(u16,usize)>=pyro.values().flat_map(|m|m.1.iter().copied()).collect();

        self.spinning=false;
        self.phases.retain(|id,_|out.contains_key(id));
        for f in &self.show.fixtures {
            let Some(p)=out.get(&f.id) else{continue};
            let profile=&self.show.profiles[f.profile];
            let o=crate::optics::optics(profile,p);
            if o.gobo_spin==0. && !o.prism && !o.shake && o.gobo!=Some(usize::MAX){continue}
            let active=p.rendered_rgb().into_iter().max().unwrap_or(0)>2;
            let lit=active && profile.shutter_lit(p.strobe,self.time);
            self.phases.entry(f.id).or_default().advance(o,dt,lit);
            self.spinning |= active && (o.prism && o.prism_spin!=0. || o.gobo.is_some() && (o.gobo_spin!=0. || o.shake || o.gobo==Some(usize::MAX)));
        }
        self.live=out;
        if let Err(e)=self.output.tick(&self.levels,&hazard){self.output.stop();self.notify(format!("Output stopped. {e}"),true);}
    }
    pub fn store_preset(&mut self,kind:PresetKind,name:&str)->u32{
        let ids:Vec<u32>=if self.sel.is_empty(){self.show.fixtures.iter().map(|f|f.id).collect()}else{self.sel.iter().copied().collect()};
        let mut looks=Looks::new();
        for &id in &ids{looks.insert(id,self.base(id));}
        let universal=looks.values().next().copied();
        let pid=self.show.id();
        let label=if name.trim().is_empty(){format!("Preset {:02}",self.show.presets.len()+1)}else{name.trim().to_owned()};
        self.show.presets.push(Preset{id:pid,name:label.clone(),kind,looks,universal});
        for id in ids{
            let mut p=self.base(id);
            match kind{
                PresetKind::Position=>p.preset_pos=Some(pid),
                PresetKind::Color=>p.preset_color=Some(pid),
                PresetKind::Beam=>p.preset_beam=Some(pid),
                PresetKind::All=>{p.preset_pos=Some(pid);p.preset_color=Some(pid);p.preset_beam=Some(pid);}
                PresetKind::Dimmer=>{}
            }
            self.show.programmer.insert(id,p);
        }
        self.force_redraw=true;
        self.notify(format!("Stored preset {label}."),false);
        pid
    }
    pub fn apply_preset(&mut self,preset_id:u32){
        let Some(pr)=self.show.preset(preset_id).cloned() else{return};
        if self.sel.is_empty(){self.notify("Select fixtures before applying a preset.",true);return}
        self.begin_prog_fade();
        for id in self.sel.clone(){
            let Some(val)=pr.looks.get(&id).or(pr.universal.as_ref()).copied() else{continue};
            let mut p=self.base(id);
            match pr.kind{
                PresetKind::Dimmer=>p.dim=val.dim,
                PresetKind::Position=>{p.pan=val.pan;p.tilt=val.tilt;p.preset_pos=Some(pr.id);}
                PresetKind::Color=>{p.rgb=val.rgb;p.white=val.white;p.amber=val.amber;p.uv=val.uv;p.preset_color=Some(pr.id);}
                PresetKind::Beam=>{
                    p.gobo=val.gobo;p.gobo_rot=val.gobo_rot;p.prism=val.prism;p.prism_rot=val.prism_rot;
                    p.prism_rays=val.prism_rays;p.prism_spread=val.prism_spread;p.prism_angle=val.prism_angle;
                    p.frost=val.frost;p.zoom=val.zoom;p.focus=val.focus;p.preset_beam=Some(pr.id);
                }
                PresetKind::All=>{
                    p.dim=val.dim;p.pan=val.pan;p.tilt=val.tilt;p.rgb=val.rgb;p.white=val.white;p.amber=val.amber;p.uv=val.uv;
                    p.gobo=val.gobo;p.gobo_rot=val.gobo_rot;p.prism=val.prism;p.prism_rot=val.prism_rot;
                    p.prism_rays=val.prism_rays;p.prism_spread=val.prism_spread;p.prism_angle=val.prism_angle;
                    p.frost=val.frost;p.zoom=val.zoom;p.focus=val.focus;
                    p.preset_pos=Some(pr.id);p.preset_color=Some(pr.id);p.preset_beam=Some(pr.id);
                }
            }
            self.show.programmer.insert(id,p);
        }
        self.force_redraw=true;
        self.notify(format!("Applied preset {}.",pr.name),false);
    }
    pub fn update_preset(&mut self,preset_id:u32){
        let targets:Vec<u32>=if !self.sel.is_empty(){self.sel.iter().copied().collect()}
            else if !self.show.programmer.is_empty(){self.show.programmer.keys().copied().collect()}
            else{self.show.preset(preset_id).map(|p|p.looks.keys().copied().collect()).unwrap_or_default()};
        let mut updated=Looks::new();
        for id in targets{updated.insert(id,self.base(id));}
        let uni=updated.values().next().copied();
        if let Some(pr)=self.show.presets.iter_mut().find(|p|p.id==preset_id){
            for (id,val) in updated{pr.looks.insert(id,val);}
            if uni.is_some(){pr.universal=uni;}
            let name=pr.name.clone();
            self.force_redraw=true;
            self.notify(format!("Updated preset {name}."),false);
        }
    }
    pub fn delete_preset(&mut self,preset_id:u32){
        self.show.presets.retain(|p|p.id!=preset_id);
        let clear_ref=|p:&mut Program|{
            if p.preset_pos==Some(preset_id){p.preset_pos=None;}
            if p.preset_color==Some(preset_id){p.preset_color=None;}
            if p.preset_beam==Some(preset_id){p.preset_beam=None;}
        };
        for p in self.show.programmer.values_mut(){clear_ref(p);}
        for s in &mut self.show.scenes{
            for p in s.looks.values_mut(){clear_ref(p);}
            for st in &mut s.chase.steps{for p in st.looks.values_mut(){clear_ref(p);}}
        }
        self.force_redraw=true;
        self.notify("Removed preset.",false);
    }
    pub fn run_command_line(&mut self,raw:&str)->Result<String,String>{
        let trimmed=raw.trim();
        if trimmed.is_empty(){return Err("Enter a command.".into())}
        let norm=trimmed.replace('@'," at ").replace(','," ").replace("thru","..").replace("THRU","..").replace("through","..");
        let raw_tokens:Vec<String>=norm.split_whitespace().map(|s|s.to_owned()).collect();
        let mut tokens:Vec<String>=Vec::with_capacity(raw_tokens.len());
        let mut i=0;
        while i<raw_tokens.len(){
            if i+2<raw_tokens.len() && raw_tokens[i+1]==".."{
                tokens.push(format!("{}..{}",raw_tokens[i],raw_tokens[i+2]));
                i+=3;
            }else{
                tokens.push(raw_tokens[i].clone());
                i+=1;
            }
        }
        let lc:Vec<String>=tokens.iter().map(|t|t.to_ascii_lowercase()).collect();
        match lc[0].as_str(){
            "clearall"=> {self.show.programmer.clear();self.force_redraw=true;return Ok("Cleared programmer.".into())}
            "clear"|"clr"=>{
                if lc.get(1).map(String::as_str)==Some("all"){self.show.programmer.clear();self.force_redraw=true;return Ok("Cleared programmer.".into())}
                self.clear_programmer();return Ok("Cleared selected programmer values.".into())
            }
            "blackout"|"bo"=>{
                self.black=match lc.get(1).map(String::as_str){Some("on")=>true,Some("off")=>false,_=>!self.black};
                return Ok(format!("Blackout {}.",if self.black{"on"}else{"off"}));
            }
            "blind"=>{
                match lc.get(1).map(String::as_str){
                    Some("on")=>self.set_blind(true),
                    Some("off")=>self.set_blind(false),
                    Some("apply")=>self.apply_blind(),
                    _=>self.set_blind(!self.blind),
                }
                return Ok(if self.blind{"Blind mode on.".into()}else{"Blind mode off (live).".into()});
            }
            "pt"|"progtime"=>{
                let s:f32=lc.get(1).and_then(|v|v.strip_suffix('s').unwrap_or(v).parse().ok()).ok_or("Specify programmer fade seconds (0–10).")?;
                self.prog_fade=s.clamp(0.,10.);
                return Ok(format!("Programmer fade time {:.1} s.",self.prog_fade));
            }
            "speed"=>{
                let m:f32=lc.get(1).and_then(|v|v.strip_suffix('x').unwrap_or(v).parse().ok()).ok_or("Specify FX speed multiplier (0.25–4).")?;
                if !m.is_finite(){return Err("Speed must be a number from 0.25 to 4.".into())}
                self.speed_mult=m.clamp(0.25,4.);
                return Ok(format!("Speed master {:.2}×.",self.speed_mult));
            }
            "pyro"=>{
                let on=match lc.get(1).map(String::as_str){Some("lock"|"safe")=>true,Some("unlock"|"arm")=>false,_=>!self.pyro_locked};
                self.set_pyro_locked(on);
                return Ok(if self.pyro_locked{"Pyro safety lock enabled.".into()}else{"Pyro armed.".into()});
            }
            "go"=>{self.go(false);return Ok("Go.".into())}
            "back"|"go-"=>{self.go(true);return Ok("Back.".into())}
            "home"=>{self.home_selected();return Ok("Home applied.".into())}
            "locate"|"highlight"=>{self.locate_selected();return Ok("Located selected fixtures.".into())}
            "cue"|"goto"=>{
                let n:usize=lc.get(1).and_then(|s|s.parse().ok()).filter(|&n: &usize|n>=1&&n<=self.show.cues.len()).ok_or("Cue number out of range.")?;
                self.fire_cue(n-1);return Ok(format!("Fired Cue {n}."));
            }
            "scene"|"sc"=>{
                let q=tokens.get(1..).unwrap_or(&[]).join(" ");
                let sid=if let Ok(n)=q.parse::<usize>(){self.show.scenes.get(n.saturating_sub(1)).map(|s|s.id)}else{
                    let ql=q.to_ascii_lowercase();
                    self.show.scenes.iter().find(|s|s.name.eq_ignore_ascii_case(&q)||s.name.to_ascii_lowercase().contains(&ql)).map(|s|s.id)
                }.ok_or("Scene not found.")?;
                self.switch_scene(sid,false,None);return Ok(format!("Activated scene {q}."));
            }
            "preset"|"pr"=>{
                let q=tokens.get(1..).unwrap_or(&[]).join(" ");
                let pid=if let Ok(n)=q.parse::<usize>(){self.show.presets.get(n.saturating_sub(1)).map(|p|p.id)}else{
                    let ql=q.to_ascii_lowercase();
                    self.show.presets.iter().find(|p|p.name.eq_ignore_ascii_case(&q)||p.name.to_ascii_lowercase().contains(&ql)).map(|p|p.id)
                }.ok_or("Preset not found.")?;
                self.apply_preset(pid);return Ok(format!("Applied preset {q}."));
            }
            "pos"|"position"=>{
                let q=tokens.get(1..).unwrap_or(&[]).join(" ");
                let pr=crate::position_presets::PositionPreset::from_name(&q)
                    .ok_or_else(||if q.is_empty(){"Specify a position preset (cross, crisscross, fanout, v, a…).".into()}else{format!("Unknown position preset '{q}'.")})?;
                let n=self.apply_position_preset(pr,1.0);
                if n==0{return Err("Select moving fixtures first.".into())}
                return Ok(format!("Applied {} to {n} fixture(s).",pr.label()));
            }
            "color"|"col"=>{
                let name=lc.get(1).ok_or("Specify a color name.")?;
                let rgb=named_color(name).ok_or_else(||format!("Unknown color '{name}'."))?;
                if self.sel.is_empty(){return Err("Select fixtures first.".into())}
                self.edit_lamps(|p|{p.rgb=rgb;p.preset_color=None;});return Ok(format!("Set color to {name}."));
            }
            "unpark"=>{
                if lc.get(1).map(String::as_str)==Some("all"){self.parked.clear();return Ok("Unparked all channels.".into())}
                let (u,ch)=parse_dmx_addr(lc.get(1).ok_or("Specify a channel.")?,self.mon_u)?;
                self.parked.remove(&(u,ch));return Ok(format!("Unparked U{u}.Ch{}.",ch+1));
            }
            "park"=>{
                let (u,ch)=parse_dmx_addr(lc.get(1).ok_or("Specify channel.")?,self.mon_u)?;
                let val_tok=if lc.get(2).map(String::as_str)==Some("at"){lc.get(3)}else{lc.get(2)}.ok_or("Specify DMX value (0-255 or %).").map(String::as_str)?;
                let v=parse_dmx_val(val_tok)?;
                self.parked.insert((u,ch),v);return Ok(format!("Parked U{u}.Ch{} at {v}.",ch+1));
            }
            _=>{}
        }
        let at_pos=lc.iter().position(|t|t=="at");
        let (target,rhs)=if let Some(pos)=at_pos{(&lc[..pos],Some(&lc[pos+1..]))}
            else if matches!(lc[0].as_str(),"full"|"out"|"zero"|"dim"){(&[][..],Some(&lc[..]))}
            else{(&lc[..],None)};
        if !target.is_empty(){
            let t0=target[0].as_str();
            if matches!(t0,"group"|"g"){
                let q=target.get(1..).unwrap_or(&[]).join(" ");
                let g=if let Ok(n)=q.parse::<usize>(){self.show.groups.get(n.saturating_sub(1))}else{
                    self.show.groups.iter().find(|g|g.name.eq_ignore_ascii_case(&q)||g.name.to_ascii_lowercase().contains(&q))
                }.ok_or("Group not found.")?;
                self.sel=g.fixtures.iter().copied().collect();self.inspector=0;
            }else if t0=="odd"||t0=="even"{
                let want_even=t0=="even";
                let next:BTreeSet<u32>=self.show.fixtures.iter().enumerate()
                    .filter(|(idx,f)|(idx%2==1)==want_even && (self.sel.is_empty()||self.sel.contains(&f.id)))
                    .map(|(_,f)|f.id).collect();
                self.sel=next;self.inspector=0;
            }else{
                let spec=if matches!(t0,"fix"|"fixture"|"f"){&target[1..]}else{target};
                if spec.is_empty(){return Err("Specify fixtures or a command.".into())}
                let indices=parse_fixture_indices(spec,self.show.fixtures.len()).ok_or("Invalid fixture selection.")?;
                self.sel=indices.into_iter().filter_map(|idx|self.show.fixtures.get(idx).map(|f|f.id)).collect();
                self.object=None;self.inspector=0;
            }
        }
        if let Some(rhs)=rhs{
            if rhs.is_empty(){return Err("Missing value after 'at'.".into())}
            let tok=if rhs[0]=="dim"&&rhs.len()>1{&rhs[1]}else{&rhs[0]};
            if self.sel.is_empty(){return Err("Select fixtures first.".into())}
            if let Some(rgb)=named_color(tok){
                self.edit_lamps(|p|{p.rgb=rgb;p.preset_color=None;});
                return Ok(format!("Set {} fixtures to {tok}.",self.sel.len()));
            }
            let level=match tok.as_str(){
                "full"=>1.0,
                "out"|"zero"=>0.0,
                s=>{
                    let clean=s.strip_suffix('%').unwrap_or(s);
                    let pct:f32=clean.parse().map_err(|_|format!("Invalid level '{s}'."))?;
                    (pct/100.).clamp(0.,1.)
                }
            };
            self.edit_lamps(|p|p.dim=level);
            return Ok(format!("{} fixtures @ {:.0}%.",self.sel.len(),level*100.));
        }
        Ok(format!("Selected {} fixture(s).",self.sel.len()))
    }
    fn animated_screen(&self)->bool {
        self.show.stage.objects.iter().any(|o|matches!(o.kind.as_str(),"LED wall"|"LED floor")&&o.surface.content==crate::stage_tools::Content::Animated)
    }
    pub fn active_effects(&self)->bool {
        self.show.fixtures.iter().any(|f|self.show.profiles.get(f.profile).is_some_and(|p|p.is_effect())&&self.live.get(&f.id).map_or(f.home.dim,|l|l.dim)>0.004)
    }
    pub fn is_animating(&self)->bool {
        let fade_end=self.fade_delay+self.fade_len.max(self.fade_pos_len).max(self.fade_col_len);
        self.playing||self.tc_run||self.strobe||self.spinning||self.animated_screen()||self.active_effects()
            ||!self.fx_triggers.is_empty()
            ||self.fade_elapsed<fade_end||self.prog_fade_elapsed<self.prog_fade_dur||self.live.values().any(|l|l.fx>0||l.tilt_saw.is_some()||l.strobe>0.01)
            ||self.freeze.is_some()||self.show.on_air.iter().filter_map(|id|self.show.scene(*id)).any(|s|s.chase.steps.len()>1)
    }
    pub fn preview_fps(&self)->u32 {[24,30,40,60][self.quality]}
    #[allow(dead_code)]
    pub fn texture(&mut self,ctx:&Context,w:usize,h:usize){
        let _=self.texture_with_options(ctx,w,h,false);
    }
    pub fn texture_with_options(&mut self,ctx:&Context,w:usize,h:usize,fast_haze:bool)->Option<f32>{
        let mut hasher=DefaultHasher::new();(w,h,self.grid,self.cutaway,self.geometry_revision).hash(&mut hasher);
        for f in [self.camera.yaw,self.camera.pitch,self.camera.distance,self.camera.target.x,self.camera.target.y,self.camera.target.z]{f.to_bits().hash(&mut hasher)}
        let geometry_key=hasher.finish();
        self.beams.hash(&mut hasher);
        let static_key=hasher.finish();
        let fps=self.preview_fps() as f32;
        if self.spinning || self.live.values().any(|p|p.strobe>0.01) || self.animated_screen() || self.active_effects() {
            ((self.time*fps) as u64).hash(&mut hasher);
        }
        let k=hasher.finish();
        if self.stage_frame.is_some() && self.stage_key==k && self.drawn_looks==self.live{return None}
        let static_changed=geometry_key!=self.last_geometry_key || static_key!=self.last_static_key;
        if self.stage_frame.is_some() && !self.force_redraw && !static_changed && self.time>self.last_stage_time && (self.time-self.last_stage_time)<(0.9/fps) {
            return None;
        }
        let start=std::time::Instant::now();
        let frame=self.stage_cache.draw_with_options(geometry_key,&self.show,&self.live,&self.camera,w,h,self.grid,self.beams,self.time,self.cutaway,&self.phases,fast_haze);
        let elapsed_ms=start.elapsed().as_secs_f32()*1000.;
        self.drawn_looks.clone_from(&self.live);
        if let Some(t)=&mut self.tex{t.set(frame.pixels.clone(),TextureOptions::LINEAR)}else{self.tex=Some(ctx.load_texture("Stage preview",frame.pixels.clone(),TextureOptions::LINEAR))}
        self.stage_key=k;self.last_geometry_key=geometry_key;self.last_static_key=static_key;self.last_stage_time=self.time;self.force_redraw=false;self.stage_frame=Some(frame);
        Some(elapsed_ms)
    }
    /// Opens a screen. Leaving a screen drops any held freeze/strobe pad, as releasing the key would.
    pub fn go_to(&mut self,screen:Screen){
        self.screen=screen;self.last_screen[screen.mode() as usize]=screen;
        self.transform_drag=None;self.strobe_pad=false;self.freeze_pad=false;
        // Full view hides the rail and the top bar; it only exists on screens with a stage.
        if !screen.has_stage(){self.big=false;}
        match screen{Screen::Stage=>{self.tool=1;self.inspector=1;self.sidebar=true;}Screen::Looks=>{self.tool=0;self.sidebar=true;}Screen::Perform=>self.tool=0,_=>{}}
    }
    /// Opens the screen last used in a mode.
    pub fn go_mode(&mut self,mode:Mode){self.go_to(self.last_screen[mode as usize]);}
    /// Editing is off in Show mode. The Show-mode guards that read this come later.
    #[allow(dead_code)]
    pub fn editing_allowed(&self)->bool{self.screen.mode()!=Mode::Show}
    pub fn ask_file(&mut self,a:FileAction){self.file=Some(a);self.overwrite=false;self.filename=if a.writing(){let name=self.show.name.replace(['/','\\',':'],"-");self.path.as_deref().or(self.source_path.as_deref()).and_then(Path::parent).unwrap_or_else(||Path::new("")).join(format!("{name}.{}",a.ext())).to_string_lossy().into_owned()}else{String::new()};}
    pub fn save_current(&mut self){if let Some(p)=self.path.clone(){match files::save(&p,&self.show){Ok(())=>{self.dirty=false;self.notify("Show saved.",false)},Err(e)=>self.notify(e,true)}}else{self.ask_file(FileAction::Save)}}
    pub fn replace(&mut self,a:Replace,ctx:&Context,confirmed:bool){
        if self.dirty&&!confirmed{self.confirm=Some(a);return}self.confirm=None;
        match a{
            Replace::Close=>{self.allow_close=true;ctx.send_viewport_cmd(ViewportCommand::Close)}
            Replace::Open=>self.ask_file(FileAction::Open),
            Replace::Empty=>self.reset(Show::default(),None),
            Replace::Demo=>self.reset(Show::demo(),None),
            Replace::Concert=>self.reset(Show::concert(),None),
        }
    }
    fn reset(&mut self,s:Show,path:Option<PathBuf>){
        self.output.stop();
        let (gpu,use_gpu,screen,last)=(self.gpu.take(),self.use_gpu,self.screen,self.last_screen);
        *self=Self::new(s);
        self.gpu=gpu;self.use_gpu=use_gpu;self.last_screen=last;self.go_to(screen);
        self.path=path;self.reset_history=true;
    }
    pub fn do_file(&mut self,a:FileAction,p:PathBuf)->Result<(),String>{
        if a.writing() && p.exists() && self.source_path.as_ref().and_then(|x|x.canonicalize().ok()).is_some_and(|src|p.canonicalize().ok()==Some(src)){return Err("Choose a new destination to preserve the imported show.".into())}
        if a.writing() && p.exists() && !(a==FileAction::Save && self.path.as_ref()==Some(&p)) && !self.overwrite{self.overwrite=true;return Ok(())}
        match a{
            FileAction::Client=>{crate::client::export(&p,&self.show,&self.live,self.time,&self.phases)?;self.notify("Interactive client stage exported.",false);}
            FileAction::Artwork=>{
                let obj=self.show.stage.objects.iter_mut().find(|o|Some(o.id)==self.object).ok_or("Choose an LED screen or a floor plan.")?;
                if !matches!(obj.kind.as_str(),"LED wall"|"LED floor"|"Floor plan"){return Err("Choose a screen or floor plan.".into())}
                let art=crate::stage_tools::Artwork::load(&p)?;
                if obj.kind=="Floor plan" {obj.size.z=obj.size.x*art.height as f32/art.width as f32;}
                obj.surface.artwork=Some(std::sync::Arc::new(art));obj.surface.content=crate::stage_tools::Content::Image;self.notify("Placed artwork on the stage.",false);
            }
            FileAction::Music=>{self.player.stop();self.tc_run=false;let (tx,rx)=std::sync::mpsc::channel();std::thread::spawn(move||{let _=tx.send(crate::music::load(&p));});self.track_job=Some(rx);self.notify("Analysing the reference audio…",false);}
            FileAction::Open=>{let mut desk=Self::open_document(&p)?;desk.reset_history=true;desk.gpu=self.gpu.take();desk.use_gpu=self.use_gpu;desk.last_screen=self.last_screen;desk.go_to(self.screen);self.output.stop();*self=desk;self.notify(if self.source_path.is_some(){"Imported a new show copy."}else{"Opened show."},false);}
            FileAction::Save=>{files::save(&p,&self.show)?;self.path=Some(p);self.dirty=false;self.reset_history=true;self.notify("Show saved.",false);}
            FileAction::Import=>{let n=files::import_patch(&p,&mut self.show)?;self.notify(n,false);}
            FileAction::Mesh=>{if self.show.stage.objects.len()>=300{return Err("The scenery limit is 300 objects.".into())}let mut o=files::import_mesh(&p)?;o.id=self.show.id();o.pos.y+=self.show.stage.height;let id=o.id;self.show.stage.objects.push(o);self.select(id,false);self.go_to(Screen::Stage);self.notify("Added model to the stage.",false);}
            FileAction::Image=>{let img=image::ImageReader::open(&p).map_err(|e|e.to_string())?.with_guessed_format().map_err(|e|e.to_string())?.decode().map_err(|e|e.to_string())?.thumbnail(256,256).to_rgb8();
                let px=&mut self.show.pixels;px.image_w=img.width() as usize;px.image_h=img.height() as usize;px.image=img.pixels().map(|p|p.0).collect();px.mode=3;self.notify("Image ready in the pixel mapper.",false);}
            FileAction::Patch=>{files::atomic(&p,files::csv(&self.show).as_bytes())?;self.notify("Patch exported.",false);}
            FileAction::Report=>{files::atomic(&p,files::report(&self.show).as_bytes())?;self.notify("Show report exported.",false);}
            FileAction::View=>{let f=render::StageCache::default().draw(0,&self.show,&self.live,&self.camera,1600,900,self.grid,self.beams,self.time,self.cutaway,&self.phases);save_image(&p,&f.pixels)?;self.notify("Stage image exported.",false);}
        }
        if matches!(a,FileAction::Import|FileAction::Mesh|FileAction::Artwork){self.geometry_revision=self.geometry_revision.wrapping_add(1);}
        self.file=None;self.overwrite=false;Ok(())
    }
    pub fn undo(&mut self,redo:bool){let other=if redo{self.redo.pop()}else{self.undo.pop_back()};if let Some(other)=other{let old=std::mem::replace(&mut self.show,other);if redo{self.undo.push_back(old)}else{self.redo.push(old)}self.reconcile();self.geometry_revision=self.geometry_revision.wrapping_add(1);self.reset_history=true;self.dirty=true;self.notify(if redo{"Redone."}else{"Undone."},false)}}
    fn reconcile(&mut self){self.sel.retain(|i|self.show.fixtures.iter().any(|f|f.id==*i));if !self.show.stage.objects.iter().any(|o|Some(o.id)==self.object){self.object=None}
        self.cue_track=self.cue_track.min(self.show.tracks.len().saturating_sub(1));self.scene_page=self.scene_page.min(self.show.pages.len().saturating_sub(1));self.patch_profile=self.patch_profile.min(self.show.profiles.len().saturating_sub(1));self.cue=self.cue.filter(|i|*i<self.show.cues.len());}
    fn shortcuts(&mut self,ctx:&Context){
        if ctx.wants_keyboard_input()||self.file.is_some()||self.confirm.is_some(){return}
        let keys=ctx.input(|i|i.events.clone());
        for e in keys{if let Event::Key{key,pressed,repeat:false,modifiers,..}=e{
            if modifiers.command{if pressed{match key{Key::S=>if modifiers.shift{self.ask_file(FileAction::Save)}else{self.save_current()},Key::O=>self.replace(Replace::Open,ctx,false),Key::N=>self.replace(Replace::Empty,ctx,false),Key::Z=>self.undo(modifiers.shift),Key::Y=>self.undo(true),Key::B=>if modifiers.shift{self.apply_blind()}else{self.set_blind(!self.blind)},Key::Num1=>self.go_mode(Mode::Build),Key::Num2=>self.go_mode(Mode::Program),Key::Num3=>self.go_mode(Mode::Show),Key::Comma=>self.go_mode(Mode::Setup),_=>{}}}continue}
            if pressed&&key==Key::F&&modifiers.shift&&!modifiers.command&&self.screen.has_stage(){self.focus_selected();continue}
            if pressed&&key==Key::Slash&&!modifiers.any(){self.cmd_focus=true;continue}
            if pressed&&key==Key::Escape{if self.big{self.big=false}else{self.release()}continue}
            if key==Key::Space{if pressed{self.black=!self.black}continue}
            if self.screen==Screen::Stage && (key==Key::W||key==Key::E) && !modifiers.any(){if pressed{self.tool=if key==Key::W{1}else{3};}continue}
            if !modifiers.any(){let s=key.name().to_lowercase();if s.len()==1{if let Some(i)=KEYS.find(&s){let sc=self.show.scenes.iter().filter(|s|s.page==self.scene_page).nth(i).cloned();
                if let Some(sc)=sc{if sc.flash{self.flash(sc.id,pressed);}else if pressed{self.switch_scene(sc.id,false,None)}}}}}
        }}
    }
    /// In Show, holding Tab is freeze, so egui must not move keyboard focus with it:
    /// a focused button would block the freeze key. A Tab pressed while a text field has
    /// focus (or a file/confirm dialog is open) stays ordinary focus traversal, so keys typed
    /// after it never reach the shortcuts. Decided once per press, from the focus held before it.
    fn hold_tab_focus(&mut self,ctx:&Context){
        if !ctx.input(|i|i.key_down(Key::Tab)){self.tab_hold=None;return}
        let typing=*self.tab_hold.get_or_insert_with(||self.file.is_some()||self.confirm.is_some()
            ||ctx.memory(|m|m.focused()).is_some_and(|id|text_edit::TextEditState::load(ctx,id).is_some()));
        if typing||self.screen!=Screen::Perform{return}
        ctx.memory_mut(|m|if let Some(id)=m.focused(){m.surrender_focus(id)});
    }
    pub fn ui(&mut self,ctx:&Context){
        let changed_input=ctx.input(|i|i.pointer.any_down()||i.events.iter().any(|e|matches!(e,Event::PointerButton{..}|Event::Text(_)|Event::Key{pressed:true,..}|Event::Paste(_)|Event::MouseWheel{..})));
        let before=changed_input.then(||self.show.clone());self.reset_history=false;
        self.hold_tab_focus(ctx);self.shortcuts(ctx);self.tick(ctx);
        if ctx.input(|i|i.viewport().close_requested()) && self.dirty && !self.allow_close{ctx.send_viewport_cmd(ViewportCommand::CancelClose);self.confirm=Some(Replace::Close);}
        self.chrome(ctx);self.dialogs(ctx);self.hold_tab_focus(ctx);
        if let Some(old)=before{self.camera.fit_growth(&old.stage,&self.show.stage);if old.stage!=self.show.stage||old.fixtures!=self.show.fixtures||old.profiles!=self.show.profiles{self.geometry_revision=self.geometry_revision.wrapping_add(1);}if old!=self.show{self.force_redraw=true;if !self.reset_history{self.dirty=true;if !self.grouped{if self.undo.len()==32{self.undo.pop_front();}self.undo.push_back(old);self.redo.clear();}self.grouped=ctx.input(|i|i.pointer.any_down());}}}
        if !ctx.input(|i|i.pointer.any_down()){self.grouped=false;}
        let fade_end=self.fade_delay+self.fade_len.max(self.fade_pos_len).max(self.fade_col_len);
        let moving=self.playing||self.tc_run||self.strobe||!self.fx_triggers.is_empty()||self.fade_elapsed<fade_end||self.prog_fade_elapsed<self.prog_fade_dur||self.live.values().any(|l|l.fx>0||l.tilt_saw.is_some()||l.strobe>0.01)||self.screen==Screen::Pixels||self.freeze.is_some()||self.show.on_air.iter().filter_map(|id|self.show.scene(*id)).any(|s|s.chase.steps.len()>1);
        let preview=self.screen.has_stage() && (self.spinning || self.animated_screen() || self.active_effects() || moving);
        let io=self.output.enabled() || self.remote.is_some() || self.midi.connected();
        let interval=if preview {1./f64::from(self.preview_fps())} else if matches!(self.screen.mode(),Mode::Program|Mode::Show) {0.033} else {0.15};
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(if io||moving{interval.min(0.025)}else{interval}));
    }
}
pub fn save_image(path:&Path,img:&ColorImage)->Result<(),String>{
    let rgba:Vec<_>=img.pixels.iter().flat_map(|c|c.to_array()).collect();let mut bytes=std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut bytes,&rgba,img.size[0] as u32,img.size[1] as u32,image::ColorType::Rgba8,image::ImageFormat::Png).map_err(|e|e.to_string())?;
    files::atomic(path,bytes.get_ref())
}
#[cfg(target_os="macos")]
pub fn browse(save:bool,suggest:&str)->Result<Option<String>,String>{
    let suffix=if save{"choose file name with prompt \"Choose a destination\" default name item 1 of argv"}else{"choose file with prompt \"Choose a file to open\""};
    let script=format!("on run argv\ntry\nset picked to {suffix}\nreturn POSIX path of picked\non error number -128\nreturn \"\"\nend try\nend run");
    let r=std::process::Command::new("/usr/bin/osascript").args(["-e",&script,"--",suggest]).output().map_err(|e|e.to_string())?;
    if !r.status.success(){return Err("The file picker could not open. Enter a path in the field.".into())}let p=String::from_utf8_lossy(&r.stdout).trim().to_owned();Ok((!p.is_empty()).then_some(p))
}
fn named_color(s:&str)->Option<[u8;3]>{
    Some(match s{
        "red"=>[255,32,32],"green"=>[40,245,80],"blue"=>[45,110,255],
        "cyan"=>[50,235,255],"magenta"=>[245,55,245],"yellow"=>[255,220,40],
        "amber"|"orange"=>[255,145,25],"pink"=>[255,105,180],
        "white"=>[255,255,255],"warm"=>[255,214,160],"uv"|"purple"=>[140,45,255],
        _=>return None,
    })
}
fn parse_dmx_addr(s:&str,default_u:u16)->Result<(u16,usize),String>{
    if let Some((u,c))=s.split_once('.'){
        let uni:u16=u.parse().map_err(|_|"Invalid universe.")?;
        let ch:usize=c.parse::<usize>().map_err(|_|"Invalid channel.")?.checked_sub(1).filter(|&i|i<512).ok_or("Channel must be 1..=512.")?;
        Ok((uni.max(1),ch))
    }else{
        let ch:usize=s.parse::<usize>().map_err(|_|"Invalid channel.")?.checked_sub(1).filter(|&i|i<512).ok_or("Channel must be 1..=512.")?;
        Ok((default_u.max(1),ch))
    }
}
fn parse_dmx_val(s:&str)->Result<u8,String>{
    if let Some(p)=s.strip_suffix('%'){
        let pct:f32=p.parse().map_err(|_|"Invalid DMX percentage.")?;
        Ok((pct.clamp(0.,100.)*2.55).round() as u8)
    }else{
        s.parse::<u8>().map_err(|_|"DMX value must be 0..=255 or %.".into())
    }
}
fn parse_fixture_indices(spec:&[String],count:usize)->Option<Vec<usize>>{
    let mut out=Vec::new();
    for tok in spec{
        match tok.as_str(){
            "all"=>out.extend(0..count),
            "none"|"clear"=>out.clear(),
            _ if tok.contains("..")=>{
                let (a,b)=tok.split_once("..")?;
                let a:usize=a.parse().ok()?;let b:usize=b.parse().ok()?;
                if a==0||b==0{return None}
                let (lo,hi)=if a<=b{(a,b)}else{(b,a)};
                for k in lo..=hi{if k<=count{out.push(k-1);}}
            }
            _ if tok.contains('-')=>{
                let (a,b)=tok.split_once('-')?;
                let a:usize=a.parse().ok()?;let b:usize=b.parse().ok()?;
                if a==0||b==0{return None}
                let (lo,hi)=if a<=b{(a,b)}else{(b,a)};
                for k in lo..=hi{if k<=count{out.push(k-1);}}
            }
            _=>{
                let n:usize=tok.parse().ok()?;
                if n==0||n>count{return None}
                out.push(n-1);
            }
        }
    }
    Some(out)
}

