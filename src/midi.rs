use crate::{desk::Desk,style::*};
use eframe::egui::*;
use serde::{Deserialize,Serialize};
use std::{collections::HashMap,sync::{Mutex,OnceLock,mpsc::{self,Receiver,SyncSender}},time::Instant};
#[derive(Clone,Debug,Default,Serialize,Deserialize,PartialEq)]
pub struct Mapping{pub status:u8,pub key:u8,pub target:String,pub scene:u32,
    /// For "Group master": the group's stable id (0 = none). `scene` keeps the group's position for older versions.
    #[serde(default,skip_serializing_if="is_zero")]pub group:u32}
fn is_zero(v:&u32)->bool{*v==0}
struct Data{bytes:[u8;256],length:usize,time:Instant}
static INPUT:OnceLock<Mutex<Option<SyncSender<Data>>>>=OnceLock::new();
#[cfg(target_os="macos")]
extern "C"{
    fn cf_source_count()->usize;
    fn cf_source(i:usize,name:*mut std::ffi::c_char,len:usize)->u32;
    fn cf_open_input(source:u32)->*mut std::ffi::c_void;
    fn cf_close_input(port:*mut std::ffi::c_void);
    fn cf_dest_count()->usize;
    fn cf_dest(i:usize,name:*mut std::ffi::c_char,len:usize)->u32;
    fn cf_open_output(dest:u32)->*mut std::ffi::c_void;
    fn cf_send_midi(out_port:*mut std::ffi::c_void,bytes:*const u8,len:usize)->std::ffi::c_int;
    fn cf_close_output(out_port:*mut std::ffi::c_void);
}
#[no_mangle]
extern "C" fn lumora_midi_bytes(data:*const u8,len:usize){
    if data.is_null()||len==0{return}let Some(q)=INPUT.get()else{return};let Ok(guard)=q.try_lock()else{return};let Some(tx)=guard.as_ref()else{return};
    let input=unsafe{std::slice::from_raw_parts(data,len)};let time=Instant::now();for chunk in input.chunks(256){let mut bytes=[0;256];bytes[..chunk.len()].copy_from_slice(chunk);let _=tx.try_send(Data{bytes,length:chunk.len(),time});}
}
#[derive(Debug,PartialEq)]
pub enum Message{Control(u8,u8,u8),Clock,Transport(u8),Timecode(crate::output::TimeSignal)}
#[derive(Default)]
pub struct Parser{status:u8,data:Vec<u8>,nibbles:[u8;8],seen:u8}
impl Parser{pub fn byte(&mut self,b:u8)->Option<Message>{
    if b>=0xf8{return match b{0xf8=>Some(Message::Clock),0xfa..=0xfc=>Some(Message::Transport(b)),_=>None}}
    if b>=0x80{self.status=b;self.data.clear();return None}if self.status==0{return None}
    let kind=self.status&0xf0;let length=match self.status{0xf1=>1,0x80..=0xbf|0xe0..=0xef=>2,0xc0..=0xdf=>1,_=>return None};
    self.data.push(b);if self.data.len()<length{return None}
    let a=self.data[0];let value=*self.data.get(1).unwrap_or(&0);self.data.clear();
    if self.status==0xf1{
        self.status=0;
        let index=(a>>4) as usize;
        // Only a complete, forward sequence is a fresh clock. Never combine
        // old nibbles with a packet after a missing quarter frame.
        if index==0{self.seen=0;}
        if index!=self.seen as usize{self.seen=0;return None;}
        self.nibbles[index]=a&15;
        self.seen+=1;
        if self.seen==8{
            self.seen=0;
            let n=self.nibbles;
            if n[1]>1 || n[3]>3 || n[5]>3 || n[7]>7{return None;}
            let mut signal=crate::output::TimeSignal::hms((n[7]&1)*16+n[6],n[5]*16+n[4],n[3]*16+n[2],n[1]*16+n[0],n[7]>>1)?;
            // The timestamp describes the first of the eight quarter frames.
            if let crate::output::TimeSignal::Frame{number,fps}=&mut signal{*number=(*number+2)%(86400**fps);}
            return Some(Message::Timecode(signal));
        }
    }else if matches!(kind,0x80|0x90|0xb0){return Some(Message::Control(if kind==0x80{0x90|self.status&15}else{self.status},a,if kind==0x80{0}else{value}));}None
}}
pub struct Input{
    sources:Vec<(u32,String)>,source:usize,port:usize,rx:Option<Receiver<Data>>,parser:Parser,learn:bool,target:usize,scene:u32,man_ch:u8,man_note:bool,man_key:u8,clock:bool,pulses:u8,last:Option<Instant>,pub info:String,old:HashMap<(u8,u8),u8>,
    dests:Vec<(u32,String)>,dest:usize,out_port:usize,pub feedback:bool,last_led:HashMap<(u8,u8),u8>,mtc_qf_idx:u8,mtc_accum:f32,mtc_frame:u64,
}
impl Default for Input{
    fn default()->Self{
        Self{
            sources:vec![],source:0,port:0,rx:None,parser:Default::default(),learn:false,target:0,scene:0,man_ch:1,man_note:false,man_key:1,clock:false,pulses:0,last:None,info:String::new(),old:HashMap::new(),
            dests:vec![],dest:0,out_port:0,feedback:true,last_led:HashMap::new(),mtc_qf_idx:0,mtc_accum:0.0,mtc_frame:0,
        }
    }
}
impl Input{
    pub fn connected(&self)->bool{self.port!=0}
    pub fn out_connected(&self)->bool{self.out_port!=0}
    fn scan(&mut self){
        self.sources.clear();
        self.dests.clear();
        #[cfg(target_os="macos")]unsafe{
            for i in 0..cf_source_count(){
                let mut bytes=[0i8;256];
                let source=cf_source(i,bytes.as_mut_ptr(),bytes.len());
                if source!=0{
                    let name=std::ffi::CStr::from_ptr(bytes.as_ptr()).to_string_lossy().into_owned();
                    self.sources.push((source,if name.is_empty(){format!("MIDI source {}",i+1)}else{name}));
                }
            }
            for i in 0..cf_dest_count(){
                let mut bytes=[0i8;256];
                let dest=cf_dest(i,bytes.as_mut_ptr(),bytes.len());
                if dest!=0{
                    let name=std::ffi::CStr::from_ptr(bytes.as_ptr()).to_string_lossy().into_owned();
                    self.dests.push((dest,if name.is_empty(){format!("MIDI output {}",i+1)}else{name}));
                }
            }
        }
        self.source=0;
        self.dest=0;
        self.info=format!("{} MIDI inputs, {} outputs found.",self.sources.len(),self.dests.len());
    }
    fn open(&mut self){
        self.close();
        let Some((source,src_name))=self.sources.get(self.source).cloned()else{return};
        let (tx,rx)=mpsc::sync_channel(512);
        if let Ok(mut q)=INPUT.get_or_init(||Mutex::new(None)).lock(){*q=Some(tx);}
        #[cfg(target_os="macos")]{self.port=unsafe{cf_open_input(source)} as usize;}
        self.rx=Some(rx);
        self.info=if self.connected(){"Listening to MIDI".into()}else{"Could not open this MIDI port.".into()};
        if self.connected() && !self.out_connected() {
            if let Some(i)=self.dests.iter().position(|(_,n)|*n==src_name){
                self.dest=i;
                self.open_out();
            }
        }
    }
    fn close(&mut self){
        if self.port!=0{#[cfg(target_os="macos")]unsafe{cf_close_input(self.port as *mut _)}self.port=0;}
        self.rx=None;self.learn=false;self.parser=Parser::default();self.old.clear();
        if let Some(m)=INPUT.get(){if let Ok(mut q)=m.lock(){*q=None}}
    }
    pub fn open_out(&mut self){
        self.close_out();
        let Some((dest,_))=self.dests.get(self.dest)else{return};
        #[cfg(target_os="macos")]{self.out_port=unsafe{cf_open_output(*dest)} as usize;}
        self.last_led.clear();
    }
    pub fn close_out(&mut self){
        if self.out_port!=0{
            #[cfg(target_os="macos")]unsafe{cf_close_output(self.out_port as *mut _)}
            self.out_port=0;
        }
        self.last_led.clear();
    }
    fn send_raw(&self,bytes:&[u8]){
        if self.out_port==0||bytes.is_empty(){return}
        #[cfg(target_os="macos")]unsafe{let _=cf_send_midi(self.out_port as *mut _,bytes.as_ptr(),bytes.len());}
    }
    pub fn send_led_feedback(&mut self,mappings:&[Mapping],on_air:&[u32],black:bool,blind:bool,master:f32,groups:&[crate::model::Group]){
        if !self.feedback||self.out_port==0{return}
        for m in mappings{
            let val=match m.target.as_str(){
                "Blackout"=>if black{127}else{0},
                "Blind toggle"=>if blind{127}else{0},
                "Grand master"=>(master.clamp(0.0,1.0)*127.0).round() as u8,
                "Scene"|"Hold scene"=>if on_air.contains(&m.scene){127}else{0},
                "Group master"=>groups.iter().find(|g|m.group!=0&&g.id==m.group).map(|g|(g.level.clamp(0.0,1.0)*127.0).round() as u8).unwrap_or(0),
                _=>continue,
            };
            if self.last_led.get(&(m.status,m.key)).copied()!=Some(val){
                self.last_led.insert((m.status,m.key),val);
                self.send_raw(&[m.status,m.key,val]);
            }
        }
    }
    pub fn send_mtc_tick(&mut self,playhead:f32,fps:u32,dt:f32){
        if self.out_port==0{return}
        let fps_val=match fps{24=>24u32,25=>25,_=>30};
        let qf_period=1.0/(4.0*fps_val as f32);
        self.mtc_accum+=dt.max(0.0);
        let rate_code:u8=match fps{24=>0,25=>1,29=>2,_=>3};
        let mut sent=0;
        while self.mtc_accum>=qf_period && sent<8{
            self.mtc_accum-=qf_period;
            if self.mtc_qf_idx==0{self.mtc_frame=((playhead-self.mtc_accum).max(0.)*fps_val as f32).floor() as u64;}
            let total_frames=self.mtc_frame;
            let fr=(total_frames%fps_val as u64) as u8;
            let total_secs=total_frames/fps_val as u64;
            let sec=(total_secs%60) as u8;
            let min=((total_secs/60)%60) as u8;
            let hr=((total_secs/3600)%24) as u8;
            let nibble=match self.mtc_qf_idx{
                0=>fr&0x0f,
                1=>(fr>>4)&0x01,
                2=>sec&0x0f,
                3=>(sec>>4)&0x03,
                4=>min&0x0f,
                5=>(min>>4)&0x03,
                6=>hr&0x0f,
                _=>((rate_code&0x03)<<1)|((hr>>4)&0x01),
            };
            let byte=(self.mtc_qf_idx<<4)|(nibble&0x0f);
            self.send_raw(&[0xf1,byte]);
            self.mtc_qf_idx=(self.mtc_qf_idx+1)&7;
            sent+=1;
        }
        if self.mtc_accum>qf_period*8.0{self.mtc_accum=0.0;}
    }
}
impl Drop for Input{fn drop(&mut self){if self.port!=0{self.close()}if self.out_port!=0{self.close_out()}}}
const TARGETS:[&str;21]=[
    "Grand master","Selected intensity","Scene level","Group master","Speed master","Programmer fade",
    "Scene","Hold scene","Next cue","Previous cue","Blackout","Tap tempo","Sync downbeat",
    "Blind toggle","FX: Flame","FX: CO2","FX: Spark","FX: Laser","FX: All Pyro","Stop FX","Release",
];
fn target_needs_scene(t:&str)->bool{matches!(t,"Scene"|"Hold scene"|"Scene level")}
fn target_needs_group(t:&str)->bool{t=="Group master"}
impl Desk{
    /// A mapping for the target chosen in the panel; a group target stores the group's stable id.
    fn new_mapping(&self,status:u8,key:u8,target:&str)->Mapping{
        if target_needs_group(target){
            let index=self.show.groups.iter().position(|g|g.id==self.midi.scene).unwrap_or(0) as u32;
            Mapping{status,key,target:target.into(),scene:index,group:self.midi.scene}
        }else{Mapping{status,key,target:target.into(),scene:self.midi.scene,group:0}}
    }
    pub fn process_midi(&mut self){
        let data:Vec<_>=self.midi.rx.as_ref().map(|rx|rx.try_iter().take(512).collect()).unwrap_or_default();
        for packet in data{for &byte in &packet.bytes[..packet.length]{let Some(event)=self.midi.parser.byte(byte)else{continue};self.handle_midi_message(event,Some(packet.time));}}
    }
    pub fn handle_midi_message(&mut self,event:Message,now:Option<Instant>){
        use crate::desk::FxKind;
        match event{
            Message::Control(status,key,value)=>{
                if self.midi.learn && value>0{
                    self.show.midi.retain(|m|!(m.status==status&&m.key==key));
                    let m=self.new_mapping(status,key,TARGETS[self.midi.target]);self.show.midi.push(m);
                    self.midi.learn=false;self.dirty=true;self.midi.info="Mapping saved in this show.".into();return;
                }
                let previous=self.midi.old.insert((status,key),value).unwrap_or(0);
                if let Some(m)=self.show.midi.iter().find(|m|m.status==status&&m.key==key).cloned(){
                    let norm=value as f32/127.;
                    match m.target.as_str(){
                        "Grand master"=>{self.show.master=norm;self.dirty=true;}
                        "Selected intensity"=>{if !self.sel.is_empty(){self.edit_lamps(|p|p.dim=norm);self.dirty=true;}}
                        "Scene level"=>{if let Some(sc)=self.show.scenes.iter_mut().find(|s|s.id==m.scene){sc.level=norm;self.dirty=true;}}
                        // By stable id: reordering or deleting other groups never moves this fader; a deleted group is a no-op.
                        "Group master"=>{if let Some(g)=self.show.groups.iter_mut().find(|g|m.group!=0&&g.id==m.group){g.level=norm;self.dirty=true;}}
                        "Speed master"=>{self.speed_mult=(0.25+norm*3.75).clamp(0.25,4.0);}
                        "Programmer fade"=>{self.prog_fade=(norm*10.0).clamp(0.,10.);}
                        "Hold scene"=>self.flash(m.scene,value>0),
                        "Scene" if self.show.scene(m.scene).is_some_and(|s|s.flash)=>self.flash(m.scene,value>0),
                        _ if value>0&&previous==0=>match m.target.as_str(){
                            "Blackout"=>self.black=!self.black,
                            "Next cue"=>self.go(false),
                            "Previous cue"=>self.go(true),
                            "Tap tempo"=>self.tap(),
                            "Sync downbeat"=>self.sync_downbeat(),
                            "Blind toggle"=>self.set_blind(!self.blind),
                            "FX: Flame"=>self.trigger_fx(FxKind::Flame),
                            "FX: CO2"=>self.trigger_fx(FxKind::Co2),
                            "FX: Spark"=>self.trigger_fx(FxKind::Spark),
                            "FX: Laser"=>self.trigger_fx(FxKind::Laser),
                            "FX: All Pyro"=>self.trigger_fx(FxKind::AllPyro),
                            "Stop FX"=>self.clear_fx_triggers(),
                            "Scene"=>self.switch_scene(m.scene,false,None),
                            "Release"=>self.release(),
                            _=>{}
                        }
                        _=>{}
                    }
                    self.force_redraw=true;
                }
            }
            Message::Clock if self.midi.clock=>{self.midi.pulses=(self.midi.pulses+1)%24;if self.midi.pulses==0{if let (Some(last),Some(t))=(self.midi.last,now){let period=t.duration_since(last).as_secs_f32();if (0.15..=3.).contains(&period){self.show.bpm=(60./period).clamp(20.,400.);}}self.midi.last=now;}}
            Message::Timecode(signal)=>self.receive_clock(crate::desk::ClockSource::Mtc,signal,now.unwrap_or_else(Instant::now)),
            Message::Transport(code) if self.midi.clock && !self.external.follow=>{if code==0xfc{self.pause_timecode();}else{self.play_timecode(code==0xfa);}}
            _=>{}
        }
    }
    pub fn midi_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            heading(ui, "MIDI & Timecode");
            badge(ui, if self.midi.connected() { OK } else { MUTED }, if self.midi.connected() { "Connected" } else { "Standby" });
        });
        ui.add_space(6.);
        let w = ui.available_width().min(720.0);
        ui.allocate_ui_with_layout(vec2(w, 0.), Layout::top_down(Align::Min), |ui| {
            crate::ui_kit::section(ui, "MIDI INPUT & TIMECODE SYNC", |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled_ui(!self.midi.connected(), |ui| {
                        crate::ui_kit::button(ui, "Find MIDI devices", crate::ui_kit::Prominence::Secondary)
                    }).inner.clicked() {
                        self.midi.scan();
                    }
                    let m = &mut self.midi;
                    if !m.sources.is_empty() {
                        ComboBox::from_id_salt("midi_source").selected_text(&m.sources[m.source].1).show_ui(ui, |ui| {
                            for (i, (_, name)) in m.sources.iter().enumerate() {
                                ui.selectable_value(&mut m.source, i, name);
                            }
                        });
                        let prom = if m.connected() { crate::ui_kit::Prominence::Destructive } else { crate::ui_kit::Prominence::Primary };
                        if crate::ui_kit::button(ui, if m.connected() { "Disconnect" } else { "Connect" }, prom).clicked() {
                            if m.connected() { m.close() } else { m.open() }
                        }
                    }
                    small(ui, &m.info);
                });
                if !self.midi.dests.is_empty() {
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        small(ui, "MIDI output:");
                        let m = &mut self.midi;
                        ComboBox::from_id_salt("midi_dest").selected_text(&m.dests[m.dest].1).show_ui(ui, |ui| {
                            for (i, (_, name)) in m.dests.iter().enumerate() {
                                ui.selectable_value(&mut m.dest, i, name);
                            }
                        });
                        let prom = if m.out_connected() { crate::ui_kit::Prominence::Destructive } else { crate::ui_kit::Prominence::Secondary };
                        if crate::ui_kit::button(ui, if m.out_connected() { "Disconnect out" } else { "Connect out" }, prom).clicked() {
                            if m.out_connected() { m.close_out() } else { m.open_out() }
                        }
                        if m.out_connected() {
                            badge(ui, OK, "Out live");
                        }
                    });
                }
                crate::ui_kit::divider(ui);
                crate::ui_kit::switch(ui, &mut self.midi.clock, "Follow MIDI clock");
                let mut mtc=self.external.follow && self.external.source==crate::desk::ClockSource::Mtc;
                let old=mtc;
                crate::ui_kit::switch(ui, &mut mtc, "Follow MIDI timecode");
                if mtc!=old {self.set_follow(crate::desk::ClockSource::Mtc,mtc);}
                crate::ui_kit::switch(ui, &mut self.midi.feedback, "Send MIDI LED feedback");
            });
            ui.add_space(8.);
            crate::ui_kit::section(ui, "LIVE WING & CONTROL MAPPINGS", |ui| {
                let target_name = TARGETS[self.midi.target];
                ui.horizontal_wrapped(|ui| {
                    ComboBox::from_id_salt("midi_target").width(155.).selected_text(target_name).show_ui(ui, |ui| {
                        for (i, t) in TARGETS.iter().enumerate() {
                            ui.selectable_value(&mut self.midi.target, i, *t);
                        }
                    });
                    if target_needs_scene(target_name) {
                        if self.show.scene(self.midi.scene).is_none() {
                            self.midi.scene = self.show.scenes.first().map(|s| s.id).unwrap_or(0);
                        }
                        ComboBox::from_id_salt("midi_scene").width(140.).selected_text(self.show.scene(self.midi.scene).map(|s| s.name.as_str()).unwrap_or("Scene")).show_ui(ui, |ui| {
                            for s in &self.show.scenes {
                                ui.selectable_value(&mut self.midi.scene, s.id, &s.name);
                            }
                        });
                    } else if target_needs_group(target_name) {
                        // The group picker holds a group id, not a position.
                        if self.show.groups.iter().any(|g| g.id == 0) { self.show.ensure_group_ids(); }
                        if !self.show.groups.iter().any(|g| g.id == self.midi.scene) {
                            self.midi.scene = self.show.groups.first().map_or(0, |g| g.id);
                        }
                        let cur_g = self.show.groups.iter().find(|g| g.id == self.midi.scene).map(|g| g.name.as_str()).unwrap_or("No groups");
                        ComboBox::from_id_salt("midi_group").width(140.).selected_text(cur_g).show_ui(ui, |ui| {
                            for g in &self.show.groups {
                                ui.selectable_value(&mut self.midi.scene, g.id, &g.name);
                            }
                        });
                    }
                    if self.midi.connected() {
                        let learn_prom = if self.midi.learn { crate::ui_kit::Prominence::Tonal } else { crate::ui_kit::Prominence::Primary };
                        if crate::ui_kit::button(ui, if self.midi.learn { "Waiting for input…" } else { "Learn control" }, learn_prom).clicked() {
                            self.midi.learn = !self.midi.learn;
                        }
                    }
                });
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    small(ui, "Manual bind:");
                    ui.add(DragValue::new(&mut self.midi.man_ch).range(1..=16).prefix("Ch "));
                    crate::ui_kit::segmented_compact(
                        ui,
                        "midi_kind_seg",
                        &mut self.midi.man_note,
                        &[(false, "CC", "Continuous fader / knob"), (true, "Note", "Pad / button")],
                    );
                    ui.add(DragValue::new(&mut self.midi.man_key).range(0..=127).prefix(if self.midi.man_note { "Note " } else { "CC " }));
                    if crate::ui_kit::button(ui, "+ Add mapping", crate::ui_kit::Prominence::Secondary).clicked() {
                        let status = (if self.midi.man_note { 0x90 } else { 0xb0 }) | (self.midi.man_ch.saturating_sub(1) & 15);
                        let key = self.midi.man_key;
                        self.show.midi.retain(|m| !(m.status == status && m.key == key));
                        let m = self.new_mapping(status, key, target_name);
                        self.show.midi.push(m);
                        self.dirty = true;
                        self.notify(format!("Bound {} to MIDI {}.", target_name, key), false);
                    }
                });
                crate::ui_kit::divider(ui);
                let mut remove = None;
                for (i, m) in self.show.midi.iter().enumerate() {
                    let detail = if target_needs_scene(&m.target) {
                        self.show.scene(m.scene).map(|s| format!(" ({})", s.name)).unwrap_or_default()
                    } else if target_needs_group(&m.target) {
                        self.show.groups.iter().find(|g| m.group != 0 && g.id == m.group).map_or_else(|| " (deleted group)".into(), |g| format!(" ({})", g.name))
                    } else {
                        String::new()
                    };
                    ui.horizontal(|ui| {
                        small(ui, format!("Ch {} · {} {:03}   →   {}{detail}", (m.status & 15) + 1, if m.status & 0xf0 == 0xb0 { "CC" } else { "Note" }, m.key, m.target));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add_sized(vec2(22., 22.), Button::new("×").corner_radius(crate::ui_kit::HIG_RADIUS)).on_hover_text("Remove mapping").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                }
                if self.show.midi.is_empty() {
                    small(ui, "No MIDI mappings saved in this show.");
                }
                if let Some(i) = remove { self.show.midi.remove(i); }
            });
        });
    }
}

