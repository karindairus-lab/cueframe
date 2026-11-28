use crate::{files,model::*,output::{self,Frames,Output},render::{self,Camera}};
use eframe::egui::*;
use std::{collections::{BTreeSet,VecDeque},path::{Path,PathBuf}};
use std::hash::{DefaultHasher,Hash,Hasher};
pub const TABS:[&str;8]=["3D Stage","Patch","Live","Cues","Pixels","Outputs","Scenes","MIDI"];
#[derive(Clone,Copy,PartialEq)]
pub enum FileAction{Open,Save,Import,Mesh,Image,Patch,Report,View,Music,Artwork,Client}
impl FileAction{
    pub fn title(self)->&'static str{match self{Self::Client=>"Export interactive stage",Self::Artwork=>"Choose stage artwork",Self::Music=>"Reference audio",Self::Open=>"Open show",Self::Save=>"Save show",Self::Import=>"Import fixture profiles or patch",Self::Mesh=>"Import an OBJ model",Self::Image=>"Import a pixel image",Self::Patch=>"Export patch CSV",Self::Report=>"Export show report",Self::View=>"Export stage image"}}
    pub fn writing(self)->bool{matches!(self,Self::Save|Self::Patch|Self::Report|Self::View|Self::Client)}
    pub fn ext(self)->&'static str{match self{Self::Save=>"cueframe",Self::Patch=>"csv",Self::Report=>"txt",Self::View=>"png",Self::Client=>"html",_=>""}}
}
#[derive(Clone,Copy,PartialEq)]pub enum Replace{Empty,Demo,Open,Close}
pub struct Desk{
    pub import_notes:Vec<String>,pub import_report:bool,pub source_path:Option<PathBuf>,
    pub cue_lanes:std::collections::BTreeMap<usize,u32>,pub burst:Option<(f32,f32,usize,bool)>,pub cue_track:usize,pub only_empty:bool,pub new_track:String,
    pub scene_starts:std::collections::BTreeMap<u32,(f32,f32)>,pub draft_steps:Vec<crate::playback::Step>,
    pub freeze:Option<(bool,f32,Looks)>,pub freeze_pad:bool,pub strobe_pad:bool,pub strobe_rate:f32,pub strobe_mode:usize,pub strobe_white:bool,
    pub library:Option<crate::catalog::Catalog>,pub library_query:String,pub library_modes:Vec<Profile>,pub library_open:bool,pub library_kind:Option<&'static str>,pub library_channels:u32,pub library_pick:Option<usize>,pub library_mode:Option<usize>,
    pub hall_open:bool,pub hall:[f32;3],pub stage_snap:f32,pub transform_drag:Option<(Pos2, Vec<(u32,V,V)>)>,pub cutaway:bool,
    pub remote:Option<crate::remote::Remote>,pub midi:crate::midi::Input,pub player:crate::music::Player,pub track_job:Option<std::sync::mpsc::Receiver<Result<crate::music::Track,String>>>,pub music_sections:bool,pub every_bars:usize,pub after_save:Option<Replace>,pub floating_inspector:bool,pub flash_saved:Option<(Vec<u32>,Looks)>,pub show:Show,pub path:Option<PathBuf>,pub dirty:bool,pub tab:usize,pub inspector:usize,pub sel:BTreeSet<u32>,pub object:Option<u32>,
    pub camera:Camera,pub grid:bool,pub beams:bool,pub labels:bool,pub tool:usize,pub big:bool,pub scene_page:usize,pub edit_scene:Option<u32>,
    pub stage_frame:Option<render::Frame>,pub tex:Option<TextureHandle>,stage_cache:render::StageCache,drawn_looks:Looks,
    pub(crate) phases:crate::optics::Phases,spinning:bool,pub quality:usize,stage_key:u64,geometry_revision:u64,pub scene_time:f32,pub beat:f32,pub time:f32,last_time:f64,
    pub black:bool,pub strobe:bool,pub playing:bool,pub tc_run:bool,pub playhead:f32,pub cue:Option<usize>,pub auto_follow:bool,
    fade_from:Looks,fade_elapsed:f32,fade_len:f32,last_trigger:f32,pub selected_cue_scene:u32,pub snap:usize,
    pub live:Looks,pub levels:Frames,pub output:Output,pub mon_u:u16,pub mon_page:usize,
    pub filter:String,pub patch_profile:usize,pub patch_u:u16,pub patch_a:u16,pub patch_n:usize,pub patch_name:String,pub floor:bool,pub add_object:usize,
    pub show_patch:bool,pub show_objects:bool,pub palette_name:String,pub group_name:String,pub new_page:String,pub new_scene:String,
    pub msg:String,pub msg_error:bool,pub file:Option<FileAction>,pub filename:String,pub overwrite:bool,pub confirm:Option<Replace>,pub allow_close:bool,
    undo:VecDeque<Show>,redo:Vec<Show>,grouped:bool,reset_history:bool,pub tap_times:VecDeque<f32>,
    pub status_time:f32,pub sidebar:bool,pub help:bool,pub flash_held:Option<u32>,pub selected_only:bool,
}
impl Default for Desk{fn default()->Self{Self::new(Show::demo())}}
impl Desk{
    pub fn open_document(path:&Path)->Result<Self,String>{
        let (show,notes)=files::open(path)?;let mut desk=Self::new(show);
        if let Some(notes)=notes{desk.source_path=Some(path.to_owned());desk.import_notes=notes;desk.import_report=true;desk.dirty=true;}
        else{desk.path=Some(path.to_owned());}
        Ok(desk)
    }
    pub fn new(show:Show)->Self{
        let mut camera=Camera::default();camera.fit_growth(&Stage::default(),&show.stage);
        let sel=show.fixtures.first().map(|f|BTreeSet::from([f.id])).unwrap_or_default();let sid=show.scenes.first().map(|s|s.id).unwrap_or(0);
        Self{import_notes:vec![],import_report:false,source_path:None,cue_lanes:Default::default(),burst:None,cue_track:0,only_empty:false,new_track:String::new(),scene_starts:Default::default(),draft_steps:vec![],freeze:None,freeze_pad:false,strobe_pad:false,strobe_rate:8.,strobe_mode:0,strobe_white:false,library:None,library_query:String::new(),library_modes:vec![],library_open:false,library_kind:None,library_channels:0,library_pick:None,library_mode:None,hall_open:false,hall:[20.,25.,4.],stage_snap:0.05,transform_drag:None,cutaway:false,remote:None,midi:Default::default(),player:Default::default(),track_job:None,music_sections:true,every_bars:4,after_save:None,floating_inspector:false,flash_saved:None,show,path:None,dirty:false,tab:2,inspector:0,sel,object:None,camera,grid:true,beams:true,labels:false,tool:0,big:false,scene_page:0,edit_scene:None,stage_frame:None,tex:None,stage_key:0,stage_cache:Default::default(),drawn_looks:Looks::new(),phases:Default::default(),spinning:false,quality:2,geometry_revision:0,scene_time:0.,beat:0.,time:0.,last_time:-1.,black:false,strobe:false,playing:false,tc_run:false,playhead:0.,cue:None,auto_follow:true,fade_from:Looks::new(),fade_elapsed:0.,fade_len:0.,last_trigger:0.,selected_cue_scene:sid,snap:0,live:Looks::new(),levels:Frames::new(),output:Output::default(),mon_u:1,mon_page:0,filter:String::new(),patch_profile:0,patch_u:1,patch_a:1,patch_n:1,patch_name:"Wash".into(),floor:false,add_object:0,show_patch:false,show_objects:false,palette_name:"New palette".into(),group_name:"New group".into(),new_page:"New page".into(),new_scene:"New scene".into(),msg:String::new(),msg_error:false,file:None,filename:String::new(),overwrite:false,confirm:None,allow_close:false,undo:VecDeque::new(),redo:vec![],grouped:false,reset_history:false,tap_times:VecDeque::new(),status_time:0.,sidebar:true,help:false,flash_held:None,selected_only:false}
    }
    pub fn notify(&mut self,msg:impl Into<String>,error:bool){self.msg=msg.into();self.msg_error=error;self.status_time=self.time;}
    pub fn select(&mut self,id:u32,multi:bool){
        if self.show.fixture(id).is_some(){if !multi{self.sel.clear();}if !self.sel.insert(id)&&multi{self.sel.remove(&id);}self.object=None;self.inspector=0;}
        else if self.show.stage.objects.iter().any(|o|o.id==id){self.object=Some(id);self.sel.clear();self.inspector=1;}
    }
    pub fn base(&self,id:u32)->Program{
        self.show.programmer.get(&id).copied().or_else(||self.show.on_air.iter().rev().filter_map(|s|self.show.scene(*s)?.looks.get(&id)).copied().next()).or_else(||self.show.fixture(id).map(|f|f.home)).unwrap_or_default()
    }
    pub fn edit_lamps(&mut self,change:impl Fn(&mut Program)){for id in self.sel.clone(){let mut p=self.base(id);change(&mut p);self.show.programmer.insert(id,p);}}
    /// Apply a position-pad edit: absolute values go to every selected fixture, relative moves
    /// shift each one from where it is (keeping a fan's spread), clamped to its own travel.
    pub fn edit_position(&mut self,e:crate::position_pad::PositionEdit){
        for id in self.sel.clone(){let Some(f)=self.show.fixture(id)else{continue};let prof=&self.show.profiles[f.profile];
            let (hp,ht)=(prof.pan.max(1.)/2.,prof.tilt.max(1.)/2.);let mut p=self.base(id);
            if let Some(v)=e.pan{p.pan=v}if let Some(v)=e.tilt{p.tilt=v}
            p.pan=(p.pan+e.d_pan).clamp(-hp,hp);p.tilt=(p.tilt+e.d_tilt).clamp(-ht,ht);
            self.show.programmer.insert(id,p);}
    }
    pub fn source(&self)->Looks{let mut p=self.show.resolved(&self.show.on_air,self.time,self.beat,&self.scene_starts);if self.fade_elapsed<self.fade_len && self.fade_len>0.{let t=self.fade_elapsed/self.fade_len;for (id,l) in &mut p{if let Some(a)=self.fade_from.get(id){*l=a.blend(*l,t)}}}p}
    pub fn switch_scene(&mut self,id:u32,force:bool,fade:Option<f32>){
        if let Some(held)=self.flash_held{self.flash(held,false);}
        let Some(sc)=self.show.scene(id)else{return};let dur=fade.unwrap_or(sc.fade);let was=self.show.on_air.contains(&id);let old=self.source();
        self.show.programmer.clear();if self.show.exclusive||force{self.show.on_air.clear()}else{self.show.on_air.retain(|i|*i!=id)}
        if !was||force{self.show.on_air.push(id);self.scene_starts.insert(id,(self.time,self.beat));}
        self.cue_lanes.retain(|_,sc|self.show.on_air.contains(sc));self.fade_from=old;self.fade_elapsed=0.;self.fade_len=dur;self.scene_time=0.;self.edit_scene=Some(id);
    }
    pub fn flash(&mut self,id:u32,down:bool){
        if down && self.flash_held.is_none() && self.show.scene(id).is_some(){
            if !self.show.on_air.contains(&id){self.scene_starts.insert(id,(self.time,self.beat));}
            let active=std::mem::replace(&mut self.show.on_air,vec![id]);
            self.flash_saved=Some((active,std::mem::take(&mut self.show.programmer)));
            self.flash_held=Some(id);self.fade_len=0.;
        }
        if !down && self.flash_held==Some(id){if let Some((active,prog))=self.flash_saved.take(){self.show.on_air=active;self.show.programmer=prog}self.flash_held=None;self.fade_len=0.;}
    }
    pub fn release(&mut self){self.freeze=None;self.strobe_pad=false;self.burst=None;self.cue_lanes.clear();self.show.programmer.clear();self.show.on_air.clear();self.fade_len=0.;self.strobe=false;self.flash_held=None;self.flash_saved=None;self.playing=false;self.tc_run=false;self.cue=None}
    pub fn record(&mut self){
        let mut looks=self.source();if self.selected_only{looks.retain(|id,_|self.sel.contains(id))}
        if looks.is_empty(){self.notify("Select or patch fixtures before recording a scene.",true);return}
        let first=self.sel.first().and_then(|i|looks.get(i)).or_else(||looks.values().next()).copied().unwrap_or_default();
        let id=self.show.id();let name=if self.new_scene.trim().is_empty()||self.new_scene=="New scene"{format!("Scene {:02}",self.show.scenes.len()+1)}else{self.new_scene.clone()};
        self.show.scenes.push(crate::model::Scene{id,name:name.clone(),color:first.rgb,page:self.scene_page,flash:false,fade:0.5,looks,level:1.,chase:Default::default()});self.switch_scene(id,true,Some(0.));self.selected_cue_scene=id;self.notify(format!("Recorded {name}."),false);
    }
    pub fn fire_cue(&mut self,i:usize){
        let Some(c)=self.show.cues.get(i).cloned()else{return};
        if let Some(held)=self.flash_held{self.flash(held,false);}
        match c.action{
            CueAction::Strobe{duration,rate,mode,white}=>self.burst=Some((self.time+duration,rate,mode,white)),
            CueAction::Blackout{all:true}=>{self.fade_from=self.source();self.cue_lanes.clear();self.show.on_air.clear();self.show.programmer.clear();self.fade_elapsed=0.;self.fade_len=c.fade;},
            action=>{
                let was_empty=self.cue_lanes.is_empty();self.fade_from=self.source();self.show.programmer.clear();
                if was_empty{self.show.on_air.clear();}
                if let Some(prev)=self.cue_lanes.remove(&c.track){if !self.cue_lanes.values().any(|id|*id==prev){self.show.on_air.retain(|id|*id!=prev);}}
                if action==CueAction::Look && self.show.scene(c.scene).is_some(){
                    self.cue_lanes.insert(c.track,c.scene);self.show.on_air.retain(|id|*id!=c.scene);self.show.on_air.push(c.scene);
                    self.scene_starts.insert(c.scene,(self.time,self.beat));self.edit_scene=Some(c.scene);self.scene_time=0.;
                }
                self.fade_elapsed=0.;self.fade_len=c.fade;
            }
        }
        self.cue=Some(i);self.last_trigger=self.time;
    }
    pub fn go(&mut self,back:bool){let n=self.show.cues.len();if n==0{return}let i=match self.cue{Some(i) if back=>i.saturating_sub(1),Some(i)=>(i+1).min(n-1),None=>0};self.fire_cue(i);}
    pub fn tap(&mut self){if self.tap_times.back().is_some_and(|t|self.time-*t>2.){self.tap_times.clear()}self.tap_times.push_back(self.time);if self.tap_times.len()>6{self.tap_times.pop_front();}if self.tap_times.len()>1{let sec=self.time-self.tap_times[0];if sec>0.15{self.show.bpm=(60.*(self.tap_times.len()-1) as f32/sec).clamp(20.,400.).round();}}}
    pub fn tick(&mut self,ctx:&Context){
        let now=ctx.input(|i|i.time);let dt=if self.last_time<0.{0.}else{(now-self.last_time).max(0.) as f32};self.last_time=now;self.time+=dt;self.scene_time+=dt;self.beat+=dt*self.show.bpm/60.;self.fade_elapsed+=dt;
        if self.tc_run{let prev=self.playhead;self.playhead+=dt;
            let mut due:Vec<(usize,f32)>=self.show.cues.iter().enumerate().filter(|(_,c)|c.timed&&(c.at>prev||prev==0.)&&c.at<=self.playhead).map(|(i,c)|(i,c.at)).collect();due.sort_by(|a,b|a.1.total_cmp(&b.1));for (i,_) in due{self.fire_cue(i);}
            if !self.show.cues.is_empty()&&self.show.music.is_none()&&self.playhead>=self.show.cues.iter().map(|c|c.at+c.hold.max(c.fade)).fold(0.,f32::max){self.tc_run=false}
        }else if self.playing{if let Some(i)=self.cue{if let Some(c)=self.show.cues.get(i){if self.time-self.last_trigger>=c.hold.max(c.fade).max(0.05) && (self.auto_follow||c.follow){if i+1<self.show.cues.len(){self.fire_cue(i+1)}else{self.playing=false}}}}}
        if let Some(result)=self.track_job.as_ref().and_then(|rx|rx.try_recv().ok()){self.track_job=None;match result{Ok(track)=>{self.show.bpm=track.bpm;self.show.music=Some(track);self.dirty=true;self.notify("Reference audio analysed.",false)},Err(e)=>self.notify(e,true)}}
        if self.tc_run{if let Some(track)=&self.show.music{if self.playhead>=track.duration{self.tc_run=false;}else if !self.player.active(){if let Err(e)=self.player.start(&track.path,self.playhead){self.tc_run=false;self.notify(e,true)}}}}
        if !self.tc_run && self.player.active(){self.player.stop();}
        self.process_midi();
        if let Some(remote)=&self.remote{
            let acts:Vec<_>=remote.actions.try_iter().collect();for act in acts{use crate::remote::Action;match act{Action::Go=>self.go(false),Action::Back=>self.go(true),Action::Release=>self.release(),Action::Blackout=>self.black=!self.black,Action::Master{value}=>self.show.master=value,Action::Scene{id}=>self.switch_scene(id,false,None)}}
            if let Some(remote)=&self.remote{let scenes:Vec<_>=self.show.scenes.iter().filter(|s|s.page==self.scene_page).map(|s|(s.id,&s.name,s.color,self.show.on_air.contains(&s.id))).collect();
                if let Ok(data)=serde_json::to_vec(&serde_json::json!({"name":self.show.name,"black":self.black,"master":self.show.master,"scenes":scenes})){remote.publish(data);}}
        }
        let mut out=self.source();let mut counts=[0usize;16];for p in out.values(){if p.fx<16{counts[p.fx]+=1}}let mut slots=[0usize;16];
        for f in &self.show.fixtures{if let Some(l)=out.get_mut(&f.id){let k=l.fx.min(15);*l=evaluate(*l,slots[k],counts[k],self.beat,&self.show,f);slots[k]+=1;
            l.dim*=self.show.master;}}
        let previous=self.freeze.as_ref().is_some_and(|f|f.0);
        let held=self.freeze_pad||(self.tab==2&&ctx.input(|i|i.focused&&i.key_down(Key::Tab))&&!ctx.wants_keyboard_input());
        if held!=previous{let last=self.freeze.take().map(|f|f.2).unwrap_or_else(||self.live.clone());self.freeze=Some((held,self.time,last));}
        if let Some((on,start,frozen))=&mut self.freeze{
            let elapsed=self.time-*start;let advance=if *on{1.-crate::playback::smooth(elapsed/0.3)}else{crate::playback::smooth(elapsed/0.5)};
            for (id,p) in &mut out{let old=frozen.entry(*id).or_insert(*p);*old=old.blend(*p,advance);*p=*old;}
            if !*on && elapsed>=0.5{self.freeze=None;}
        }
        if self.burst.is_some_and(|(until,_,_,_)|self.time>=until){self.burst=None;}
        self.strobe=self.burst.is_some()||self.strobe_pad||self.tab==2&&ctx.input(|i|i.focused&&i.modifiers.shift&&!i.pointer.any_down())&&!ctx.wants_keyboard_input();
        let lit:Vec<_>=self.show.fixtures.iter().filter_map(|f|out.get(&f.id).filter(|p|p.dim>0.).map(|_|f.id)).collect();
        let (_,rate,mode,white)=self.burst.unwrap_or((0.,self.strobe_rate,self.strobe_mode,self.strobe_white));
        if self.strobe {for (i,id) in lit.iter().enumerate(){if let Some(l)=out.get_mut(id){if !crate::playback::strobe_lit(mode,self.time,rate,i,lit.len()){l.dim=0.;}if white{l.rgb=[255;3];}}}}
        if self.black{for l in out.values_mut(){l.dim=0.;}}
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
        self.live=out;self.levels=output::frames(&self.show,&self.live,self.beat);
        if let Err(e)=self.output.tick(&self.levels){self.output.stop();self.notify(format!("Output stopped. {e}"),true);}
    }
    fn animated_screen(&self)->bool {
        self.show.stage.objects.iter().any(|o|matches!(o.kind.as_str(),"LED wall"|"LED floor")&&o.surface.content==crate::stage_tools::Content::Animated)
    }
    pub fn preview_fps(&self)->u32 {[24,30,40,60][self.quality]}
    pub fn texture(&mut self,ctx:&Context,w:usize,h:usize){
        let mut hasher=DefaultHasher::new();(w,h,self.grid,self.cutaway,self.geometry_revision).hash(&mut hasher);
        for f in [self.camera.yaw,self.camera.pitch,self.camera.distance,self.camera.target.x,self.camera.target.y,self.camera.target.z]{f.to_bits().hash(&mut hasher)}
        let geometry_key=hasher.finish();
        self.beams.hash(&mut hasher);
        let fps=self.preview_fps() as f32;
        if self.spinning || self.live.values().any(|p|p.strobe>0.01) || self.animated_screen() {
            ((self.time*fps) as u64).hash(&mut hasher);
        }
        let k=hasher.finish();
        if self.stage_frame.is_some() && self.stage_key==k && self.drawn_looks==self.live{return}
        let frame=self.stage_cache.draw(geometry_key,&self.show,&self.live,&self.camera,w,h,self.grid,self.beams,self.time,self.cutaway,&self.phases);
        self.drawn_looks.clone_from(&self.live);
        if let Some(t)=&mut self.tex{t.set(frame.pixels.clone(),TextureOptions::LINEAR)}else{self.tex=Some(ctx.load_texture("Stage preview",frame.pixels.clone(),TextureOptions::LINEAR))}
        self.stage_key=k;self.stage_frame=Some(frame)
    }
    pub fn ask_file(&mut self,a:FileAction){self.file=Some(a);self.overwrite=false;self.filename=if a.writing(){let name=self.show.name.replace(['/','\\',':'],"-");self.path.as_deref().or(self.source_path.as_deref()).and_then(Path::parent).unwrap_or_else(||Path::new("")).join(format!("{name}.{}",a.ext())).to_string_lossy().into_owned()}else{String::new()};}
    pub fn save_current(&mut self){if let Some(p)=self.path.clone(){match files::save(&p,&self.show){Ok(())=>{self.dirty=false;self.notify("Show saved.",false)},Err(e)=>self.notify(e,true)}}else{self.ask_file(FileAction::Save)}}
    pub fn replace(&mut self,a:Replace,ctx:&Context,confirmed:bool){
        if self.dirty&&!confirmed{self.confirm=Some(a);return}self.confirm=None;
        match a{Replace::Close=>{self.allow_close=true;ctx.send_viewport_cmd(ViewportCommand::Close)},Replace::Open=>self.ask_file(FileAction::Open),Replace::Empty|Replace::Demo=>{self.reset(if a==Replace::Empty{Show::default()}else{Show::demo()},None);}}
    }
    fn reset(&mut self,s:Show,path:Option<PathBuf>){self.output.stop();*self=Self::new(s);self.path=path;self.reset_history=true;}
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
            FileAction::Open=>{let mut desk=Self::open_document(&p)?;desk.reset_history=true;self.output.stop();*self=desk;self.notify(if self.source_path.is_some(){"Imported a new show copy."}else{"Opened show."},false);}
            FileAction::Save=>{files::save(&p,&self.show)?;self.path=Some(p);self.dirty=false;self.reset_history=true;self.notify("Show saved.",false);}
            FileAction::Import=>{let n=files::import_patch(&p,&mut self.show)?;self.notify(n,false);}
            FileAction::Mesh=>{if self.show.stage.objects.len()>=300{return Err("The scenery limit is 300 objects.".into())}let mut o=files::import_mesh(&p)?;o.id=self.show.id();o.pos.y+=self.show.stage.height;let id=o.id;self.show.stage.objects.push(o);self.select(id,false);self.tab=0;self.notify("Added model to the stage.",false);}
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
            if modifiers.command{if pressed{match key{Key::S=>if modifiers.shift{self.ask_file(FileAction::Save)}else{self.save_current()},Key::O=>self.replace(Replace::Open,ctx,false),Key::N=>self.replace(Replace::Empty,ctx,false),Key::Z=>self.undo(modifiers.shift),Key::Y=>self.undo(true),_=>{}}}continue}
            if pressed&&key==Key::Escape{if self.big{self.big=false}else{self.release()}continue}
            if key==Key::Space{if pressed{self.black=!self.black}continue}
            if self.tab==0 && (key==Key::W||key==Key::E) && !modifiers.any(){if pressed{self.tool=if key==Key::W{1}else{3};}continue}
            if !modifiers.any(){let s=key.name().to_lowercase();if s.len()==1{if let Some(i)=KEYS.find(&s){let sc=self.show.scenes.iter().filter(|s|s.page==self.scene_page).nth(i).cloned();
                if let Some(sc)=sc{if sc.flash{self.flash(sc.id,pressed);}else if pressed{self.switch_scene(sc.id,false,None)}}}}}
        }}
    }
    pub fn ui(&mut self,ctx:&Context){
        let changed_input=ctx.input(|i|i.pointer.any_down()||i.events.iter().any(|e|matches!(e,Event::PointerButton{..}|Event::Text(_)|Event::Key{pressed:true,..}|Event::Paste(_)|Event::MouseWheel{..})));
        let before=changed_input.then(||self.show.clone());self.reset_history=false;
        self.shortcuts(ctx);self.tick(ctx);
        if ctx.input(|i|i.viewport().close_requested()) && self.dirty && !self.allow_close{ctx.send_viewport_cmd(ViewportCommand::CancelClose);self.confirm=Some(Replace::Close);}
        self.chrome(ctx);self.dialogs(ctx);
        if let Some(old)=before{self.camera.fit_growth(&old.stage,&self.show.stage);if old.stage!=self.show.stage||old.fixtures!=self.show.fixtures||old.profiles!=self.show.profiles{self.geometry_revision=self.geometry_revision.wrapping_add(1);}if old!=self.show&&!self.reset_history{self.dirty=true;if !self.grouped{if self.undo.len()==32{self.undo.pop_front();}self.undo.push_back(old);self.redo.clear();}self.grouped=ctx.input(|i|i.pointer.any_down());}}
        if !ctx.input(|i|i.pointer.any_down()){self.grouped=false;}
        let moving=self.playing||self.tc_run||self.strobe||self.fade_elapsed<self.fade_len||self.live.values().any(|l|l.fx>0||l.tilt_saw.is_some()||l.strobe>0.01)||self.tab==4||self.freeze.is_some()||self.show.on_air.iter().filter_map(|id|self.show.scene(*id)).any(|s|s.chase.steps.len()>1);
        let preview=matches!(self.tab,0|2) && (self.spinning || self.animated_screen() || moving);
        let io=self.output.enabled() || self.remote.is_some() || self.midi.connected();
        let interval=if preview {1./f64::from(self.preview_fps())} else {0.15};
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

