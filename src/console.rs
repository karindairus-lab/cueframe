use crate::{desk::*,model::*,output::Protocol,style::*};
use eframe::egui::*;
use std::{path::{Path,PathBuf}};

impl Desk{
    pub fn fixture_select(&mut self,ui:&mut Ui){
        ui.horizontal_wrapped(|ui|{if pill(ui,"All",self.sel.len()==self.show.fixtures.len()&&!self.sel.is_empty()).clicked(){self.sel=self.show.fixtures.iter().map(|f|f.id).collect();}
            if pill(ui,"None",self.sel.is_empty()).clicked(){self.sel.clear();}
            for g in &self.show.groups{if pill(ui,&g.name,!g.fixtures.is_empty()&&g.fixtures.len()==self.sel.len()&&g.fixtures.iter().all(|id|self.sel.contains(id))).clicked(){self.sel=g.fixtures.iter().copied().collect();self.inspector=0}}
        });
        if self.tab==2&&!self.show.fixtures.is_empty(){
            let cols=(ui.available_width()/76.).floor().clamp(2.,6.) as usize;
            let width=(ui.available_width()/cols as f32-7.).max(32.);
            let mut pick=None;
            ScrollArea::vertical().id_salt("live_fixture_grid").max_height(160.).show_rows(ui,29.,self.show.fixtures.len().div_ceil(cols),|ui,rows|{
                for row in rows{ui.horizontal(|ui|for f in self.show.fixtures.iter().skip(row*cols).take(cols){
                    let label=format!("{}.{:03}",f.universe,f.address);
                    let button=Button::new(RichText::new(label).monospace()).selected(self.sel.contains(&f.id));
                    if ui.add_sized([width,29.],button).on_hover_text(&f.name).clicked(){pick=Some(f.id);}
                });}
            });
            if let Some(id)=pick{self.select(id,ui.input(|i|i.modifiers.shift||i.modifiers.command));}
        }
    }
    pub fn patch_panel(&mut self,ui:&mut Ui){ui.horizontal(|ui|{heading(ui,"Fixture patch");ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if primary(ui,"+  Patch fixtures").clicked(){self.patch_dialog()}if ui.button("Import…").clicked(){self.ask_file(FileAction::Import)}if ui.button("Export…").clicked(){self.ask_file(FileAction::Patch)}});});
        ui.add_space(4.);self.fixture_select(ui);ui.horizontal_wrapped(|ui|{ui.add(TextEdit::singleline(&mut self.filter).hint_text("Find fixture, profile or universe").desired_width(230.));small(ui,format!("{} selected",self.sel.len()));
            if ui.button("Select in 3D").clicked(){self.tab=0;self.inspector=0;self.sidebar=true}if !self.sel.is_empty()&&ui.button("Remove selected").clicked(){self.show.remove_fixtures(&self.sel);self.sel.clear();}
        });ui.separator();
        let filter=self.filter.to_lowercase();let mut select=None;
        let avail=ui.available_height();ScrollArea::both().id_salt("patch_table").auto_shrink([false,false]).max_height((avail-145.).max(100.)).show(ui,|ui|{
            Grid::new("patched_fixtures").striped(true).spacing([18.,7.]).min_row_height(27.).show(ui,|ui|{
                for h in ["","FIXTURE","PROFILE","UNIVERSE","ADDRESS","CHANNELS","POSITION (m)"]{cap(ui,h)}ui.end_row();
                for f in &self.show.fixtures{let p=&self.show.profiles[f.profile];if !format!("{} {} U{}",f.name,p.name,f.universe).to_lowercase().contains(&filter){continue}
                    let mut on=self.sel.contains(&f.id);if ui.checkbox(&mut on,"").changed(){select=Some((f.id,true));}
                    if ui.selectable_label(on,&f.name).clicked(){select=Some((f.id,ui.input(|i|i.modifiers.shift||i.modifiers.command)))}
                    small(ui,&p.name);ui.monospace(format!("{:02}",f.universe));ui.monospace(format!("{:03}",f.address));small(ui,p.channels.len().to_string());small(ui,format!("{:.2}   {:.2}   {:.2}",f.pos.x,f.pos.y,f.pos.z));ui.end_row();
                }
            });
        });if let Some((id,multi))=select{self.select(id,multi)}
        ui.separator();if let Some(id)=self.sel.first().copied(){if let Some(f)=self.show.fixture(id).cloned(){
            ui.horizontal_wrapped(|ui|{cap(ui,"EDIT PATCH");if let Some(light)=self.show.fixtures.iter_mut().find(|it|it.id==id){ui.add(TextEdit::singleline(&mut light.name).desired_width(140.));}
                let mut u=f.universe;let mut a=f.address;ui.label("U");let ch=ui.add(DragValue::new(&mut u).range(1..=63999)).changed();
                ui.label("Address");if ui.add(DragValue::new(&mut a).range(1..=512)).changed()||ch{if self.show.patch_ok(u,a,self.show.profiles[f.profile].channels.len(),Some(id)){let f=self.show.fixtures.iter_mut().find(|f|f.id==id).unwrap();f.universe=u;f.address=a}else{self.notify("That channel range is occupied.",true)}}
                if ui.button("Duplicate").clicked(){if let Some(a)=self.show.free_address(f.universe,f.profile,1){let mut new=f.clone();let old=self.base(id);new.id=self.show.id();new.name+=" copy";new.pos.x+=0.6;new.address=a;new.home=old;let id=new.id;self.show.fixtures.push(new);self.select(id,false)}else{self.notify("No free block in this universe.",true)}}
            });
        }}
        ui.horizontal_wrapped(|ui|{ui.add(TextEdit::singleline(&mut self.group_name).hint_text("Group name").desired_width(135.));if ui.add_enabled(!self.sel.is_empty(),Button::new("Save selection as group")).clicked(){self.show.groups.push(Group{name:self.group_name.clone(),fixtures:self.sel.iter().copied().collect()});self.notify("Fixture group saved.",false);}
            if ui.button("Refresh address").on_hover_text("Find the next free range for a batch").clicked(){self.patch_dialog();}
        });
    }
    pub fn live_panel(&mut self,ui:&mut Ui){
        ScrollArea::vertical().id_salt("live_all").show(ui,|ui|{
            heading(ui,"Scenes");self.fixture_select(ui);ui.separator();
            if ui.available_width()<620.{self.looks_panel(ui);ui.separator();self.fixture_inspector(ui)}
            else{ui.columns(2,|cols|{self.looks_panel(&mut cols[0]);self.fixture_inspector(&mut cols[1]);});}
        });
    }
    fn looks_panel(&mut self,ui:&mut Ui){
        cap(ui,"SCENE EDITOR");ui.horizontal_wrapped(|ui|{small(ui,"Page");ComboBox::from_id_salt("live_page").selected_text(&self.show.pages[self.scene_page]).show_ui(ui,|ui|for (i,n) in self.show.pages.iter().enumerate(){ui.selectable_value(&mut self.scene_page,i,n);});
            ui.add(TextEdit::singleline(&mut self.new_page).desired_width(80.));if ui.add_enabled(self.show.pages.len()<20,Button::new("+ Page")).clicked(){self.show.pages.push(self.new_page.clone());self.scene_page=self.show.pages.len()-1;}});
        ui.horizontal_wrapped(|ui|{ui.add(TextEdit::singleline(&mut self.new_scene).desired_width(130.));if primary(ui,"Record look").clicked(){self.record()}});ui.checkbox(&mut self.selected_only,"Record selected fixtures only");ui.checkbox(&mut self.show.exclusive,"Play one scene at a time");
        let scenes:Vec<_>=self.show.scenes.iter().filter(|s|s.page==self.scene_page).map(|s|(s.id,s.name.clone())).collect();
        ComboBox::from_id_salt("editing_scene").selected_text(self.edit_scene.and_then(|id|self.show.scene(id)).map(|s|s.name.as_str()).unwrap_or("Choose scene to edit")).show_ui(ui,|ui|for (id,name) in &scenes{ui.selectable_value(&mut self.edit_scene,Some(*id),name);});
        if let Some(id)=self.edit_scene{if let Some(sc)=self.show.scenes.iter_mut().find(|s|s.id==id){
            ui.horizontal(|ui|{ui.color_edit_button_srgb(&mut sc.color);ui.text_edit_singleline(&mut sc.name);});
            pct(ui,"Scene level",&mut sc.level);
            if sc.chase.steps.len()>1{
                let ch=&mut sc.chase;ui.label(format!("{} chase steps",ch.steps.len()));ui.checkbox(&mut ch.sync,"Sync to tempo");
                if ch.sync{ComboBox::from_id_salt("step_beats").selected_text(format!("{} beats",ch.beats)).show_ui(ui,|ui|for b in [0.25,0.5,1.,2.,4.,8.,16.]{ui.selectable_value(&mut ch.beats,b,format!("{b} beats"));});}else{ui.add(DragValue::new(&mut ch.seconds).speed(0.05).range(0.05..=120.).suffix(" s / step"));}
                pct(ui,"Step fade",&mut ch.crossfade);ui.horizontal_wrapped(|ui|{for(i,n)in ["Loop","Once","Bounce","Random"].iter().enumerate(){ui.selectable_value(&mut ch.mode,i,*n);}ui.add(DragValue::new(&mut ch.speed).speed(0.05).range(0.125..=8.).suffix(" ×"));});
                ui.collapsing("Step lengths",|ui|for (i,step) in ch.steps.iter_mut().enumerate(){ui.horizontal(|ui|{ui.label(format!("Step {}",i+1));ui.add(DragValue::new(&mut step.length).range(0.5..=4.).speed(0.5).suffix(" ×"));});});
            }
            ui.horizontal_wrapped(|ui|{ui.label("Fade");ui.add(DragValue::new(&mut sc.fade).range(0.0..=120.).speed(0.05).suffix(" s"));ui.checkbox(&mut sc.flash,"Momentary flash");
                ComboBox::from_id_salt("move_scene").selected_text(&self.show.pages[sc.page]).show_ui(ui,|ui|for (i,n) in self.show.pages.iter().enumerate(){ui.selectable_value(&mut sc.page,i,n);});});
            ui.horizontal_wrapped(|ui|{if ui.button("Update look").clicked(){let mut looks=self.source();if self.selected_only{looks.retain(|i,_|self.sel.contains(i));}
                let sc=self.show.scenes.iter_mut().find(|s|s.id==id).unwrap();if self.selected_only{sc.looks.extend(looks)}else{sc.looks=looks}self.notify("Updated scene.",false)}
                if ui.button("Add to cue list").clicked(){self.append_cue(id)}if ui.button("Delete scene").clicked(){self.show.scenes.retain(|s|s.id!=id);self.show.cues.retain(|c|c.action!=CueAction::Look||c.scene!=id);self.show.on_air.retain(|i|*i!=id);self.edit_scene=None;self.cue=None;}
            });
        }}
        ui.separator();ui.collapsing("Step chase",|ui|{
            let count=self.draft_steps.len();small(ui,format!("{count} recorded steps"));
            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(count<128&&!self.show.fixtures.is_empty(),Button::new("+ Capture step")).clicked(){let mut looks=self.source();if self.selected_only{looks.retain(|id,_|self.sel.contains(id));}if !looks.is_empty(){self.draft_steps.push(crate::playback::Step{looks,length:1.});}}
                if ui.add_enabled(count>0,Button::new("Undo step")).clicked(){self.draft_steps.pop();}
                if ui.add_enabled(count>=2,Button::new("Record chase").fill(PURPLE)).clicked(){
                    let looks=self.draft_steps[0].looks.clone();let color=looks.values().next().map(|p|p.rgb).unwrap_or([160,95,232]);let id=self.show.id();
                    let name=if self.new_scene.trim().is_empty()||self.new_scene=="New scene"{format!("Chase {}",self.show.scenes.len()+1)}else{self.new_scene.clone()};
                    self.show.scenes.push(crate::model::Scene{id,name,color,page:self.scene_page,flash:false,fade:0.5,level:1.,looks,chase:crate::playback::Chase{steps:std::mem::take(&mut self.draft_steps),..Default::default()}});
                    self.switch_scene(id,true,Some(0.));self.edit_scene=Some(id);self.selected_cue_scene=id;
                }
            });
        });ui.separator();cap(ui,"PALETTES");ui.horizontal_wrapped(|ui|{ui.add(TextEdit::singleline(&mut self.palette_name).desired_width(130.));if ui.button("+ Save palette").clicked(){if let Some(id)=self.sel.first(){self.show.palettes.push((self.palette_name.clone(),self.base(*id)));}}});
        ui.horizontal_wrapped(|ui|{for (name,p) in self.show.palettes.clone(){if ui.button(RichText::new(name).color(color(p.rgb))).clicked(){self.edit_lamps(|l|*l=p)}}});
    }
    fn append_cue(&mut self,id:u32){if let Some(s)=self.show.scene(id){let t=self.show.cues.iter().map(|c|c.at+c.hold.max(c.fade)).fold(0.,f32::max);self.show.cues.push(Cue{scene:id,name:s.name.clone(),at:snap(t,self.show.bpm,self.snap),fade:s.fade,hold:5.,follow:false,track:self.cue_track,timed:true,action:CueAction::Look})}}
    pub fn cues_panel(&mut self,ui:&mut Ui){ui.horizontal_wrapped(|ui|{heading(ui,"Cue list");ui.add_space(10.);if ui.button("‹  Back").clicked(){self.go(true)}if primary(ui,"GO  ›").clicked(){self.go(false)}
        if ui.button(if self.playing{"Pause cues"}else{"Play cues"}).clicked(){self.playing=!self.playing;self.tc_run=false;if self.playing&&self.cue.is_none(){self.fire_cue(0)}}
        ui.checkbox(&mut self.auto_follow,"Auto follow");});
        ui.add_space(3.);Frame::new().fill(LIFT).corner_radius(6.).inner_margin(Margin::same(9)).show(ui,|ui|{
            ui.horizontal_wrapped(|ui|{ui.label(RichText::new(tc(self.playhead,self.show.fps)).monospace().size(24.).color(TEAL));ui.add_space(8.);if ui.button(if self.tc_run{"Pause clock"}else{"Run timecode"}).clicked(){self.tc_run=!self.tc_run;self.playing=false;}
                if ui.button("Rewind").clicked(){self.playhead=0.;self.cue=None;self.tc_run=false}if ui.add(DragValue::new(&mut self.playhead).range(0.0..=86400.).speed(0.1).suffix(" s")).changed(){self.player.stop();}
                ComboBox::from_id_salt("fps").selected_text(format!("{} fps",self.show.fps)).show_ui(ui,|ui|for r in [24,25,30]{ui.selectable_value(&mut self.show.fps,r,format!("{r} fps"));});
                ui.add(DragValue::new(&mut self.show.bpm).range(20.0..=400.).suffix(" BPM"));if ui.button("Tap").clicked(){self.tap()}});});
        ui.collapsing("Reference audio & automatic timecode",|ui|{
            ui.horizontal_wrapped(|ui|{if ui.add_enabled(self.track_job.is_none(),Button::new("Load reference audio…")).clicked(){self.ask_file(FileAction::Music)}
                if self.track_job.is_some(){ui.spinner();small(ui,"Analysing track…");}
                if let Some(t)=&self.show.music{small(ui,format!("{}   ·   {:.2} BPM",Path::new(&t.path).file_name().unwrap_or_default().to_string_lossy(),t.bpm));}});
            if let Some(t)=&self.show.music{
                let (r,res)=ui.allocate_exact_size(vec2(ui.available_width(),42.),Sense::click());let p=ui.painter_at(r);p.rect_filled(r,4.,LIFT);for (i,amp) in t.waveform.iter().enumerate(){let x=r.left()+r.width()*i as f32/t.waveform.len() as f32;let d=amp*17.;p.line_segment([pos2(x,r.center().y-d),pos2(x,r.center().y+d)],Stroke::new(2_f32,VIOLET));}
                if res.clicked(){if let Some(pos)=res.interact_pointer_pos(){self.playhead=((pos.x-r.left())/r.width()*t.duration).max(0.);self.player.stop();}}
                ui.horizontal_wrapped(|ui|{ui.selectable_value(&mut self.music_sections,true,"Song sections");ui.selectable_value(&mut self.music_sections,false,"Fixed bars");if !self.music_sections{ui.add(DragValue::new(&mut self.every_bars).range(1..=32).suffix(" bars"));}
                    ui.checkbox(&mut self.only_empty,"Untimed cues only");
                    if ui.button("Set cue times").clicked(){let existing:Vec<_>=self.show.cues.iter().map(|c|c.timed.then_some(c.at)).collect();let times=t.assign(&existing,self.music_sections,self.every_bars,self.only_empty);let n=times.iter().flatten().count();for (c,v) in self.show.cues.iter_mut().zip(times){if let Some(v)=v{c.at=v;c.timed=true;}}self.msg=format!("Placed {n} cues on the audio grid.");self.msg_error=false;self.status_time=self.time;}
                });
            }
        });
        ui.horizontal_wrapped(|ui|{let name=self.show.scene(self.selected_cue_scene).map(|s|s.name.clone()).unwrap_or_else(||"Choose scene".into());ComboBox::from_id_salt("cue_src").selected_text(name).show_ui(ui,|ui|for s in &self.show.scenes{ui.selectable_value(&mut self.selected_cue_scene,s.id,&s.name);});if ui.button("+ Add cue").clicked(){self.append_cue(self.selected_cue_scene)}
            ui.label("Snap");let opts=["Off","Quarter beat","Beat","Bar"];ComboBox::from_id_salt("snap").selected_text(opts[self.snap]).show_ui(ui,|ui|for (i,n) in opts.iter().enumerate(){ui.selectable_value(&mut self.snap,i,*n);});});ui.separator();
        ui.horizontal_wrapped(|ui|{
            ui.label("Cue track");ComboBox::from_id_salt("cue_track").selected_text(&self.show.tracks[self.cue_track]).show_ui(ui,|ui|for(i,n)in self.show.tracks.iter().enumerate(){ui.selectable_value(&mut self.cue_track,i,n);});
            ui.add(TextEdit::singleline(&mut self.new_track).desired_width(92.).hint_text("Track name"));
            if ui.add_enabled(!self.new_track.trim().is_empty()&&self.show.tracks.len()<16,Button::new("+ Track")).clicked(){self.show.tracks.push(self.new_track.trim().to_string());self.cue_track=self.show.tracks.len()-1;self.new_track.clear();}
            for (name,action) in [("+ Blackout",CueAction::Blackout{all:true}),("+ Strobe",CueAction::Strobe{duration:1.,rate:self.strobe_rate,mode:self.strobe_mode,white:self.strobe_white})]{if ui.button(name).clicked(){
                let at=self.show.cues.iter().map(|c|c.at+c.hold).fold(0.,f32::max);self.show.cues.push(Cue{scene:0,name:name[2..].into(),at,fade:0.,hold:1.,follow:false,track:self.cue_track,timed:true,action});
            }}
        });
        let mut go=None;let mut remove=None;let mut reorder=None;
        ScrollArea::both().id_salt("cues_table").show(ui,|ui|{Grid::new("cue_grid").striped(true).spacing([12.,6.]).min_row_height(26.).show(ui,|ui|{
            for h in ["CUE","NAME","TRACK","TIMED","TIMECODE (s)","FADE (s)","HOLD (s)","FOLLOW","ORDER",""]{cap(ui,h)}ui.end_row();
            for (i,c) in self.show.cues.iter_mut().enumerate(){ui.push_id(i,|ui|{if pill(ui,&format!("{:02}  ›",i+1),self.cue==Some(i)).clicked(){go=Some(i)}});ui.add(TextEdit::singleline(&mut c.name).desired_width(125.));
                ComboBox::from_id_salt(("track_for",i)).width(78.).selected_text(&self.show.tracks[c.track]).show_ui(ui,|ui|for (k,n) in self.show.tracks.iter().enumerate(){ui.selectable_value(&mut c.track,k,n);});ui.checkbox(&mut c.timed,"");
                if ui.add(DragValue::new(&mut c.at).range(0.0..=86400.).speed(0.05)).drag_stopped(){c.at=snap(c.at,self.show.bpm,self.snap)}ui.add(DragValue::new(&mut c.fade).range(0.0..=120.).speed(0.05));ui.add(DragValue::new(&mut c.hold).range(0.05..=3600.).speed(0.1));ui.checkbox(&mut c.follow,"");
                ui.horizontal(|ui|{if ui.small_button("↑").clicked()&&i>0{reorder=Some((i,i-1))}if ui.small_button("↓").clicked(){reorder=Some((i,i+1))}});if ui.small_button("Remove").clicked(){remove=Some(i)}ui.end_row();
            }
        });});
        if let Some(i)=go{self.fire_cue(i)}if let Some(i)=remove{self.show.cues.remove(i);self.cue=None}
        if let Some((a,b))=reorder{if b<self.show.cues.len(){self.show.cues.swap(a,b);self.cue=None}}
    }
    pub fn pixels_panel(&mut self,ui:&mut Ui){
        ui.horizontal(|ui|{heading(ui,"Pixel mapper");ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if ui.button("Import image…").clicked(){self.ask_file(FileAction::Image)};});});
        ui.horizontal_wrapped(|ui|{let p=&mut self.show.pixels;for (i,n) in ["Bands","Ripple","Checker","Image"].iter().enumerate(){if pill(ui,n,p.mode==i).clicked(){p.mode=i}}
            ui.separator();ui.color_edit_button_srgb(&mut p.colors[0]);ui.color_edit_button_srgb(&mut p.colors[1]);ui.checkbox(&mut p.mirrored,"Mirror");});
        ui.horizontal_wrapped(|ui|{let p=&mut self.show.pixels;ui.label("Grid");ui.add(DragValue::new(&mut p.cols).range(1..=64));ui.label("×");ui.add(DragValue::new(&mut p.rows).range(1..=64));ui.label("Speed");ui.add(DragValue::new(&mut p.speed).range(-8.0..=8.).speed(0.05));ui.label("Scale");ui.add(DragValue::new(&mut p.scale).range(0.1..=12.).speed(0.05));});ui.separator();
        let (rect,_)=ui.allocate_exact_size(vec2(ui.available_width(),(ui.available_height()-106.).clamp(85.,420.)),Sense::hover());let p=&self.show.pixels;let paint=ui.painter_at(rect);paint.rect_filled(rect,6.,LIFT);
        let sq=(rect.width()/p.cols as f32).min(rect.height()/p.rows as f32);let min=rect.center()-vec2(p.cols as f32*sq,p.rows as f32*sq)*0.5;
        for y in 0..p.rows{for x in 0..p.cols{let c=p.sample(p.mode,(x as f32+0.5)/p.cols as f32,(y as f32+0.5)/p.rows as f32,self.beat);
            paint.rect_filled(Rect::from_min_size(min+vec2(x as f32*sq,y as f32*sq),vec2(sq,sq)).shrink((sq*0.06).clamp(0.5,3.)),2.,color(c));}}
        self.fixture_select(ui);ui.horizontal_wrapped(|ui|{if ui.add_enabled(!self.sel.is_empty(),Button::new("Apply to selected fixtures").fill(PURPLE)).clicked(){let mode=self.show.pixels.mode;self.edit_lamps(|l|{l.set_fx(12+mode);l.dim=1.;});self.notify("Pixel map applied to the selected fixtures.",false)}
            if ui.button("View on stage").clicked(){self.tab=0}small(ui,format!("{} fixtures selected",self.sel.len()));});
    }
    pub fn outputs_panel(&mut self,ui:&mut Ui){
        ui.horizontal(|ui|{heading(ui,"Outputs");badge(ui,if self.output.enabled(){TEAL}else{MUTED},if self.output.enabled(){"Transmitting"}else{"Simulation"});});
        Frame::new().fill(PANEL).corner_radius(8.).inner_margin(Margin::same(12)).show(ui,|ui|{
            ui.horizontal_wrapped(|ui|{let on=self.output.enabled();ui.add_enabled_ui(!on,|ui|{for k in [Protocol::ArtNet,Protocol::Sacn]{if pill(ui,k.name(),self.output.protocol==k).clicked(){self.output.protocol=k;}}
                ui.label("Destination");ui.add(TextEdit::singleline(&mut self.output.dest).desired_width(140.));if self.output.protocol==Protocol::Sacn{ui.label("Priority");ui.add(DragValue::new(&mut self.output.priority).range(0..=200));if ui.button("Multicast").clicked(){self.output.dest="multicast".into();}}});
                if primary(ui,if on{"Stop output"}else{"Start output"}).clicked(){if on{self.output.stop();self.notify("Network output stopped.",false)}else if self.output.protocol==Protocol::ArtNet&&self.show.fixtures.iter().any(|f|f.universe>32768){self.notify("Art-Net accepts show universes 1–32768.",true)}else{match self.output.start(){Ok(())=>self.notify("Network output started.",false),Err(e)=>self.notify(format!("Could not start output. {e}"),true)}}}
            });small(ui,format!("{} packets sent   ·   UDP {}   ·   40 Hz",self.output.sent,if self.output.protocol==Protocol::ArtNet{6454}else{5568}));
        });
        ui.collapsing("Phone remote",|ui|{
            if let Some(remote)=&self.remote{let link=remote.link.clone();let address=remote.address.clone();ui.horizontal_wrapped(|ui|{small(ui,format!("Paired link on {address}"));if ui.button("Copy remote link").clicked(){ui.ctx().copy_text(link);}if ui.button("Stop remote").clicked(){self.remote=None;}});
            }else{ui.horizontal_wrapped(|ui|{if ui.button("Start LAN remote").clicked(){match crate::remote::Remote::start(){Ok(r)=>self.remote=Some(r),Err(e)=>self.notify(e,true)}}small(ui,"Use the pairing link on a phone connected to the same network.");});}
        });
        ui.separator();ui.horizontal_wrapped(|ui|{ui.label(RichText::new("DMX monitor").size(16.).strong());ui.add_space(12.);ui.label("Universe");ui.add(DragValue::new(&mut self.mon_u).range(1..=63999));
            for i in 0..4{if pill(ui,&format!("{}–{}",i*128+1,(i+1)*128),self.mon_page==i).clicked(){self.mon_page=i;}}});
        let empty=[0;512];let levels=self.levels.get(&self.mon_u).unwrap_or(&empty);
        ScrollArea::vertical().show(ui,|ui|{let cols=((ui.available_width()/54.).floor() as usize).clamp(4,16);let w=(ui.available_width()-(cols-1) as f32*4.)/cols as f32;
            for start in (0..128).step_by(cols){ui.horizontal(|ui|{ui.spacing_mut().item_spacing.x=4.;for j in start..(start+cols).min(128){let a=self.mon_page*128+j;let n=levels[a];let (r,res)=ui.allocate_exact_size(vec2(w,36.),Sense::hover());let p=ui.painter();p.rect_filled(r,4.,LIFT);
                p.rect_filled(Rect::from_min_max(pos2(r.left(),r.bottom()-2.),pos2(r.left()+w*n as f32/255.,r.bottom())),1.,VIOLET);
                p.text(r.left_top()+vec2(4.,2.),Align2::LEFT_TOP,format!("{:03}",a+1),FontId::monospace(9.),MUTED);p.text(r.center()+vec2(0.,3.),Align2::CENTER_CENTER,n,FontId::monospace(13.),if n>0{TEAL}else{MUTED});
                res.on_hover_text(format!("Universe {} · channel {} · value {n}",self.mon_u,a+1));
            }});}});
    }
    pub fn dialogs(&mut self,ctx:&Context){
        self.stage_dialogs(ctx);
        if self.import_report {
            let mut open=true;Window::new("Show import").open(&mut open).default_width(420.).show(ctx,|ui|{
                ui.label(format!("{} fixtures, {} scenery objects and {} cues loaded.",self.show.fixtures.len(),self.show.stage.objects.len(),self.show.cues.len()));
                if self.import_notes.is_empty(){small(ui,"The patch and supported show settings are ready to edit.");}else{
                    ui.separator();ui.label("Review before playback");ScrollArea::vertical().max_height(260.).show(ui,|ui|for note in &self.import_notes{ui.label(note);});
                }
                if primary(ui,"Continue editing").clicked(){self.import_report=false;}
            });self.import_report&=open;
        }
        if self.floating_inspector{let mut open=true;Window::new("Stage inspector").open(&mut open).default_width(280.).show(ctx,|ui|self.inspector_panel(ui));self.floating_inspector=open;}
        if self.file.is_none()&&!self.dirty{if let Some(action)=self.after_save.take(){self.replace(action,ctx,true)}}

        if self.show_patch{let mut open=true;Window::new("Patch fixtures").open(&mut open).collapsible(false).resizable(false).show(ctx,|ui|{
            ui.set_min_width(340.);ui.horizontal(|ui|{ui.label("Fixture profile");if ui.button("Search fixture library…").clicked(){
                if self.library.is_some(){self.library_open=true;}else{match crate::catalog::Catalog::installed(){Ok(lib)=>{self.library=Some(lib);self.library_open=true;},Err(e)=>{self.notify(format!("{e} Import GDTF or OFL files to add profiles."),true)}}}
            }});let old=self.patch_profile;
            ui.horizontal(|ui|{ui.label("Built-in model");ComboBox::from_id_salt("patch_model").width(230.).selected_text("Add a model to this show…").show_ui(ui,|ui|{
                for group in ["My equipment","Basic","Generic","Lasers, LED bars and blinders","Special effects"]{ui.label(RichText::new(group).size(11.).color(MUTED));
                    for (g,model) in crate::optics::templates(){if g!=group{continue}if ui.selectable_label(false,&model.name).clicked(){
                        self.patch_profile=match self.show.profiles.iter().position(|p|p.name==model.name){Some(i)=>i,None=>{self.show.profiles.push(model);self.show.profiles.len()-1}};}}}
            });});
            ComboBox::from_id_salt("patch_profile").width(300.).selected_text(&self.show.profiles[self.patch_profile].name).show_ui(ui,|ui|for (i,p) in self.show.profiles.iter().enumerate(){ui.selectable_value(&mut self.patch_profile,i,&p.name);});
            ui.horizontal(|ui|{ui.label("Fixture name");ui.text_edit_singleline(&mut self.patch_name);});
            let previous=(self.patch_n,self.patch_u);ui.horizontal(|ui|{ui.label("Quantity");ui.add(DragValue::new(&mut self.patch_n).range(1..=512));ui.label("Universe");ui.add(DragValue::new(&mut self.patch_u).range(1..=63999));});
            if old!=self.patch_profile{self.patch_name=self.show.profiles[self.patch_profile].kind.clone();}
            if old!=self.patch_profile||previous!=(self.patch_n,self.patch_u){if let Some(a)=self.show.free_address(self.patch_u,self.patch_profile,self.patch_n){self.patch_a=a;}}
            ui.horizontal(|ui|{ui.label("Start address");ui.add(DragValue::new(&mut self.patch_a).range(1..=512));if ui.button("Find free range").clicked(){if let Some(a)=self.show.free_address(self.patch_u,self.patch_profile,self.patch_n){self.patch_a=a}else{self.notify("No free block in that universe.",true)}}});
            ui.checkbox(&mut self.floor,"Mount on the floor");let span=self.show.profiles[self.patch_profile].channels.len()*self.patch_n;let ok=self.show.patch_ok(self.patch_u,self.patch_a,span,None);
            ui.colored_label(if ok{TEAL}else{ALERT},if ok{format!("U{} · channels {}–{}",self.patch_u,self.patch_a,self.patch_a as usize+span-1)}else{"Overlapping or out-of-range channels".into()});
            if ui.add_enabled(ok,Button::new("Patch fixtures").fill(PURPLE)).clicked(){match self.show.patch(self.patch_profile,&self.patch_name,self.patch_u,self.patch_a,self.patch_n,self.floor){
                Ok(ids)=>{self.sel=ids.into_iter().collect();self.inspector=0;self.show_patch=false;self.notify(format!("Patched {} fixtures.",self.sel.len()),false)},Err(e)=>self.notify(e,true)}}});self.show_patch&=open;}
        if self.show_objects{let mut open=true;Window::new("Add scenery").open(&mut open).collapsible(false).show(ctx,|ui|{
            ComboBox::from_id_salt("scenery_type").selected_text(OBJECTS[self.add_object].0).width(230.).show_ui(ui,|ui|for (i,(name,_)) in OBJECTS.iter().enumerate(){ui.selectable_value(&mut self.add_object,i,*name);});
            let sz=OBJECTS[self.add_object].1;small(ui,format!("{} × {} × {} m",sz.x,sz.y,sz.z));if primary(ui,"Add to stage").clicked(){if let Some(id)=self.show.add_object(self.add_object){self.select(id,false);self.show_objects=false}else{self.notify("The scenery limit is 300 objects.",true)}}});self.show_objects&=open;}
        if let Some(a)=self.file{let mut open=true;Window::new(a.title()).open(&mut open).collapsible(false).resizable(false).show(ctx,|ui|{
            ui.set_min_width(380.);small(ui,match a{FileAction::Client=>"Interactive stage · opens offline in a browser",FileAction::Artwork=>"PNG or JPEG artwork",FileAction::Open=>"Cueframe show or compatible show JSON",FileAction::Music=>"Audio or video reference track",FileAction::Import=>"GDTF, QXF, OFL JSON, MVR or a patch CSV",FileAction::Mesh=>"Wavefront OBJ with polygon faces",FileAction::Image=>"PNG or JPEG",_=>"Destination file"});
            ui.horizontal(|ui|{if ui.add(TextEdit::singleline(&mut self.filename).desired_width(286.).hint_text("File path")).changed(){self.overwrite=false}
                #[cfg(target_os="macos")]
                if ui.button("Browse…").clicked(){let s=Path::new(&self.filename).file_name().unwrap_or_default().to_string_lossy();match browse(a.writing(),&s){Ok(Some(path))=>{self.filename=path;self.overwrite=false},Ok(None)=>{},Err(e)=>self.notify(e,true)}}
            });
            if self.overwrite{ui.colored_label(ALERT,"A file already exists at this destination.");}
            ui.horizontal(|ui|{let label=if self.overwrite{"Replace file"}else if a.writing(){"Save"}else{"Open"};
                if ui.add_enabled(!self.filename.trim().is_empty(),Button::new(label).fill(PURPLE)).clicked(){let mut path=PathBuf::from(self.filename.trim());if a.writing()&&path.extension().is_none(){path.set_extension(a.ext());}if let Err(e)=self.do_file(a,path){self.notify(e,true)}}
                if ui.button("Cancel").clicked(){self.file=None;self.after_save=None;}
            });if self.msg_error{ui.colored_label(ALERT,&self.msg);}
        });if !open{self.file=None;self.after_save=None}}
        if let Some(a)=self.confirm{Window::new("Save changes?").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER,Vec2::ZERO).show(ctx,|ui|{
            ui.label(format!("{} has unsaved changes.",self.show.name));ui.horizontal(|ui|{if ui.button("Keep editing").clicked(){self.confirm=None}if ui.button("Discard changes").clicked(){self.replace(a,ctx,true)}if primary(ui,"Save show").clicked(){self.confirm=None;self.after_save=Some(a);self.save_current();}});});}
        if self.help{Window::new("Controls").open(&mut self.help).show(ctx,|ui|{for (k,v) in [("Drag","Orbit the stage"),("Shift-drag / right drag","Pan the camera"),("Scroll / pinch","Zoom the camera"),("Click / Shift-click","Select one or more fixtures"),("Space","Toggle blackout"),("Escape","Release playback"),("1–9, 0, then letters","Trigger scenes on this page"),("⌘S / ⌘O","Save / open show"),("⌘Z / ⇧⌘Z","Undo / redo")]{ui.horizontal(|ui|{ui.monospace(k);small(ui,v);});}});}
    }
}

