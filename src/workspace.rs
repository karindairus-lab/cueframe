use crate::{desk::*,model::*,style::*};
use eframe::egui::*;
use std::collections::BTreeSet;

impl Desk{
    pub fn chrome(&mut self,ctx:&Context){
        let width=ctx.screen_rect().width();
        if !self.big{
            TopBottomPanel::top("global_header").exact_height(53.).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(15,0))).show(ctx,|ui|{
                ui.horizontal_centered(|ui|{brand(ui);if width>=1180.{ui.add_space(8.);self.navigation(ui,false);}ui.add_space(6.);ui.separator();ui.add_space(5.);
                    let doc=if self.dirty{format!("{} *",self.show.name)}else{self.show.name.clone()};ui.menu_button(RichText::new(format!("{doc}  ▾")).size(14.).color(INK),|ui|{
                        ui.set_min_width(180.);for (name,act) in [("New show",Replace::Empty),("Open show…",Replace::Open),("Open example",Replace::Demo)]{if ui.button(name).clicked(){ui.close_menu();self.replace(act,ctx,false)}}
                        ui.separator();if ui.button("Save show").clicked(){ui.close_menu();self.save_current()}if ui.button("Save as…").clicked(){ui.close_menu();self.ask_file(FileAction::Save)}
                        ui.separator();for (name,a) in [("Export client stage…",FileAction::Client),("Export patch…",FileAction::Patch),("Export stage image…",FileAction::View),("Export show report…",FileAction::Report)]{if ui.button(name).clicked(){ui.close_menu();self.ask_file(a)}}
                        ui.separator();if ui.button("Undo").clicked(){ui.close_menu();self.undo(false)}if ui.button("Redo").clicked(){ui.close_menu();self.undo(true)}
                        if self.source_path.is_some()&&ui.button("Import report").clicked(){ui.close_menu();self.import_report=true}
                        if ui.button("Controls").clicked(){ui.close_menu();self.help=true}
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        if ui.add(Button::new(RichText::new("Blackout").strong().color(if self.black{Color32::WHITE}else{MUTED})).fill(if self.black{Color32::from_rgb(158,46,60)}else{LIFT}).stroke(Stroke::new(1_f32,if self.black{ALERT}else{EDGE})).min_size(vec2(76.,28.))).on_hover_text("Toggle blackout · Space").clicked(){self.black=!self.black;}
                        if width>=1180.{if ui.button("Save").clicked(){self.save_current()}if ui.button("Open…").clicked(){self.replace(Replace::Open,ctx,false)}}else if width>605.{ui.separator();ui.monospace(format!("{:3}%",(self.show.master*100.).round() as i32));ui.spacing_mut().slider_width=78.;ui.add(Slider::new(&mut self.show.master,0.0..=1.0).show_value(false)).on_hover_text("Grand master");small(ui,"Master");}
                    });
                });
            });
            if width<1180. {TopBottomPanel::top("tabs").exact_height(42.).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12,0))).show(ctx,|ui|{
                ui.horizontal_centered(|ui|{ui.spacing_mut().item_spacing.x=3.;self.navigation(ui,width<830.);ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if width>840.{badge(ui,if self.output.enabled(){TEAL}else{VIOLET},if self.output.enabled(){"DMX live"}else{"Offline studio"});}});});
            });
        }}
        TopBottomPanel::bottom("status").exact_height(27.).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(15,0))).show(ctx,|ui|{
            ui.horizontal_centered(|ui|{
                if !self.msg.is_empty() && (self.msg_error||self.time-self.status_time<7.){ui.colored_label(if self.msg_error{ALERT}else{TEAL},&self.msg);}
                else{let n=self.show.fixtures.len();let u=self.show.fixtures.iter().map(|f|f.universe).collect::<BTreeSet<_>>().len();small(ui,format!("{n} fixtures   ·   {u} universes"));if width>710.{ui.separator();small(ui,format!("{} × {} m stage",self.show.stage.width,self.show.stage.depth));}}
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.label(RichText::new(tc(self.playhead,self.show.fps)).monospace().size(12.).color(if self.tc_run{TEAL}else{MUTED}));small(ui,format!("{} fps",self.show.fps));ui.separator();small(ui,concat!("Cueframe by ",env!("CARGO_PKG_AUTHORS")));});
            });
        });
        if self.tab==2 && !self.big && width>975. {
            SidePanel::right("live_master").exact_width((width*0.067).clamp(100.,132.)).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(9,12))).show(ctx,|ui|{self.master_panel(ui);});
        }else{self.freeze_pad=false;self.strobe_pad=false;}
        if (self.tab==0||self.tab==2)&&!self.big&&self.sidebar&&width>760.{
            SidePanel::right("inspector").resizable(true).default_width(if self.tab==2{(width*0.22).clamp(246.,420.)}else{285.}).width_range(226.0..=460.).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12,12))).show(ctx,|ui|{
                if self.tab==2 {heading(ui,"Programmer");ui.add_space(4.);self.fixture_select(ui);ui.separator();ScrollArea::vertical().id_salt("live_inspect").show(ui,|ui|self.fixture_inspector(ui));}
                else{self.inspector_panel(ui);}
            });
        }
        if !self.big && self.tab==2{
            let height=ctx.available_rect().height();
            TopBottomPanel::bottom("scenes_dock").resizable(true).default_height(height*0.38).height_range(105.0..=(height*0.58).max(105.)).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(12,8))).show(ctx,|ui|self.scene_dock(ui));
        }
        CentralPanel::default().frame(panel(BG,if self.tab==0||self.tab==2{8}else{16})).show(ctx,|ui|{
            match self.tab{0|2=>self.stage_panel(ui),1=>self.patch_panel(ui),3=>self.cues_panel(ui),4=>self.pixels_panel(ui),6=>self.live_panel(ui),7=>{heading(ui,"MIDI");self.midi_panel(ui);},_=>self.outputs_panel(ui)}
        });
    }
    fn navigation(&mut self,ui:&mut Ui,compact:bool){
        for i in [2,3,6,0,1,4,7,5]{
            if tab(ui,TABS[i],self.tab==i,compact).clicked(){
                self.tab=i;self.transform_drag=None;self.strobe_pad=false;self.freeze_pad=false;
                if i==0{self.tool=1;self.inspector=1;self.sidebar=true;}else if i==2{self.tool=0;self.sidebar=true;}
            }
        }
    }
    fn master_panel(&mut self,ui:&mut Ui){
        ui.vertical_centered(|ui|{
            cap(ui,"MASTER");ui.add_space(6.);
            ui.add(DragValue::new(&mut self.show.bpm).range(20.0..=400.).suffix(" BPM"));
            if ui.button("Tap tempo").clicked(){self.tap()}
            ui.separator();ui.add_space(6.);let h=(ui.available_height()*0.28).clamp(100.,200.);
            ui.spacing_mut().slider_width=h;ui.horizontal(|ui|{ui.add_space((ui.available_width()-21.)*0.5);ui.add(Slider::new(&mut self.show.master,0.0..=1.).vertical().show_value(false));});
            ui.label(RichText::new(format!("{:.0}%",self.show.master*100.)).monospace().strong());ui.separator();
            if pill(ui,"Blackout",self.black).clicked(){self.black=!self.black}
            self.freeze_pad=pill(ui,"Hold freeze",self.freeze.as_ref().is_some_and(|s|s.0)).on_hover_text("Hold Tab").is_pointer_button_down_on();
            self.strobe_pad=pill(ui,"Hold strobe",self.strobe).on_hover_text("Hold Shift").is_pointer_button_down_on();
            ui.add(DragValue::new(&mut self.strobe_rate).range(1.0..=15.).suffix(" Hz"));
            ComboBox::from_id_salt("strobe_mode").width(76.).selected_text(["All","Sweep","Bounce","Random"][self.strobe_mode]).show_ui(ui,|ui|for(i,n)in ["All","Sweep","Bounce","Random"].iter().enumerate(){ui.selectable_value(&mut self.strobe_mode,i,*n);});
            ui.checkbox(&mut self.strobe_white,"White");
            ui.separator();if ui.button("Release all").clicked(){self.release()}
        });
    }
    fn scene_dock(&mut self,ui:&mut Ui){
        ui.set_min_height(ui.max_rect().height());
        ui.horizontal(|ui|{ui.label(RichText::new("Scenes").size(16.).strong());ui.add_space(4.);ComboBox::from_id_salt("dock_bank").selected_text(&self.show.pages[self.scene_page]).width(82.).show_ui(ui,|ui|{for (i,n) in self.show.pages.iter().enumerate(){ui.selectable_value(&mut self.scene_page,i,n);}});
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if primary(ui,"+  Record").on_hover_text("Record the current look").clicked(){self.record()}if ui.small_button("Edit scenes").clicked(){self.tab=6}if ui.small_button("Release").clicked(){self.release()}if ui.available_width()>115.{ui.checkbox(&mut self.show.exclusive,"One at a time");}});
        });ui.add_space(1.);
        let scenes:Vec<_>=self.show.scenes.iter().enumerate().filter(|(_,s)|s.page==self.scene_page).map(|(i,s)|(i,s.id,s.name.clone(),s.color,s.flash)).collect();
        let pad_h=(ui.available_height()-12.).clamp(48.,320.);
        ScrollArea::horizontal().id_salt("scene_pad_row").show(ui,|ui|{ui.horizontal(|ui|{
            if scenes.is_empty(){small(ui,"Set a look on the fixtures, then record your first scene.");}
            for (j,(index,id,name,c,flash)) in scenes.into_iter().enumerate(){let (r,res)=ui.allocate_exact_size(vec2(108.,pad_h),Sense::click_and_drag());let active=self.show.on_air.contains(&id);let co=color(c);let p=ui.painter_at(r);
                p.rect_filled(r,5.,if active{Color32::from_rgb((c[0]/7)+17,(c[1]/7)+18,(c[2]/7)+20)}else if res.hovered(){Color32::from_rgb(34,37,50)}else{LIFT});
                p.rect_stroke(r.shrink(0.5),5.,Stroke::new(1_f32,if active{co}else{EDGE}),StrokeKind::Inside);
                p.rect_filled(Rect::from_min_size(r.min+vec2(1.,7.),vec2(2.5,r.height()-14.)),2.,co);
                let key=KEYS.chars().nth(j).unwrap_or(' ').to_ascii_uppercase();p.text(r.left_top()+vec2(10.,6.),Align2::LEFT_TOP,key,FontId::monospace(10.),if active{co}else{MUTED});
                if active{p.circle_filled(r.right_top()+vec2(-10.,11.),3.,co);}else if flash{p.text(r.right_top()+vec2(-8.,5.),Align2::RIGHT_TOP,"FLASH",FontId::proportional(9.),MUTED);}
                p.text(r.left_bottom()+vec2(10.,-6.),Align2::LEFT_BOTTOM,&name,FontId::proportional(14.),INK);
                res.widget_info(||WidgetInfo::selected(WidgetType::SelectableLabel,true,active,&name));
                if res.secondary_clicked(){self.edit_scene=Some(id);self.tab=6}
                if flash{if res.is_pointer_button_down_on()&&self.flash_held!=Some(id){self.flash(id,true)}
                    if self.flash_held==Some(id)&&ui.input(|i|i.pointer.any_released()){self.flash(id,false);}}
                else if res.clicked(){self.switch_scene(id,false,None)}
                ui.allocate_ui_with_layout(vec2(30.,pad_h),Layout::top_down(Align::Center),|ui|{
                    let level=&mut self.show.scenes[index].level;
                    ui.spacing_mut().slider_width=(pad_h-24.).max(22.);
                    ui.add(Slider::new(level,0.0..=1.0).vertical().show_value(false))
                        .on_hover_text(format!("{name} level"));
                    small(ui,format!("{:.0}%",*level*100.));
                });
            }
        });});
    }
    fn stage_panel(&mut self,ui:&mut Ui){
        let ctx=ui.ctx().clone();let narrow=ui.available_width()<600.;
        let live=self.tab==2;
        ui.horizontal_wrapped(|ui|{
            ComboBox::from_id_salt("camera").selected_text(["Perspective","Front","Top","Side"][self.camera.preset]).width(92.).show_ui(ui,|ui|for (i,n) in ["Perspective","Front","Top","Side"].iter().enumerate(){if ui.selectable_label(i==self.camera.preset,*n).clicked(){self.camera.view(i,&self.show.stage);}});
            for (i,n) in ["Orbit","Move","Aim","Rotate"].iter().enumerate(){if (!live||i==0||i==2)&&pill(ui,n,self.tool==i).clicked(){self.tool=i}}
            if !live{
                ComboBox::from_id_salt("stage_snap").width(70.).selected_text(if self.stage_snap==0.{"Free".into()}else{format!("{} cm",(self.stage_snap*100.).round())}).show_ui(ui,|ui|for step in [0.,0.01,0.05,0.10,0.25,0.5,1.]{ui.selectable_value(&mut self.stage_snap,step,if step==0.{"Free move".into()}else{format!("{} cm",(step*100.).round())});});
                ui.menu_button("+ Add",|ui|{if ui.button("Fixtures…").clicked(){ui.close_menu();self.patch_dialog()}if ui.button("Scenery…").clicked(){ui.close_menu();self.show_objects=true}if ui.button("Venue…").clicked(){ui.close_menu();self.hall_open=true}if ui.button("3D model…").clicked(){ui.close_menu();self.ask_file(FileAction::Mesh)}});
            }
            ui.menu_button("View",|ui|{ui.checkbox(&mut self.grid,"Ground grid");ui.checkbox(&mut self.beams,"Light beams");ui.checkbox(&mut self.labels,"Fixture labels");ui.checkbox(&mut self.cutaway,"Hide walls and roof");
                if ui.button("Export client stage…").clicked(){ui.close_menu();self.ask_file(FileAction::Client)}});
            let quality_names=["Saver","Low","Medium","High"];
            ComboBox::from_id_salt("stage_quality").width(74.).selected_text(quality_names[self.quality]).show_ui(ui,|ui|{
                for (i,label) in quality_names.iter().enumerate(){ui.selectable_value(&mut self.quality,i,*label);}
            }).response.on_hover_text("3D preview quality");
            if (narrow || !live) && ui.small_button("Inspector").clicked(){if ctx.screen_rect().width()<=760.||self.big{self.floating_inspector=true}else{self.sidebar=!self.sidebar}}
            if ui.small_button(if self.big{"Exit full view"}else{"Expand"}).clicked(){self.big=!self.big;}
        });ui.add_space(2.);
        let size=ui.available_size().max(vec2(16.,16.));let (r,res)=ui.allocate_exact_size(size,Sense::click_and_drag());
        let scale=ctx.pixels_per_point().min([1.,1.,1.25,2.][self.quality]);
        let max_width=[850.,1050.,1440.,2400.][self.quality];
        let navigating=res.dragged() && (self.tool==0 || res.dragged_by(PointerButton::Secondary)
            || res.dragged_by(PointerButton::Middle) || ctx.input(|i|i.modifiers.shift||i.modifiers.command));
        let ratio=(max_width/size.x.max(1.)).min(scale).min((max_width*0.8)/size.y.max(1.));
        let ratio=if navigating{ratio*0.7}else{ratio};
        let w=(size.x*ratio).max(16.) as usize;let h=(size.y*ratio).max(16.) as usize;
        self.texture(&ctx,w,h);let painter=ui.painter_at(r);
        if let Some(t)=&self.tex{painter.image(t.id(),r,Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),Color32::WHITE);}
        painter.rect_stroke(r.shrink(0.5),6.,Stroke::new(1_f32,EDGE),StrokeKind::Inside);
        let screen=|p:[f32;2]|r.min+vec2(p[0]*r.width(),p[1]*r.height());
        if let Some(frame)=&self.stage_frame{
            for f in &self.show.fixtures{if let Some(p)=frame.projection.screen(f.pos){let xy=screen(p);let selected=self.sel.contains(&f.id);
                if selected{let s=9.;let l=4.;for (x,y) in [(-1.,-1.),(1.,-1.),(-1.,1.),(1.,1.)]{let a=xy+vec2(x*s,y*s);painter.line_segment([a,a-vec2(x*l,0.)],Stroke::new(1.5_f32,TEAL));painter.line_segment([a,a-vec2(0.,y*l)],Stroke::new(1.5_f32,TEAL));}}
                if self.labels{painter.text(xy+vec2(0.,12.),Align2::CENTER_TOP,&f.name,FontId::proportional(10.),INK);}
            }}
            if let Some(o)=self.object.and_then(|id|self.show.stage.objects.iter().find(|o|o.id==id)){
                if let Some(p)=frame.projection.screen(o.pos){let at=screen(p);painter.circle_stroke(at,9.,Stroke::new(1.5_f32,VIOLET));painter.text(at+vec2(12.,-2.),Align2::LEFT_CENTER,&o.name,FontId::proportional(12.),INK);}
            }
        }
        let tl=r.min+vec2(17.,16.);painter.text(tl,Align2::LEFT_TOP,&self.show.name,FontId::proportional(20.),INK);
        painter.text(tl+vec2(0.,26.),Align2::LEFT_TOP,"3D stage",FontId::proportional(12.),MUTED);
        let center=r.left_bottom()+vec2(37.,-32.);
        if let Some(f)=&self.stage_frame{if let Some(base)=f.projection.screen(self.camera.target){for (a,c,t) in [(v(1.,0.,0.),Color32::from_rgb(228,121,142),"X"),(v(0.,1.,0.),TEAL,"Y"),(v(0.,0.,1.),Color32::from_rgb(139,144,241),"Z")]{
            if let Some(q)=f.projection.screen(self.camera.target+a){let delta=screen(q)-screen(base);let end=center+delta.normalized()*17.;painter.line_segment([center,end],Stroke::new(1.5_f32,c));painter.text(end+delta.normalized()*5.,Align2::CENTER_CENTER,t,FontId::monospace(9.),c);}}}}
        let hint=match self.tool{1=>"Drag the selection to move  ·  Shift-drag to pan",2=>"Click the stage to aim selected fixtures",3=>"Drag to rotate  ·  Option-drag to tilt",_=>"Drag to orbit   ·   Shift-drag to pan   ·   Scroll to zoom"};
        if size.x>400.{painter.text(r.right_bottom()-vec2(14.,11.),Align2::RIGHT_BOTTOM,hint,FontId::proportional(11.),MUTED);}
        if !live&&size.x>360.{let mut right=r.right()-12.;
            for (i,n) in [(3,"Side"),(2,"Top"),(0,"3/4"),(1,"Front")]{let w=if n.len()>3{54.}else{44.};let at=Rect::from_min_size(pos2(right-w,r.top()+12.),vec2(w,24.));right-=w+5.;
                let on=self.camera.preset==i;if ui.put(at,Button::new(RichText::new(n).size(12.).color(if on{Color32::WHITE}else{INK})).fill(if on{PURPLE}else{Color32::from_rgba_unmultiplied(20,22,30,220)})).clicked(){self.camera.view(i,&self.show.stage);}}}
        if res.hovered(){let d=ctx.input(|i|i.smooth_scroll_delta.y+i.raw_scroll_delta.y*0.25);if d.abs()>0.01{self.camera.zoom(d,&self.show.stage)}}
        if let Some(mouse)=res.interact_pointer_pos(){let fx=(mouse.x-r.left())/r.width();let fy=(mouse.y-r.top())/r.height();let delta=res.drag_delta();
            let multi=ctx.input(|i|i.modifiers.shift||i.modifiers.command);
            if res.double_clicked()&&self.tool==0{self.camera.view(0,&self.show.stage)}
            else if res.clicked(){if self.tool==2{if let Some(target)=self.stage_frame.as_ref().and_then(|f|f.projection.aim_point(fx,fy,&self.show.stage)){
                let mut n=0;for id in self.sel.clone(){let Some(f)=self.show.fixture(id).cloned()else{continue};let prof=&self.show.profiles[f.profile];let mut p=self.base(id);
                    if prof.channels.iter().any(|x|x=="pan"){
                        let pan_sign=if f.invert_pan{-1.}else{1.};
                        let tilt_sign=if f.invert_tilt{-1.}else{1.};
                        let (pan,tilt)=aim(f.pos,target,f.rot,prof.pan,prof.tilt,p.pan*pan_sign,p.tilt*tilt_sign);
                        p.pan=pan*pan_sign;p.tilt=tilt*tilt_sign;
                        self.show.programmer.insert(id,p);n+=1;
                    }}
                self.notify(format!("Aimed {n} moving fixtures."),false);
            }}else if let Some(id)=self.stage_frame.as_ref().and_then(|f|f.pick(fx,fy,&self.show.fixtures)){self.select(id,multi)}}
            if res.dragged_by(PointerButton::Secondary)||res.dragged_by(PointerButton::Middle)||res.dragged()&&multi{self.camera.pan(delta.x,delta.y,r.height());}
            else if res.dragged() && self.tool==0{self.camera.orbit(delta.x,delta.y);}
            else if res.dragged()&&(self.tool==1||self.tool==3){
                let origin=ctx.input(|i|i.pointer.press_origin()).unwrap_or(mouse);
                if self.transform_drag.is_none(){
                    if let Some(id)=self.stage_frame.as_ref().and_then(|f|f.pick((origin.x-r.left())/r.width(),(origin.y-r.top())/r.height(),&self.show.fixtures)){
                        if !self.sel.contains(&id)&&self.object!=Some(id){self.select(id,false)}
                    }
                    let mut poses:Vec<_>=self.show.fixtures.iter().filter(|f|self.sel.contains(&f.id)).map(|f|(f.id,f.pos,f.rot)).collect();
                    if let Some(o)=self.show.stage.objects.iter().find(|o|Some(o.id)==self.object&&!o.surface.locked){poses.push((o.id,o.pos,o.rot));}
                    self.transform_drag=Some((origin,poses));
                }
                if let Some((start,poses))=self.transform_drag.clone(){if let Some((_,base,_))=poses.first(){
                    let total=mouse-start;let rotate=self.tool==3;let vertical=ctx.input(|i|i.modifiers.alt);
                    let step=if rotate{15.}else{self.stage_snap};let snap=|v:f32|if step>0.{(v/step).round()*step}else{v};
                    let pj=self.stage_frame.as_ref().map(|f|f.projection);
                    let displacement=if rotate{
                        if vertical{v(snap(total.y*0.5),0.,0.)}else{v(0.,snap(total.x*0.5),0.)}
                    }else if vertical{v(0.,snap(-total.y*self.camera.distance*0.93/r.height()),0.)}
                    else if let Some((a,b))=pj.and_then(|p|Some((p.plane((start.x-r.left())/r.width(),(start.y-r.top())/r.height(),base.y)?,p.plane(fx,fy,base.y)?))){
                        v(snap(b.x-a.x),0.,snap(b.z-a.z))
                    }else{V::default()};
                    for (id,pos,rot) in poses{self.transform_selection(id,if rotate{rot+displacement}else{pos+displacement},rotate);}
                }}
            }
        }
        if !ctx.input(|i|i.pointer.primary_down()){self.transform_drag=None;}
        if self.black{painter.text(r.center_top()+vec2(0.,15.),Align2::CENTER_TOP,"BLACKOUT",FontId::monospace(14.),ALERT);}
    }
    pub fn inspector_panel(&mut self,ui:&mut Ui){
        ui.horizontal(|ui|{heading(ui,"Inspector");});ui.add_space(2.);
        ui.horizontal(|ui|{for (i,n) in ["Fixtures","Scenery","Stage"].iter().enumerate(){if pill(ui,n,self.inspector==i).clicked(){self.inspector=i;}}});ui.separator();
        ScrollArea::vertical().id_salt("inspector_content").auto_shrink([false,false]).show(ui,|ui|{match self.inspector{0=>self.fixture_inspector(ui),1=>self.object_inspector(ui),_=>self.stage_inspector(ui)}});
    }
    pub fn fixture_inspector(&mut self,ui:&mut Ui){
        let Some(id)=self.sel.first().copied()else{small(ui,"Select a fixture in the stage or patch a new one.");if primary(ui,"+  Patch fixtures").clicked(){self.patch_dialog()}return};
        let Some(f)=self.show.fixture(id).cloned()else{return};let profile=self.show.profiles[f.profile].clone();
        Frame::new().fill(LIFT).corner_radius(6.).inner_margin(Margin::same(9)).show(ui,|ui|{ui.horizontal(|ui|{
            let (r,_)=ui.allocate_exact_size(vec2(31.,32.),Sense::hover());ui.painter().rect_filled(r,5.,Color32::from_rgb(48,36,70));icon(ui.painter(),r.center(),21.,"Fixture",VIOLET);
            ui.vertical(|ui|{ui.label(RichText::new(if self.sel.len()==1{f.name.clone()}else{format!("{} fixtures selected",self.sel.len())}).size(15.).strong());small(ui,format!("U{} · {:03}     {}",f.universe,f.address,profile.kind));});
        });});
        ui.add_space(7.);cap(ui,"PROGRAMMER");let old=self.base(id);let mut p=old;
        let intensity=pct(ui,"Intensity",&mut p.dim);if intensity{self.edit_lamps(|l|l.dim=p.dim)}
        ui.horizontal(|ui|{ui.label("Color");ui.with_layout(Layout::right_to_left(Align::Center),|ui|{if ui.color_edit_button_srgb(&mut p.rgb).changed(){self.edit_lamps(|l|l.rgb=p.rgb);}ui.label(RichText::new(format!("#{:02X}{:02X}{:02X}",p.rgb[0],p.rgb[1],p.rgb[2])).monospace().size(11.).color(MUTED));});});
        ui.horizontal(|ui|{for c in [[232,240,251],[255,170,87],[241,93,127],[166,103,250],[77,147,255],[77,223,221],[132,225,131]]{let (r,res)=ui.allocate_exact_size(vec2(21.,18.),Sense::click());ui.painter().rect_filled(r,4.,color(c));if res.clicked(){self.edit_lamps(|p|p.rgb=c)}}});
        ui.separator();
        let moves=profile.channels.iter().any(|c|c=="pan"||c=="tilt");
        CollapsingHeader::new("Position").default_open(moves).show(ui,|ui|{
            if !moves{small(ui,"This model has no pan or tilt. Use the Move tool to place it.");return}
            let others:Vec<(f32,f32)>=self.sel.iter().filter(|o|**o!=id).filter(|o|self.show.fixture(**o).is_some_and(|x|x.profile==f.profile)).map(|o|{let b=self.base(*o);(b.pan,b.tilt)}).collect();
            let edit=crate::position_pad::position_pad(ui,p.pan,p.tilt,profile.pan,profile.tilt,&others);
            if edit.changed(){self.edit_position(edit);}
        });
        CollapsingHeader::new("Beam & effects").default_open(true).show(ui,|ui|self.beam_controls(ui,&profile,&mut p));
        let extras:Vec<_>=profile.channels.iter().enumerate().filter(|(_,a)|!matches!(a.as_str(),"red"|"green"|"blue"|"white"|"amber"|"uv"|"cyan"|"magenta"|"yellow"|"dimmer"|"pan"|"tilt"|"panFine"|"tiltFine"|"zoom"|"strobe"|"gobo"|"goboRotation"|"prism"|"prismRotation"|"focus"|"frost"|"colorWheel")).collect();
        if !extras.is_empty(){ui.collapsing("Additional channels",|ui|{
            for (i,attr) in extras{let home=profile.defaults.get(i).copied().unwrap_or(0);let label=profile.labels.get(i).unwrap_or(attr);
                let mut value=f.channels.get(&i).copied().unwrap_or(home);
                ui.push_id(i,|ui|if ui.add(Slider::new(&mut value,0..=255).text(label)).changed(){
                    for lamp in self.show.fixtures.iter_mut().filter(|lamp|self.sel.contains(&lamp.id)&&lamp.profile==f.profile){
                        if value==home{lamp.channels.remove(&i);}else{lamp.channels.insert(i,value);}
                    }
                });
            }
        });}
        self.effects(ui,id);ui.separator();cap(ui,"TRANSFORM");
        if let Some(f)=self.show.fixtures.iter_mut().find(|f|f.id==id){vector_fields(ui,"Position",&mut f.pos," m",0.05);ui.collapsing("Mount rotation",|ui|{vector_fields(ui,"Rotation",&mut f.rot,"°",1.);ui.checkbox(&mut f.invert_pan,"Invert pan");ui.checkbox(&mut f.invert_tilt,"Invert tilt");});}
        ui.separator();ui.horizontal(|ui|{if ui.button("Fixture list").clicked(){self.tab=1}if ui.button("+ Patch").clicked(){self.patch_dialog()}});
    }
    fn beam_controls(&mut self,ui:&mut Ui,profile:&Profile,p:&mut Program){
        use crate::optics::{self as op,GOBOS};
        let has=|a:&str|profile.channels.iter().any(|c|c==a);
        let o=op::optics(profile,p);let kind=op::kind(profile);
        small(ui,format!("{} · {:.1}° beam",match kind{op::Kind::Beam=>"Beam",op::Kind::Moving=>"Moving head",op::Kind::ParCan=>"Conventional",op::Kind::Par=>"PAR / wash"},op::spread(kind,&o).to_degrees()));
        if has("zoom")&&pct(ui,"Zoom",&mut p.zoom){let z=p.zoom;self.edit_lamps(|l|l.zoom=z)}
        if pct(ui,"Strobe",&mut p.strobe){let s=p.strobe;self.edit_lamps(|l|l.strobe=s)}
        if !profile.wheel.is_empty(){ui.label("Color wheel");ui.horizontal_wrapped(|ui|for (value,c) in profile.wheel.clone(){
            let (r,res)=ui.allocate_exact_size(vec2(20.,18.),Sense::click());ui.painter().rect_filled(r,4.,Color32::from_rgb(c[0],c[1],c[2]));
            if p.rgb==c{ui.painter().rect_stroke(r,4.,Stroke::new(2_f32,Color32::WHITE),StrokeKind::Outside);}
            if res.on_hover_text(format!("DMX {value}")).clicked(){p.rgb=c;self.edit_lamps(|l|l.rgb=c)}});}
        // The profile's own gobo wheel, or the generic layout (open below 8, then slots of 16).
        let generic=Profile{gobos:vec![],..profile.clone()};
        let slots:Vec<(u8,Option<usize>,bool,bool)>=if !profile.gobos.is_empty(){profile.gobos.iter().map(|g|(((g.from as u16+g.to as u16)/2) as u8,op::gobo_index(&g.gobo).filter(|i|*i!=0),g.shake,g.gobo=="scroll")).collect()}
            else{std::iter::once((0u8,None,false,false)).chain((0..13u16).map(|i|{let value=(16+16*i) as u8;(value,op::optics(&generic,&Program{gobo:value,..*p}).gobo,false,false)})).collect()};
        if !has("gobo")&&!has("prism"){small(ui,"No gobo wheel or prism on this model. Patch a spot or beam model for gobo and prism effects.");}
        if has("gobo"){ui.label("Gobo");
        ui.horizontal_wrapped(|ui|{ui.spacing_mut().item_spacing=vec2(4.,4.);
            for (value,shape,shake,scroll) in slots{
                let (r,res)=ui.allocate_exact_size(vec2(30.,30.),Sense::click());
                let selected=if profile.gobos.is_empty(){if shape.is_none(){p.gobo<8}else{o.gobo==shape}}else{profile.gobos.iter().any(|g|(g.from..=g.to).contains(&p.gobo)&&((g.from as u16+g.to as u16)/2) as u8==value)};
                let paint=ui.painter();paint.rect_filled(r,5.,if selected{Color32::from_rgb(76,52,120)}else{Color32::from_rgb(30,32,42)});
                let g=shape.unwrap_or(0);
                if !scroll {
                    let custom=op::slot_image(profile,value);
                    let key=Id::new(("gobo icon",g,custom.map(|c|c.key())));
                    let texture=ui.ctx().data(|d|d.get_temp::<TextureHandle>(key)).unwrap_or_else(||{
                        let samples=if let Some(mask)=custom.and_then(|c|c.mask()) {
                            (0..48*48).map(|i|mask.sample(((i%48) as f32+0.5)/48.,((i/48) as f32+0.5)/48.)).collect()
                        }else{op::preview(g,48)};
                        let pixels=samples.into_iter().map(|a|Color32::from_white_alpha((255.*a) as u8)).collect();
                        let t=ui.ctx().load_texture(format!("Gobo {g}"),ColorImage{size:[48,48],pixels},TextureOptions::LINEAR);
                        ui.ctx().data_mut(|d|d.insert_temp(key,t.clone()));t
                    });
                    paint.image(texture.id(),r.shrink(4.),Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),Color32::WHITE);
                }
                else{paint.text(r.center(),Align2::CENTER_CENTER,"↻",FontId::proportional(15.),TEAL);}
                if shake{paint.text(r.right_bottom()-vec2(3.,1.),Align2::RIGHT_BOTTOM,"~",FontId::proportional(12.),TEAL);}
                if selected{paint.rect_stroke(r,5.,Stroke::new(1.5_f32,VIOLET),StrokeKind::Inside);}
                let name=if scroll{"Scroll through all".to_string()}else{format!("{}{}",GOBOS[g].1,if shake{" · shake"}else{""})};
                if res.on_hover_text(format!("{name} · DMX {value}")).clicked(){p.gobo=value;self.edit_lamps(|l|l.gobo=value)}
            }});}
        if has("goboRotation"){let mut speed=if p.gobo_rot<10{0.}else{(p.gobo_rot as f32-128.)/127.};
            let shown=if speed.abs()<0.01{"Stopped".into()}else{format!("{}{:.0}%",if speed<0.{"◀ "}else{"▶ "},speed.abs()*100.)};
            if level(ui,"Gobo rotation",&mut speed,-1.0..=1.,shown){
                let byte=if speed.abs()<0.01{0}else{(128.+speed*127.).round().clamp(10.,255.) as u8};p.gobo_rot=byte;self.edit_lamps(|l|l.gobo_rot=byte)}}
        let mut prism_on=o.prism;
        if has("prism"){
            let on_value=profile.prism_on.first().map_or(128,|r|((r[0] as u16+r[1] as u16)/2) as u8);
            if ui.checkbox(&mut prism_on,"Prism").changed(){
                let v=if prism_on{on_value}else{0};
                p.prism=v;self.edit_lamps(|l|l.prism=v)
            }
            if prism_on{
                small(ui,"Prism layout · 3D preview");
                let mut rays=o.prism_rays;
                let shown=rays.to_string();
                if level(ui,"Beam count",&mut rays,2..=16,shown){self.edit_lamps(|l|l.prism_rays=Some(rays))}
                let mut spread=o.prism_spread.to_degrees();
                let shown=format!("{spread:.1}°");
                if level(ui,"Beam separation",&mut spread,0.5..=30.,shown){self.edit_lamps(|l|l.prism_spread=Some(spread))}
                let mut locked=o.prism_angle.is_some();
                let mut angle=o.prism_angle.unwrap_or_else(||self.sel.first().and_then(|id|self.phases.get(id)).map_or(0.,|phase|phase.prism)).to_degrees();
                if ui.checkbox(&mut locked,"Lock prism angle").changed(){
                    p.prism_angle=locked.then_some(angle);self.edit_lamps(|l|l.prism_angle=p.prism_angle);
                }
                let shown=format!("{angle:.0}°");
                if locked&&level(ui,"Prism angle",&mut angle,0.0..=359.,shown){self.edit_lamps(|l|l.prism_angle=Some(angle))}
            }
        }
        if has("prismRotation")&&(!prism_on||p.prism_angle.is_none()){let mut speed=p.prism_rot as f32/255.;
            let shown=if speed<10./255.{"Slow drift".into()}else{format!("{:.0}%",speed*100.)};
            if level(ui,"Prism rotation",&mut speed,0.0..=1.,shown){let byte=(speed*255.).round() as u8;p.prism_rot=byte;self.edit_lamps(|l|l.prism_rot=byte)}}
        for (n,attr) in [("Frost","frost"),("Focus","focus")]{let mut val=if attr=="frost"{p.frost}else{p.focus};
            if has(attr)&&{let shown=val.to_string();level(ui,n,&mut val,0..=255,shown)}{if attr=="frost"{p.frost=val}else{p.focus=val}self.edit_lamps(|l|if attr=="frost"{l.frost=val}else{l.focus=val})}}
        for (n,attr) in [("White","white"),("Amber","amber"),("UV","uv")]{if !has(attr){continue}let mut val=match attr{"white"=>p.white,"amber"=>p.amber,_=>p.uv};
            if {let shown=val.to_string();level(ui,n,&mut val,0..=255,shown)}{self.edit_lamps(|l|match attr{"white"=>l.white=val,"amber"=>l.amber=val,_=>l.uv=val})}}
    }
    pub fn effects(&mut self,ui:&mut Ui,id:u32){
        let old=self.base(id);let mut p=old;
        ui.horizontal(|ui|{ui.label("Effect");ComboBox::from_id_salt(ui.id().with("fx")).selected_text(FX[p.fx.min(FX.len()-1)]).width(124.).show_ui(ui,|ui|for (i,n) in FX.iter().enumerate(){if ui.selectable_label(i==p.fx,*n).clicked(){self.edit_lamps(|l|l.set_fx(i));p.set_fx(i)}});});
        if p.fx!=0{ui.horizontal(|ui|{small(ui,"Cycle");ComboBox::from_id_salt(ui.id().with("cycle")).selected_text(format!("{} beats",p.beats)).show_ui(ui,|ui|for b in [0.25,0.5,1.,2.,4.,8.,16.]{if ui.selectable_label(b==p.beats,format!("{b} beats")).clicked(){self.edit_lamps(|p|p.beats=b)}});});
            if pct(ui,"Size",&mut p.size){self.edit_lamps(|l|l.size=p.size)}if pct(ui,"Spread",&mut p.spread){self.edit_lamps(|l|l.spread=p.spread)}}
        let mut enabled=p.tilt_saw.is_some();
        if ui.checkbox(&mut enabled,"Tilt saw").changed(){self.edit_lamps(|l|l.tilt_saw=enabled.then_some(l.tilt_saw.unwrap_or(TiltSaw{beats:4.,size:0.35,phase:0.})));}
        if let Some(mut saw)=self.base(id).tilt_saw{
            if ui.add(DragValue::new(&mut saw.beats).range(0.0625..=64.).suffix(" beats / sweep")).changed(){self.edit_lamps(|l|if let Some(s)=&mut l.tilt_saw{s.beats=saw.beats});}
            if pct(ui,"Tilt travel",&mut saw.size){self.edit_lamps(|l|if let Some(s)=&mut l.tilt_saw{s.size=saw.size});}
            if pct(ui,"Phase offset",&mut saw.phase){self.edit_lamps(|l|if let Some(s)=&mut l.tilt_saw{s.phase=saw.phase});}
        }
    }
    fn object_inspector(&mut self,ui:&mut Ui){ui.horizontal(|ui|{if primary(ui,"+  Add object").clicked(){self.show_objects=true}if ui.button("Build venue…").clicked(){self.hall_open=true}});ui.add_space(4.);
        let cur=self.object;ComboBox::from_id_salt("object_list").width(ui.available_width()-12.).selected_text(self.show.stage.objects.iter().find(|o|Some(o.id)==cur).map(|o|o.name.as_str()).unwrap_or("Select scenery")).show_ui(ui,|ui|for o in &self.show.stage.objects{ui.selectable_value(&mut self.object,Some(o.id),&o.name);});
        if let Some(id)=self.object{self.surface_controls(ui,id);}
        if let Some(o)=self.show.stage.objects.iter_mut().find(|o|Some(o.id)==self.object){
            ui.add_space(6.);ui.text_edit_singleline(&mut o.name);small(ui,&o.kind);ui.separator();
            ui.add_enabled_ui(!o.surface.locked,|ui|{vector_fields(ui,"Position",&mut o.pos," m",0.05);ui.add_enabled_ui(o.surface.led.is_none(),|ui|vector_fields(ui,"Dimensions",&mut o.size," m",0.05));o.size=v(o.size.x.max(0.01),o.size.y.max(0.01),o.size.z.max(0.01));vector_fields(ui,"Rotation",&mut o.rot,"°",1.);});ui.horizontal(|ui|{ui.label("Material");ui.color_edit_button_srgb(&mut o.color);});
            let mut clone=o.clone();ui.separator();if ui.button("Duplicate object").clicked()&&self.show.stage.objects.len()<300{clone.id=self.show.id();clone.pos.x+=0.5;clone.name+=" copy";self.object=Some(clone.id);self.show.stage.objects.push(clone)}
            if ui.button("Remove object").clicked(){self.show.stage.objects.retain(|o|Some(o.id)!=self.object);self.object=None}
        }else{let cols=if ui.available_width()>245.{3}else{2};let w=(ui.available_width()-(cols-1) as f32*5.)/cols as f32;
            ui.spacing_mut().item_spacing=vec2(5.,5.);for (row,items) in OBJECTS.chunks(cols).enumerate(){ui.horizontal(|ui|for (col,(name,_)) in items.iter().enumerate(){if ui.add_sized(vec2(w,36.),Button::new(*name).wrap()).clicked(){
                if let Some(id)=self.show.add_object(row*cols+col){self.select(id,false)}else{self.notify("The scenery limit is 300 objects.",true)}
            }});}
        }
    }
    fn stage_inspector(&mut self,ui:&mut Ui){ui.label("Show name");ui.text_edit_singleline(&mut self.show.name);ui.separator();cap(ui,"STAGE DIMENSIONS");
        let s=&mut self.show.stage;for (n,p,lo,hi) in [("Width",&mut s.width,2.,60.),("Depth",&mut s.depth,2.,40.),("Deck height",&mut s.height,0.,3.),("Rig height",&mut s.rig,2.,20.)]{field(ui,n,p,lo..=hi," m");}
        ui.checkbox(&mut s.platform,"Show platform");ui.checkbox(&mut s.backdrop,"Backdrop");ui.separator();pct(ui,"Atmospheric haze",&mut s.haze);
        ui.separator();if ui.button("Build a venue…").clicked(){self.hall_open=true}if ui.button("Export client stage…").clicked(){self.ask_file(FileAction::Client)}if ui.button("Export stage image…").clicked(){self.ask_file(FileAction::View)}if ui.button("Equipment report…").clicked(){self.ask_file(FileAction::Report)}
    }
    pub fn patch_dialog(&mut self){self.show_patch=true;if let Some(a)=self.show.free_address(self.patch_u,self.patch_profile,self.patch_n){self.patch_a=a;}}
}
pub fn vector_fields(ui:&mut Ui,name:&str,p:&mut V,suffix:&str,speed:f64){ui.label(RichText::new(name).size(12.).color(MUTED));ui.horizontal(|ui|{ui.spacing_mut().item_spacing.x=3.;let w=((ui.available_width()-8.)/3.).clamp(45.,100.);
    for (n,a) in [("X ",&mut p.x),("Y ",&mut p.y),("Z ",&mut p.z)]{ui.add_sized(vec2(w,23.),DragValue::new(a).prefix(n).suffix(suffix).speed(speed).range(-500.0..=500.).max_decimals(2));}});}

