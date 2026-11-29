use crate::model::{v, Object, Show, Stage, V};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Artwork {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<[u8; 3]>,
}

impl Artwork {
    pub fn load(path: &Path) -> Result<Self, String> {
        let img = image::ImageReader::open(path).map_err(|e| e.to_string())?
            .with_guessed_format().map_err(|e| e.to_string())?
            .decode().map_err(|e| e.to_string())?.thumbnail(1024, 1024).into_rgb8();
        Ok(Self { width: img.width() as usize, height: img.height() as usize, rgb: img.pixels().map(|p| p.0).collect() })
    }
    pub fn at(&self, x: f32, y: f32) -> [u8; 3] {
        let ix = ((x.clamp(0., 1.) * self.width as f32) as usize).min(self.width - 1);
        let iy = ((y.clamp(0., 1.) * self.height as f32) as usize).min(self.height - 1);
        self.rgb[iy * self.width + ix]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content { #[default] Animated, Solid, Image, Off }

pub const CABINETS:[(&str,V);5]=[("500 × 500",v(0.5,0.5,0.08)),("500 × 1000",v(0.5,1.,0.08)),("960 × 960",v(0.96,0.96,0.12)),("640 × 480",v(0.64,0.48,0.09)),("600 × 337.5",v(0.6,0.3375,0.07))];
pub const PITCHES:[f32;9]=[1.9,2.6,2.9,3.9,4.8,5.9,6.6,8.,10.];
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
pub struct LedGrid{pub module:usize,pub cols:u16,pub rows:u16,pub pitch:f32}
impl Default for LedGrid{fn default()->Self{Self{module:0,cols:8,rows:4,pitch:3.9}}}
impl LedGrid {
    pub fn size(self)->V{let m=CABINETS[self.module].1;v(m.x*self.cols as f32,m.y*self.rows as f32,m.z)}
    pub fn resolution(self)->[u32;2]{let size=self.size();[size.x,size.y].map(|n|(n*1000./self.pitch).round() as u32)}
    pub fn valid(self)->bool{self.module<CABINETS.len()&&(1..=80).contains(&self.cols)&&(1..=40).contains(&self.rows)&&PITCHES.contains(&self.pitch)}
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Finish {
    pub content: Content,
    pub brightness: f32,
    pub locked: bool,
    pub doorway: bool,
    pub rails:usize, pub handrail:bool, pub round:bool,
    pub audience:u16, pub modules:u8, pub splay:f32,
    #[serde(skip_serializing_if="Option::is_none")]pub led:Option<LedGrid>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub artwork: Option<Arc<Artwork>>,
}
impl Default for Finish {
    fn default() -> Self { Self { content: Content::Animated, brightness: 1., locked: false, doorway: false, rails:4, handrail:false, round:false, audience:36, modules:5, splay:0., led:None, artwork: None } }
}
impl Finish {
    pub fn valid(&self) -> bool {
        (0.0..=1.0).contains(&self.brightness) && (2..=4).contains(&self.rails) && (1..=5000).contains(&self.audience) && (1..=24).contains(&self.modules) && (0.0..=10.0).contains(&self.splay) && self.led.is_none_or(|g|g.valid()) && self.artwork.as_ref().is_none_or(|a| {
            a.width > 0 && a.height > 0 && a.width <= 1024 && a.height <= 1024 && a.width * a.height == a.rgb.len()
        })
    }
}

pub fn place(id: u32, kind: &str, mut size: V, s: &Stage, count: usize) -> Object {
    let n = count as f32;
    let side = if count % 2 == 0 { -1. } else { 1. };
    let pair = (count / 2) as f32;
    let (width, depth, deck) = (s.width, s.depth, s.height);
    let upstage = 1. - depth / 2.;
    let pos = match kind {
        "Truss" => v(-width / 2. + (n + 0.5) * size.x, s.rig, upstage),
        "Corner" => v(-(width + size.x) / 2. + n * 0.6, s.rig, upstage),
        "Tower" => v(side * (width / 2. + 0.5), size.y / 2., upstage + pair * 2.),
        "Truss ring" => v(n * (size.x + 1.), s.rig, 0.),
        "LED wall" => v(4.5 * n, deck + 1.6 + size.y / 2., 0.2 - depth / 2.),
        "LED floor" => v(0., size.y / 2., depth / 2. + size.z / 2. + 1.),
        "Case" => v(side * (width / 2. - 1. - pair * 1.4), deck + size.y / 2., 1.2 - depth / 2.),
        "Riser" => v(n * 2.5, deck + size.y / 2., -1.),
        "Speaker" | "Speaker on stand" | "Wedge monitor" | "Line array" | "Single subwoofer" | "Double subwoofer" =>
            v(side * (width / 2. + 0.6), size.y / 2., depth / 2. - 0.4 + pair * (size.z + 0.2)),
        "Booth" => v(0., deck + size.y / 2., 0.5),
        "Audience" => v(0., size.y / 2., (depth + size.z) / 2. + 1.5),
        "Scaffold" => v(side * ((width + size.x) / 2. + 1. + pair * (size.x + 1.)), size.y / 2., 0.),
        "Hoist" => v(side * (width / 2. + 1.6), size.y / 2., upstage + pair * 3.),
        "Barrier" => v(0., size.y / 2., depth / 2. + 1.5 + n * 0.8),
        "Platform" => { size.y = deck.max(0.01); v(side * (width / 2. + 3. + pair * 6.), size.y / 2., 0.) }
        "Runway" => { size.y = deck.max(0.01); v(0., size.y / 2., depth / 2. + 4.) }
        "Round stage" => v(n * (size.x + 1.), size.y / 2., (depth + size.z) / 2. + 1.),
        "Floor plan" => v(0., 0.006, depth / 2.),
        "Pool" => v(side * (width / 2. + 8.), -0.7, depth / 2. + 6.),
        "Garden" => v(0., 0.015, depth / 2. + 8.),
        "Stairs" => { size.y = deck.max(0.2); size.z = step_count(size.y) as f32 * 0.28; v(side * (width / 2. - 1.2), size.y / 2., (depth + size.z) / 2.) }
        "Pillar" => v(side * (width / 2. + 2. + pair * 4.), size.y / 2., depth / 2. + 2.),
        "Wall" => { size.x = width + 8.; v(0., 2., -depth / 2. - 1. - n * 0.5) }
        "Roof" => { size.x = width + 10.; size.z = depth + 16.; v(0., (s.rig + 1.5).max(5.) + 0.15, depth / 2.) }
        "Floor" => v(0., 0.01, depth / 2. + 5.),
        "Drape" => { size.x = width; v(0., deck + 2., 0.15 - depth / 2. + n * 0.3) }
        "Mirror ball" => v(n * 1.5 - if count == 0 { 0. } else { 0.75 }, (s.rig - 1.).max(2.5), depth / 2. + 3.),
        "Dance floor" => v(0., 0.025, depth / 2. + 4. + 6.5 * n),
        _ => v(n * (size.x + 1.), size.y / 2., (depth + size.z) / 2. + 2.),
    };
    let color = match kind {
        "Truss" | "Tower" | "Truss ring" | "Corner" => [150, 160, 180],
        "LED wall" | "LED floor" => [130, 72, 231],
        "Wall" | "Roof" | "Floor plan" | "Dance floor" => [180, 185, 198],
        "Garden" => [52, 101, 76], "Pool" => [45, 113, 160], _ => [64, 70, 86],
    };
    Object { id, kind: kind.into(), name: kind.into(), pos, size, rot: V::default(), color, triangles: Arc::default(), surface: Finish::default() }
}

pub fn step_count(height: f32) -> usize { ((height / 0.18 - 0.001).ceil() as usize).clamp(1, 150) }

impl Show {
    pub fn add_hall(&mut self, width: f32, depth: f32, height: f32) -> Result<u32, String> {
        if self.stage.objects.len() + 5 > 300 { return Err("The hall needs five free scenery slots.".into()); }
        if !(4.0..=120.).contains(&width) || !(4.0..=120.).contains(&depth) || !(2.2..=25.).contains(&height) {
            return Err("Choose a hall 4–120 m wide and deep, and 2.2–25 m high.".into());
        }
        let rear = -self.stage.depth / 2. - 1.125;
        let mid = rear + depth / 2.;
        let first = self.next_id;
        for (name, pos, size, yaw) in [
            ("Rear wall", v(0., height/2., rear), v(width+0.25,height,0.25), 0.),
            ("Entrance wall", v(0., height/2., rear+depth), v(width+0.25,height,0.25), 0.),
            ("Left wall", v(-width/2.,height/2.,mid), v(depth,height,0.25), 90.),
            ("Right wall", v(width/2.,height/2.,mid), v(depth,height,0.25), 90.),
            ("Hall ceiling", v(0.,height+0.15,mid), v(width+0.25,0.3,depth+0.25), 0.),
        ] {
            let id = self.id();
            let mut obj = place(id, if name == "Hall ceiling" { "Roof" } else { "Wall" }, size, &self.stage, 0);
            obj.name = name.into(); obj.pos = pos; obj.size = size; obj.rot.y = yaw;
            obj.surface.doorway = name == "Entrance wall";
            self.stage.objects.push(obj);
        }
        Ok(first)
    }
}

use crate::{desk::{Desk, FileAction}, style::{primary, small}};
use eframe::egui::{self, RichText, ScrollArea, Window};

impl Desk {
    pub fn stage_dialogs(&mut self, ctx: &egui::Context) {
        if self.hall_open {
            let mut open=true;
            Window::new("Build a venue").open(&mut open).collapsible(false).show(ctx, |ui| {
                for (label, i, range) in [("Width",0,4.0..=120.),("Depth",1,4.0..=120.),("Ceiling height",2,2.2..=25.)] {
                    ui.horizontal(|ui| {ui.label(label);ui.add(egui::DragValue::new(&mut self.hall[i]).range(range).suffix(" m").speed(0.1));});
                }
                if primary(ui,"Add walls and ceiling").clicked() {
                    match self.show.add_hall(self.hall[0],self.hall[1],self.hall[2]) {
                        Ok(id)=>{self.select(id,false);self.hall_open=false;self.cutaway=true;self.notify("Venue added. Use View to show the walls and roof.",false);}
                        Err(e)=>self.notify(e,true),
                    }
                }
            });
            self.hall_open &= open;
        }
        if !self.library_open {return}
        let mut open=true;
        Window::new("Fixture library").open(&mut open).default_size([860.,560.]).min_width(640.).max_height((ctx.screen_rect().height()-60.).clamp(420.,680.)).show(ctx,|ui|{
            let Some(library)=&self.library else{return};
            ui.horizontal(|ui|{ui.label(RichText::new("Fixture library").strong().size(16.));
                small(ui,format!("{} fixtures · {} brands · works offline",library.entries.len(),library.brands));});
            ui.horizontal(|ui|{
                ui.add(egui::TextEdit::singleline(&mut self.library_query).desired_width((ui.available_width()-150.).max(200.)).hint_text("Brand or model: shehds beam, uking par, betopper, chauvet…"));
                ui.label("Channels").on_hover_text("Only fixtures with a mode of exactly this many channels (any = no filter)");
                ui.add(egui::DragValue::new(&mut self.library_channels).range(0..=96).custom_formatter(|n,_|if n==0.{"any".into()}else{format!("{n}")}));
            });
            ui.horizontal_wrapped(|ui|{
                if ui.selectable_label(self.library_kind.is_none(),"All").clicked(){self.library_kind=None;}
                for (id,label) in crate::catalog::TYPES{let on=self.library_kind==Some(id);
                    if ui.selectable_label(on,label).clicked(){self.library_kind=if on{None}else{Some(id)};}}
            });
            let channels=(self.library_channels>0).then_some(self.library_channels as usize);
            let hits=library.search(&self.library_query,self.library_kind,channels);
            let mut chosen=None;let mut use_mode=None;
            ui.separator();
            let body_h=((ctx.screen_rect().height()-60.).clamp(420.,680.)-250.).max(170.);
            ui.horizontal_top(|ui|{
                ui.vertical(|ui|{ui.set_width(330.);
                    small(ui,if hits.len()>300{format!("Showing 300 of {} matches — type more to narrow it down",hits.len())}else{format!("{} matches",hits.len())});
                    let shown=&hits[..hits.len().min(300)];
                    ScrollArea::vertical().id_salt("library_results").max_height(body_h).auto_shrink([false,false]).show_rows(ui,34.,shown.len(),|ui,range|{
                        for row in range{let i=shown[row];let e=&library.entries[i];
                            let modes=e.modes.iter().map(|n|n.to_string()).collect::<Vec<_>>().join(" / ");
                            let text=format!("{} {}\n{} · {} · {} ch",e.brand,e.model,crate::catalog::type_label(&e.kind),crate::catalog::source_label(&e.src),modes);
                            if ui.add_sized([320.,32.],egui::SelectableLabel::new(self.library_pick==Some(i),RichText::new(text).size(12.))).clicked(){chosen=Some(i)}
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui|{
                    match self.library_pick.and_then(|i|library.entries.get(i)){
                        None=>{ui.label(RichText::new("How to find your fixture").strong());
                            ui.label("1. Search for the brand or model written on its label or manual.");
                            ui.label("2. Don't know the brand? Set Channels to the count in the manual (for example 9CH or d-009): every similar fixture appears.");
                            ui.label("3. Compare the channel list with the manual and use the mode that matches.");}
                        Some(e)=>{
                            ui.label(RichText::new(format!("{} {}",e.brand,e.model)).strong().size(15.));
                            small(ui,format!("{} · {}",crate::catalog::type_label(&e.kind),crate::catalog::source_label(&e.src)));
                            ui.label("Pick the same mode your fixture is set to (the channel count on its display).");
                            let text=ui.visuals().text_color();
                            ScrollArea::vertical().id_salt("library_modes").max_height(body_h-60.).auto_shrink([false,false]).show(ui,|ui|for (k,p) in self.library_modes.iter().enumerate(){
                                let matched=channels==Some(p.channels.len());let open_mode=self.library_mode==Some(k);
                                let title=RichText::new(format!("{:>3} ch   {}",p.channels.len(),p.name)).color(if matched{egui::Color32::from_rgb(120,200,255)}else{text});
                                if ui.selectable_label(open_mode,title).clicked(){self.library_mode=if open_mode{None}else{Some(k)};}
                                if open_mode{ui.indent(("mode",k),|ui|{
                                    for (n,attr) in p.channels.iter().enumerate(){let label=p.labels.get(n).filter(|l|*l!=attr).cloned().unwrap_or_else(||friendly(attr).to_string());
                                        ui.label(RichText::new(format!("{:>2}. {label}",n+1)).size(12.));}
                                    if primary(ui,"Use this mode").clicked(){use_mode=Some(k)}
                                });}
                            });
                        }
                    }
                });
            });
            ui.separator();
            let sources=library.sources.join(" · ");
            ui.horizontal(|ui|{
                if ui.button("Import file (.gdtf, .qxf, OFL .json)…").on_hover_text("Fixture files from the manufacturer's site (GDTF) or QLC+").clicked(){self.ask_file(FileAction::Import);}
                small(ui,format!("Data: {sources}"));
            });
            if let Some(i)=chosen{self.library_pick=Some(i);self.library_mode=None;
                let library=self.library.as_ref().unwrap();
                match library.modes(i){Ok(m)=>{self.library_mode=channels.and_then(|n|m.iter().position(|p|p.channels.len()==n));self.library_modes=m},Err(e)=>{self.library_modes.clear();self.notify(e,true);}}}
            if let Some(i)=use_mode{let p=self.library_modes[i].clone();self.patch_name=p.kind.clone();
                self.patch_profile=if let Some(k)=self.show.profiles.iter().position(|existing|existing==&p){k}else{self.show.profiles.push(p.clone());self.show.profiles.len()-1};
                self.notify(format!("Added to your profiles: {}",p.name),false);
                self.library_open=false;self.patch_dialog();
            }
        });
        self.library_open &= open;
    }

    pub fn surface_controls(&mut self,ui:&mut egui::Ui,id:u32) {
        let Some(obj)=self.show.stage.objects.iter_mut().find(|o|o.id==id) else{return};
        ui.checkbox(&mut obj.surface.locked,"Lock position and size");
        if obj.kind=="Wall"{ui.checkbox(&mut obj.surface.doorway,"Entrance opening");}
        if obj.kind=="Audience"{ui.add(egui::DragValue::new(&mut obj.surface.audience).range(1..=5000).suffix(" people"));}
        if obj.kind=="Line array"{ui.horizontal_wrapped(|ui|{
            ui.add(egui::DragValue::new(&mut obj.surface.modules).range(1..=24).suffix(" cabinets"));
            ui.add(egui::DragValue::new(&mut obj.surface.splay).range(0.0..=10.0).suffix("° splay"));
        });}
        let screen=matches!(obj.kind.as_str(),"LED wall"|"LED floor");
        if matches!(obj.kind.as_str(),"Pool"|"Pillar"){ui.checkbox(&mut obj.surface.round,"Round footprint");}
        if obj.kind=="Stairs"{ui.checkbox(&mut obj.surface.handrail,"Handrails");}
        if matches!(obj.kind.as_str(),"Truss"|"Tower"|"Truss ring"|"Corner"){
            ui.add_enabled_ui(!obj.surface.locked,|ui|ui.collapsing("Truss construction",|ui|{
                ui.horizontal_wrapped(|ui|for(n,description)in [(4,"Square"),(3,"Triangular"),(2,"Ladder")]{ui.selectable_value(&mut obj.surface.rails,n,description);});
                ui.horizontal_wrapped(|ui|{ui.label("Section");for section in [0.22,0.29,0.4]{if ui.button(format!("{} cm",(section*100.) as u32)).clicked(){
                    match obj.kind.as_str(){"Truss"=>{obj.size.y=section;obj.size.z=section},"Tower"=>{obj.size.x=section;obj.size.z=section},"Corner"=>obj.size=v(section,section,section),_=>obj.size.y=section}
                }}});
                if obj.kind=="Truss"{ui.horizontal_wrapped(|ui|{ui.label("Length");for n in 1..=8{let length=n as f32*0.5;if ui.small_button(format!("{length} m")).clicked(){obj.size.x=length;}}});}
            }));
        }
        if screen {
            ui.add_enabled_ui(!obj.surface.locked,|ui|{
                let previous_size=obj.surface.led.map(LedGrid::size);
                let mut on=obj.surface.led.is_some();
                if ui.checkbox(&mut on,"Build from LED cabinets").changed(){obj.surface.led=on.then(LedGrid::default);}
                if let Some(g)=&mut obj.surface.led{
                    egui::ComboBox::from_id_salt("led_cabinet").selected_text(CABINETS[g.module].0).show_ui(ui,|ui|for(i,(label,_))in CABINETS.iter().enumerate(){ui.selectable_value(&mut g.module,i,*label);});
                    ui.horizontal_wrapped(|ui|{ui.add(egui::DragValue::new(&mut g.cols).range(1..=80).suffix(" cols"));ui.add(egui::DragValue::new(&mut g.rows).range(1..=40).suffix(" rows"));});
                    egui::ComboBox::from_id_salt("led_pitch").selected_text(format!("{} mm pitch",g.pitch)).show_ui(ui,|ui|for p in PITCHES{ui.selectable_value(&mut g.pitch,p,format!("{p} mm"));});
                    let s=g.size();
                    if previous_size!=Some(s){obj.size=if obj.kind=="LED wall"{s}else{v(s.x,s.z,s.y)};}
                    let [w,h]=g.resolution();small(ui,format!("{} cabinets · {w} × {h} px",g.cols as u32*g.rows as u32));
                }
            });
            egui::ComboBox::from_id_salt("screen_content").selected_text(format!("{:?}",obj.surface.content)).show_ui(ui,|ui|{
                for (mode,label) in [(Content::Animated,"Animated visual"),(Content::Solid,"Solid color"),(Content::Image,"Artwork"),(Content::Off,"Off")]{
                    ui.selectable_value(&mut obj.surface.content,mode,label);
                }
            });
        }
        if screen || obj.kind=="Floor plan" {
            ui.add(egui::Slider::new(&mut obj.surface.brightness,0.0..=1.).text("Brightness"));
            if ui.button(if obj.surface.artwork.is_some(){"Change image…"}else{"Load image…"}).clicked(){self.ask_file(FileAction::Artwork);}
        }
    }

    pub fn transform_selection(&mut self,id:u32,value:V,rotate:bool){
        if let Some(obj)=self.show.stage.objects.iter_mut().find(|o|o.id==id) {
            if !obj.surface.locked{if rotate{obj.rot=value}else{obj.pos=value}}
        }else if let Some(f)=self.show.fixtures.iter_mut().find(|f|f.id==id){if rotate{f.rot=value}else{f.pos=value}}
    }
}

/// Readable names for channel attributes in the library's channel lists.
fn friendly(attr:&str)->&str{match attr{"dimmer"=>"Dimmer","red"=>"Red","green"=>"Green","blue"=>"Blue","white"=>"White","amber"=>"Amber","uv"=>"UV",
    "cyan"=>"Cyan","magenta"=>"Magenta","yellow"=>"Yellow","strobe"=>"Strobe / shutter","pan"=>"Pan","panFine"=>"Pan fine","tilt"=>"Tilt","tiltFine"=>"Tilt fine",
    "ptSpeed"=>"Pan/tilt speed","zoom"=>"Zoom","focus"=>"Focus","colorWheel"=>"Colour wheel","gobo"=>"Gobo wheel","goboRotation"=>"Gobo rotation",
    "prism"=>"Prism","prismRotation"=>"Prism rotation","frost"=>"Frost","output"=>"Effect output","arm"=>"Safety (arm)","other"=>"Other",a=>a}}
