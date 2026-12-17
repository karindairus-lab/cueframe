mod timecode;
mod versions;
mod media;
mod follow;
pub(crate) use follow::ClockSource;
use crate::{files,mode::{Mode,Screen},model::*,output::{self,Frames,Output},render::{self,Camera}};
use eframe::egui::*;
use std::{collections::{BTreeMap,BTreeSet,VecDeque},path::{Path,PathBuf}};
use std::hash::{DefaultHasher,Hash,Hasher};
#[derive(Clone,Copy,Debug,PartialEq)]
pub enum FileAction{Open,Save,Import,Mesh,Image,Patch,Report,PatchReport,PdfPlot,ExportExr,ExportHdr,ExportGdtf,ExportMvr,ReimportMvrDiff,View,Music,Artwork,Client,Movie}
impl FileAction{
    pub fn title(self)->&'static str{match self{Self::Movie=>"Export ProRes video",Self::Client=>"Export interactive stage",Self::Artwork=>"Choose stage artwork",Self::Music=>"Reference audio",Self::Open=>"Open show",Self::Save=>"Save show",Self::Import=>"Import fixture profiles or patch",Self::Mesh=>"Import an OBJ model",Self::Image=>"Import a pixel image",Self::Patch=>"Export patch CSV",Self::Report=>"Export show report",Self::PatchReport=>"Export console patch report",Self::PdfPlot=>"Export lighting plot (.pdf)",Self::ExportExr=>"Export OpenEXR frame (.exr)",Self::ExportHdr=>"Export Radiance frame (.hdr)",Self::ExportGdtf=>"Export GDTF profile",Self::ExportMvr=>"Export MVR scene",Self::ReimportMvrDiff=>"Re-import MVR (Diff)",Self::View=>"Export stage image"}}
    pub fn writing(self)->bool{matches!(self,Self::Save|Self::Patch|Self::Report|Self::PatchReport|Self::PdfPlot|Self::ExportExr|Self::ExportHdr|Self::ExportGdtf|Self::ExportMvr|Self::View|Self::Client|Self::Movie)}
    pub fn ext(self)->&'static str{match self{Self::Save=>"lumora",Self::Patch=>"csv",Self::Report|Self::PatchReport=>"txt",Self::PdfPlot=>"pdf",Self::ExportExr=>"exr",Self::ExportHdr=>"hdr",Self::ExportGdtf=>"gdtf",Self::ExportMvr=>"mvr",Self::Movie=>"mov",Self::View=>"png",Self::Client=>"html",_=>""}}
    pub fn format_badge(self)->&'static str{match self{Self::Save=>".lumora",Self::Open=>".lumora · .json",Self::Patch=>".csv",Self::Report|Self::PatchReport=>".txt",Self::PdfPlot=>".pdf",Self::ExportExr=>".exr",Self::ExportHdr=>".hdr",Self::ExportGdtf=>".gdtf",Self::ExportMvr|Self::ReimportMvrDiff=>".mvr",Self::Movie=>".mov",Self::View=>".png",Self::Client=>".html",Self::Import=>".gdtf · .qxf · .json · .mvr · .xml · .csv · .fxt · .pff",Self::Mesh=>".obj",Self::Image|Self::Artwork=>".png · .jpg",Self::Music=>"Audio / Video"}}
    pub fn dialog_prompt(self)->&'static str{match self{Self::Save=>"Save show as (.lumora)",Self::Open=>"Open show (.lumora, .json)",Self::Patch=>"Export patch CSV (.csv)",Self::Report=>"Export show report (.txt)",Self::PatchReport=>"Export console patch report (.txt)",Self::PdfPlot|Self::ExportExr|Self::ExportHdr=>self.title(),Self::ExportGdtf=>"Export GDTF profile (.gdtf)",Self::ExportMvr=>"Export MVR scene (.mvr)",Self::ReimportMvrDiff=>"Re-import MVR diff (.mvr)",Self::Movie=>"Export ProRes video (.mov)",Self::View=>"Export stage image (.png)",Self::Client=>"Export interactive stage (.html)",Self::Import=>"Import fixture or patch (.gdtf, .qxf, .json, .mvr, .xml, .csv, .fxt, .pff)",Self::Mesh=>"Import 3D model (.obj)",Self::Image|Self::Artwork=>"Choose image (.png, .jpg)",Self::Music=>"Choose reference audio or video"}}
    pub fn normalize_write_path(self,path:PathBuf)->PathBuf{
        if !self.writing(){return path}
        let ext=self.ext();
        if path.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case(ext)){return path}
        if self==Self::Save && path.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case("cueframe")||e.eq_ignore_ascii_case("json")){return path.with_extension("lumora")}
        if self==Self::Client && path.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case("htm")){return path.with_extension("html")}
        let mut os=path.into_os_string();os.push(".");os.push(ext);PathBuf::from(os)
    }
}
#[derive(Clone,Debug,Default)]
pub struct LiveTestState{
    pub fixture_id:Option<u32>,
    pub saved_channels:Option<(u32,BTreeMap<usize,u8>)>,
    pub saved_dmx_driven:Option<bool>,
    pub active:bool,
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
pub const OSC_TARGETS:[&str;14]=[
    "go","back","release","blackout","tap","sync","master","speed",
    "cue","scene","scene_flash","scene_level","group","preset",
];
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
#[derive(Clone,Debug,Default)]
pub(crate) struct LaneFade{
    pub ease:bool,
    wheel_dark: Vec<(u32,f32)>,
    pub from:Looks,
    pub elapsed:f32,
    pub delay:f32,
    pub len:f32,
    pub out_len:f32,
    pub pos_len:f32,
    pub col_len:f32,
    pub beam_len:f32,
    pub fixtures:BTreeSet<u32>,
}
impl LaneFade{
    pub fn max_len(&self)->f32{self.len.max(self.out_len).max(self.pos_len).max(self.col_len).max(self.beam_len)}
}
pub struct Desk{
    pub(crate) tc:timecode::Playback,
    pub(crate) alternate:Option<versions::Version>,
    version_job:Option<std::sync::mpsc::Receiver<Result<versions::Version,String>>>,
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
    pub remote:Option<crate::remote::Remote>,pub midi:crate::midi::Input,pub player:crate::music::Player,pub movie_settings:[u32;3],pub movie_job:Option<std::sync::mpsc::Receiver<Result<(),String>>>,pub track_job:Option<media::Import>,pub music_sections:bool,pub every_bars:usize,pub after_save:Option<Replace>,pub floating_inspector:bool,pub flash_saved:Option<(Vec<u32>,Looks)>,pub show:Show,pub path:Option<PathBuf>,pub dirty:bool,pub screen:Screen,pub last_screen:[Screen;4],pub tab_hold:Option<bool>,pub inspector:usize,pub prog_tab:usize,pub sel:BTreeSet<u32>,pub object:Option<u32>,
    pub camera:Camera,pub grid:bool,pub beams:bool,pub labels:bool,pub tool:usize,pub big:bool,pub scene_page:usize,pub edit_scene:Option<u32>,
    pub stage_frame:Option<render::Frame>,pub tex:Option<TextureHandle>,stage_cache:render::StageCache,drawn_looks:Looks,drawn_cells:CellLooks,
    pub gpu:Option<std::sync::Arc<std::sync::Mutex<render::gpu::GpuStage>>>,pub use_gpu:bool,
    pub(crate) phases:crate::optics::Phases,pub(crate) spinning:bool,pub quality:usize,stage_key:u64,last_geometry_key:u64,last_static_key:u64,last_stage_time:f32,pub(crate) force_redraw:bool,pub(crate) render_ema_ms:f32,pub(crate) drs_level:usize,pub(crate) drs_hold:u8,pub(crate) geometry_revision:u64,pub scene_time:f32,pub beat:f32,pub time:f32,last_time:f64,
    pub black:bool,pub strobe:bool,pub playing:bool,pub tc_run:bool,pub playhead:f32,pub cue:Option<usize>,pub auto_follow:bool,
    fade_from:Looks,pub(crate) fade_elapsed:f32,pub(crate) fade_len:f32,fade_out_len:f32,fade_delay:f32,fade_pos_len:f32,fade_col_len:f32,fade_beam_len:f32,last_trigger:f32,pub selected_cue_scene:u32,pub snap:usize,
    blind_wheel:BTreeMap<u32,(usize,usize,f32)>,wheel_blackout:BTreeMap<u32,(usize,usize,f32)>,pub hold_cmd:Option<(&'static str,f32)>,pub reset_pulses:BTreeMap<(u32,usize),(u8,f32)>,
    pub smoke_manual:bool,pub smoke_timer_on:bool,pub smoke_burst_s:f32,pub smoke_interval_s:f32,pub smoke_timer_elapsed:f32,
    pub fixture_editor:crate::fixture_editor::FixtureEditorState,
    pub patch_view_grid:bool,pub patch_grid_drag:Option<(u32,f32,bool)>,pub patch_allow_link:bool,
    pub live:Looks,pub live_cells:CellLooks,pub levels:Frames,pub output:Output,pub mon_u:u16,pub mon_page:usize,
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
    pub cam_goal:Option<Camera>,pub work_light:f32,pub bloom_strength:f32,pub floor_gloss:f32,pub lens_flare:f32,pub axis_lock:Option<u8>,
    pub box_select:Option<(Pos2,Pos2)>,pub palette_open:bool,pub palette_query:String,pub palette_sel:usize,pub palette_focus:bool,
    pub stage_hover_id:Option<u32>,pub aim_preview:Option<V>,
    pub stage_view_mode:usize,pub layout_proj:usize,pub layout_filter:usize,pub layout_zoom:f32,pub layout_pan:Vec2,
    pub layout_box:Option<(Pos2,Pos2)>,pub layout_hover_id:Option<u32>,
    pub sel_order:Vec<u32>,pub active_layout:usize,pub layout_arrange:bool,pub layout_show_order:bool,
    pub motor_physics:bool,motor_settling:bool,
    pub osc:crate::osc::OscServer,
    pub dmx_in:crate::output::DmxInput,
    pub dmx_in_port:u16,
    pub dmx_in_sacn:bool,
    pub dmx_in_frames:Frames,
    preview_events:VecDeque<output::InputEvent>,
    preview_input:Frames,
    routing:crate::dmx_decode::Routing,
    pub(crate) external:follow::External,
    pub tc_flywheel:crate::output::TimecodeFlywheel,
    pub tc_out_artnet:bool,
    pub tc_out_mtc:bool,
    pub remote_subtab:usize,
    pub output_subtab:usize,
    pub artnet_responder:crate::output::ArtNetResponder,
    pub rdm:crate::rdm::RdmController,
    pub mvr_xchange:crate::mvr_xchange::Station,
    pub rdm_node_ip:String,
    pub rdm_universe:u16,
    pub rdm_pending_write:Option<crate::rdm::PendingRdmWrite>,
    pub rdm_edit_addr:BTreeMap<String,u16>,
    pub rdm_edit_pers:BTreeMap<String,u8>,
    pub live_test:LiveTestState,
    pub usb_probe_msg:String,
    osc_last_feedback:(Vec<u32>,bool,f32,Option<usize>,Vec<f32>),
    tc_artnet_accum:f32,
    pub audio_in:crate::audio_in::LiveAudio,
    pub ai_cfg:crate::auto_show::AiShowConfig,
    pub al_ritmo:crate::auto_show::AlRitmoState,
    pub ai_config_open:bool,
    pub al_ritmo_config_open:bool,
    pub favorites_open:bool,
    pub stage_popout:bool,
    pub stage_popout_pin:bool,
    pub stage_second_screen:bool,
    pub venue_rig_open:bool,
    pub venue_rig_name:String,
    pub venue_rig_path:String,
    pub backups_open:bool,
    autosave_elapsed:f32,
    clock_seconds:f64,clock_beat:f64,clock_tc:f64,
    pub lang:crate::i18n::Lang,
    pub sel_objects:BTreeSet<u32>,
    pub copied_objects:Vec<Object>,
    pub rehearsal:Option<crate::rehearsal::Preview>,
    pub physics:crate::physics::PhysicsEngine,
    pub dmx_driven_preview:bool,
    pub dmx_in_mode:crate::model::DmxInMode,
    pub store_active_only:bool,
    pub align_mode:crate::model::AlignMode,

    mib_blend:BTreeMap<u32,(Program,f32)>,
    eval_target_buf:Vec<Program>,
    eval_base_buf:Vec<Program>,
    pub(crate) lane_fades:BTreeMap<usize,LaneFade>,
    pub rig_topo:Option<(u64,usize,crate::rig_topology::RigTopology)>,
    pub visual_analyzer:crate::visual_sync::VisualAnalyzer,
    pub visual_features:crate::visual_sync::VisualFrameFeatures,
    pub auto_director:crate::auto_director::LiveAutoDirector,
    pub track_recognizer:crate::audio_in::TrackRecognizer,
    pub auto_setlist:crate::auto_director::SetlistManager,
    auto_haze_active:bool,
}
impl Default for Desk{fn default()->Self{Self::new(Show::demo())}}
impl Desk{
    pub fn open_document(path:&Path)->Result<Self,String>{
        let (show,notes)=files::open(path)?;let mut desk=Self::new(show);
        desk.physics.snap(&Looks::new());
        let is_lumora=path.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case("lumora"));
        if let Some(notes)=notes{desk.source_path=Some(path.to_owned());desk.import_notes=notes;desk.import_report=true;desk.dirty=true;desk.path=None;}
        else if !is_lumora{desk.source_path=Some(path.to_owned());desk.path=None;}
        else{desk.path=Some(path.to_owned());}
        Ok(desk)
    }
    pub fn new(mut show:Show)->Self{
        show.ensure_group_ids();show.migrate_midi_groups();
        let mut ai_cfg=crate::auto_show::AiShowConfig::default();
        if let Some(slot)=show.media_slots.iter().find(|s|Some(s.id)==show.active_media_slot){
            Self::slot_config(&mut ai_cfg,slot);
        }else if show.music.is_none() && show.media_slots.is_empty(){
            ai_cfg.beam_combo=crate::auto_director::BeamCombo::Mix;
            ai_cfg.allow_strobe=false;
        }
        // Bind pre-versioned favorites once, before any cue edits or media switch.
        for i in 0..show.favorites.len(){
            let fav=&show.favorites[i];
            if fav.kind==FavoriteKind::Cue && fav.cue_key.is_none(){
                let index=fav.id as usize;
                let key=show.cues.get(index).and_then(|c|c.pin).unwrap_or_else(||show.id());
                if let Some(c)=show.cues.get_mut(index){c.pin=Some(key);}
                show.favorites[i].cue_key=Some(key);
            }
        }
        let mut camera=Camera::default();camera.fit_growth(&Stage::default(),&show.stage);
        let sel=show.fixtures.first().map(|f|BTreeSet::from([f.id])).unwrap_or_default();let sel_order:Vec<u32>=sel.iter().copied().collect();let sid=show.scenes.first().map(|s|s.id).unwrap_or(0);
        let (init_work_light,init_bloom,init_floor_gloss,init_lens_flare)=(show.stage.work_light.clamp(0.,1.),show.stage.bloom.clamp(0.,1.2),show.stage.floor_gloss.clamp(0.,1.),show.stage.lens_flare.clamp(0.,1.2));
        Self{external:Default::default(),version_job:None,alternate:None,tc:Default::default(),import_notes:vec![],import_report:false,source_path:None,cue_lanes:Default::default(),burst:None,cue_track:0,only_empty:true,new_track:String::new(),scene_starts:Default::default(),draft_steps:vec![],freeze:None,freeze_pad:false,strobe_pad:false,strobe_rate:8.,strobe_mode:0,strobe_white:false,blind:false,prog_fade:0.,speed_mult:1.,pyro_locked:true,show_dock_tab:0,prog_fade_from:Looks::new(),prog_fade_elapsed:0.,prog_fade_dur:0.,live_prog:Looks::new(),dmx_fade_from:Looks::new(),dmx_prog_fade_from:Looks::new(),freeze_dmx:Looks::new(),dmx_looks:Looks::new(),flash_live:None,fx_quant:BeatQuant::Beat,fx_beats:1.,fx_loop:false,fx_triggers:vec![],library:None,library_query:String::new(),library_modes:vec![],library_open:false,library_kind:None,library_channels:0,library_pick:None,library_mode:None,hall_open:false,hall:[20.,25.,4.],led_layout_open:false,led_layout_replace:false,stage_snap:0.05,transform_drag:None,cutaway:false,remote:None,midi:Default::default(),player:Default::default(),movie_settings:[10,25,4],movie_job:None,track_job:None,music_sections:true,every_bars:4,after_save:None,floating_inspector:false,flash_saved:None,show,path:None,dirty:false,screen:Screen::Looks,tab_hold:None,last_screen:[Screen::Stage,Screen::Looks,Screen::Perform,Screen::Output],inspector:0,prog_tab:0,sel,object:None,camera,grid:true,beams:true,labels:false,tool:0,big:false,scene_page:0,edit_scene:None,stage_frame:None,tex:None,gpu:None,use_gpu:true,stage_key:0,last_geometry_key:0,last_static_key:0,last_stage_time:-1.,force_redraw:true,render_ema_ms:8.,drs_level:0,drs_hold:0,stage_cache:Default::default(),drawn_looks:Looks::new(),drawn_cells:CellLooks::new(),phases:Default::default(),spinning:false,quality:2,geometry_revision:0,scene_time:0.,beat:0.,time:0.,last_time:-1.,black:false,strobe:false,playing:false,tc_run:false,playhead:0.,cue:None,auto_follow:true,fade_from:Looks::new(),fade_elapsed:0.,fade_len:0.,fade_out_len:0.,fade_delay:0.,fade_pos_len:0.,fade_col_len:0.,fade_beam_len:0.,last_trigger:0.,selected_cue_scene:sid,snap:0,blind_wheel:Default::default(),wheel_blackout:Default::default(),hold_cmd:None,reset_pulses:Default::default(),smoke_manual:false,smoke_timer_on:false,smoke_burst_s:5.0,smoke_interval_s:180.0,smoke_timer_elapsed:0.0,fixture_editor:Default::default(),patch_view_grid:false,patch_grid_drag:None,patch_allow_link:false,live:Looks::new(),live_cells:CellLooks::new(),levels:Frames::new(),output:Output::default(),mon_u:1,mon_page:0,parked:Default::default(),park_selected:None,preset_kind:PresetKind::All,preset_name:String::new(),cmd_input:String::new(),cmd_focus:false,artnet_nodes:vec![],artnet_scan:None,usb_ports:vec![],filter:String::new(),patch_profile:0,patch_u:1,patch_a:1,patch_n:1,patch_name:"Wash".into(),floor:false,add_object:0,show_patch:false,show_objects:false,palette_name:"New palette".into(),group_name:"New group".into(),new_page:"New page".into(),new_scene:String::new(),msg:String::new(),msg_error:false,file:None,filename:String::new(),overwrite:false,confirm:None,allow_close:false,undo:VecDeque::new(),redo:vec![],grouped:false,reset_history:false,tap_times:VecDeque::new(),status_time:0.,sidebar:true,help:false,flash_held:None,selected_only:false,shift_chord:false,unlock_hold:BTreeSet::new(),cam_goal:None,work_light:init_work_light,bloom_strength:init_bloom,floor_gloss:init_floor_gloss,lens_flare:init_lens_flare,axis_lock:None,box_select:None,palette_open:false,palette_query:String::new(),palette_sel:0,palette_focus:false,stage_hover_id:None,aim_preview:None,stage_view_mode:0,layout_proj:0,layout_filter:0,layout_zoom:1.0,layout_pan:Vec2::ZERO,layout_box:None,layout_hover_id:None,sel_order,active_layout:0,layout_arrange:false,layout_show_order:true,motor_physics:true,motor_settling:false,osc:Default::default(),dmx_in:Default::default(),dmx_in_port:6454,dmx_in_sacn:false,dmx_in_frames:Frames::new(),preview_events:VecDeque::new(),preview_input:Frames::new(),routing:Default::default(),tc_flywheel:Default::default(),tc_out_artnet:false,tc_out_mtc:false,remote_subtab:0,output_subtab:0,artnet_responder:Default::default(),rdm:Default::default(),mvr_xchange:Default::default(),rdm_node_ip:"127.0.0.1".into(),rdm_universe:1,rdm_pending_write:None,rdm_edit_addr:BTreeMap::new(),rdm_edit_pers:BTreeMap::new(),live_test:LiveTestState::default(),usb_probe_msg:String::new(),osc_last_feedback:(vec![],false,-1.0,None,vec![]),tc_artnet_accum:0.0,audio_in:Default::default(),ai_cfg,al_ritmo:Default::default(),ai_config_open:false,al_ritmo_config_open:false,favorites_open:false,stage_popout:false,stage_popout_pin:false,stage_second_screen:false,venue_rig_open:false,venue_rig_name:String::new(),venue_rig_path:String::new(),backups_open:false,autosave_elapsed:0.,clock_seconds:0.,clock_beat:0.,clock_tc:0.,lang:crate::i18n::Lang::default(),sel_objects:BTreeSet::new(),copied_objects:vec![],rehearsal:None,physics:crate::physics::PhysicsEngine::default(),dmx_driven_preview:false,dmx_in_mode:crate::model::DmxInMode::Htp,store_active_only:false,align_mode:crate::model::AlignMode::Off,mib_blend:BTreeMap::new(),eval_target_buf:Vec::new(),eval_base_buf:Vec::new(),lane_fades:BTreeMap::new(),rig_topo:None,visual_analyzer:Default::default(),visual_features:Default::default(),auto_director:Default::default(),track_recognizer:Default::default(),auto_setlist:Default::default(),auto_haze_active:false}
    }
    pub fn init_gpu(&mut self,gl:std::sync::Arc<eframe::glow::Context>){
        if let Ok(stage)=render::gpu::GpuStage::new(gl){
            self.gpu=Some(std::sync::Arc::new(std::sync::Mutex::new(stage)));
        }
    }
    pub fn gpu_frame(&mut self,w:usize,h:usize)->std::sync::Arc<render::gpu::GpuFrameInput>{
        self.gpu_frame_for(w, h, true)
    }
    pub(crate) fn gpu_frame_for(&mut self,w:usize,h:usize,realtime:bool)->std::sync::Arc<render::gpu::GpuFrameInput>{
        let mut hasher=DefaultHasher::new();(self.cutaway,self.geometry_revision).hash(&mut hasher);
        let static_key=hasher.finish();
        let owned_preview;
        let preview=if let Some(frame)=self.tc.preview.as_ref().filter(|_|!self.black){&frame.looks}else if !self.live.is_empty(){
            &self.live
        }else{
            owned_preview=self.preview_looks();
            &owned_preview
        };
        let fallback_cells=if self.live_cells.is_empty() && self.dmx_in_mode==DmxInMode::VisualizerOnly && !self.dmx_in_frames.is_empty(){
            let mut c=crate::dmx_decode::preview_cells(&self.show,&self.dmx_in_frames,self.pyro_locked);
            if self.black{for cs in c.values_mut(){for cell in cs{cell.dim=0.;}}}
            Some(c)
        }else{None};
        let cells_opt=fallback_cells.as_ref().or_else(||(!self.live_cells.is_empty()).then_some(&self.live_cells));
        let (input,frame)=self.stage_cache.prepare_gpu_frame_with_cells(static_key,&self.show,preview,cells_opt,&self.camera,w,h,self.grid,self.beams,self.time,self.cutaway,&self.phases,self.work_light,self.bloom_strength,self.floor_gloss,self.lens_flare,realtime);
        if self.drawn_looks.len()==preview.len() && self.drawn_looks.keys().eq(preview.keys()){
            for (dst,&src) in self.drawn_looks.values_mut().zip(preview.values()){*dst=src;}
        }else{
            self.drawn_looks.clone_from(preview);
        }
        if let Some(c)=cells_opt{self.drawn_cells.clone_from(c);}else{self.drawn_cells.clear();}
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
    pub fn reset_zeroed_groups(&mut self){
        let mut count=0usize;
        for g in &mut self.show.groups{
            if g.level<0.01{g.level=1.0;count+=1;}
        }
        if count>0{
            self.dirty=true;
            self.force_redraw=true;
            self.notify(format!("Reset {count} zeroed group master(s) to 100%."),false);
        }else{
            self.notify("No zeroed group masters found.",false);
        }
    }
    fn dispatch_osc_target(&mut self,target:&str,id:u32,args:&[crate::osc::OscArg]){
        let trig=args.first().and_then(|a|a.as_f32()).map_or(true,|v|v>0.5);
        match target{
            "go"|"Next cue"=>if trig{self.go(false);self.force_redraw=true;},
            "back"|"Previous cue"=>if trig{self.go(true);self.force_redraw=true;},
            "release"|"Release"=>if trig{self.release();self.force_redraw=true;},
            "blackout"|"Blackout"=>{
                if let Some(b)=args.first().and_then(|a|a.as_bool()){self.black=b;}else{self.black=!self.black;}
                self.force_redraw=true;
            }
            "tap"|"Tap tempo"=>if trig{self.tap();},
            "sync"|"Sync"=>self.send_osc_feedback(true),
            "master"|"Grand master"=>{
                if let Some(v)=args.first().and_then(|a|a.as_f32()).filter(|v|v.is_finite()){
                    self.show.master=v.clamp(0.0,1.0);self.dirty=true;self.force_redraw=true;
                }
            }
            "speed"|"Speed master"=>{
                if let Some(v)=args.first().and_then(|a|a.as_f32()).filter(|v|v.is_finite()){
                    self.speed_mult=(0.25+v.clamp(0.0,1.0)*3.75).clamp(0.25,4.0);
                }
            }
            "cue"|"Cue"=>{
                let n=id as usize;
                if trig && n>=1 && n<=self.show.cues.len(){self.fire_cue(n-1);self.force_redraw=true;}
            }
            "scene"|"Scene"=>{
                if self.show.scene(id).is_some(){
                    if let Some(on)=args.first().and_then(|a|a.as_bool()){
                        if on!=self.show.on_air.contains(&id){self.switch_scene(id,false,None);}
                    }else{
                        self.switch_scene(id,false,None);
                    }
                    self.force_redraw=true;
                }
            }
            "scene_flash"|"Scene flash"|"Hold scene"=>{
                let down=args.first().and_then(|a|a.as_bool()).unwrap_or(true);
                self.flash(id,down);self.force_redraw=true;
            }
            "scene_level"|"Scene level"=>{
                if let Some(v)=args.first().and_then(|a|a.as_f32()).filter(|v|v.is_finite()){
                    if let Some(sc)=self.show.scenes.iter_mut().find(|s|s.id==id){
                        sc.level=v.clamp(0.0,1.0);self.dirty=true;self.force_redraw=true;
                    }
                }
            }
            "group"|"Group"|"Group master"=>{
                if let Some(v)=args.first().and_then(|a|a.as_f32()).filter(|v|v.is_finite()){
                    if let Some(g)=self.show.groups.iter_mut().find(|g|g.id==id){
                        g.level=v.clamp(0.0,1.0);self.dirty=true;self.force_redraw=true;
                    }
                }else if let Some(ids)=self.show.groups.iter().find(|g|g.id==id).map(|g|g.fixtures.clone()){
                    self.set_selection_ordered(ids);self.force_redraw=true;
                }
            }
            "preset"|"Preset"=>{
                if trig{self.apply_preset(id);self.force_redraw=true;}
            }
            _=>{}
        }
    }
    fn process_osc(&mut self){
        let msgs=self.osc.poll();
        if msgs.is_empty(){return}
        for (msg,_peer) in msgs{
            if self.osc.learn{
                let target=OSC_TARGETS.get(self.osc.learn_target).copied().unwrap_or("go").to_owned();
                let id=self.osc.learn_id;
                let path=msg.addr.clone();
                self.show.osc.retain(|m|m.path!=path);
                self.show.osc.push(crate::osc::OscMapping{path:path.clone(),target,id});
                self.osc.learn=false;
                self.dirty=true;
                self.osc.info=format!("Learned OSC {path}");
                continue;
            }
            // Custom show OSC mappings
            let matched:Vec<crate::osc::OscMapping>=self.show.osc.iter().filter(|m|m.path==msg.addr).cloned().collect();
            for m in matched{
                self.dispatch_osc_target(&m.target,m.id,&msg.args);
            }
            // Canonical /lumora/* routes
            if let Some(rest)=msg.addr.strip_prefix("/lumora/"){
                let parts:Vec<&str>=rest.split('/').filter(|s|!s.is_empty()).collect();
                match parts.as_slice(){
                    ["go"]=>self.dispatch_osc_target("go",0,&msg.args),
                    ["back"]=>self.dispatch_osc_target("back",0,&msg.args),
                    ["release"]=>self.dispatch_osc_target("release",0,&msg.args),
                    ["blackout"]=>self.dispatch_osc_target("blackout",0,&msg.args),
                    ["tap"]=>self.dispatch_osc_target("tap",0,&msg.args),
                    ["sync"]=>self.dispatch_osc_target("sync",0,&msg.args),
                    ["master"]=>self.dispatch_osc_target("master",0,&msg.args),
                    ["speed"]=>self.dispatch_osc_target("speed",0,&msg.args),
                    ["cue",n]=>if let Ok(num)=n.parse::<u32>(){self.dispatch_osc_target("cue",num,&msg.args)},
                    ["scene",id]=>if let Ok(sid)=id.parse::<u32>(){self.dispatch_osc_target("scene",sid,&msg.args)},
                    ["scene",id,"flash"]=>if let Ok(sid)=id.parse::<u32>(){self.dispatch_osc_target("scene_flash",sid,&msg.args)},
                    ["scene",id,"level"]=>if let Ok(sid)=id.parse::<u32>(){self.dispatch_osc_target("scene_level",sid,&msg.args)},
                    ["group",id]=>if let Ok(gid)=id.parse::<u32>(){self.dispatch_osc_target("group",gid,&msg.args)},
                    ["preset",id]=>if let Ok(pid)=id.parse::<u32>(){self.dispatch_osc_target("preset",pid,&msg.args)},
                    _=>{}
                }
            }
        }
    }
    fn send_osc_feedback(&mut self,force:bool){
        if !self.osc.enabled()||!self.osc.feedback_on{return}
        let group_levels:Vec<f32>=self.show.groups.iter().map(|g|g.level).collect();
        let cur=(self.show.on_air.clone(),self.black,self.show.master,self.cue,group_levels);
        if !force&&self.osc_last_feedback==cur{return}
        let (prev_on_air,prev_black,prev_master,_prev_cue,prev_groups)=&self.osc_last_feedback;
        if force||*prev_black!=cur.1{
            self.osc.send_feedback("/lumora/blackout",&[crate::osc::OscArg::Float(if cur.1{1.0}else{0.0})]);
        }
        if force||(*prev_master-cur.2).abs()>1e-4{
            self.osc.send_feedback("/lumora/master",&[crate::osc::OscArg::Float(cur.2)]);
        }
        if force||*prev_on_air!=cur.0{
            for s in &self.show.scenes{
                let on=cur.0.contains(&s.id);
                let was=prev_on_air.contains(&s.id);
                if force||on!=was{
                    self.osc.send_feedback(&format!("/lumora/scene/{}",s.id),&[crate::osc::OscArg::Float(if on{1.0}else{0.0})]);
                }
            }
        }
        if force||*prev_groups!=cur.4{
            for (i,g) in self.show.groups.iter().enumerate(){
                let prev_l=prev_groups.get(i).copied().unwrap_or(-1.0);
                if force||(prev_l-g.level).abs()>1e-4{
                    self.osc.send_feedback(&format!("/lumora/group/{}",g.id),&[crate::osc::OscArg::Float(g.level)]);
                }
            }
        }
        self.osc_last_feedback=cur;
    }
    pub fn notify(&mut self,msg:impl Into<String>,error:bool){self.msg=msg.into();self.msg_error=error;self.status_time=self.time;}
    pub fn sync_sel_order(&mut self){
        let mut seen=BTreeSet::new();
        self.sel_order.retain(|id|self.sel.contains(id)&&seen.insert(*id));
        for f in &self.show.fixtures{
            if self.sel.contains(&f.id)&&seen.insert(f.id){self.sel_order.push(f.id);}
        }
        for &id in &self.sel{
            if seen.insert(id){self.sel_order.push(id);}
        }
    }
    pub fn set_selection_ordered(&mut self,ids:Vec<u32>){
        let mut seen=BTreeSet::new();
        let mut ordered=Vec::with_capacity(ids.len());
        for id in ids{
            if seen.insert(id){ordered.push(id);}
        }
        self.sel=seen;
        self.sel_order=ordered;
        self.object=None;
        self.inspector=0;
    }
    pub fn reverse_selection_order(&mut self){
        self.sync_sel_order();
        self.sel_order.reverse();
        self.notify("Reversed selection order.",false);
    }
    pub fn center_out_selection_order(&mut self){
        self.sync_sel_order();
        let n=self.sel_order.len();
        if n>1{
            let src=std::mem::take(&mut self.sel_order);
            let mut out=Vec::with_capacity(n);
            if n%2==1{
                let mid=n/2;
                out.push(src[mid]);
                for step in 1..=mid{
                    out.push(src[mid-step]);
                    out.push(src[mid+step]);
                }
            }else{
                let right0=n/2;
                let left0=right0-1;
                for step in 0..right0{
                    out.push(src[left0-step]);
                    out.push(src[right0+step]);
                }
            }
            self.sel_order=out;
        }
        self.notify("Ordered selection center-out.",false);
    }
    pub fn select(&mut self,id:u32,multi:bool){
        if self.show.fixture(id).is_some(){
            if !multi{self.sel.clear();self.sel_order.clear();}
            if self.sel.insert(id){
                self.sel_order.retain(|x|*x!=id);
                self.sel_order.push(id);
            }else if multi{
                self.sel.remove(&id);
                self.sel_order.retain(|x|*x!=id);
            }
            self.object=None;self.sel_objects.clear();self.inspector=0;
        }
        else if let Some(gid)=self.show.stage.objects.iter().find(|o|o.id==id).map(|o|o.surface.group_id){
            self.sel.clear();self.sel_order.clear();self.inspector=1;
            if multi{
                if !self.sel_objects.insert(id){self.sel_objects.remove(&id);}
                self.object=if self.sel_objects.contains(&id){Some(id)}else{self.sel_objects.iter().next().copied()};
            }else{
                self.sel_objects.clear();
                if let Some(g)=gid{
                    for o in &self.show.stage.objects{if o.surface.group_id==Some(g){self.sel_objects.insert(o.id);}}
                }else{
                    self.sel_objects.insert(id);
                }
                self.object=Some(id);
            }
        }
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
            self.blind_wheel.clone_from(&self.wheel_blackout);
            self.dmx_fade_from.clone_from(&self.fade_from);
            self.dmx_prog_fade_from.clone_from(&self.prog_fade_from);
            if self.dmx_looks.is_empty(){self.dmx_looks.clone_from(&self.live);}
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
        self.blind_wheel.clear();
        self.fade_from=std::mem::take(&mut self.dmx_fade_from);
        // Under a held freeze, the frozen output stays the DMX look until the freeze is released.
        if let Some((_,_,frozen))=&mut self.freeze{frozen.clone_from(&self.freeze_dmx);}
        self.live_prog.clear();
        self.dmx_looks.clear();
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
    #[allow(dead_code)]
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
        self.cam_goal=None;
        self.force_redraw=true;
    }
    pub fn set_camera_view(&mut self,preset:usize){
        let mut c=self.camera;
        c.view(preset,&self.show.stage);
        self.cam_goal=Some(c);
        self.force_redraw=true;
    }
    pub fn focus_selected_smooth(&mut self){
        let mut goal=self.camera;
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
        if any{goal.focus_bounds(lo,hi,&self.show.stage);}else{goal.view(0,&self.show.stage);}
        self.cam_goal=Some(goal);
        self.force_redraw=true;
    }
    pub fn duplicate_selection(&mut self){
        if !self.editing_allowed(){self.notify("Duplicating is disabled in Show mode.",true);return}
        if let Some(oid)=self.object{
            if self.show.stage.objects.len()>=300{self.notify("The scenery limit is 300 objects.",true);return}
            if let Some(mut clone)=self.show.stage.objects.iter().find(|o|o.id==oid).cloned(){
                clone.id=self.show.id();
                clone.mvr_uuid.clear();
                clone.pos.x+=0.6;
                clone.name+=" copy";
                let nid=clone.id;
                self.show.stage.objects.push(clone);
                self.object=Some(nid);
                self.geometry_revision=self.geometry_revision.wrapping_add(1);
                self.force_redraw=true;
                self.notify("Duplicated scenery object.",false);
            }
            return;
        }
        if self.sel.is_empty(){self.notify("Select fixtures or scenery to duplicate.",true);return}
        let selected:Vec<u32>=self.sel.iter().copied().collect();
        let mut new_ids=Vec::new();
        for id in selected{
            let Some(f)=self.show.fixture(id).cloned() else{continue};
            let mut u=f.universe;
            let addr=if let Some(a)=self.show.free_address(u,f.profile,1){a}else{
                let mut found=None;
                for try_u in (u+1)..=63999u16{
                    if let Some(a)=self.show.free_address(try_u,f.profile,1){u=try_u;found=Some(a);break}
                }
                let Some(a)=found else{self.notify("No free DMX block available.",true);break};
                a
            };
            let mut new_f=f;
            new_f.id=self.show.id();
            new_f.mvr_uuid.clear();
            new_f.name+=" copy";
            new_f.pos.x+=0.6;
            new_f.universe=u;
            new_f.address=addr;
            new_f.home=self.base(id);
            let nid=new_f.id;
            self.show.fixtures.push(new_f);
            new_ids.push(nid);
        }
        if !new_ids.is_empty(){
            let n=new_ids.len();
            self.set_selection_ordered(new_ids);
            self.geometry_revision=self.geometry_revision.wrapping_add(1);
            self.force_redraw=true;
            self.notify(format!("Duplicated {n} fixture(s)."),false);
        }
    }
    pub fn selected_object_ids(&self)->Vec<u32>{
        let mut ids:BTreeSet<u32>=self.sel_objects.clone();
        if let Some(oid)=self.object{
            ids.insert(oid);
            if let Some(Some(gid))=self.show.stage.objects.iter().find(|o|o.id==oid).map(|o|o.surface.group_id){
                for o in &self.show.stage.objects{if o.surface.group_id==Some(gid){ids.insert(o.id);}}
            }
        }
        ids.into_iter().collect()
    }
    pub fn rig_selected_on_truss(&mut self){
        if !self.editing_allowed(){return}
        let ids:Vec<u32>=self.sel.iter().copied().collect();
        if ids.is_empty(){self.notify("Select fixtures to rig on truss.",true);return}
        match crate::stage_tools::auto_rig_on_truss(&mut self.show,&ids,None){
            Ok(n)=>{
                self.geometry_revision=self.geometry_revision.wrapping_add(1);
                self.force_redraw=true;self.dirty=true;
                self.notify(format!("Rigged {n} fixture(s) on truss."),false);
            }
            Err(e)=>self.notify(e,true),
        }
    }
    pub fn group_selected_objects(&mut self){
        if !self.editing_allowed(){return}
        if self.sel_objects.len()<2{self.notify("Shift-click 2+ scenery objects to group.",true);return}
        let gid=self.show.id();
        for o in &mut self.show.stage.objects{
            if self.sel_objects.contains(&o.id){o.surface.group_id=Some(gid);}
        }
        self.dirty=true;
        self.notify(format!("Grouped {} scenery objects.",self.sel_objects.len()),false);
    }
    pub fn ungroup_selected_objects(&mut self){
        if !self.editing_allowed(){return}
        let ids=self.selected_object_ids();
        if ids.is_empty(){return}
        let mut n=0usize;
        for o in &mut self.show.stage.objects{
            if ids.contains(&o.id) && o.surface.group_id.take().is_some(){n+=1;}
        }
        if n>0{self.dirty=true;self.notify(format!("Ungrouped {n} scenery object(s)."),false);}
    }
    pub fn rotate_selected_objects(&mut self,deg:f32){
        if !self.editing_allowed(){return}
        let ids=self.selected_object_ids();
        let mut moved=0usize;
        for o in &mut self.show.stage.objects{
            if ids.contains(&o.id) && !o.surface.locked{
                o.rot.y=(o.rot.y+deg).rem_euclid(360.);
                moved+=1;
            }
        }
        if moved>0{
            self.geometry_revision=self.geometry_revision.wrapping_add(1);
            self.force_redraw=true;self.dirty=true;
        }
    }
    pub fn copy_selected_objects(&mut self){
        let ids=self.selected_object_ids();
        if ids.is_empty(){return}
        self.copied_objects=self.show.stage.objects.iter().filter(|o|ids.contains(&o.id)).cloned().collect();
        self.notify(format!("Copied {} scenery object(s).",self.copied_objects.len()),false);
    }
    pub fn paste_selected_objects(&mut self){
        if !self.editing_allowed()||self.copied_objects.is_empty(){return}
        let mut new_ids=Vec::new();
        for mut o in self.copied_objects.clone(){
            if self.show.stage.objects.len()>=300{self.notify("The scenery limit is 300 objects.",true);break}
            o.id=self.show.id();
            o.mvr_uuid.clear();
            o.pos.x+=0.6;
            o.surface.locked=false;
            o.surface.group_id=None;
            o.name+=" copy";
            let nid=o.id;
            self.show.stage.objects.push(o);
            new_ids.push(nid);
        }
        if !new_ids.is_empty(){
            self.sel_objects=new_ids.iter().copied().collect();
            self.object=new_ids.first().copied();
            self.geometry_revision=self.geometry_revision.wrapping_add(1);
            self.force_redraw=true;self.dirty=true;
            self.notify(format!("Pasted {} scenery object(s).",new_ids.len()),false);
        }
    }
    pub fn delete_selection(&mut self){
        if !self.editing_allowed(){return}
        let obj_ids=self.selected_object_ids();
        if !obj_ids.is_empty(){
            let before=self.show.stage.objects.len();
            self.show.stage.objects.retain(|o|!obj_ids.contains(&o.id)||o.surface.locked);
            let removed=before-self.show.stage.objects.len();
            if removed==0{
                self.notify("Scenery object is locked.",true);
                return;
            }
            self.sel_objects.retain(|id|self.show.stage.objects.iter().any(|o|o.id==*id));
            if self.object.is_some_and(|oid|!self.show.stage.objects.iter().any(|o|o.id==oid)){self.object=self.sel_objects.iter().next().copied();}
            self.geometry_revision=self.geometry_revision.wrapping_add(1);
            self.force_redraw=true;
            self.notify(if removed==1{"Removed scenery object. Undo with ⌘Z.".into()}else{format!("Removed {removed} scenery objects. Undo with ⌘Z.")},false);
        }else if !self.sel.is_empty(){
            let n=self.sel.len();
            self.show.remove_fixtures(&self.sel);
            self.sel.clear();
            self.sel_order.clear();
            self.geometry_revision=self.geometry_revision.wrapping_add(1);
            self.force_redraw=true;
            self.notify(format!("Removed {n} fixture(s). Undo with ⌘Z."),false);
        }
    }
    pub fn align_selected(&mut self,axis:u8){
        if self.sel.len()<2{self.notify("Select at least 2 fixtures to align.",true);return}
        let vals:Vec<f32>=self.show.fixtures.iter().filter(|f|self.sel.contains(&f.id)).map(|f|match axis{0=>f.pos.x,1=>f.pos.y,_=>f.pos.z}).collect();
        if vals.is_empty(){return}
        let avg=vals.iter().sum::<f32>()/vals.len() as f32;
        for f in &mut self.show.fixtures{
            if self.sel.contains(&f.id){match axis{0=>f.pos.x=avg,1=>f.pos.y=avg,_=>f.pos.z=avg}}
        }
        self.geometry_revision=self.geometry_revision.wrapping_add(1);
        self.force_redraw=true;
        self.notify(format!("Aligned {} fixtures on {}.",vals.len(),["X","Y","Z"][axis.min(2) as usize]),false);
    }
    pub fn distribute_selected(&mut self,axis:u8){
        if self.sel.len()<3{self.notify("Select at least 3 fixtures to distribute evenly.",true);return}
        let mut pts:Vec<(u32,f32)>=self.show.fixtures.iter().filter(|f|self.sel.contains(&f.id)).map(|f|(f.id,if axis==0{f.pos.x}else{f.pos.z})).collect();
        pts.sort_by(|a,b|a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let (lo,hi)=(pts.first().unwrap().1,pts.last().unwrap().1);
        let n=pts.len();
        for (i,(id,_)) in pts.iter().enumerate(){
            let t=i as f32/(n-1) as f32;
            let val=lo+(hi-lo)*t;
            if let Some(f)=self.show.fixtures.iter_mut().find(|f|f.id==*id){if axis==0{f.pos.x=val}else{f.pos.z=val}}
        }
        self.geometry_revision=self.geometry_revision.wrapping_add(1);
        self.force_redraw=true;
        self.notify(format!("Distributed {n} fixtures evenly on {}.",if axis==0{"X"}else{"Z"}),false);
    }
    pub fn mirror_selected_x(&mut self){
        if !self.editing_allowed(){return}
        if let Some(oid)=self.object{
            if let Some(o)=self.show.stage.objects.iter_mut().find(|o|o.id==oid && !o.surface.locked){
                o.pos.x=-o.pos.x;o.rot.y=-o.rot.y;
                self.geometry_revision=self.geometry_revision.wrapping_add(1);
                self.force_redraw=true;
                self.notify("Mirrored scenery across X=0.",false);
            }
            return;
        }
        if self.sel.is_empty(){return}
        for f in &mut self.show.fixtures{
            if self.sel.contains(&f.id){f.pos.x=-f.pos.x;f.rot.y=-f.rot.y;}
        }
        self.geometry_revision=self.geometry_revision.wrapping_add(1);
        self.force_redraw=true;
        self.notify(format!("Mirrored {} fixture(s) across X=0.",self.sel.len()),false);
    }
    pub fn nudge_stage_selection(&mut self,dx:f32,dy:f32,dz:f32){
        if !self.editing_allowed(){return}
        let d=v(dx,dy,dz);
        let obj_ids=self.selected_object_ids();
        if !obj_ids.is_empty(){
            for o in &mut self.show.stage.objects{if obj_ids.contains(&o.id) && !o.surface.locked{o.pos=o.pos+d;}}
        }else{
            for f in &mut self.show.fixtures{if self.sel.contains(&f.id){f.pos=f.pos+d;}}
        }
        self.geometry_revision=self.geometry_revision.wrapping_add(1);
        self.force_redraw=true;
    }
    pub fn step_fixture_selection(&mut self,delta:isize){
        let n=self.show.fixtures.len();
        if n==0{return}
        let cur=self.sel_order.first().or_else(||self.sel.first()).and_then(|id|self.show.fixtures.iter().position(|f|f.id==*id)).unwrap_or(0);
        let next=(cur as isize+delta).rem_euclid(n as isize) as usize;
        let id=self.show.fixtures[next].id;
        self.set_selection_ordered(vec![id]);
        self.notify(format!("Selected {}.",self.show.fixtures[next].name),false);
    }
    pub fn select_odd_even(&mut self,want_even:bool){
        let next:Vec<u32>=if self.sel.len()>=2{
            self.sync_sel_order();
            self.sel_order.iter().copied().enumerate()
                .filter(|(idx,_)|(idx%2==1)==want_even)
                .map(|(_,id)|id).collect()
        }else{
            self.show.fixtures.iter().enumerate()
                .filter(|(idx,_)|(idx%2==1)==want_even)
                .map(|(_,f)|f.id).collect()
        };
        self.set_selection_ordered(next);
        self.notify(format!("Selected {} {} fixture(s).",self.sel.len(),if want_even{"even"}else{"odd"}),false);
    }
    pub fn invert_selection(&mut self){
        let next:Vec<u32>=self.show.fixtures.iter().filter(|f|!self.sel.contains(&f.id)).map(|f|f.id).collect();
        self.set_selection_ordered(next);
        self.notify(format!("Inverted selection ({} fixture(s)).",self.sel.len()),false);
    }
    pub fn update_active_scene(&mut self){
        if !self.editing_allowed(){return}
        let Some(id)=self.edit_scene else{self.notify("Select a scene to update first.",true);return};
        let mut looks=self.source();
        if self.selected_only{looks.retain(|i,_|self.sel.contains(i));}
        if let Some(sc)=self.show.scenes.iter_mut().find(|s|s.id==id){
            if self.selected_only{sc.looks.extend(looks);}else{sc.looks=looks;}
            let name=sc.name.clone();
            self.notify(format!("Updated scene {name}."),false);
        }
    }
    pub fn record_and_add_cue(&mut self){
        if !self.editing_allowed(){return}
        let before=self.show.scenes.len();
        self.record();
        if self.show.scenes.len()>before{
            if let Some(sc)=self.show.scenes.last(){
                let sid=sc.id;
                let name=sc.name.clone();
                let fade=sc.fade;
                let at=if self.playhead>0.01{self.playhead}else{self.show.cues.iter().map(Cue::end_time).fold(0.,f32::max)};
                self.show.cues.push(Cue{scene:sid,name,at:snap(at,self.show.bpm,self.snap),fade,hold:5.,follow:false,track:self.cue_track,timed:true,action:CueAction::Look,..Default::default()});
                self.cue=Some(self.show.cues.len()-1);
                self.notify(format!("Recorded look and added Cue {}.",self.show.cues.len()),false);
            }
        }
    }
    pub fn duplicate_active_cue(&mut self){
        if !self.editing_allowed(){return}
        let Some(i)=self.cue else{self.notify("Fire or select a cue first.",true);return};
        if let Some(mut c)=self.show.cues.get(i).cloned(){
            c.at+=c.hold.max(c.fade).max(1.0);
            c.name+=" copy";c.pin=None;c.generated=Some(false);
            self.show.cues.insert(i+1,c);
            self.cue=Some(i+1);
            self.notify(format!("Duplicated Cue {}.",i+1),false);
        }
    }
    pub fn toggle_cue_playback(&mut self){
        if self.external.follow||self.show.music.is_some()||self.show.cues.iter().any(|c|c.timed){
            if self.transport_running(){self.pause_timecode()}else{self.play_timecode(false)}
        }else{
            self.playing=!self.playing;self.tc_run=false;
            if self.playing&&self.cue.is_none(){self.fire_cue(0);}
        }
    }
    pub fn step_scene_page(&mut self,delta:isize){
        let n=self.show.pages.len();
        if n<=1{return}
        self.scene_page=(self.scene_page as isize+delta).rem_euclid(n as isize) as usize;
        self.notify(format!("Bank: {}",self.show.pages[self.scene_page]),false);
    }
    pub fn step_stage_snap(&mut self,delta:isize){
        const SNAPS:[f32;7]=[0.,0.01,0.05,0.10,0.25,0.5,1.];
        let cur=SNAPS.iter().position(|&s|(s-self.stage_snap).abs()<0.002).unwrap_or(2);
        let next=(cur as isize+delta).clamp(0,(SNAPS.len()-1) as isize) as usize;
        self.stage_snap=SNAPS[next];
        self.notify(if self.stage_snap==0.{"Stage snap: Free".into()}else{format!("Stage snap: {} cm",(self.stage_snap*100.).round())},false);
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
    pub fn stomp_fx(&mut self){
        let ids:Vec<u32>=if self.sel.is_empty(){self.show.fixtures.iter().map(|f|f.id).collect()}else{self.sel.iter().copied().collect()};
        if ids.is_empty(){return}
        for id in ids{
            let mut p=self.base(id);
            p.fx=0;
            p.tilt_saw=None;
            p.flyout=None;
            if p.prism_sync.is_some(){
                if let Some(f)=self.show.fixture(id){p.pause_prism(&self.show.profiles[f.profile]);}
                p.prism_angle=self.live.get(&id).and_then(|l|l.prism_angle).or(Some(0.));
                p.prism_sync=None;
            }
            if self.store_active_only{p.active_mask|=attr_mask::FX;}
            self.show.programmer.insert(id,p);
        }
        self.force_redraw=true;
        self.notify("Stomped active FX.",false);
    }
    fn align_targets(&self)->Vec<u32>{
        let mut ids:Vec<u32>=self.sel_order.iter().copied().filter(|id|self.sel.contains(id)).collect();
        for &id in &self.sel{if !ids.contains(&id){ids.push(id);}}
        if ids.is_empty(){ids=self.show.fixtures.iter().map(|f|f.id).collect();}
        ids
    }
    fn align_signed_factor(mode:crate::model::AlignMode,i:usize,n:usize)->f32{
        use crate::model::AlignMode;
        if n<=1{return 0.}
        let u=i as f32/(n-1) as f32;
        match mode{
            AlignMode::Off=>u*2.-1.,
            AlignMode::Left=>u,
            AlignMode::Right=>-(1.-u),
            AlignMode::CenterOut=>{
                let half=(n as f32-1.)*0.5;
                if half<=0.{0.}else{(i as f32-half)/half}
            }
            AlignMode::EdgesIn=>{
                let half=(n as f32-1.)*0.5;
                if half<=0.{0.}else{let d=(i as f32-half).abs()/half;let s=if i as f32>=half{1.}else{-1.};(1.-d)*s}
            }
        }
    }
    fn align_unit_factor(mode:crate::model::AlignMode,i:usize,n:usize)->f32{
        use crate::model::AlignMode;
        if n<=1{return 0.}
        let u=i as f32/(n-1) as f32;
        match mode{
            AlignMode::Off|AlignMode::Left=>u,
            AlignMode::Right=>1.-u,
            AlignMode::CenterOut=>((u-0.5).abs()*2.).clamp(0.,1.),
            AlignMode::EdgesIn=>(1.-(u-0.5).abs()*2.).clamp(0.,1.),
        }
    }
    pub fn fan_selected_pan_tilt(&mut self,pan_fan_deg:f32,tilt_fan_deg:f32){
        let ids=self.align_targets();
        let n=ids.len();
        if n==0{return}
        for (i,&id) in ids.iter().enumerate(){
            let k=Self::align_signed_factor(self.align_mode,i,n);
            let Some(f)=self.show.fixture(id).cloned() else{continue};
            let pf=&self.show.profiles[f.profile];
            let mut p=self.show.resolve_presets(id,self.base(id));
            p.pan=(p.pan+pan_fan_deg*k).clamp(-pf.pan*0.5,pf.pan*0.5);
            p.tilt=(p.tilt+tilt_fan_deg*k).clamp(-pf.tilt*0.5,pf.tilt*0.5);
            if self.store_active_only{p.active_mask|=attr_mask::POS;}
            self.show.programmer.insert(id,p);
        }
        self.force_redraw=true;
    }
    pub fn fan_selected_zoom(&mut self,from:f32,to:f32){
        let ids=self.align_targets();
        let n=ids.len();
        if n==0{return}
        for (i,&id) in ids.iter().enumerate(){
            let t=Self::align_unit_factor(self.align_mode,i,n);
            let mut p=self.show.resolve_presets(id,self.base(id));
            p.zoom=(from+(to-from)*t).clamp(0.,1.);
            if self.store_active_only{p.active_mask|=attr_mask::BEAM;}
            self.show.programmer.insert(id,p);
        }
        self.force_redraw=true;
    }
    pub fn fan_selected_color_gradient(&mut self,a:[u8;3],b:[u8;3]){
        let ids=self.align_targets();
        let n=ids.len();
        if n==0{return}
        for (i,&id) in ids.iter().enumerate(){
            let t=Self::align_unit_factor(self.align_mode,i,n);
            let mut p=self.show.resolve_presets(id,self.base(id));
            p.rgb=std::array::from_fn(|c|(a[c] as f32+(b[c] as f32-a[c] as f32)*t).round().clamp(0.,255.) as u8);
            if self.store_active_only{p.active_mask|=attr_mask::COLOR;}
            self.show.programmer.insert(id,p);
        }
        self.force_redraw=true;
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
            (p.pan,p.tilt)=aim_program(&f,prof,cur,target,prof.physics.longest_pan);
            p.preset_pos=None;
            self.show.programmer.insert(id,p);
        }
        self.force_redraw=true;
        self.notify(format!("Applied {} to {count} fixtures.",preset.label()),false);
        count
    }
    /// What the preview shows (before effects): scenes, the edited programmer and running fades.
    pub fn source(&self)->Looks{self.compose(&self.show.programmer,&self.fade_from,&self.prog_fade_from,0.)}
    /// What DMX is built from: the same as source() unless Blind keeps the live programmer apart.
    pub fn dmx_source(&self)->Looks{if self.blind{self.compose(&self.live_prog,&self.dmx_fade_from,&self.dmx_prog_fade_from,0.)}else{self.source()}}
    fn compose(&self,programmer:&Looks,fade_from:&Looks,prog_fade_from:&Looks,back:f32)->Looks{
        let back=if self.tc.active && !self.tc_run{0.}else{back};
        let (time,beat)=self.scene_clock(back);
        let mut p=self.show.resolved_scenes_only(&self.show.on_air,time,beat,&self.scene_starts);
        if self.tc.active && self.flash_held.is_none(){
            for (&id,&off) in &self.tc.dark{p.insert(id,off);}
        }
        for (&id,&l) in programmer{p.insert(id,self.show.resolve_presets(id,l));}
        if self.tc.active && self.flash_held.is_some(){return p;}
        if (self.tc.active && !self.lane_fades.is_empty()) || (self.lane_fades.len()>1 && !self.blind){
            for lf in self.lane_fades.values(){
                let dt=lf.elapsed-back-lf.delay;
                let max_len=lf.max_len();
                if max_len>0.||lf.delay>0.{
                    if dt<max_len{
                        let prog=|len:f32|if len<=0.{if dt>=0.{1.}else{0.}}else{(dt/len).clamp(0.,1.)};
                        let (dim_in_t,dim_out_t,pos_t,col_t,beam_t)=(prog(lf.len),prog(lf.out_len),prog(lf.pos_len),prog(lf.col_len),prog(lf.beam_len));
                        let pos_t=if lf.ease{crate::playback::smooth(pos_t)}else{pos_t};
                        for id in &lf.fixtures{
                            if self.tc.active && programmer.contains_key(id){continue;}
                            if let (Some(l),Some(a))=(p.get_mut(id),lf.from.get(id)){
                                *l=a.blend_split_beam(*l,dim_in_t,dim_out_t,pos_t,if self.tc.active{self.show.color_fade(*id,col_t)}else{col_t},beam_t);
                            }
                        }
                    }
                }
                for &(id,until) in &lf.wheel_dark{
                    if dt>=0. && dt<until && !programmer.contains_key(&id){
                        if let Some(l)=p.get_mut(&id){l.dim=0.;l.strobe=0.;}
                    }
                }
            }
        }else{
            let max_len=self.fade_len.max(self.fade_out_len).max(self.fade_pos_len).max(self.fade_col_len).max(self.fade_beam_len);
            if max_len>0.||self.fade_delay>0.{
                let dt=self.fade_elapsed-back-self.fade_delay;
                if dt<max_len{
                    let prog=|len:f32|if len<=0.{if dt>=0.{1.}else{0.}}else{(dt/len).clamp(0.,1.)};
                    let (dim_in_t,dim_out_t,pos_t,col_t,beam_t)=(prog(self.fade_len),prog(self.fade_out_len),prog(self.fade_pos_len),prog(self.fade_col_len),prog(self.fade_beam_len));
                    for (id,l) in &mut p{if self.tc.active && programmer.contains_key(id){continue;}if let Some(a)=fade_from.get(id){*l=a.blend_split_beam(*l,dim_in_t,dim_out_t,pos_t,if self.tc.active{self.show.color_fade(*id,col_t)}else{col_t},beam_t);}}
                }
            }
        }
        if self.prog_fade_dur>0. && self.prog_fade_elapsed-back<self.prog_fade_dur{
            let t=crate::playback::smooth(((self.prog_fade_elapsed-back)/self.prog_fade_dur).clamp(0.,1.));
            for (id,l) in &mut p{if let Some(a)=prog_fade_from.get(id){*l=a.blend_parts(*l,t,t,if self.tc.active{self.show.color_fade(*id,t)}else{t});}}
        }
        if self.tc.active {
            self.apply_attributes(&mut p,programmer,time);
            self.timed_mib(&mut p,programmer,time);
        }
        else if let Some(next_cue)=self.cue.and_then(|i|self.show.cues.get(i+1)){
            if next_cue.mib && next_cue.action==CueAction::Look{
                if let Some(next_sc)=self.show.scene(next_cue.scene){
                    for (id,l) in &mut p{
                        if l.dim<=0.005 && !programmer.contains_key(id){
                            if let Some(&raw_next)=next_sc.looks.get(id){
                                let next_l=self.show.resolve_presets(*id,raw_next);
                                if let Some(&(start_p,raw_t))=self.mib_blend.get(id){
                                    let t=crate::playback::smooth(raw_t.clamp(0.,1.));
                                    let mix=|a:f32,b:f32|a+(b-a)*t;
                                    let mix_u8=|a:u8,b:u8|(a as f32+(b as f32-a as f32)*t).round().clamp(0.,255.) as u8;
                                    l.pan=mix(start_p.pan,next_l.pan);
                                    l.tilt=mix(start_p.tilt,next_l.tilt);
                                    l.zoom=mix(start_p.zoom,next_l.zoom);
                                    l.focus=mix_u8(start_p.focus,next_l.focus);
                                    l.frost=mix_u8(start_p.frost,next_l.frost);
                                    l.iris=mix_u8(start_p.iris,next_l.iris);
                                    if t>=0.5{
                                        l.gobo=next_l.gobo;l.gobo_rot=next_l.gobo_rot;
                                        l.prism=next_l.prism;l.prism_rot=next_l.prism_rot;l.prism_rays=next_l.prism_rays;
                                        l.prism_spread=next_l.prism_spread;l.prism_angle=next_l.prism_angle;l.prism_sync=next_l.prism_sync;
                                    }
                                    l.dim=0.;
                                }else{
                                    l.pan=next_l.pan;l.tilt=next_l.tilt;l.gobo=next_l.gobo;l.gobo_rot=next_l.gobo_rot;
                                    l.prism=next_l.prism;l.prism_rot=next_l.prism_rot;l.prism_rays=next_l.prism_rays;
                                    l.prism_spread=next_l.prism_spread;l.prism_angle=next_l.prism_angle;l.prism_sync=next_l.prism_sync;
                                    l.frost=next_l.frost;l.zoom=next_l.zoom;l.focus=next_l.focus;l.iris=next_l.iris;
                                    l.dim=0.;
                                }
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
        self.cue_lanes.retain(|_,sc|self.show.on_air.contains(sc));self.lane_fades.clear();self.fade_elapsed=0.;self.fade_delay=0.;self.fade_len=dur;self.fade_out_len=dur;self.fade_pos_len=dur;self.fade_col_len=dur;self.fade_beam_len=dur;self.mib_blend.clear();self.scene_time=0.;self.edit_scene=Some(id);
    }
    pub fn flash(&mut self,id:u32,down:bool){
        if down && self.flash_held.is_none() && self.show.scene(id).is_some(){
            if !self.show.on_air.contains(&id){self.scene_starts.insert(id,(self.time,self.beat));}
            let active=std::mem::replace(&mut self.show.on_air,vec![id]);
            self.flash_saved=Some((active,std::mem::take(&mut self.show.programmer)));
            self.flash_live=self.blind.then(||std::mem::take(&mut self.live_prog));
            self.flash_held=Some(id);if !self.tc.active{self.lane_fades.clear();}self.fade_len=0.;self.fade_out_len=0.;self.fade_delay=0.;self.fade_pos_len=0.;self.fade_col_len=0.;self.fade_beam_len=0.;
        }
        if !down && self.flash_held==Some(id){if let Some((active,prog))=self.flash_saved.take(){self.show.on_air=active;self.show.programmer=prog}
            // In Blind the live programmer comes back to DMX; one stashed before Blind began was live then.
            match self.flash_live.take(){Some(l) if self.blind=>self.live_prog=l,None if self.blind=>self.live_prog=self.show.programmer.clone(),_=>{}}
            self.flash_held=None;self.fade_len=0.;self.fade_out_len=0.;self.fade_delay=0.;self.fade_pos_len=0.;self.fade_col_len=0.;self.fade_beam_len=0.;}
    }
    pub fn release(&mut self){self.reset_timecode();self.freeze=None;self.strobe_pad=false;self.burst=None;self.fx_triggers.clear();self.cue_lanes.clear();self.lane_fades.clear();self.clear_live_programmer();self.prog_fade_dur=0.;self.flash_live=None;self.show.on_air.clear();self.fade_len=0.;self.fade_out_len=0.;self.fade_delay=0.;self.fade_pos_len=0.;self.fade_col_len=0.;self.fade_beam_len=0.;self.mib_blend.clear();self.strobe=false;self.flash_held=None;self.flash_saved=None;self.playing=false;self.tc_run=false;self.cue=None}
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
        if on{
            self.fx_triggers.clear();
            self.unlock_hold.clear();
            // A redraw may precede the next DMX tick. Drop stale previews immediately.
            for (id, (whole, _)) in self.pyro_masks() {
                if !whole { continue; }
                if let Some(look) = self.live.get_mut(&id) { look.dim = 0.; }
                if let Some(cells) = self.live_cells.get_mut(&id) {
                    for cell in cells { cell.dim = 0.; }
                }
            }
        }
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
            let m=self.show.pyro_mask(f)?;
            let chs=if f.is_unpatched(){vec![]}else{
                let a=(f.address as usize).saturating_sub(1);
                m.channels.iter().map(|i|a+i).filter(|c|*c<512).map(|c|(f.universe,c)).collect()
            };
            Some((f.id,(m.whole,chs)))
        }).collect()
    }
    pub fn record(&mut self){
        let mut looks=if self.store_active_only{self.show.programmer.clone()}else{self.source()};
        if self.selected_only{looks.retain(|id,_|self.sel.contains(id))}
        if looks.is_empty(){self.notify("Select or patch fixtures before recording a scene.",true);return}
        let first=self.sel.first().and_then(|i|looks.get(i)).or_else(||looks.values().next()).copied().unwrap_or_default();
        let id=self.show.id();let name=if self.new_scene.trim().is_empty()||self.new_scene=="New scene"{format!("Scene {:02}",self.show.scenes.len()+1)}else{self.new_scene.clone()};
        self.show.scenes.push(crate::model::Scene{id,name:name.clone(),color:first.rgb,page:self.scene_page,flash:false,fade:0.5,looks,level:1.,chase:Default::default(),merge:Default::default(),source_fx:None,..Default::default()});
        self.selected_cue_scene=id;
        // In Blind the new scene is stored but not put live.
        if self.blind{self.edit_scene=Some(id);self.notify(format!("Recorded {name} in Blind (not live)."),false);return}
        self.switch_scene(id,true,Some(0.));self.notify(format!("Recorded {name}."),false);
    }
    pub fn fire_cue(&mut self,i:usize){
        if !self.tc_run{self.tc.active=false;}
        self.apply_cue(i,false)
    }
    fn apply_cue(&mut self,i:usize,timed:bool){
        let Some(c)=self.show.cues.get(i).cloned()else{return};
        if let Some(held)=self.flash_held{self.flash(held,false);}
        self.mib_blend.clear();
        if let Some(h)=c.haze{self.show.stage.haze=h;}
        match c.action{
            CueAction::Strobe{duration,rate,mode,white}=>self.burst=Some((self.time+duration,rate,mode,white)),
            CueAction::Blackout{all:true}=>{self.start_live_fade();self.cue_lanes.clear();self.lane_fades.clear();self.show.on_air.clear();if !timed{self.clear_live_programmer();}self.fade_elapsed=0.;self.fade_delay=c.delay.max(0.);self.fade_len=c.fade.max(0.);self.fade_out_len=self.fade_len;self.fade_pos_len=self.fade_len;self.fade_col_len=self.fade_len;self.fade_beam_len=self.fade_len;},
            action=>{
                let prev_lane_scene=self.cue_lanes.get(&c.track).copied();
                let was_empty=self.cue_lanes.is_empty();self.start_live_fade();if !timed{self.clear_live_programmer();}
                if timed && self.blind{self.fade_from.clone_from(&self.dmx_fade_from);}
                if timed && self.track_attributes(&c){self.cue=Some(i);self.last_trigger=self.time;return;}
                if was_empty{self.show.on_air.clear();}
                if let Some(prev)=self.cue_lanes.remove(&c.track){if !self.cue_lanes.values().any(|id|*id==prev){self.show.on_air.retain(|id|*id!=prev);}}
                let mut lane_fixtures=BTreeSet::new();
                if let Some(prev_id)=prev_lane_scene{
                    if let Some(prev_sc)=self.show.scene(prev_id){
                        lane_fixtures.extend(prev_sc.looks.keys().copied());
                    }
                }
                if action==CueAction::Look{
                    if let Some(sc)=self.show.scene(c.scene){
                        lane_fixtures.extend(sc.looks.keys().copied());
                        if sc.looks.is_empty(){
                            if let Some(first)=sc.chase.steps.first(){lane_fixtures.extend(first.looks.keys().copied());}
                        }
                        self.cue_lanes.insert(c.track,c.scene);self.show.on_air.retain(|id|*id!=c.scene);self.show.on_air.push(c.scene);
                        self.scene_starts.insert(c.scene,self.scene_clock(0.));self.edit_scene=Some(c.scene);self.scene_time=0.;
                    }
                }
                let delay=c.delay.max(0.);let len=c.fade.max(0.);
                let out_len=c.out_fade.unwrap_or(c.fade).max(0.);
                let pos_len=c.pos_fade.unwrap_or(c.fade).max(0.);
                let col_len=c.color_fade.unwrap_or(c.fade).max(0.);
                let beam_len=c.beam_fade.unwrap_or(c.fade).max(0.);
                let mut wheel_dark=vec![];
                if timed && action==CueAction::Look{
                    if let Some(sc)=self.show.scene(c.scene){
                        for (&id,&target) in &sc.looks{
                            let Some(f)=self.show.fixture(id) else{continue;};
                            if !c.is_generated() && !f.blackout_color_jump{continue;}
                            let Some(pf)=self.show.profiles.get(f.profile).filter(|pf|pf.wheel_only()) else{continue;};
                            let Some(a)=self.fade_from.get(&id) else{continue;};
                            let slots=pf.nearest_wheel(a.rgb).abs_diff(pf.nearest_wheel(self.show.resolve_presets(id,target).rgb));
                            if slots>=2 {wheel_dark.push((id,pf.physics.wheel_ms*0.001*slots as f32));}
                        }
                    }
                }
                self.lane_fades.insert(c.track,LaneFade{ease:c.is_generated(),wheel_dark,from:self.fade_from.clone(),elapsed:0.,delay,len,out_len,pos_len,col_len,beam_len,fixtures:lane_fixtures});
                self.fade_elapsed=0.;self.fade_delay=delay;self.fade_len=len;
                self.fade_out_len=out_len;
                self.fade_pos_len=pos_len;self.fade_col_len=col_len;
                self.fade_beam_len=beam_len;
            }
        }
        if timed && !matches!(c.action,CueAction::Strobe{..}) {
            // Avoid snapping to a luminous fixture home when a lane releases it.
            let mut owned=BTreeSet::new();
            for id in self.cue_lanes.values(){
                if let Some(sc)=self.show.scene(*id){
                    owned.extend(sc.looks.keys().copied());
                    for step in &sc.chase.steps {owned.extend(step.looks.keys().copied());}
                }
            }
            let dropped=if c.action== (CueAction::Blackout{all:true}) {
                self.fade_from.keys().copied().collect()
            }else{
                self.lane_fades.get(&c.track).map_or_else(BTreeSet::new, |lf|lf.fixtures.clone())
            };
            for id in dropped.difference(&owned) {
                if let Some(p)=self.fade_from.get(id){self.tc.dark.insert(*id,timecode::dark_position(*p));}
            }
            for id in owned {self.tc.dark.remove(&id);}
        }
        self.cue=Some(i);self.last_trigger=self.time;
    }
    pub fn sync_cues_to_playhead(&mut self){
        self.restore_timecode(self.playhead)
    }
    /// Saves the current `show.music`, `show.cues`, and `ai_cfg` settings back into the active `MediaShowSlot`.
    pub fn save_active_media_slot(&mut self){
        Self::sync_slot(&mut self.show,&self.ai_cfg);
    }
    fn sync_slot(show:&mut Show,config:&crate::auto_show::AiShowConfig){
        let Some(active_id)=show.active_media_slot else{return};
        let Some(slot)=show.media_slots.iter_mut().find(|s|s.id==active_id) else{return};
        if let Some(track)=&show.music{
            slot.track=track.clone();
        }
        slot.cues=show.cues.clone();
        slot.vibe_brief=config.brief.clone();
        slot.motion_genre=config.motion_genre;
        slot.parallel_beams=config.parallel_beams;
        slot.beam_combo=config.beam_combo;
        slot.hit_rate=config.hit_rate;
        slot.prism_rays=config.prism_rays;
        slot.palette_override=config.palette_override;
        slot.fan_width=config.fan_width;
        slot.prism_mode=config.prism_mode;
        slot.use_floor_halo=config.use_floor_halo;
        slot.allow_gobo=config.allow_gobo;
        slot.allow_strobe=config.allow_strobe;
        slot.allow_blinder=config.allow_blinder;
        slot.blackout_before_drop=config.blackout_before_drop;
        slot.auto_haze=config.auto_haze;
        slot.led_color_weight=config.led_color_weight;
        slot.seed=config.seed;
    }
    #[cfg(test)]
    pub fn add_or_select_media_slot(&mut self,track:crate::music::Track)->u32{
        let id=self.register_media(track,true);
        self.select_media_slot(id);
        id
    }
    fn slot_config(cfg:&mut crate::auto_show::AiShowConfig,slot:&MediaShowSlot){
        cfg.brief=slot.vibe_brief.clone();
        cfg.motion_genre=slot.motion_genre;
        cfg.parallel_beams=slot.parallel_beams;
        cfg.beam_combo=slot.beam_combo;
        cfg.hit_rate=slot.hit_rate;
        cfg.prism_rays=slot.prism_rays.clamp(2,16);
        cfg.palette_override=slot.palette_override;
        cfg.fan_width=slot.fan_width;
        cfg.prism_mode=slot.prism_mode;
        cfg.use_floor_halo=slot.use_floor_halo;
        cfg.allow_gobo=slot.allow_gobo;
        cfg.allow_strobe=slot.allow_strobe;
        cfg.allow_blinder=slot.allow_blinder;
        cfg.blackout_before_drop=slot.blackout_before_drop;
        cfg.auto_haze=slot.auto_haze;
        cfg.led_color_weight=slot.led_color_weight;
        cfg.seed=slot.seed.max(1);
    }
    pub(crate) fn ai_config_dirty(&self)->bool{
        let Some(id)=self.show.active_media_slot else{return false};
        let Some(slot)=self.show.media_slots.iter().find(|s|s.id==id) else{return false};
        let c=&self.ai_cfg;
        slot.vibe_brief!=c.brief
            || slot.motion_genre!=c.motion_genre
            || slot.parallel_beams!=c.parallel_beams
            || slot.beam_combo!=c.beam_combo
            || slot.hit_rate!=c.hit_rate
            || slot.prism_rays!=c.prism_rays
            || slot.palette_override!=c.palette_override
            || slot.fan_width!=c.fan_width
            || slot.prism_mode!=c.prism_mode
            || slot.use_floor_halo!=c.use_floor_halo
            || slot.allow_strobe!=c.allow_strobe
            || slot.allow_blinder!=c.allow_blinder
            || slot.allow_gobo!=c.allow_gobo
            || slot.blackout_before_drop!=c.blackout_before_drop
            || slot.auto_haze!=c.auto_haze
            || (slot.led_color_weight-c.led_color_weight).abs()>0.005
            || slot.seed!=c.seed
    }
    /// Switches the active Timecode workspace to `slot_id`, restoring its track, cues, vibe settings, and LED link.
    pub fn select_media_slot(&mut self,slot_id:u32)->bool{
        if self.show.active_media_slot==Some(slot_id) && self.show.music.is_some(){
            return true;
        }
        if self.external.follow{
            self.notify("Turn off Follow before switching the live song.",true);
            return false;
        }
        self.save_active_media_slot();
        let Some(slot)=self.show.media_slots.iter().find(|s|s.id==slot_id).cloned() else{return false};
        self.reset_timecode();
        self.alternate=None;
        self.version_job=None;
        self.show.active_media_slot=Some(slot_id);
        self.show.bpm=slot.track.bpm;
        self.show.music=Some(slot.track.clone());
        self.show.cues=slot.cues.clone();
        Self::slot_config(&mut self.ai_cfg,&slot);
        if slot.track.has_video && slot.sync_led_wall{
            let led_idx=slot.linked_led_object_id
                .and_then(|oid|self.show.stage.objects.iter().position(|o|o.id==oid))
                .or_else(||self.show.stage.objects.iter().position(|o|o.kind=="LED wall"))
                .or_else(||self.show.stage.objects.iter().position(|o|o.surface.led.is_some()));
            if let Some(idx)=led_idx{
                let obj=&mut self.show.stage.objects[idx];
                obj.surface.content=crate::stage_tools::Content::Video;
                obj.surface.video_path=slot.track.path.clone();
                obj.surface.video_sync_playhead=true;
            }
        }
        self.cue_lanes.clear();self.lane_fades.clear();self.show.on_air.clear();self.cue=None;
        self.dirty=true;
        true
    }
    /// Removes a media slot and cleans up any orphaned `[AI]` scenes.
    pub fn remove_media_slot(&mut self,slot_id:u32){
        let was_active=self.show.active_media_slot==Some(slot_id);
        if was_active && self.external.follow{
            self.notify("Turn off Follow before removing the live song.",true);
            return;
        }
        self.show.media_slots.retain(|s|s.id!=slot_id);
        if was_active{
            self.reset_timecode();
            self.show.active_media_slot=None;
            if let Some(next_id)=self.show.media_slots.first().map(|s|s.id){
                self.select_media_slot(next_id);
            }else{
                self.show.music=None;
                self.show.cues.clear();
                self.sync_cues_to_playhead();
            }
        }
        crate::auto_director::gc_orphaned_auto_scenes(&mut self.show);
        self.dirty=true;
    }
    /// Selects `slot_id`, auto-generates cues if empty, syncs LED video, and starts Timecode playback cleanly.
    pub fn run_media_slot_timecode(&mut self,slot_id:u32){
        if !self.select_media_slot(slot_id){return}
        if self.show.cues.is_empty(){
            if let Err(e)=self.generate_first_show(){self.notify(e,true);return;}
        }
        self.play_timecode(true);
    }
    pub fn go(&mut self,back:bool){let n=self.show.cues.len();if n==0{return}let i=match self.cue{Some(i) if back=>i.saturating_sub(1),Some(i)=>(i+1).min(n-1),None=>0};self.fire_cue(i);}
    pub fn tap(&mut self){if self.tap_times.back().is_some_and(|t|self.time-*t>2.){self.tap_times.clear()}self.tap_times.push_back(self.time);if self.tap_times.len()>6{self.tap_times.pop_front();}if self.tap_times.len()>1{let sec=self.time-self.tap_times[0];if sec>0.15{self.show.bpm=(60.*(self.tap_times.len()-1) as f32/sec).clamp(20.,400.).round();}}}
    pub fn toggle_favorite(&mut self,kind:FavoriteKind,id:u32,label:String){
        if let Some(pos)=self.show.favorites.iter().position(|f|f.kind==kind && if kind==FavoriteKind::Cue{f.cue_index(&self.show.cues)==Some(id as usize)}else{f.id==id}){
            let removed=self.show.favorites.remove(pos);
            self.dirty=true;
            self.notify(format!("Unpinned '{}' from ★ Favorites.",removed.label),false);
        }else{
            let cue_key=if kind==FavoriteKind::Cue {
                let Some(c)=self.show.cues.get(id as usize) else{return};
                let key=c.pin.unwrap_or_else(||self.show.id());
                self.show.cues[id as usize].pin=Some(key);
                Some(key)
            }else{None};
            self.show.favorites.push(FavoriteItem{kind,id,label:label.clone(),cue_key});
            self.dirty=true;
            self.notify(format!("Pinned '{}' to ★ Favorites.",label),false);
        }
    }
    pub fn is_favorite(&self,kind:FavoriteKind,id:u32)->bool{
        self.show.favorites.iter().any(|f|f.kind==kind && if kind==FavoriteKind::Cue{f.cue_index(&self.show.cues)==Some(id as usize)}else{f.id==id})
    }
    pub fn freeze_fx_to_chase(&mut self)->Option<u32>{
        let mut targets:Vec<(u32,Program)>=self.show.fixtures.iter()
            .filter(|f|self.sel.contains(&f.id))
            .filter_map(|f|{
                let p=self.show.resolve_presets(f.id,self.base(f.id));
                (p.fx>0).then_some((f.id,p))
            })
            .collect();
        if targets.is_empty(){
            targets=self.show.fixtures.iter()
                .filter_map(|f|{
                    let p=self.show.resolve_presets(f.id,self.base(f.id));
                    (p.fx>0).then_some((f.id,p))
                })
                .collect();
        }
        if targets.is_empty(){
            self.notify("No active FX on fixtures to freeze into a chase.",true);
            return None;
        }
        let lead_prog=targets[0].1;
        let cycle_beats=lead_prog.beats.max(0.25);
        let n_fx=FX.len().max(1);
        let mut counts=vec![0usize;n_fx];
        for (_,p) in &targets{if p.fx<n_fx{counts[p.fx]+=1;}}
        let mut steps=Vec::with_capacity(16);
        for step_idx in 0..16usize{
            let sample_beat=(step_idx as f32/16.0)*cycle_beats;
            let mut slots=vec![0usize;n_fx];
            let mut step_looks=Looks::new();
            for &(fid,base_prog) in &targets{
                let Some(f)=self.show.fixture(fid) else{continue};
                let k=base_prog.fx.min(n_fx-1);
                let mut ev=evaluate(base_prog,slots[k],counts[k],sample_beat,&self.show,f);
                slots[k]+=1;
                ev.fx=0;
                ev.fx_slot=None;
                ev.tilt_saw=None;
                ev.flyout=None;
                ev.prism_sync=None;
                step_looks.insert(fid,ev);
            }
            steps.push(crate::playback::Step{looks:step_looks,length:1.0});
        }
        let id=self.show.id();
        let fx_name=FX.get(lead_prog.fx).copied().unwrap_or("FX");
        let name=format!("{fx_name} Chase {:02}",self.show.scenes.len()+1);
        let looks=steps[0].looks.clone();
        let color=lead_prog.rgb;
        self.show.scenes.push(crate::model::Scene{
            id,
            name:name.clone(),
            color,
            page:self.scene_page,
            flash:false,
            fade:0.5,
            looks,
            level:1.0,
            chase:crate::playback::Chase{steps,beats:lead_prog.beats,crossfade:0.5,..Default::default()},
            merge:Default::default(),
            source_fx:Some(Box::new(lead_prog)),
            ..Default::default()
        });
        self.dirty=true;
        self.edit_scene=Some(id);
        self.selected_cue_scene=id;
        self.force_redraw=true;
        self.notify(format!("Frozen {fx_name} to 16-step chase '{name}'."),false);
        Some(id)
    }
    pub fn reopen_chase_in_fx(&mut self,scene_id:u32)->bool{
        let Some((fx_prog,fids))=self.show.scene(scene_id).and_then(|sc|{
            let prog=*sc.source_fx.as_deref()?;
            let mut ids:Vec<u32>=sc.looks.keys().copied().collect();
            if ids.is_empty(){
                if let Some(first)=sc.chase.steps.first(){
                    ids=first.looks.keys().copied().collect();
                }
            }
            Some((prog,ids))
        }) else{return false};
        let target_ids=if fids.is_empty(){self.sel.iter().copied().collect()}else{fids};
        for &fid in &target_ids{
            self.show.programmer.insert(fid,fx_prog);
        }
        if !target_ids.is_empty(){
            self.set_selection_ordered(target_ids);
        }
        self.go_to(Screen::Looks);
        self.prog_tab=3;
        self.force_redraw=true;
        self.notify("Reopened FX from chase for editing.",false);
        true
    }
    pub(crate) fn source_into_flat(&self,out:&mut Vec<Program>){self.compose_into_flat(&self.show.programmer,&self.fade_from,&self.prog_fade_from,0.,out)}
    pub(crate) fn compose_into_flat(&self,programmer:&Looks,fade_from:&Looks,prog_fade_from:&Looks,back:f32,out:&mut Vec<Program>){
        out.clear();
        out.reserve(self.show.fixtures.len());
        let max_len=self.fade_len.max(self.fade_out_len).max(self.fade_pos_len).max(self.fade_col_len).max(self.fade_beam_len);
        let lane_fading=self.lane_fades.len()>1 && self.lane_fades.values().any(|lf|{let ml=lf.max_len();(ml>0.||lf.delay>0.)&&(lf.elapsed-back-lf.delay)<ml});
        let fading=lane_fading||((max_len>0.||self.fade_delay>0.) && (self.fade_elapsed-back-self.fade_delay)<max_len);
        let prog_fading=self.prog_fade_dur>0. && self.prog_fade_elapsed-back<self.prog_fade_dur;
        let mib_active=self.cue.and_then(|i|self.show.cues.get(i+1)).is_some_and(|c|c.mib && c.action==CueAction::Look);
        if !self.tc.active && self.show.on_air.is_empty() && !fading && !prog_fading && !mib_active {
            for f in &self.show.fixtures {
                let p=if let Some(&l)=programmer.get(&f.id){
                    if l.preset_pos.is_none()&&l.preset_color.is_none()&&l.preset_beam.is_none(){l}else{self.show.resolve_presets(f.id,l)}
                }else{
                    Program{dim:0.,..f.home}
                };
                out.push(p);
            }
            return;
        }
        let composed=self.compose(programmer,fade_from,prog_fade_from,back);
        for f in &self.show.fixtures {
            out.push(composed.get(&f.id).copied().unwrap_or(f.home));
        }
    }
    fn fx_kind_idx(kind:FxKind)->usize{
        match kind{
            FxKind::Flame=>0,
            FxKind::Co2=>1,
            FxKind::Spark=>2,
            FxKind::Laser=>3,
            FxKind::Confetti=>4,
            FxKind::AllPyro=>5,
        }
    }
    fn active_fx_levels(&self,beat:f32)->[f32;6]{
        let mut lvls=[0.0f32;6];
        for t in &self.fx_triggers{
            if let Some((_,lvl))=fx_level(t,beat){
                if lvl>0.001{
                    let idx=Self::fx_kind_idx(t.kind);
                    lvls[idx]=lvls[idx].max(lvl);
                }
            }
        }
        lvls
    }
    #[inline]
    fn is_safe_moving_head(&self,f:&Fixture)->bool{
        if self.show.is_pyro(f){return false;}
        let Some(p)=self.show.profiles.get(f.profile) else{return false;};
        if p.is_effect(){return false;}
        p.kind.eq_ignore_ascii_case("Moving head")
            || (p.channels.iter().any(|c|c=="pan") && p.channels.iter().any(|c|c=="tilt"))
    }
    fn apply_al_ritmo_limits_looks(&self,out:&mut Looks){
        if self.al_ritmo.enabled && !self.tc.active{
            self.al_ritmo.apply_live_limits(&self.show,out,self.audio_in.analyzer.vu);
            return;
        }
        let (tmin,tmax)=if self.al_ritmo.tilt_min<=self.al_ritmo.tilt_max{
            (self.al_ritmo.tilt_min,self.al_ritmo.tilt_max)
        }else{
            (self.al_ritmo.tilt_max,self.al_ritmo.tilt_min)
        };
        let has_ap=self.al_ritmo.aperture<0.999;
        let ap=self.al_ritmo.aperture.clamp(0.0,1.0);
        for f in &self.show.fixtures{
            let Some(l)=out.get_mut(&f.id) else{continue};
            if !has_ap && l.tilt>=tmin && l.tilt<=tmax {continue}
            if !self.is_safe_moving_head(f){continue}
            if has_ap{
                l.pan=f.home.pan+(l.pan-f.home.pan)*ap;
                l.tilt=f.home.tilt+(l.tilt-f.home.tilt)*ap;
                l.size*=ap;
            }
            l.tilt=l.tilt.clamp(tmin,tmax);
        }
    }
    fn apply_al_ritmo_limits_flat(&self,out:&mut [Program]){
        let (tmin,tmax)=if self.al_ritmo.tilt_min<=self.al_ritmo.tilt_max{
            (self.al_ritmo.tilt_min,self.al_ritmo.tilt_max)
        }else{
            (self.al_ritmo.tilt_max,self.al_ritmo.tilt_min)
        };
        let has_ap=self.al_ritmo.aperture<0.999;
        let ap=self.al_ritmo.aperture.clamp(0.0,1.0);
        if !self.al_ritmo.enabled || self.tc.active{
            for (f,l) in self.show.fixtures.iter().zip(out.iter_mut()){
                if !has_ap && l.tilt>=tmin && l.tilt<=tmax {continue}
                if !self.is_safe_moving_head(f){continue}
                if has_ap{
                    l.pan=f.home.pan+(l.pan-f.home.pan)*ap;
                    l.tilt=f.home.tilt+(l.tilt-f.home.tilt)*ap;
                    l.size*=ap;
                }
                l.tilt=l.tilt.clamp(tmin,tmax);
            }
            return;
        }
        let vu_clamped=self.audio_in.analyzer.vu.clamp(0.0,1.0);
        for (f,l) in self.show.fixtures.iter().zip(out.iter_mut()){
            if self.show.is_pyro(f){continue}
            let Some(p)=self.show.profiles.get(f.profile) else{continue};
            if p.is_effect(){continue}
            let in_scope=self.al_ritmo.groups.is_empty()
                || self.show.groups.iter().any(|g|self.al_ritmo.groups.contains(&g.id) && g.fixtures.contains(&f.id));
            let is_mover=p.kind.eq_ignore_ascii_case("Moving head")
                || (p.channels.iter().any(|c|c=="pan") && p.channels.iter().any(|c|c=="tilt"));
            if is_mover{
                if self.al_ritmo.resting && in_scope{
                    l.rgb=[255,240,220];
                    l.white=180;
                    l.amber=40;
                    l.dim=0.28;
                    l.pan=0.0;
                    l.tilt=0.0;
                    l.fx=0;
                    l.strobe=0.0;
                }else if has_ap{
                    l.pan=f.home.pan+(l.pan-f.home.pan)*ap;
                    l.tilt=f.home.tilt+(l.tilt-f.home.tilt)*ap;
                    l.size*=ap;
                }
                l.tilt=l.tilt.clamp(tmin,tmax);
            }else if self.al_ritmo.vu_effect && !self.al_ritmo.resting && in_scope
                && (p.kind.eq_ignore_ascii_case("Wash") || p.kind.eq_ignore_ascii_case("Pixel bar"))
            {
                let gain=0.15+0.85*vu_clamped;
                l.dim=(l.dim*gain).clamp(0.0,1.0);
            }
        }
    }
    fn effect_sampler(&self,beat:f32)->impl Fn(Program,usize,usize,&Fixture)->Program + '_ {
        let (song,prism)=if self.tc.active {
            let lag=if self.tc_run{(self.beat-beat).max(0.)*60./(self.show.bpm*self.speed()).max(1.)}else{0.};
            let (at,song)=self.scene_clock(lag);
            // A speed fader may retime a chase. Prism ramps are anchored to the audio grid.
            (song,self.show.music.as_ref().map_or(song,|t|t.beat_at(at)))
        }else{(beat,beat)};
        move |p,slot,count,f| {
            let at=if p.prism_sync.is_some(){prism}else if self.show.programmer.contains_key(&f.id){beat}else{song};
            let mut result=evaluate(p,slot,count,at,&self.show,f);
            if self.tc.active && !self.tc_run && p.prism_sync.is_some(){
                result.pause_prism(&self.show.profiles[f.profile]);
            }
            result
        }
    }
    pub(crate) fn finalize_evaluated(&self,out:&mut Looks){self.evaluate_at(out,self.beat)}
    pub(crate) fn finalize_evaluated_flat(&self,out:&mut [Program],beat:f32){
        const MAX_FX:usize=32;
        let n_fx=FX.len().clamp(1,MAX_FX);
        let mut counts=[0usize;MAX_FX];
        let mut any_fx=false;
        for p in out.iter(){
            if p.fx<n_fx{counts[p.fx]+=1;}
            if p.has_fx(){any_fx=true;}
        }
        if any_fx{
            let sample=self.effect_sampler(beat);
            let mut slots=[0usize;MAX_FX];
            for (f,l) in self.show.fixtures.iter().zip(out.iter_mut()){
                let k=l.fx.min(n_fx-1);
                if l.has_fx(){
                    *l=sample(*l,slots[k],counts[k],f);
                }
                slots[k]+=1;
            }
        }
        if self.tc.active && !self.tc_run {
            for (p,f) in out.iter_mut().zip(&self.show.fixtures){
                if !self.show.programmer.contains_key(&f.id){p.strobe=0.;}
            }
        }
        self.apply_al_ritmo_limits_flat(out);
        if self.auto_director.enabled && !self.external.follow && !self.tc_run && !self.tc.active{
            if let Some((_,_,ref topo))=self.rig_topo{
                let mut dummy_cells=CellLooks::new();
                self.auto_director.apply_live_reactive_flat(
                    &self.show,
                    topo,
                    &self.audio_in.analyzer,
                    &self.visual_features,
                    self.ai_cfg.led_sync_mode,
                    self.ai_cfg.led_color_weight,
                    out,
                    &mut dummy_cells,
                );
            }
        }
        let master=self.show.master;
        if (master-1.0).abs()>1e-6{
            for l in out.iter_mut(){l.dim*=master;}
        }
        for g in &self.show.groups{
            if g.level<0.9999{
                let gl=g.level.clamp(0.,1.);
                for (f,l) in self.show.fixtures.iter().zip(out.iter_mut()){
                    if g.fixtures.contains(&f.id){l.dim*=gl;}
                }
            }
        }
        if !self.fx_triggers.is_empty(){
            let fx_lvls=self.active_fx_levels(beat);
            for (f,l) in self.show.fixtures.iter().zip(out.iter_mut()){
                let Some(pf)=self.show.profiles.get(f.profile) else{continue};
                if !pf.is_effect(){continue}
                let mut lvl=0.0f32;
                for (idx,&kind) in FxKind::ALL.iter().enumerate(){
                    if fx_lvls[idx]>lvl && kind.matches_profile(&pf.kind){lvl=fx_lvls[idx];}
                }
                if lvl>0.001{
                    l.dim=l.dim.max(lvl*master);
                }
            }
        }
    }
    fn evaluate_at(&self,out:&mut Looks,beat:f32){
        const MAX_FX:usize=32;
        let n_fx=FX.len().clamp(1,MAX_FX);
        let mut counts=[0usize;MAX_FX];
        let mut any_fx=false;
        for p in out.values(){
            if p.fx<n_fx{counts[p.fx]+=1;}
            if p.has_fx(){any_fx=true;}
        }
        if any_fx{
            let sample=self.effect_sampler(beat);
            let mut slots=[0usize;MAX_FX];
            for f in &self.show.fixtures{
                if let Some(l)=out.get_mut(&f.id){
                    let k=l.fx.min(n_fx-1);
                    if l.has_fx(){
                        *l=sample(*l,slots[k],counts[k],f);
                    }
                    slots[k]+=1;
                }
            }
        }
        if self.tc.active && !self.tc_run {
            for (id,p) in out.iter_mut(){if !self.show.programmer.contains_key(id){p.strobe=0.;}}
        }
        self.apply_al_ritmo_limits_looks(out);
        if self.auto_director.enabled && !self.external.follow && !self.tc_run && !self.tc.active{
            if let Some((_,_,ref topo))=self.rig_topo{
                let mut flat:Vec<Program>=self.show.fixtures.iter().map(|f|out.get(&f.id).copied().unwrap_or(f.home)).collect();
                let mut dummy_cells=CellLooks::new();
                self.auto_director.apply_live_reactive_flat(
                    &self.show,
                    topo,
                    &self.audio_in.analyzer,
                    &self.visual_features,
                    self.ai_cfg.led_sync_mode,
                    self.ai_cfg.led_color_weight,
                    &mut flat,
                    &mut dummy_cells,
                );
                for (f,p) in self.show.fixtures.iter().zip(flat.into_iter()){
                    if let Some(slot)=out.get_mut(&f.id){*slot=p;}
                }
            }
        }
        let master=self.show.master;
        if (master-1.0).abs()>1e-6{
            for l in out.values_mut(){l.dim*=master;}
        }
        for g in &self.show.groups{
            if g.level<0.9999{
                let gl=g.level.clamp(0.,1.);
                for id in &g.fixtures{if let Some(l)=out.get_mut(id){l.dim*=gl;}}
            }
        }
        if !self.fx_triggers.is_empty(){
            let fx_lvls=self.active_fx_levels(beat);
            for f in &self.show.fixtures{
                let Some(pf)=self.show.profiles.get(f.profile) else{continue};
                if !pf.is_effect(){continue}
                let mut lvl=0.0f32;
                for (idx,&kind) in FxKind::ALL.iter().enumerate(){
                    if fx_lvls[idx]>lvl && kind.matches_profile(&pf.kind){lvl=fx_lvls[idx];}
                }
                if lvl>0.001{
                    if let Some(l)=out.get_mut(&f.id){l.dim=l.dim.max(lvl*master);}
                }
            }
        }
    }
    pub fn has_smoke_fixture(&self)->bool{
        self.show.fixtures.iter().any(|f|self.show.profiles.get(f.profile).is_some_and(|p|matches!(p.kind.as_str(),"Fog machine"|"Hazer")))
    }
    pub fn smoke_active(&self)->bool{
        !self.black&&(self.smoke_manual||self.auto_haze_active||(self.smoke_timer_on&&self.smoke_timer_elapsed<self.smoke_burst_s.max(0.1)))
    }
    pub fn trigger_lamp_or_reset(&mut self,action:&str){
        let ids:Vec<u32>=if self.sel.is_empty(){self.show.fixtures.iter().map(|f|f.id).collect()}else{self.sel.iter().copied().collect()};
        let mut count=0usize;
        for id in ids{
            let Some(f)=self.show.fixture(id) else{continue};
            let Some(pf)=self.show.profiles.get(f.profile) else{continue};
            let (ch,val)=match action{
                "reset"=>match pf.reset_val{
                    Some(rv)=>match pf.channels.iter().position(|c|c=="reset").or_else(||pf.channels.iter().position(|c|c=="lamp")){
                        Some(i)=>(i,rv),
                        None=>continue,
                    },
                    None=>continue,
                },
                "lamp_on"|"lampOn"=>match (pf.lamp_on,pf.channels.iter().position(|c|c=="lamp")){
                    (Some(v),Some(i))=>(i,v),
                    _=>continue,
                },
                "lamp_off"|"lampOff"=>match (pf.lamp_off,pf.channels.iter().position(|c|c=="lamp")){
                    (Some(v),Some(i))=>(i,v),
                    _=>continue,
                },
                _=>continue,
            };
            if action!="reset"{self.physics.lamp(id,Some(val)==pf.lamp_on);}
            self.reset_pulses.insert((id,ch),(val,5.0));
            count+=1;
        }
        if count>0{
            self.notify(format!("Triggered {action} pulse (5s) on {count} fixture(s)."),false);
        }else{
            self.notify(format!("No selected fixtures support {action}."),true);
        }
    }
    pub fn toggle_front_display(&mut self,id:u32){
        if let Some(f)=self.show.fixtures.iter_mut().find(|f|f.id==id){
            f.front_display=if f.front_display.is_some(){None}else{Some([0.5,0.5])};
        }
    }
    pub fn apply_wheel_blackout(&mut self,out:&mut Looks){
        for f in &self.show.fixtures{
            if !f.blackout_color_jump&&!f.blackout_gobo_jump{
                self.wheel_blackout.remove(&f.id);
                continue;
            }
            let Some(p)=out.get_mut(&f.id) else{continue};
            let Some(pf)=self.show.profiles.get(f.profile) else{continue};
            let cur_col=if pf.wheel_only(){pf.nearest_wheel(p.rgb)}else{0};
            let cur_gobo=if pf.gobos.is_empty(){
                if p.gobo<=7{0}else{1+(p.gobo as usize-8)/16}
            }else{
                pf.gobos.iter().position(|s|(s.from..=s.to).contains(&p.gobo)).unwrap_or(0)
            };
            let entry=self.wheel_blackout.entry(f.id).or_insert((cur_col,cur_gobo,0.));
            let mut jump=0usize;
            if f.blackout_color_jump&&cur_col!=entry.0{jump=jump.max(cur_col.abs_diff(entry.0));}
            if f.blackout_gobo_jump&&cur_gobo!=entry.1{jump=jump.max(cur_gobo.abs_diff(entry.1));}
            if jump>=2{
                let transit=pf.physics.wheel_ms*0.001*jump as f32;
                entry.2=entry.2.max(if self.tc.active{transit}else if jump>=5{0.50}else{0.33});
            }
            entry.0=cur_col;
            entry.1=cur_gobo;
            if entry.2>0.{p.dim=0.;}
        }
    }
    fn apply_smoke(&self,out:&mut Looks){
        if !self.smoke_active(){return}
        for f in &self.show.fixtures{
            if self.show.profiles.get(f.profile).is_some_and(|p|matches!(p.kind.as_str(),"Fog machine"|"Hazer")){
                if let Some(l)=out.get_mut(&f.id){l.dim=self.show.master;}
            }
        }
    }
    pub(crate) fn apply_post_fx(&self,out:&mut Looks){self.post_at(out,self.time,self.strobe)}
    pub(crate) fn apply_post_fx_flat(&self,out:&mut [Program]){self.post_at_flat(out,self.time,self.strobe)}
    fn post_at_flat(&self,out:&mut [Program],time:f32,strobe:bool){
        if !strobe&&!self.black{return}
        if strobe{
            let scope=self.tc.burst_scene.and_then(|sid|self.show.scene(sid));
            let lit_len=out.iter().zip(&self.show.fixtures).filter(|(p,f)|p.dim>0. && scope.is_none_or(|s|s.looks.contains_key(&f.id))).count();
            let (_,rate,mode,white)=self.burst.unwrap_or((0.,self.strobe_rate,self.strobe_mode,self.strobe_white));
            let mut i=0usize;
            for (l,f) in out.iter_mut().zip(&self.show.fixtures){
                if l.dim>0. && scope.is_none_or(|s|s.looks.contains_key(&f.id)){
                    if !crate::playback::strobe_lit(mode,time,rate,i,lit_len){l.dim=0.;}
                    if white{l.rgb=[255;3];}
                    i+=1;
                }
            }
        }
        if self.black{for l in out.iter_mut(){l.dim=0.;}}
    }
    fn post_at(&self,out:&mut Looks,time:f32,strobe:bool){
        if !strobe&&!self.black{return}
        if strobe{
            let scope=self.tc.burst_scene.and_then(|sid|self.show.scene(sid));
            let lit_len=self.show.fixtures.iter().filter(|f|out.get(&f.id).is_some_and(|p|p.dim>0.) && scope.is_none_or(|s|s.looks.contains_key(&f.id))).count();
            let (_,rate,mode,white)=self.burst.unwrap_or((0.,self.strobe_rate,self.strobe_mode,self.strobe_white));
            let mut i=0usize;
            for f in &self.show.fixtures{
                if let Some(l)=out.get_mut(&f.id){
                    if l.dim>0. && scope.is_none_or(|s|s.looks.contains_key(&f.id)){
                        if !crate::playback::strobe_lit(mode,time,rate,i,lit_len){l.dim=0.;}
                        if white{l.rgb=[255;3];}
                        i+=1;
                    }
                }
            }
        }
        if self.black{for l in out.values_mut(){l.dim=0.;}}
    }
    pub fn preview_looks(&self)->Looks{
        if let Some(p)=self.preview_override(){return p.clone()}
        if !self.live.is_empty(){return self.live.clone()}
        let dmx_driven=self.dmx_driven_preview || self.dmx_in_mode==DmxInMode::VisualizerOnly;
        let mut out=if !self.live.is_empty(){
            self.live.clone()
        }else{
            let mut target=self.source();
            self.finalize_evaluated(&mut target);
            self.apply_smoke(&mut target);
            self.apply_post_fx(&mut target);
            let pyro=self.pyro_masks();
            for (id,(is_whole,_)) in &pyro{
                if (self.pyro_locked||self.unlock_hold.contains(id)) && *is_whole{
                    if let Some(l)=target.get_mut(id){l.dim=0.;}
                }
            }
            target
        };
        if dmx_driven{
            if self.dmx_in_mode==DmxInMode::VisualizerOnly{
                let mut preview=crate::dmx_decode::preview_with_pyro(&self.show,&self.dmx_in_frames,&out,self.pyro_locked);
                if self.black{for p in preview.values_mut(){p.dim=0.;}}
                return preview;
            }
            let frames=if !self.levels.is_empty(){
                self.levels.clone()
            }else{
                let mut fr=output::frames_with_cells(&self.show,&out,(!self.live_cells.is_empty()).then_some(&self.live_cells),self.beat);
                if !self.dmx_in_frames.is_empty(){
                    crate::dmx_decode::merge_patched(&self.show,&mut fr,&self.dmx_in_frames,self.dmx_in_mode);
                }
                fr
            };
            out=crate::dmx_decode::decode_frames(&self.show,&frames,&out,self.pyro_locked);
            if self.pyro_locked{
                for (id,(is_whole,_)) in self.pyro_masks(){
                    if is_whole{if let Some(l)=out.get_mut(&id){l.dim=0.;}}
                }
            }
        }
        out
    }
    pub fn push_mvr_commit(&mut self) -> Result<(), String> {
        if self.mvr_xchange.busy() || self.mvr_xchange.listen_addr().is_none() {
            return Err(crate::i18n::tr(self.lang, "Station unavailable").into());
        }
        let bytes = crate::mvr_export::export_mvr(&mut self.show)?;
        self.dirty = true;
        self.mvr_xchange.publish(bytes).map_err(|e| e.to_string())
    }

    pub fn pull_mvr_diff(&mut self) -> std::io::Result<()> {
        self.set_pyro_locked(true);
        self.mvr_xchange.connect(true)
    }

    fn apply_mvr_pull(&mut self, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        use crate::i18n::tr;
        self.set_pyro_locked(true);
        if !self.editing_allowed() { return Err(tr(self.lang, "Exit Show mode to pull MVR").into()); }
        let tmp = std::env::temp_dir().join(format!("lumora-{}.mvr", crate::gdtf_export::new_uuid_v4()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp).map_err(|e| e.to_string())?;
        if self.live_test.active { self.exit_live_test(); }
        let before = self.show.clone();
        let result = file.write_all(bytes).map_err(|e| e.to_string())
            .and_then(|_| files::reimport_mvr_diff(&tmp, &mut self.show));
        drop(file);
        let cleanup = std::fs::remove_file(&tmp);
        let diff = result?;
        self.hold_cmd = None;
        self.reset_pulses.clear();
        self.reconcile();
        self.physics.snap(&Looks::new());
        self.geometry_revision = self.geometry_revision.wrapping_add(1);
        self.dirty = true;
        // A background pull can finish on a frame without input or a UI undo snapshot.
        if self.show != before {
            self.camera.fit_growth(&before.stage, &self.show.stage);
            if self.undo.len() == 32 { self.undo.pop_front(); }
            self.undo.push_back(before);
            self.redo.clear();
            self.reset_history = true;
        }
        let warn = !diff.conflicts.is_empty() || !diff.warnings.is_empty();
        self.mvr_xchange.last_diff = Some(diff);
        cleanup.map_err(|e| e.to_string())?;
        self.notify(tr(self.lang, "MVR diff applied · Pyro Safe"), warn);
        Ok(())
    }

    fn poll_mvr_xchange(&mut self) {
        use crate::{i18n::tr, mvr_xchange::Event};
        let Some(event) = self.mvr_xchange.poll() else { return };
        match event {
            Ok(Event::Joined(_)) => self.notify(tr(self.lang, "Connected to MVR station"), false),
            Ok(Event::Published(0)) => self.notify(tr(self.lang, "MVR commit published"), false),
            Ok(Event::Published(n)) => self.notify(format!("{} · {n}", tr(self.lang, "Published · unreachable peers")), true),
            Ok(Event::Pulled(_, bytes)) => {
                if let Err(e) = self.apply_mvr_pull(&bytes) { self.notify(e, true); }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => self.notify(tr(self.lang, "No MVR commit available"), true),
            Err(e) => self.notify(format!("MVR-xchange · {e}"), true),
        }
    }

    pub fn tick(&mut self,ctx:&Context){
        self.poll_mvr_xchange();
        self.poll_versions(ctx);
        if self.black || ctx.input(|i| !i.focused || !i.pointer.primary_down() || i.pointer.any_released()){
            self.hold_cmd=None;
        }
        let now=ctx.input(|i|i.time);
        let elapsed=if self.last_time<0.{0.}else{(now-self.last_time).max(0.)};
        let dt=elapsed as f32;
        self.last_time=now;
        if self.time!=self.clock_seconds as f32{self.clock_seconds=f64::from(self.time);}
        if self.beat!=self.clock_beat as f32{self.clock_beat=f64::from(self.beat);}
        self.clock_seconds+=elapsed;
        self.clock_beat+=elapsed*f64::from(self.show.bpm*self.speed())/60.;
        self.time=self.clock_seconds as f32;
        self.beat=self.clock_beat as f32;
        if !self.tc.active && !self.tc_run{self.advance_fades(dt);}
        self.prog_fade_elapsed+=dt;
        if !cfg!(test) && self.dirty {
            self.autosave_elapsed += dt;
            if self.autosave_elapsed >= 30.0 {
                self.autosave_elapsed = 0.0;
                self.save_active_media_slot();
                if let Err(e)=crate::files::save_autosave(&self.show){self.notify(e,true);}
            }
        } else if !self.dirty {
            self.autosave_elapsed = 0.0;
        }
        if self.smoke_timer_on{
            let period=(self.smoke_burst_s+self.smoke_interval_s).max(0.5);
            self.smoke_timer_elapsed=(self.smoke_timer_elapsed+dt)%period;
        }else{
            self.smoke_timer_elapsed=0.;
        }
        for (_,_,rem) in self.wheel_blackout.values_mut().chain(self.blind_wheel.values_mut()){*rem=(*rem-dt).max(0.);}
        if let Some(goal)=self.cam_goal{if self.camera.step_toward(&goal,dt.max(1./60.)){self.cam_goal=None;}self.force_redraw=true;}
        let mut preview_dt=dt;
        let mut cue_edges=vec![];
        self.process_midi();
        if self.external.follow{
            self.external_tick(ctx,&mut preview_dt,&mut cue_edges);
        }else if self.tc_run{
            self.internal_tick(elapsed,&mut preview_dt,&mut cue_edges);
        }else if self.playing{if let Some(i)=self.cue{if let Some(c)=self.show.cues.get(i){if self.time-self.last_trigger>=c.hold.max(c.fade).max(0.05) && (self.auto_follow||c.follow){if i+1<self.show.cues.len(){self.fire_cue(i+1)}else{self.playing=false}}}}}
        if let Some(job)=&self.movie_job{
            match job.try_recv(){
                Ok(result)=>{ self.movie_job=None;match result{Ok(())=>self.notify("ProRes export complete.",false),Err(e)=>self.notify(e,true)} }
                Err(std::sync::mpsc::TryRecvError::Disconnected)=>{self.movie_job=None;self.notify("Video export interrupted.",true);}
                Err(_)=>ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            }
        }
        self.poll_import(ctx);
        if self.tc_run && !self.external.follow{
            if self.tc_out_artnet{
                let period=1.0/self.show.fps.max(1) as f32;
                self.tc_artnet_accum+=dt;
                if self.tc_artnet_accum>=period{
                    self.tc_artnet_accum%=period;
                    crate::output::send_arttimecode(&self.output.dest,self.playhead,self.show.fps);
                }
            }
            if self.tc_out_mtc{
                self.midi.send_mtc_tick(self.playhead,self.show.fps,dt);
            }
        }else{
            self.tc_artnet_accum=0.0;
            if self.player.opened(){self.player.stop();}
        }
        self.audio_in.poll(dt);
        if self.auto_director.enabled{
            let n_fix=self.show.fixtures.len();
            let stale=self.rig_topo.as_ref().is_none_or(|(rev,len,_)|*rev!=self.geometry_revision||*len!=n_fix);
            if stale{
                let topo=crate::rig_topology::RigTopology::analyze(&self.show,self.active_layout,&self.ai_cfg.groups);
                self.rig_topo=Some((self.geometry_revision,n_fix,topo));
            }
        }
        let mut led_cells=CellLooks::new();
        let playhead_opt=self.tc.active.then_some(self.playhead);
        self.visual_features=render::sample_active_led_visual(
            &self.show,
            self.time,
            playhead_opt,
            Some(&self.audio_in.analyzer.spectrum),
            &mut self.stage_cache.media,
            &mut self.visual_analyzer,
            Some(&mut led_cells),
        );
        if self.auto_director.enabled && !self.external.follow && !self.tc_run && !self.tc.active{
            ctx.request_repaint();
            if self.auto_director.source_mode==crate::auto_director::AutoSourceMode::TrackRecognition{
                self.track_recognizer.feed_mags(&self.audio_in.analyzer.last_mags,dt);
                self.auto_director.update_track_recognition(&self.track_recognizer,&self.auto_setlist.tracks);
            }
            self.auto_haze_active=self.auto_director.step_auto_haze(
                dt,
                self.black,
                self.ai_cfg.auto_haze||self.auto_director.directive.auto_haze,
                self.audio_in.analyzer.musical_state,
                self.visual_features.visual_flux,
            );
            if let Some(sid)=self.auto_director.maybe_step_led_scene(self.time,&self.visual_features,&mut self.show,&mut self.ai_cfg){
                self.switch_scene(sid,true,Some(0.35));
                self.force_redraw=true;
            }
        }else if !self.auto_director.enabled{
            self.auto_haze_active=false;
        }
        if self.audio_in.listening || (self.al_ritmo.enabled && !self.external.follow && !self.tc_run && !self.tc.active) {
            ctx.request_repaint();
        }
        if self.al_ritmo.enabled && !self.external.follow && !self.tc_run && !self.tc.active {
            let vu = self.audio_in.analyzer.vu;
            let live_bpm = self.audio_in.analyzer.bpm;
            let beat_pulse = self.audio_in.analyzer.beat_pulse;
            let drop_detected = self.audio_in.analyzer.drop_detected;
            let is_silent = self.audio_in.analyzer.is_silent;
            let waiting_for_music = self.audio_in.analyzer.waiting_for_music;
            let act = self.al_ritmo.step(
                dt,
                self.time,
                self.beat,
                vu,
                live_bpm,
                beat_pulse,
                drop_detected,
                is_silent,
                waiting_for_music,
                &mut self.show,
                &mut self.ai_cfg,
            );
            if let Some(sid) = act.switch_scene {
                self.switch_scene(sid, true, Some(0.35));
                self.force_redraw = true;
            }
            if let Some(target_bpm) = act.target_bpm {
                let slew = (dt * 1.5).clamp(0.0, 1.0);
                self.show.bpm = (self.show.bpm + (target_bpm - self.show.bpm) * slew).clamp(40.0, 240.0);
            }
            if let Some(mult) = act.speed_mult {
                self.speed_mult = mult.clamp(0.25, 4.0);
            }
            if act.trigger_drop_strobe {
                self.burst = Some((self.time + 0.6, 12.0, 0, true));
            }
        }
        self.midi.send_led_feedback(&self.show.midi,&self.show.on_air,self.black,self.blind,self.show.master,&self.show.groups);
        self.process_osc();
        self.send_osc_feedback(false);
        if let Some(rx)=&self.artnet_scan{
            if let Ok(nodes)=rx.try_recv(){
                let n=nodes.len();self.artnet_nodes=nodes;self.artnet_scan=None;
                self.notify(if n==0{"No Art-Net nodes replied.".into()}else{format!("Found {n} Art-Net node(s).")},false);
            }
        }
        if let Some(remote)=&self.remote{
            let acts:Vec<_>=remote.actions.try_iter().collect();
            for act in acts{
                use crate::remote::Action;
                match act{
                    Action::Go=>self.go(false),
                    Action::Back=>self.go(true),
                    Action::Release=>self.release(),
                    Action::Blackout=>self.black=!self.black,
                    Action::Master{value}=>self.show.master=value,
                    Action::Scene{id}=>self.switch_scene(id,false,None),
                    Action::Tap=>self.tap(),
                    Action::Select{ids}=>self.set_selection_ordered(ids),
                    Action::Aim{x,z}=>{
                        let target=v(x,self.show.stage.height,z);
                        let sel_moving:Vec<u32>=self.sel.iter().copied().filter(|&id|{
                            self.show.fixture(id).is_some_and(|f|self.show.profiles.get(f.profile).is_some_and(|p|p.channels.iter().any(|c|c=="pan"||c=="tilt")))
                        }).collect();
                        let moving_ids=if !sel_moving.is_empty(){sel_moving}else{
                            self.show.fixtures.iter().filter(|f|self.show.profiles.get(f.profile).is_some_and(|p|p.channels.iter().any(|c|c=="pan"||c=="tilt"))).map(|f|f.id).collect()
                        };
                        for id in moving_ids{
                            let Some(f)=self.show.fixture(id).cloned() else{continue};
                            let Some(prof)=self.show.profiles.get(f.profile) else{continue};
                            let mut p=self.base(id);
                            let cur=self.show.resolve_presets(id,p);
                            (p.pan,p.tilt)=aim_program(&f,prof,cur,target,false);
                            p.preset_pos=None;
                            self.show.programmer.insert(id,p);
                        }
                        self.force_redraw=true;
                    }
                    Action::Pad{d_pan,d_tilt}=>self.edit_position(crate::position_pad::PositionEdit{d_pan,d_tilt,..Default::default()}),
                    Action::AutoSound=>{
                        self.al_ritmo.enabled=!self.al_ritmo.enabled;
                        if self.al_ritmo.enabled && !self.audio_in.listening {
                            self.audio_in.start();
                        }
                        self.notify(if self.al_ritmo.enabled{"Al Ritmo sound-to-light enabled."}else{"Al Ritmo sound-to-light disabled."},false);
                    }
                }
            }
            if let Some(remote)=&self.remote{
                let scenes:Vec<_>=self.show.scenes.iter().filter(|s|s.page==self.scene_page).map(|s|(s.id,&s.name,s.color,self.show.on_air.contains(&s.id))).collect();
                let fixtures:Vec<_>=self.show.fixtures.iter().map(|f|{
                    let is_moving=self.show.profiles.get(f.profile).is_some_and(|p|p.channels.iter().any(|c|c=="pan"||c=="tilt"));
                    let selected=self.sel.contains(&f.id);
                    let look=self.live.get(&f.id).copied().unwrap_or(f.home);
                    serde_json::json!({"id":f.id,"name":f.name,"x":f.pos.x,"z":f.pos.z,"moving":is_moving,"sel":selected,"color":look.rgb,"dim":look.dim})
                }).collect();
                if let Ok(data)=serde_json::to_vec(&serde_json::json!({
                    "name":self.show.name,
                    "black":self.black,
                    "master":self.show.master,
                    "scenes":scenes,
                    "stage":[self.show.stage.width,self.show.stage.depth],
                    "fixtures":fixtures,
                })){remote.publish(data);}
            }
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
        if self.tc.active {self.mib_blend.clear();}
        else if let Some(next_cue)=self.cue.and_then(|i|self.show.cues.get(i+1)){
            if next_cue.mib && next_cue.action==CueAction::Look{
                let dur=next_cue.mib_fade.max(0.25);
                let step=if dt>0. && (!self.tc.active || self.tc_run){dt/dur}else{0.};
                let cur_scenes=self.show.resolved_scenes_only(&self.show.on_air,self.time,self.beat,&self.scene_starts);
                for f in &self.show.fixtures{
                    let is_dark=cur_scenes.get(&f.id).is_none_or(|l|l.dim<=0.005);
                    if is_dark && !self.show.programmer.contains_key(&f.id){
                        let entry=self.mib_blend.entry(f.id).or_insert_with(||(self.live.get(&f.id).copied().unwrap_or(f.home),0.));
                        entry.1=(entry.1+step).min(1.);
                    }else{
                        self.mib_blend.remove(&f.id);
                    }
                }
            }else{
                self.mib_blend.clear();
            }
        }else if !self.mib_blend.is_empty(){
            self.mib_blend.clear();
        }
        let mut out=self.source();
        let fading=self.fade_elapsed-dt<self.fade_delay+self.fade_len.max(self.fade_out_len).max(self.fade_pos_len).max(self.fade_col_len).max(self.fade_beam_len)
            || self.prog_fade_elapsed-dt<self.prog_fade_dur;
        let changing=fading || self.show.on_air.iter().any(|&id|self.show.scene(id).is_some_and(|s|!s.chase.steps.is_empty()));
        let fx_base=(self.strobe_pad || self.burst.is_some() || changing || out.values().any(Program::has_fx)).then(||out.clone());
        self.finalize_evaluated(&mut out);
        self.apply_smoke(&mut out);
        if self.burst.is_some_and(|(until,_,_,_)|self.time>=until){self.burst=None;}
        // Only a key pressed while Shift is down makes a chord; keys already held (Tab freeze, a flash key) do not.
        let (shift,chord)=ctx.input(|i|(i.modifiers.shift,i.events.iter().any(|e|matches!(e,Event::Key{key,pressed:true,repeat:false,..} if *key!=Key::Tab))));
        if !shift{self.shift_chord=false}else if chord{self.shift_chord=true}
        self.strobe=self.burst.is_some()||self.strobe_pad||self.screen==Screen::Perform&&!self.shift_chord&&ctx.input(|i|i.focused&&i.modifiers.shift&&!i.pointer.any_down())&&!ctx.wants_keyboard_input();

        let previous=self.freeze.as_ref().is_some_and(|f|f.0);
        let held=self.freeze_pad||(self.screen==Screen::Perform&&ctx.input(|i|i.focused&&i.key_down(Key::Tab))&&!ctx.wants_keyboard_input());
        if held!=previous{
            // A new freeze holds what each side shows now: the preview look, and in Blind the DMX look.
            if self.freeze.is_none(){self.freeze_dmx=if self.dmx_looks.is_empty(){self.live.clone()}else{self.dmx_looks.clone()};}
            let last=self.freeze.take().map(|f|f.2).unwrap_or_else(||self.live.clone());self.freeze=Some((held,self.time,last));
        }
        let freeze_advance=self.freeze.as_ref().map(|(on,start,_)|{let elapsed=self.time-*start;if *on{1.-crate::playback::smooth(elapsed/0.3)}else{crate::playback::smooth(elapsed/0.5)}});
        if let Some((on,start,frozen))=&mut self.freeze{
            let elapsed=self.time-*start;let advance=freeze_advance.unwrap_or(1.);
            for (id,p) in &mut out{if whole(id){continue}let old=frozen.entry(*id).or_insert(*p);*old=old.blend(*p,advance);*p=*old;}
            if !*on && elapsed>=0.5{self.freeze=None;}
        }
        self.apply_post_fx(&mut out);
        if self.blind{std::mem::swap(&mut self.blind_wheel,&mut self.wheel_blackout);}
        self.apply_wheel_blackout(&mut out);
        if self.blind{std::mem::swap(&mut self.blind_wheel,&mut self.wheel_blackout);}

        let dmx_source=if self.blind{
            let mut dmx_out=self.dmx_source();
            self.finalize_evaluated(&mut dmx_out);
            self.apply_smoke(&mut dmx_out);
            if let Some(advance)=freeze_advance{
                for (id,p) in &mut dmx_out{if whole(id){continue}let old=self.freeze_dmx.entry(*id).or_insert(*p);*old=old.blend(*p,advance);*p=*old;}
            }
            self.apply_post_fx(&mut dmx_out);
            self.apply_wheel_blackout(&mut dmx_out);
            self.dmx_looks.clone_from(&dmx_out);
            Some(dmx_out)
        }else{
            if let Some((_,_,frozen))=&self.freeze{self.freeze_dmx.clone_from(frozen);}
            None
        };

        let dmx_looks = dmx_source.as_ref().unwrap_or(&out);
        let mut decoded_cells = CellLooks::new();
        self.stage_cache.media.retain_syphon_sources(&self.show);
        if !self.black && self.dmx_in_mode != DmxInMode::VisualizerOnly
            && self.show.stage.objects.iter().any(|o| o.surface.content == crate::stage_tools::Content::Syphon
                && render::animated_screen(o))
        {
            render::sample_video_pixel_map(&self.show, self.time, &mut self.stage_cache.media, &mut decoded_cells);
            for (id, cells) in &mut decoded_cells {
                let dim = dmx_looks.get(id).map_or(0., |p| p.dim);
                for cell in cells { cell.dim = dim; }
            }
        }
        if !self.black && self.dmx_in_mode != DmxInMode::VisualizerOnly && self.auto_director.enabled
            && self.ai_cfg.led_sync_mode != crate::visual_sync::LedSyncMode::Off
            && decoded_cells.is_empty() && !led_cells.is_empty()
        {
            for (id, mut cells) in led_cells {
                if self.show.fixture(id).is_some_and(|f| !self.show.is_pyro(f) && self.show.profiles.get(f.profile).is_some_and(|p| !p.is_effect() && !p.unverified)) {
                    let dim = dmx_looks.get(&id).map_or(0., |p| p.dim);
                    for cell in &mut cells { cell.dim = dim; }
                    decoded_cells.insert(id, cells);
                }
            }
        }
        self.levels=output::frames_with_cells(&self.show,dmx_looks,(!decoded_cells.is_empty()).then_some(&decoded_cells),self.beat);
        // Parked values cannot override the hold-only channels, even during an input merge.
        for (&(u,ch),&val) in &self.parked{
            if ch>=512{continue}
            let reserved=self.show.fixtures.iter().filter(|f|!f.is_unpatched() && f.universe==u).any(|f|{
                ch.checked_sub(f.address as usize-1).and_then(|i|self.show.profiles[f.profile].channels.get(i))
                    .is_some_and(|a|matches!(a.as_str(),"lamp"|"reset"))
            });
            if !reserved{self.levels.entry(u).or_insert([0;512])[ch]=val;}
        }
        if !self.reset_pulses.is_empty(){
            let mut expired=vec![];
            for (&(fid,ch),&mut (val,ref mut rem)) in &mut self.reset_pulses{
                *rem-=dt;
                if *rem<=0.{expired.push((fid,ch));continue}
                if let Some(f)=self.show.fixture(fid){
                    if f.is_unpatched() || !self.show.profiles[f.profile].channels.get(ch).is_some_and(|a|matches!(a.as_str(),"lamp"|"reset")){
                        expired.push((fid,ch));continue
                    }
                    let slot=f.address as usize-1+ch;
                    if slot<512{self.levels.entry(f.universe).or_insert([0;512])[slot]=val;}
                }

            }
            for k in expired{self.reset_pulses.remove(&k);}
        }

        // DMX Input merge runs BEFORE Pyro Safe so the safety lock always wins.
        let (latest,mut events)=if self.dmx_in.enabled(){self.dmx_in.drain()}else{Default::default()};
        let now=std::time::Instant::now();
        let visual=self.dmx_in_mode==DmxInMode::VisualizerOnly;
        let mut history=std::mem::take(&mut self.preview_input);
        if visual && self.dmx_in.enabled() && self.preview_events.len()+events.len()<=4096{
            self.preview_events.append(&mut events);
            events=std::mem::take(&mut self.preview_events);
        }else{
            if visual && self.dmx_in.enabled(){self.notify("Preview input backlog. Resuming from latest DMX.",true);}
            self.preview_events.clear();
            events.clear();
            history.clone_from(&latest);
        }
        self.dmx_in_frames=latest;
        let internal=if visual{Some(out.clone())}else{None};
        self.routing.merge(&self.show,&mut self.levels,&self.dmx_in_frames,self.dmx_in_mode);
        // After unlock, a pyro fixture stays held until its level has been zero once: a whole machine by its
        // look level and any parked/overridden channel, a laser module of a multi-function light by its bytes.
        if !self.unlock_hold.is_empty(){
            let mut hold=std::mem::take(&mut self.unlock_hold);
            let looks=dmx_source.as_ref().unwrap_or(&out);
            hold.retain(|id|{
                let Some((whole,chs))=pyro.get(id)else{return false};
                let f=self.show.fixture(*id);
                let byte=|&(u,c):&(u16,usize)|self.levels.get(&u).map_or(0,|b|b[c]);
                let forced=|&(u,c):&(u16,usize)|(!visual&&self.dmx_in_frames.get(&u).is_some_and(|b|b[c]!=0))||self.parked.contains_key(&(u,c))||f.is_some_and(|f|!f.is_unpatched()&&f.universe==u&&c+1>=f.address as usize&&f.channels.contains_key(&(c+1-f.address as usize)));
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
        let mut hazard:Vec<(u16,usize)>=pyro.values().flat_map(|m|m.1.iter().copied()).collect();
        for &(id,ch) in self.reset_pulses.keys(){
            if let Some(f)=self.show.fixture(id).filter(|f|!f.is_unpatched()){hazard.push((f.universe,f.address as usize-1+ch));}
        }
        if !self.blind{self.dmx_looks.clone_from(&out);}

        let dmx_driven=self.dmx_driven_preview || self.dmx_in_mode==DmxInMode::VisualizerOnly;
        if dmx_driven{
            let input=if self.dmx_in_mode==DmxInMode::VisualizerOnly{&self.dmx_in_frames}else{&self.levels};
            let (dec_looks,dec_cells)=if self.dmx_in_mode==DmxInMode::VisualizerOnly{
                (
                    crate::dmx_decode::preview_with_pyro(&self.show,input,&out,self.pyro_locked),
                    crate::dmx_decode::preview_cells(&self.show,input,self.pyro_locked),
                )
            }else{
                crate::dmx_decode::decode_frames_with_cells(&self.show,input,&out,self.pyro_locked)
            };
            out=dec_looks;
            decoded_cells=dec_cells;
            for (id,(is_whole,_)) in &pyro{
                if (self.pyro_locked||self.unlock_hold.contains(id)) && *is_whole{
                    if let Some(l)=out.get_mut(id){l.dim=0.;}
                    if let Some(cs)=decoded_cells.get_mut(id){for c in cs{c.dim=0.;}}
                }
            }
        }

        if self.black{
            for u in self.levels.values_mut(){u.fill(0);}
            self.reset_pulses.clear();
        }
        // Publish targets and blackout before any potentially long visual catch-up.
        if let Err(e)=self.output.tick(&self.levels,&hazard){self.output.stop();self.notify(format!("Output stopped. {e}"),true);}
        let mut physics=std::mem::take(&mut self.physics);
        let mut phases=std::mem::take(&mut self.phases);
        let mut live_out=std::mem::take(&mut self.live);
        let mut eval_target_buf=std::mem::take(&mut self.eval_target_buf);
        let mut eval_base_buf=std::mem::take(&mut self.eval_base_buf);
        let bpm=self.show.bpm*self.speed()/60.;
        let resample=fx_base.as_ref().filter(|_|!dmx_driven && self.freeze.is_none());
        // A suspended host cannot reconstruct the missed live input. Resume at the latest sample.
        let sim_dt=if dt>5.{
            self.notify("Live clock interrupted. Resuming from current DMX input.",true);
            1./crate::physics::HZ as f32
        }else{preview_dt};
        eval_base_buf.clear();
        if internal.is_none(){
            if let Some(base)=resample{
                if !changing{
                    eval_base_buf.extend(self.show.fixtures.iter().map(|f|base.get(&f.id).copied().unwrap_or(f.home)));
                }
            }else{
                eval_base_buf.extend(self.show.fixtures.iter().map(|f|out.get(&f.id).copied().unwrap_or(f.home)));
            }
        }
        let has_override_checks=!self.wheel_blackout.is_empty() || !pyro.is_empty() || !self.fx_triggers.is_empty();
        physics.advance_flat(&self.show,sim_dt,self.motor_physics,|back,buf|{
            if let Some(fallback)=&internal{
                while events.front().is_some_and(|(at,_,_)|now.duration_since(*at).as_secs_f32()>=back){
                    if let Some((_,u,data))=events.pop_front(){
                        if let Some(values)=data{history.insert(u,values);}else{history.remove(&u);}
                    }
                }
                let frame=if events.is_empty(){&self.dmx_in_frames}else{&history};
                let dec=crate::dmx_decode::preview_with_pyro(&self.show,frame,fallback,self.pyro_locked);
                buf.clear();
                buf.extend(self.show.fixtures.iter().map(|f|dec.get(&f.id).copied().unwrap_or(f.home)));
            }else if resample.is_some(){
                if changing{
                    self.compose_into_flat(&self.show.programmer,&self.fade_from,&self.prog_fade_from,back,buf);
                }else{
                    buf.clear();
                    buf.extend_from_slice(&eval_base_buf);
                }
                self.finalize_evaluated_flat(buf,self.beat-back*bpm);
                if self.strobe {self.post_at_flat(buf,self.time-back,true);}
                if has_override_checks{
                    for (f,p) in self.show.fixtures.iter().zip(buf.iter_mut()){
                        if self.wheel_blackout.contains_key(&f.id) || whole(&f.id) || (!self.fx_triggers.is_empty() && self.show.profiles.get(f.profile).is_some_and(|pf|pf.is_effect())){
                            if let Some(final_target)=out.get(&f.id){
                                p.dim=final_target.dim;
                                p.rgb=final_target.rgb;
                            }
                        }
                    }
                }
            }else{
                buf.clear();
                buf.extend_from_slice(&eval_base_buf);
            }
        },&mut eval_target_buf,&mut live_out,&mut phases);
        // An end cue exactly at EOF has no remaining physics interval in this frame.
        let song_dark=self.tc.finished && !dmx_driven && out.values().all(|p|p.dim==0.);
        out=live_out;
        self.eval_target_buf=eval_target_buf;
        self.eval_base_buf=eval_base_buf;
        if visual{
            self.preview_input=if events.is_empty(){self.dmx_in_frames.clone()}else{history};
            self.preview_events=events;
        }
        if !cue_edges.is_empty(){
            cue_edges.append(&mut physics.edges);
            physics.edges=cue_edges;
        }
        physics.expose_live(&mut out);
        self.motor_settling=physics.busy;
        self.spinning=physics.busy;
        self.physics=physics;
        self.phases=phases;
        for (id,p) in &mut out{
            if self.black || song_dark || (whole(id) && (self.pyro_locked||self.unlock_hold.contains(id))){p.dim=0.;}
        }
        if self.black{
            for cs in decoded_cells.values_mut(){for c in cs{c.dim=0.;}}
        }
        self.live=out;
        self.live_cells=decoded_cells;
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
                PresetKind::Color=>{p.rgb=val.rgb;p.white=val.white;p.amber=val.amber;p.uv=val.uv;p.cto=val.cto;p.ctb=val.ctb;p.color_split=val.color_split;p.color_secondary=val.color_secondary;p.preset_color=Some(pr.id);}
                PresetKind::Beam=>{
                    p.animation=val.animation;p.gobo=val.gobo;p.gobo_rot=val.gobo_rot;p.prism=val.prism;p.prism_rot=val.prism_rot;
                    p.prism_rays=val.prism_rays;p.prism_spread=val.prism_spread;p.prism_angle=val.prism_angle;p.prism_sync=val.prism_sync;
                    p.frost=val.frost;p.zoom=val.zoom;p.focus=val.focus;p.iris=val.iris;p.shutter_blades=val.shutter_blades;p.shutter_rot=val.shutter_rot;p.preset_beam=Some(pr.id);
                }
                PresetKind::All=>{
                    p.dim=val.dim;p.pan=val.pan;p.tilt=val.tilt;p.rgb=val.rgb;p.white=val.white;p.amber=val.amber;p.uv=val.uv;p.cto=val.cto;p.ctb=val.ctb;p.color_split=val.color_split;p.color_secondary=val.color_secondary;
                    p.animation=val.animation;p.gobo=val.gobo;p.gobo_rot=val.gobo_rot;p.prism=val.prism;p.prism_rot=val.prism_rot;
                    p.prism_rays=val.prism_rays;p.prism_spread=val.prism_spread;p.prism_angle=val.prism_angle;p.prism_sync=val.prism_sync;
                    p.frost=val.frost;p.zoom=val.zoom;p.focus=val.focus;p.iris=val.iris;p.shutter_blades=val.shutter_blades;p.shutter_rot=val.shutter_rot;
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
            "record"|"rec"=>{
                if !self.editing_allowed(){return Err("Recording is disabled in Show mode.".into())}
                let name=tokens.get(1..).unwrap_or(&[]).join(" ");
                if !name.is_empty(){self.new_scene=name;}
                self.record();return Ok("Recorded look.".into())
            }
            "update"|"upd"=>{
                if !self.editing_allowed(){return Err("Updating is disabled in Show mode.".into())}
                self.update_active_scene();return Ok("Updated scene.".into())
            }
            "addcue"=>{
                if !self.editing_allowed(){return Err("Adding cues is disabled in Show mode.".into())}
                self.record_and_add_cue();return Ok("Added cue.".into())
            }
            "dup"|"duplicate"=>{
                if !self.editing_allowed(){return Err("Duplicating is disabled in Show mode.".into())}
                self.duplicate_selection();return Ok("Duplicated selection.".into())
            }
            "cam"|"camera"=>{
                let v=lc.get(1).map(String::as_str).unwrap_or("3/4");
                match v{
                    "front"|"1"=>self.set_camera_view(1),
                    "top"|"2"=>self.set_camera_view(2),
                    "side"|"3"=>self.set_camera_view(3),
                    "back"|"4"=>self.set_camera_view(4),
                    "focus"|"f"=>self.focus_selected_smooth(),
                    _=>self.set_camera_view(0),
                }
                return Ok(format!("Camera → {v}."));
            }
            "worklight"|"wl"=>{
                let tok=lc.get(1).map(String::as_str).unwrap_or("65");
                let pct:f32=tok.strip_suffix('%').unwrap_or(tok).parse().map_err(|_|"Specify work light 0..100%.")?;
                self.work_light=(pct/100.).clamp(0.,1.);self.force_redraw=true;
                return Ok(format!("Work light {:.0}%.",self.work_light*100.));
            }
            "align"=>{
                if !self.editing_allowed(){return Err("Align is disabled in Show mode.".into())}
                let ax=match lc.get(1).map(String::as_str){Some("y")=>1,Some("z")=>2,_=>0};
                self.align_selected(ax);return Ok("Aligned selection.".into())
            }
            "distribute"|"dist"=>{
                if !self.editing_allowed(){return Err("Distribute is disabled in Show mode.".into())}
                let ax=if lc.get(1).map(String::as_str)==Some("z"){2}else{0};
                self.distribute_selected(ax);return Ok("Distributed selection.".into())
            }
            "mirror"=>{
                if !self.editing_allowed(){return Err("Mirror is disabled in Show mode.".into())}
                self.mirror_selected_x();return Ok("Mirrored across X=0.".into())
            }
            "next"=>{self.step_fixture_selection(1);return Ok("Next fixture.".into())}
            "prev"=>{self.step_fixture_selection(-1);return Ok("Previous fixture.".into())}
            "bpm"=>{
                let b:f32=lc.get(1).and_then(|v|v.parse().ok()).ok_or("Specify BPM (20–400).")?;
                if !b.is_finite(){return Err("BPM must be 20–400.".into())}
                self.show.bpm=b.clamp(20.,400.);return Ok(format!("Tempo {:.0} BPM.",self.show.bpm));
            }
            "master"=>{
                let tok=lc.get(1).ok_or("Specify Grand Master % (0–100).")?;
                let pct:f32=tok.strip_suffix('%').unwrap_or(tok).parse().map_err(|_|"Specify Grand Master % (0–100).")?;
                self.show.master=(pct/100.).clamp(0.,1.);self.force_redraw=true;
                return Ok(format!("Grand Master {:.0}%.",self.show.master*100.));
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
                let ids=g.fixtures.clone();
                self.set_selection_ordered(ids);
            }else if t0=="odd"||t0=="even"{
                let want_even=t0=="even";
                let next:Vec<u32>=if self.sel.len()>=2{
                    self.sync_sel_order();
                    self.sel_order.iter().copied().enumerate()
                        .filter(|(idx,_)|(idx%2==1)==want_even)
                        .map(|(_,id)|id).collect()
                }else{
                    self.show.fixtures.iter().enumerate()
                        .filter(|(idx,f)|(idx%2==1)==want_even && (self.sel.is_empty()||self.sel.contains(&f.id)))
                        .map(|(_,f)|f.id).collect()
                };
                self.set_selection_ordered(next);
            }else{
                let spec=if matches!(t0,"fix"|"fixture"|"f"){&target[1..]}else{target};
                if spec.is_empty(){return Err("Specify fixtures or a command.".into())}
                let indices=parse_fixture_indices(spec,self.show.fixtures.len()).ok_or("Invalid fixture selection.")?;
                let picked:Vec<u32>=indices.into_iter().filter_map(|idx|self.show.fixtures.get(idx).map(|f|f.id)).collect();
                self.set_selection_ordered(picked);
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
        self.show.stage.objects.iter().any(|o| render::animated_screen(o) && o.surface.brightness > 0.)
    }
    pub fn active_effects(&self)->bool {
        self.show.fixtures.iter().any(|f|self.show.profiles.get(f.profile).is_some_and(|p|p.is_effect())&&self.live.get(&f.id).map_or(f.home.dim,|l|l.dim)>0.004)
    }
    pub fn is_animating(&self)->bool {
        let fade_end=self.fade_delay+self.fade_len.max(self.fade_out_len).max(self.fade_pos_len).max(self.fade_col_len);
        self.playing||self.tc_run||self.strobe||self.spinning||self.motor_settling||self.animated_screen()||self.active_effects()
            ||!self.fx_triggers.is_empty()
            ||self.fade_elapsed<fade_end||self.prog_fade_elapsed<self.prog_fade_dur||self.live.values().any(|l|l.has_fx()||l.strobe>0.01)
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
        self.show.stage.haze.to_bits().hash(&mut hasher);
        self.show.stage.beam_visibility.to_bits().hash(&mut hasher);
        // View ▾ look controls: any change must miss the cached preview frame.
        let st=&self.show.stage;
        (st.exposure.to_bits(),st.tone_map as u8,st.haze_turbulence.to_bits(),st.shadow_quality as u8).hash(&mut hasher);
        let fps=self.preview_fps() as f32;
        if self.spinning || self.live.values().any(|p|p.strobe>0.01) || self.animated_screen() || self.active_effects() {
            ((self.time*fps) as u64).hash(&mut hasher);
        }
        let k=hasher.finish();
        let shown=self.tc.preview.as_ref().filter(|_|!self.black).map_or(&self.live,|frame|&frame.looks);
        if self.stage_frame.is_some() && self.stage_key==k && self.drawn_looks==*shown && self.drawn_cells==self.live_cells{return None}
        let static_changed=geometry_key!=self.last_geometry_key || static_key!=self.last_static_key;
        if self.stage_frame.is_some() && !self.force_redraw && !static_changed && self.time>self.last_stage_time && (self.time-self.last_stage_time)<(0.9/fps) {
            return None;
        }
        let start=std::time::Instant::now();
        let cells_opt=(!self.live_cells.is_empty()).then_some(&self.live_cells);
        let frame=self.stage_cache.draw_with_cells(geometry_key,&self.show,shown,cells_opt,&self.camera,w,h,self.grid,self.beams,self.time,self.cutaway,&self.phases,fast_haze);
        let elapsed_ms=start.elapsed().as_secs_f32()*1000.;
        self.drawn_looks.clone_from(shown);
        self.drawn_cells.clone_from(&self.live_cells);
        if let Some(t)=&mut self.tex{t.set(frame.pixels.clone(),TextureOptions::LINEAR)}else{self.tex=Some(ctx.load_texture("Stage preview",frame.pixels.clone(),TextureOptions::LINEAR))}
        self.stage_key=k;self.last_geometry_key=geometry_key;self.last_static_key=static_key;self.last_stage_time=self.time;self.force_redraw=false;self.stage_frame=Some(frame);
        Some(elapsed_ms)
    }
    /// Opens a screen. Leaving a screen drops any held freeze/strobe pad, as releasing the key would.
    pub fn go_to(&mut self,screen:Screen){
        if screen!=Screen::Output && self.live_test.active{
            self.exit_live_test();
        }
        self.screen=screen;self.last_screen[screen.mode() as usize]=screen;
        self.transform_drag=None;self.strobe_pad=false;self.freeze_pad=false;
        self.axis_lock=None;self.box_select=None;self.aim_preview=None;
        // Full view hides the rail and the top bar; it only exists on screens with a stage.
        if !screen.has_stage(){self.big=false;}
        match screen{Screen::Stage=>{self.tool=1;self.inspector=1;self.sidebar=true;}Screen::Looks=>{self.tool=0;self.sidebar=true;}Screen::Perform=>self.tool=0,_=>{}}
    }
    pub fn set_output_subtab(&mut self,tab:usize){
        let next=tab.min(2);
        self.output_subtab=next;
        if next==2{
            if let Some(fid)=self.live_test.fixture_id.filter(|id|self.show.fixture(*id).is_some())
                .or_else(||self.sel.first().copied().filter(|id|self.show.fixture(*id).is_some()))
                .or_else(||self.show.fixtures.first().map(|f|f.id))
            {
                self.enter_live_test(fid);
            }
        }else if self.live_test.active{
            self.exit_live_test();
        }
    }
    pub fn open_live_fixture_test(&mut self,fixture_id:Option<u32>){
        self.go_to(Screen::Output);
        self.live_test.fixture_id=fixture_id
            .filter(|id|self.show.fixture(*id).is_some())
            .or_else(||self.sel.first().copied().filter(|id|self.show.fixture(*id).is_some()))
            .or_else(||self.show.fixtures.first().map(|f|f.id));
        self.set_output_subtab(2);
    }
    pub fn enter_live_test(&mut self,fixture_id:u32){
        if self.show.fixture(fixture_id).is_none(){return}
        if let Some((old_id,old_chs))=self.live_test.saved_channels.take(){
            if old_id!=fixture_id{
                if let Some(old_f)=self.show.fixtures.iter_mut().find(|f|f.id==old_id){
                    old_f.channels=old_chs;
                }
            }else{
                self.live_test.saved_channels=Some((old_id,old_chs));
            }
        }
        if self.live_test.saved_dmx_driven.is_none(){
            self.live_test.saved_dmx_driven=Some(self.dmx_driven_preview);
            self.dmx_driven_preview=true;
        }
        if self.live_test.saved_channels.is_none(){
            if let Some(f)=self.show.fixture(fixture_id){
                self.live_test.saved_channels=Some((fixture_id,f.channels.clone()));
            }
        }
        self.live_test.fixture_id=Some(fixture_id);
        self.live_test.active=true;
        self.select(fixture_id,false);
        self.force_redraw=true;
    }
    pub fn reset_live_test_overrides(&mut self){
        if let Some((id,ref saved))=self.live_test.saved_channels{
            if let Some(f)=self.show.fixtures.iter_mut().find(|f|f.id==id){
                f.channels=saved.clone();
            }
        }
        self.force_redraw=true;
    }
    pub fn exit_live_test(&mut self){
        if let Some((id,saved))=self.live_test.saved_channels.take(){
            if let Some(f)=self.show.fixtures.iter_mut().find(|f|f.id==id){
                f.channels=saved;
            }
        }
        if let Some(prev)=self.live_test.saved_dmx_driven.take(){
            self.dmx_driven_preview=prev;
        }
        self.live_test.active=false;
        self.hold_cmd=None;
        self.force_redraw=true;
    }
    pub fn live_test_near_reset_val(profile:&Profile,ch_idx:usize,val:u8)->bool{
        let Some(rv)=profile.reset_val else{return false};
        if rv.abs_diff(val)>5{return false}
        let attr=profile.channels.get(ch_idx).map(String::as_str).unwrap_or("");
        let lbl=profile.labels.get(ch_idx).map(String::as_str).unwrap_or("");
        matches!(attr,"lamp"|"reset"|"control"|"macro"|"auto"|"unused")
            || lbl.to_ascii_lowercase().contains("reset")
            || lbl.to_ascii_lowercase().contains("lamp")
            || lbl.to_ascii_lowercase().contains("control")
    }
    pub fn live_test_channel_blocked(&self,fixture_id:u32,ch_idx:usize)->Option<&'static str>{
        if !self.editing_allowed(){return Some("Show mode")}
        let f=self.show.fixture(fixture_id)?;
        let p=self.show.profiles.get(f.profile)?;
        let attr=p.channels.get(ch_idx).map(String::as_str)?;
        if matches!(attr,"lamp"|"reset"){return Some("Hold 5s only")}
        if self.pyro_locked{
            if let Some(m)=self.show.pyro_mask(f){
                if m.whole || m.channels.contains(&ch_idx){
                    return Some(if p.unverified{"Unverified · Locked"}else{"Pyro Safe · Locked"});
                }
            }
        }
        None
    }
    pub fn live_test_set_channel(&mut self,fixture_id:u32,ch_idx:usize,val:u8)->Result<(),String>{
        if !self.editing_allowed(){return Err("Live Fixture Test is disabled in Show mode.".into())}
        let (prof_idx,attr_name,near_reset,rv_opt,pyro_blocked,unverified)={
            let f=self.show.fixture(fixture_id).ok_or("Fixture not found.")?;
            let p=self.show.profiles.get(f.profile).ok_or("Profile not found.")?;
            let attr=p.channels.get(ch_idx).ok_or("Channel index out of range.")?.clone();
            let pyro_blocked=self.pyro_locked && self.show.pyro_mask(f).is_some_and(|m|m.whole||m.channels.contains(&ch_idx));
            (f.profile,attr,Self::live_test_near_reset_val(p,ch_idx,val),p.reset_val,pyro_blocked,p.unverified)
        };
        if matches!(attr_name.as_str(),"lamp"|"reset"){
            return Err("Lamp and Reset channels require the 5-second continuous hold button.".into());
        }
        if pyro_blocked{
            return Err(if unverified{
                "Channel is locked because this profile is unverified (Pyro Safe).".into()
            }else{
                "Channel is locked by Pyro Safe.".into()
            });
        }
        if near_reset{
            let rv=rv_opt.unwrap_or(0);
            return Err(format!("Blocked: value {val} is within ±5 of reset value {rv} (startup safety)."));
        }
        let _=prof_idx;
        self.enter_live_test(fixture_id);
        if let Some(f)=self.show.fixtures.iter_mut().find(|f|f.id==fixture_id){
            f.channels.insert(ch_idx,val);
        }
        self.force_redraw=true;
        Ok(())
    }
    pub fn live_test_set_function_raw(&mut self,fixture_id:u32,cf:&ChannelFunction,raw:u32)->Result<(),String>{
        if !self.editing_allowed(){return Err("Live Fixture Test is disabled in Show mode.".into())}
        if cf.offsets.is_empty() || cf.offsets.len()>4{return Err("Invalid channel function offsets.".into())}
        let ch_len={
            let f=self.show.fixture(fixture_id).ok_or("Fixture not found.")?;
            let p=self.show.profiles.get(f.profile).ok_or("Profile not found.")?;
            p.channels.len()
        };
        let mut scratch=vec![0u8;ch_len];
        if !crate::physics::write_dmx_multi(&mut scratch,&cf.offsets,raw){
            return Err("Channel function offsets out of range.".into());
        }
        for &off in &cf.offsets{
            let idx=off as usize;
            if let Some(reason)=self.live_test_channel_blocked(fixture_id,idx){
                return Err(format!("Blocked on channel {}: {reason}.",idx+1));
            }
            let f=self.show.fixture(fixture_id).ok_or("Fixture not found.")?;
            let p=self.show.profiles.get(f.profile).ok_or("Profile not found.")?;
            if Self::live_test_near_reset_val(p,idx,scratch[idx]){
                return Err(format!("Blocked: value {} on ch {} is within ±5 of reset value {}.",scratch[idx],idx+1,p.reset_val.unwrap_or(0)));
            }
        }
        self.enter_live_test(fixture_id);
        if let Some(f)=self.show.fixtures.iter_mut().find(|f|f.id==fixture_id){
            for &off in &cf.offsets{
                f.channels.insert(off as usize,scratch[off as usize]);
            }
        }
        self.force_redraw=true;
        Ok(())
    }
    pub fn queue_rdm_set_address(&mut self,uid:crate::rdm::RdmUid,new_address:u16,fixture_id:Option<u32>)->Result<(),String>{
        let pending=self.rdm.prepare_set_address(&self.show,uid,new_address,fixture_id)?;
        self.rdm_pending_write=Some(pending);
        Ok(())
    }
    pub fn queue_rdm_set_personality(&mut self,uid:crate::rdm::RdmUid,new_personality:u8,fixture_id:Option<u32>)->Result<(),String>{
        let pending=self.rdm.prepare_set_personality(uid,new_personality,fixture_id)?;
        self.rdm_pending_write=Some(pending);
        Ok(())
    }
    pub fn confirm_pending_rdm_write(&mut self)->Result<crate::rdm::RdmAuditEntry,String>{
        let pending=self.rdm_pending_write.take().ok_or("No pending RDM write to confirm.")?;
        let token=pending.confirm(true)?;
        let res=self.rdm.execute_confirmed_write(token,Some(&mut self.show),Some(&self.output));
        self.set_pyro_locked(true);
        let entry=res?;
        self.dirty=true;
        self.force_redraw=true;
        Ok(entry)
    }
    pub fn cancel_pending_rdm_write(&mut self){
        if let Some(pending)=self.rdm_pending_write.take(){
            let _=self.rdm.reject_unconfirmed_write(&pending);
        }
    }
    /// Opens the screen last used in a mode.
    pub fn go_mode(&mut self,mode:Mode){self.go_to(self.last_screen[mode as usize]);}
    /// Editing is off in Show mode. The Show-mode guards that read this come later.
    #[allow(dead_code)]
    pub fn editing_allowed(&self)->bool{self.screen.mode()!=Mode::Show}
    pub fn ask_file(&mut self,a:FileAction){
        self.file=Some(a);self.overwrite=false;
        self.filename=if a.writing(){
            let parent=self.path.as_deref().or(self.source_path.as_deref()).and_then(Path::parent).unwrap_or_else(||Path::new(""));
            if a==FileAction::ExportGdtf{
                let pidx=self.sel.first().and_then(|id|self.show.fixture(*id)).map(|f|f.profile).unwrap_or(self.patch_profile).min(self.show.profiles.len().saturating_sub(1));
                let fname=self.show.profiles.get(pidx).map(crate::gdtf_export::suggested_gdtf_filename).unwrap_or_else(||"Lumora@Fixture.gdtf".into());
                parent.join(fname).to_string_lossy().into_owned()
            }else{
                let stem=if a==FileAction::Save && self.path.is_none(){
                    self.source_path.as_deref().and_then(Path::file_stem).map(|s|s.to_string_lossy().into_owned()).filter(|s|!s.trim().is_empty())
                }else{None}.unwrap_or_else(||{
                    let cleaned=self.show.name.replace(['/','\\',':'],"-");
                    if cleaned.trim().is_empty(){"Untitled show".into()}else{cleaned}
                });
                let suffix = match a {
                    FileAction::PatchReport => "_patch_report",
                    FileAction::PdfPlot => "_lighting_plot",
                    FileAction::ExportExr | FileAction::ExportHdr => "_frame",
                    _ => "",
                };
                let base = format!("{}{suffix}.{}", files::public_label(&stem), a.ext());
                parent.join(base).to_string_lossy().into_owned()
            }
        }else{String::new()};
    }
    pub fn save_current(&mut self){
        self.save_active_media_slot();
        if let Some(p)=self.path.clone().filter(|p|p.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case("lumora"))){
            self.show.stage.work_light=self.work_light.clamp(0.,1.);
            self.show.stage.bloom=self.bloom_strength.clamp(0.,1.2);
            self.show.stage.floor_gloss=self.floor_gloss.clamp(0.,1.);
            self.show.stage.lens_flare=self.lens_flare.clamp(0.,1.2);
            match files::save(&p,&self.show){
                Ok(())=>{self.dirty=false;self.notify(format!("Saved {}.",p.file_name().unwrap_or_default().to_string_lossy()),false)},
                Err(e)=>self.notify(e,true),
            }
        }else{self.ask_file(FileAction::Save)}
    }
    pub fn replace(&mut self,a:Replace,ctx:&Context,confirmed:bool){
        if self.dirty&&!confirmed{self.confirm=Some(a);return}self.confirm=None;
        if !cfg!(test) && matches!(a,Replace::Empty|Replace::Open) {
            let tag=if matches!(a,Replace::Empty){"before_new"}else{"before_open"};
            let _=crate::files::write_rolling_backup(&self.show,tag);
        }
        match a{
            Replace::Close=>{self.allow_close=true;ctx.send_viewport_cmd(ViewportCommand::Close)}
            Replace::Open=>self.ask_file(FileAction::Open),
            Replace::Empty=>self.reset(Show::default(),None),
            Replace::Demo=>self.reset(Show::demo(),None),
            Replace::Concert=>self.reset(Show::concert(),None),
        }
    }
    fn reset(&mut self,s:Show,path:Option<PathBuf>){
        self.exit_live_test();
        self.artnet_responder.stop();
        self.output.stop();
        let (gpu,use_gpu,screen,last,wl,bl,fg,lf,vm,mp)=(self.gpu.take(),self.use_gpu,self.screen,self.last_screen,self.work_light,self.bloom_strength,self.floor_gloss,self.lens_flare,self.stage_view_mode,self.motor_physics);
        *self=Self::new(s);
        self.gpu=gpu;self.use_gpu=use_gpu;self.last_screen=last;self.work_light=wl;self.bloom_strength=bl;self.floor_gloss=fg;self.lens_flare=lf;self.stage_view_mode=vm;self.motor_physics=mp;self.physics.snap(&Looks::new());self.go_to(screen);
        self.path=path;self.reset_history=true;
    }
    pub fn do_file(&mut self,a:FileAction,p:PathBuf)->Result<(),String>{
        if a.writing() && p.exists() && self.source_path.as_ref().and_then(|x|x.canonicalize().ok()).is_some_and(|src|p.canonicalize().ok()==Some(src)){return Err("Choose a new destination to preserve the imported show.".into())}
        let p=a.normalize_write_path(p);
        if a.writing(){self.filename=p.to_string_lossy().into_owned();}
        if a.writing() && p.exists() && self.source_path.as_ref().and_then(|x|x.canonicalize().ok()).is_some_and(|src|p.canonicalize().ok()==Some(src)){return Err("Choose a new destination to preserve the imported show.".into())}
        if a==FileAction::Movie && p.exists(){return Err("Choose a new movie path. Existing videos are preserved.".into())}
        if a.writing() && p.exists() && !(a==FileAction::Save && self.path.as_ref()==Some(&p)) && !self.overwrite{self.overwrite=true;return Ok(())}
        match a{
            #[cfg(not(target_os="macos"))]
            FileAction::Movie=>return Err("ProRes export requires macOS.".into()),
            #[cfg(target_os="macos")]
            FileAction::Movie=>{
                if self.movie_job.is_some(){return Err("An export is in progress.".into())}
                let mut show=self.show.clone();
                show.stage.bloom=self.bloom_strength;
                show.stage.lens_flare=self.lens_flare;
                show.stage.work_light=self.work_light;
                show.stage.floor_gloss=self.floor_gloss;
                files::validate(&show)?;
                let (tx,rx)=std::sync::mpsc::channel();
                let (camera,settings)=(self.camera,self.movie_settings);
                std::thread::Builder::new().name("ProRes export".into()).spawn(move||{
                    let _=tx.send(crate::movie::export(show,camera,p,settings));
                }).map_err(|e|e.to_string())?;
                self.movie_job=Some(rx);
                self.notify("Rendering ProRes. Keep Lumora open until export completes.",false);
            }
            FileAction::Client=>{crate::client::export(&p,&self.show,&self.live,self.time,&self.phases)?;self.notify("Interactive client stage exported.",false);}
            FileAction::Artwork=>{
                let obj=self.show.stage.objects.iter_mut().find(|o|Some(o.id)==self.object).ok_or("Choose an LED screen or a floor plan.")?;
                if !matches!(obj.kind.as_str(),"LED wall"|"LED floor"|"Floor plan"){return Err("Choose a screen or floor plan.".into())}
                let art=crate::stage_tools::Artwork::load(&p)?;
                if obj.kind=="Floor plan" {obj.size.z=obj.size.x*art.height as f32/art.width as f32;}
                obj.surface.artwork=Some(std::sync::Arc::new(art));obj.surface.content=crate::stage_tools::Content::Image;self.notify("Placed artwork on the stage.",false);
            }
            FileAction::Music=>self.load_media(p),
            FileAction::Open=>{let fname=p.file_name().unwrap_or_default().to_string_lossy().into_owned();let mut desk=Self::open_document(&p)?;desk.reset_history=true;desk.gpu=self.gpu.take();desk.use_gpu=self.use_gpu;desk.motor_physics=self.motor_physics;desk.lang=self.lang;desk.last_screen=self.last_screen;desk.go_to(self.screen);self.output.stop();*self=desk;self.notify(if self.import_report{"Imported legacy show · Save will write a .lumora file.".into()}else if self.source_path.is_some(){"Opened legacy show · Save will write a .lumora file.".into()}else{format!("Opened {fname}.")},false);}
            FileAction::Save=>{self.save_active_media_slot();self.show.stage.work_light=self.work_light.clamp(0.,1.);self.show.stage.bloom=self.bloom_strength.clamp(0.,1.2);self.show.stage.floor_gloss=self.floor_gloss.clamp(0.,1.);self.show.stage.lens_flare=self.lens_flare.clamp(0.,1.2);let fname=p.file_name().unwrap_or_default().to_string_lossy().into_owned();files::save(&p,&self.show)?;self.path=Some(p);if self.import_notes.is_empty(){self.source_path=None;}self.dirty=false;self.reset_history=true;self.notify(format!("Saved {fname}."),false);}
            FileAction::Import=>{
                let report=files::import_patch(&p,&mut self.show)?;
                self.set_pyro_locked(true);
                self.import_notes=report.lines().skip(1).map(str::to_owned).collect();
                self.import_report=!self.import_notes.is_empty();
                self.notify(report.lines().next().unwrap_or_default().to_owned(),false);
            }
            FileAction::Mesh=>{if self.show.stage.objects.len()>=300{return Err("The scenery limit is 300 objects.".into())}let mut o=files::import_mesh(&p)?;o.id=self.show.id();o.pos.y+=self.show.stage.height;let id=o.id;self.show.stage.objects.push(o);self.select(id,false);self.go_to(Screen::Stage);self.notify("Added model to the stage.",false);}
            FileAction::Image=>{let img=image::ImageReader::open(&p).map_err(|e|e.to_string())?.with_guessed_format().map_err(|e|e.to_string())?.decode().map_err(|e|e.to_string())?.thumbnail(256,256).to_rgb8();
                let px=&mut self.show.pixels;px.image_w=img.width() as usize;px.image_h=img.height() as usize;px.image=img.pixels().map(|p|p.0).collect();px.mode=3;self.notify("Image ready in the pixel mapper.",false);}
            FileAction::Patch=>{files::atomic(&p,files::csv(&self.show).as_bytes())?;self.notify("Patch exported.",false);}
            FileAction::Report=>{files::atomic(&p,files::report(&self.show).as_bytes())?;self.notify("Show report exported.",false);}
            FileAction::PatchReport=>{files::atomic(&p,files::console_patch_report(&self.show).as_bytes())?;self.notify("Console patch report exported.",false);}
            FileAction::PdfPlot => {
                files::save_pdf_plot(&p, &self.show)?;
                self.notify(crate::i18n::tr(self.lang, "Lighting plot exported."), false);
            }
            FileAction::ExportExr | FileAction::ExportHdr => {
                let unavailable = crate::i18n::tr(self.lang, "GPU preview is required for HDR export.");
                let gpu = self.gpu.clone().filter(|_| self.use_gpu).ok_or(unavailable)?;
                let mut stage = gpu.lock().map_err(|_| unavailable)?;
                let (w, h) = stage.hdr_size().unwrap_or((1600, 900));
                let rgba = stage.read_hdr_linear_f32(&self.gpu_frame_for(w, h, false), false)?;
                drop(stage);
                files::save_hdr(&p, w, h, &rgba)?;
                let msg = if a == FileAction::ExportExr { "OpenEXR frame exported." } else { "Radiance HDR frame exported." };
                self.notify(crate::i18n::tr(self.lang, msg), false);
            }
            FileAction::ExportGdtf=>{
                let pidx=self.sel.first().and_then(|id|self.show.fixture(*id)).map(|f|f.profile).unwrap_or(self.patch_profile).min(self.show.profiles.len().saturating_sub(1));
                let prof=self.show.profiles.get(pidx).ok_or("No fixture profile available to export.")?;
                let msg=files::save_gdtf(&p,prof)?;
                self.notify(msg,false);
            }
            FileAction::ExportMvr=>{
                let msg=files::save_mvr(&p,&mut self.show)?;
                self.dirty=true;
                self.notify(msg,false);
            }
            FileAction::ReimportMvrDiff=>{
                let diff=files::reimport_mvr_diff(&p,&mut self.show)?;
                self.set_pyro_locked(true);
                self.reconcile();
                self.import_notes=diff.notes();
                self.import_report=true;
                self.dirty=true;
                self.notify(diff.summary(),!diff.conflicts.is_empty());
            }
            FileAction::View=>{let f=render::StageCache::default().draw_with_cells(0,&self.show,&self.live,(!self.live_cells.is_empty()).then_some(&self.live_cells),&self.camera,1600,900,self.grid,self.beams,self.time,self.cutaway,&self.phases,false);save_image(&p,&f.pixels)?;self.notify("Stage image exported.",false);}
        }
        if matches!(a,FileAction::Import|FileAction::ReimportMvrDiff|FileAction::Mesh|FileAction::Artwork){self.geometry_revision=self.geometry_revision.wrapping_add(1);}
        self.file=None;self.overwrite=false;Ok(())
    }
    pub fn undo(&mut self,redo:bool){let other=if redo{self.redo.pop()}else{self.undo.pop_back()};if let Some(other)=other{let old=std::mem::replace(&mut self.show,other);if redo{self.undo.push_back(old)}else{self.redo.push(old)}self.reconcile();self.geometry_revision=self.geometry_revision.wrapping_add(1);self.reset_history=true;self.dirty=true;self.notify(if redo{"Redone."}else{"Undone."},false)}}
    fn reconcile(&mut self){self.sel.retain(|i|self.show.fixtures.iter().any(|f|f.id==*i));self.sync_sel_order();self.sel_objects.retain(|id|self.show.stage.objects.iter().any(|o|o.id==*id));if !self.show.stage.objects.iter().any(|o|Some(o.id)==self.object){self.object=None}
        self.cue_track=self.cue_track.min(self.show.tracks.len().saturating_sub(1));self.scene_page=self.scene_page.min(self.show.pages.len().saturating_sub(1));self.patch_profile=self.patch_profile.min(self.show.profiles.len().saturating_sub(1));self.cue=self.cue.filter(|i|*i<self.show.cues.len());
        if self.active_layout>self.show.layouts.len(){self.active_layout=0;}}
    fn shortcuts(&mut self,ctx:&Context){
        let keys=ctx.input(|i|i.events.clone());
        if self.palette_open{
            for e in &keys{if let Event::Key{key,pressed:true,repeat:false,modifiers,..}=e{
                if *key==Key::Escape||(modifiers.command&&*key==Key::K){self.palette_open=false;return}
            }}
            return;
        }
        if ctx.wants_keyboard_input()||self.file.is_some()||self.confirm.is_some(){return}
        for e in keys{if let Event::Key{key,pressed,repeat:false,modifiers,..}=e{
            if modifiers.command{
                if pressed{
                    match key{
                        Key::S=>if modifiers.shift{self.ask_file(FileAction::Save)}else{self.save_current()},
                        Key::O=>self.replace(Replace::Open,ctx,false),
                        Key::N=>self.replace(Replace::Empty,ctx,false),
                        Key::Z=>self.undo(modifiers.shift),
                        Key::Y=>self.undo(true),
                        Key::B=>if modifiers.shift{self.apply_blind()}else{self.set_blind(!self.blind)},
                        Key::Num1=>self.go_mode(Mode::Build),
                        Key::Num2=>self.go_mode(Mode::Program),
                        Key::Num3=>self.go_mode(Mode::Show),
                        Key::Comma=>self.go_mode(Mode::Setup),
                        Key::K=>{self.palette_open=true;self.palette_focus=true;self.palette_query.clear();self.palette_sel=0;},
                        Key::Slash=>self.help=!self.help,
                        Key::Backslash=>self.sidebar=!self.sidebar,
                        Key::F if modifiers.shift && self.screen.has_stage()=>self.big=!self.big,
                        Key::Enter|Key::ArrowRight=>self.go(modifiers.shift),
                        Key::ArrowLeft=>self.go(true),
                        Key::ArrowUp=>{self.show.master=(self.show.master+0.1).min(1.);self.force_redraw=true;},
                        Key::ArrowDown=>{self.show.master=(self.show.master-0.1).max(0.);self.force_redraw=true;},
                        Key::OpenBracket|Key::CloseBracket=>{
                            let screens=self.screen.mode().screens();
                            if screens.len()>1{
                                let idx=screens.iter().position(|&s|s==self.screen).unwrap_or(0);
                                let d:isize=if key==Key::CloseBracket{1}else{-1};
                                let next=(idx as isize+d).rem_euclid(screens.len() as isize) as usize;
                                self.go_to(screens[next]);
                            }
                        }
                        Key::A if self.editing_allowed()=>{
                            if modifiers.shift{self.sel.clear();self.sel_order.clear();self.object=None;}
                            else{let ids:Vec<u32>=self.show.fixtures.iter().map(|f|f.id).collect();self.set_selection_ordered(ids);}
                        }
                        Key::D if self.editing_allowed()=>self.duplicate_selection(),
                        Key::C if self.screen==Screen::Stage && (self.object.is_some()||!self.sel_objects.is_empty())=>self.copy_selected_objects(),
                        Key::V if self.screen==Screen::Stage && !self.copied_objects.is_empty() && self.editing_allowed()=>self.paste_selected_objects(),
                        Key::L if self.editing_allowed()=>self.locate_selected(),
                        Key::H if modifiers.shift&&self.editing_allowed()=>self.home_selected(),
                        Key::R if self.editing_allowed()=>self.record(),
                        Key::U if self.editing_allowed()=>self.update_active_scene(),
                        Key::Backspace if self.editing_allowed()=>self.clear_programmer(),
                        _=>{}
                    }
                }
                continue;
            }
            if modifiers.alt{
                if pressed{
                    match key{
                        Key::Num1 if self.screen.has_stage()=>self.set_camera_view(1),
                        Key::Num2 if self.screen.has_stage()=>self.set_camera_view(0),
                        Key::Num3 if self.screen.has_stage()=>self.set_camera_view(2),
                        Key::Num4 if self.screen.has_stage()=>self.set_camera_view(3),
                        Key::Num5 if self.screen.has_stage()=>self.set_camera_view(4),
                        Key::T=>{self.tap();self.notify(format!("Tempo: {:.0} BPM",self.show.bpm),false);},
                        Key::G if self.screen.has_stage()=>{self.grid=!self.grid;self.force_redraw=true;},
                        Key::B if self.screen.has_stage()=>{self.beams=!self.beams;self.force_redraw=true;},
                        Key::N if self.screen.has_stage()=>{self.labels=!self.labels;},
                        Key::W if self.screen.has_stage()=>{self.work_light=if self.work_light>0.3{0.}else{0.65};self.force_redraw=true;self.notify(format!("Work light {}%",(self.work_light*100.).round() as i32),false);},
                        Key::H if self.screen.has_stage()=>{self.cutaway=!self.cutaway;self.force_redraw=true;},
                        Key::L if self.screen.has_stage()=>{self.stage_view_mode=(self.stage_view_mode+1)%3;let m=["3D Stage View","3D + 2D Split Layout","2D Layout View"][self.stage_view_mode];self.notify(m,false);},
                        Key::Space=>self.toggle_cue_playback(),
                        Key::OpenBracket=>self.step_scene_page(-1),
                        Key::CloseBracket=>self.step_scene_page(1),
                        Key::F if self.editing_allowed()=>self.edit_lamps(|l|l.dim=1.0),
                        Key::Num0 if self.editing_allowed()=>self.edit_lamps(|l|l.dim=0.0),
                        Key::Minus if self.editing_allowed()=>self.edit_lamps(|l|l.dim=(l.dim-0.1).clamp(0.,1.)),
                        Key::Equals|Key::Plus if self.editing_allowed()=>self.edit_lamps(|l|l.dim=(l.dim+0.1).clamp(0.,1.)),
                        Key::C if self.editing_allowed()=>self.clear_programmer(),
                        Key::O if self.editing_allowed()=>self.select_odd_even(false),
                        Key::E if self.editing_allowed()=>self.select_odd_even(true),
                        Key::ArrowUp|Key::ArrowDown if self.screen==Screen::Stage=>{
                            let step=(if self.stage_snap>0.{self.stage_snap}else{0.10})*if modifiers.shift{5.}else{1.};
                            self.nudge_stage_selection(0.,if key==Key::ArrowUp{step}else{-step},0.);
                        }
                        Key::ArrowLeft|Key::ArrowRight|Key::ArrowUp|Key::ArrowDown if self.screen.mode()==Mode::Program=>{
                            let deg=if modifiers.shift{15.}else{5.};
                            let (dp,dt)=match key{Key::ArrowLeft=>(-deg,0.),Key::ArrowRight=>(deg,0.),Key::ArrowUp=>(0.,deg),_ =>(0.,-deg)};
                            self.edit_position(crate::position_pad::PositionEdit{d_pan:dp,d_tilt:dt,..Default::default()});
                        }
                        _=>{}
                    }
                }
                continue;
            }
            if pressed&&key==Key::F&&modifiers.shift&&self.screen.has_stage(){self.focus_selected_smooth();continue}
            if pressed&&(key==Key::Questionmark||(key==Key::Slash&&modifiers.shift)){self.help=!self.help;continue}
            if pressed&&key==Key::Slash&&!modifiers.any(){if self.screen!=Screen::Perform{self.cmd_focus=true;}continue}
            if pressed&&key==Key::Escape{
                if self.favorites_open{self.favorites_open=false;}
                else if self.help{self.help=false;}
                else if self.axis_lock.is_some(){self.axis_lock=None;}
                else if self.big{self.big=false;}
                else{self.release();}
                continue;
            }
            if key==Key::Space&&!modifiers.any(){if pressed{self.black=!self.black;}continue}
            if pressed&&!modifiers.any(){
                match key{
                    Key::PageDown=>{self.go(false);continue}
                    Key::PageUp=>{self.go(true);continue}
                    _=>{}
                }
            }
            if self.screen==Screen::Stage{
                if !modifiers.any()&&pressed{
                    match key{
                        Key::Q=>{self.tool=0;self.axis_lock=None;continue}
                        Key::W=>{self.tool=1;self.axis_lock=None;continue}
                        Key::E=>{self.tool=3;self.axis_lock=None;continue}
                        Key::R=>{self.tool=2;self.axis_lock=None;continue}
                        Key::B=>{self.tool=4;self.axis_lock=None;continue}
                        Key::X|Key::Y|Key::Z if self.tool==1||self.tool==3=>{
                            let ax=match key{Key::X=>0,Key::Y=>1,_=>2};
                            self.axis_lock=if self.axis_lock==Some(ax){None}else{Some(ax)};
                            continue;
                        }
                        Key::OpenBracket=>{self.step_stage_snap(-1);continue}
                        Key::CloseBracket=>{self.step_stage_snap(1);continue}
                        Key::Backspace|Key::Delete=>{self.delete_selection();continue}
                        _=>{}
                    }
                }
                if pressed&&matches!(key,Key::ArrowLeft|Key::ArrowRight|Key::ArrowUp|Key::ArrowDown){
                    let step=(if self.stage_snap>0.{self.stage_snap}else{0.10})*if modifiers.shift{5.}else{1.};
                    let (dx,dz)=match key{Key::ArrowLeft=>(-step,0.),Key::ArrowRight=>(step,0.),Key::ArrowUp=>(0.,-step),_ =>(0.,step)};
                    self.nudge_stage_selection(dx,0.,dz);
                    continue;
                }
            }
            if self.screen.mode()==Mode::Program&&modifiers.shift&&pressed{
                match key{
                    Key::ArrowUp=>{self.edit_lamps(|l|l.dim=(l.dim+0.1).clamp(0.,1.));continue}
                    Key::ArrowDown=>{self.edit_lamps(|l|l.dim=(l.dim-0.1).clamp(0.,1.));continue}
                    Key::ArrowLeft=>{self.step_fixture_selection(-1);continue}
                    Key::ArrowRight=>{self.step_fixture_selection(1);continue}
                    _=>{}
                }
            }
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
    /// Opens a file handed to Lumora by the OS (Finder double-click, `open -a Lumora`, Dock drop).
    pub fn open_external_path(&mut self,path:PathBuf){
        let ext=path.extension().and_then(|e|e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
        match ext.as_str(){
            "lumora"|"cueframe"=>{if self.dirty{self.notify("Save or discard changes before opening another show.",true);}else if let Err(e)=self.do_file(FileAction::Open,path){self.notify(e,true);}}
            "obj"=>{if let Err(e)=self.do_file(FileAction::Mesh,path){self.notify(e,true);}}
            "gdtf"|"qxf"|"mvr"|"xml"|"csv"|"fxt"|"pff"=>{if let Err(e)=self.do_file(FileAction::Import,path){self.notify(e,true);}}
            "json"=>{if !self.dirty{if self.do_file(FileAction::Open,path.clone()).is_err(){if let Err(e)=self.do_file(FileAction::Import,path){self.notify(e,true);}}}else if let Err(e)=self.do_file(FileAction::Import,path){self.notify(e,true);}}
            "mp3"|"wav"|"flac"|"m4a"|"aac"|"ogg"|"mp4"|"mov"|"m4v"|"mkv"|"webm"=>{if let Err(e)=self.do_file(FileAction::Music,path){self.notify(e,true);}}
            _=>{if self.dirty{self.notify("Save or discard changes before opening another show.",true);}else if let Err(e)=self.do_file(FileAction::Open,path){self.notify(e,true);}}
        }
    }
    pub fn ui(&mut self,ctx:&Context){
        let changed_input=ctx.input(|i|i.pointer.any_down()||i.events.iter().any(|e|matches!(e,Event::PointerButton{..}|Event::Text(_)|Event::Key{pressed:true,..}|Event::Paste(_)|Event::MouseWheel{..})));
        let before=changed_input.then(||self.show.clone());self.reset_history=false;
        self.hold_tab_focus(ctx);self.shortcuts(ctx);self.tick(ctx);
        if self.file.is_none()&&self.confirm.is_none()&&self.screen.mode()!=Mode::Show{
            if let Some(path)=ctx.input(|i|i.raw.dropped_files.iter().find_map(|f|f.path.clone())){
                let ext=path.extension().and_then(|e|e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
                match ext.as_str(){
                    "lumora"|"cueframe"=>{if self.dirty{self.notify("Save or discard changes before opening another show.",true);}else if let Err(e)=self.do_file(FileAction::Open,path){self.notify(e,true);}}
                    "obj"=>{if let Err(e)=self.do_file(FileAction::Mesh,path){self.notify(e,true);}}
                    "gdtf"|"qxf"|"mvr"|"xml"|"csv"|"fxt"|"pff"=>{if let Err(e)=self.do_file(FileAction::Import,path){self.notify(e,true);}}
                    "json"=>{if !self.dirty{if self.do_file(FileAction::Open,path.clone()).is_err(){if let Err(e)=self.do_file(FileAction::Import,path){self.notify(e,true);}}}else if let Err(e)=self.do_file(FileAction::Import,path){self.notify(e,true);}}
                    "mp3"|"wav"|"flac"|"m4a"|"aac"|"ogg"|"mp4"|"mov"|"m4v"|"mkv"|"webm"=>{if let Err(e)=self.do_file(FileAction::Music,path){self.notify(e,true);}}
                    _=>{}
                }
            }
        }
        if ctx.input(|i|i.viewport().close_requested()) && self.dirty && !self.allow_close{ctx.send_viewport_cmd(ViewportCommand::CancelClose);self.confirm=Some(Replace::Close);}
        if self.favorites_open{
            let mut open=self.favorites_open;
            self.favorites_overlay(ctx,&mut open);
            self.favorites_open=open;
        }else{
            self.chrome(ctx);
        }
        self.dialogs(ctx);
        if let (Some(view),Some(gpu))=(&mut self.rehearsal,self.gpu.clone()){
            if !view.window(ctx,gpu,self.black,!self.tc_run && !self.external.follow){self.rehearsal=None;}
        }
        if self.stage_popout || self.stage_second_screen {
            let mut builder=ViewportBuilder::default()
                .with_title("Lumora — 3D Stage")
                .with_inner_size([1024.0,640.0])
                .with_min_inner_size([480.0,320.0]);
            if self.stage_popout_pin{builder=builder.with_always_on_top();}
            if self.stage_second_screen{builder=builder.with_fullscreen(true);}
            let mut close_popout=false;
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("lumora_stage_popout"),
                builder,
                |vctx,_|{
                    if vctx.input(|i|i.viewport().close_requested()){close_popout=true;}
                    if vctx.input(|i|i.key_pressed(Key::Escape))&&self.stage_second_screen{close_popout=true;}
                    TopBottomPanel::top("popout_stage_bar")
                        .exact_height(34.0)
                        .frame(Frame::new().fill(crate::style::PANEL).stroke(Stroke::new(1.0_f32,crate::style::EDGE)).inner_margin(Margin::symmetric(10,4)))
                        .show(vctx,|ui|{
                            ui.horizontal_centered(|ui|{
                                ui.label(RichText::new("3D Stage").strong().color(crate::style::INK));
                                ui.checkbox(&mut self.stage_popout_pin,"Always on top");
                                ui.checkbox(&mut self.stage_second_screen,"Fullscreen");
                                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                                    if ui.small_button("Close").clicked(){close_popout=true;}
                                    if ui.add(
                                        Button::new(RichText::new("Blackout").strong().color(if self.black{Color32::WHITE}else{crate::style::MUTED}))
                                            .fill(if self.black{crate::style::ALERT_FILL}else{crate::style::LIFT})
                                            .stroke(Stroke::new(1.0_f32,if self.black{crate::style::ALERT}else{crate::style::EDGE}))
                                            .corner_radius(CornerRadius::same(crate::ui_kit::HIG_RADIUS as u8)),
                                    ).clicked(){
                                        self.black=!self.black;
                                        self.force_redraw=true;
                                    }
                                });
                            });
                        });
                    CentralPanel::default()
                        .frame(crate::style::panel(crate::style::BG,4))
                        .show(vctx,|ui|{
                            let avail=ui.available_size().max(vec2(16.0,16.0));
                            match self.stage_view_mode{
                                2=>self.layout_2d_panel(ui),
                                _=>self.stage_3d_canvas(ui,avail),
                            }
                        });
                },
            );
            if close_popout{
                self.stage_popout=false;
                self.stage_second_screen=false;
            }
        }
        self.hold_tab_focus(ctx);
        if let Some(old)=before{self.camera.fit_growth(&old.stage,&self.show.stage);if old.stage!=self.show.stage||old.fixtures!=self.show.fixtures||old.profiles!=self.show.profiles{self.geometry_revision=self.geometry_revision.wrapping_add(1);}if old!=self.show{self.force_redraw=true;if !self.reset_history{self.dirty=true;if !self.grouped{if self.undo.len()==32{self.undo.pop_front();}self.undo.push_back(old);self.redo.clear();}self.grouped=ctx.input(|i|i.pointer.any_down());}}}
        if !ctx.input(|i|i.pointer.any_down()){self.grouped=false;}
        let fade_end=self.fade_delay+self.fade_len.max(self.fade_out_len).max(self.fade_pos_len).max(self.fade_col_len);
        let moving=self.playing||self.tc_run||self.strobe||!self.fx_triggers.is_empty()||self.fade_elapsed<fade_end||self.prog_fade_elapsed<self.prog_fade_dur||self.live.values().any(|l|l.has_fx()||l.strobe>0.01)||self.screen==Screen::Pixels||self.freeze.is_some()||self.show.on_air.iter().filter_map(|id|self.show.scene(*id)).any(|s|s.chase.steps.len()>1);
        let preview=self.screen.has_stage() && (self.spinning || self.motor_settling || self.animated_screen() || self.active_effects() || moving || self.cam_goal.is_some());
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
pub fn browse(action:FileAction,current:&str,lang:crate::i18n::Lang)->Result<Option<String>,String>{
    let cur=Path::new(current);
    let default_dir=cur.parent().filter(|p|!p.as_os_str().is_empty()&&p.is_dir()).map(|p|p.to_string_lossy().into_owned()).unwrap_or_default();
    let suggest=cur.file_name().map(|n|n.to_string_lossy().into_owned()).filter(|s|!s.is_empty()).unwrap_or_else(||if action.writing(){format!("Untitled.{}",action.ext())}else{String::new()});
    let prompt=crate::i18n::tr(lang,action.dialog_prompt());
    let script=if action.writing(){
        if default_dir.is_empty(){
            "on run argv\ntry\nset picked to choose file name with prompt (item 1 of argv) default name (item 2 of argv)\nreturn POSIX path of picked\non error number -128\nreturn \"\"\nend try\nend run"
        }else{
            "on run argv\ntry\nset picked to choose file name with prompt (item 1 of argv) default name (item 2 of argv) default location (POSIX file (item 3 of argv))\nreturn POSIX path of picked\non error number -128\nreturn \"\"\nend try\nend run"
        }
    }else if default_dir.is_empty(){
        "on run argv\ntry\nset picked to choose file with prompt (item 1 of argv)\nreturn POSIX path of picked\non error number -128\nreturn \"\"\nend try\nend run"
    }else{
        "on run argv\ntry\nset picked to choose file with prompt (item 1 of argv) default location (POSIX file (item 3 of argv))\nreturn POSIX path of picked\non error number -128\nreturn \"\"\nend try\nend run"
    };
    let mut cmd=std::process::Command::new("/usr/bin/osascript");
    cmd.args(["-e",script,"--",prompt,&suggest]);
    if !default_dir.is_empty(){cmd.arg(&default_dir);}
    let r=cmd.output().map_err(|e|e.to_string())?;
    if !r.status.success(){return Err("The file picker could not open. Enter a path in the field.".into())}
    let p=String::from_utf8_lossy(&r.stdout).trim().to_owned();
    if p.is_empty(){return Ok(None)}
    Ok(Some(if action.writing(){action.normalize_write_path(PathBuf::from(p)).to_string_lossy().into_owned()}else{p}))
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

