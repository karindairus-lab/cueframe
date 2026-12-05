use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, f32::consts::TAU, ops::{Add, Sub, Mul}, sync::Arc};

#[derive(Clone,Copy,Default,Debug,PartialEq,Serialize,Deserialize)]
pub struct V {pub x:f32,pub y:f32,pub z:f32}
pub const fn v(x:f32,y:f32,z:f32)->V {V{x,y,z}}
impl V {
    pub fn dot(self,b:V)->f32{self.x*b.x+self.y*b.y+self.z*b.z}
    pub fn cross(self,b:V)->V{v(self.y*b.z-self.z*b.y,self.z*b.x-self.x*b.z,self.x*b.y-self.y*b.x)}
    pub fn len(self)->f32{self.dot(self).sqrt()}
    pub fn unit(self)->V{self*(1.0/self.len().max(0.00001))}
    pub fn rotate(self,r:V)->V{
        let (s,c)=r.x.to_radians().sin_cos(); let a=v(self.x,self.y*c-self.z*s,self.y*s+self.z*c);
        let (s,c)=r.z.to_radians().sin_cos(); let a=v(a.x*c-a.y*s,a.x*s+a.y*c,a.z);
        let (s,c)=r.y.to_radians().sin_cos(); v(a.x*c+a.z*s,a.y,-a.x*s+a.z*c)
    }
    pub fn unrotate(self,r:V)->V{
        self.rotate(v(0.,-r.y,0.)).rotate(v(0.,0.,-r.z)).rotate(v(-r.x,0.,0.))
    }
    pub fn finite(self)->bool{self.x.is_finite() && self.y.is_finite() && self.z.is_finite()}
}
impl Add for V{type Output=V;fn add(self,b:V)->V{v(self.x+b.x,self.y+b.y,self.z+b.z)}}
impl Sub for V{type Output=V;fn sub(self,b:V)->V{v(self.x-b.x,self.y-b.y,self.z-b.z)}}
impl Mul<f32> for V{type Output=V;fn mul(self,b:f32)->V{v(self.x*b,self.y*b,self.z*b)}}

pub const FX:&[&str]=&["Static","Circle","Figure eight","Pan sweep","Tilt sweep","Fan","Rainbow","Color wave","Chase","Pulse","Saw","Strobe","Pixel bands","Pixel ripple","Pixel checker","Pixel image"];
pub const KEYS:&str="1234567890qwertyuiopasdfghjklzxcvbnm";
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq)]
pub struct TiltSaw{pub beats:f32,pub size:f32,pub phase:f32}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum PresetKind{#[default] All,Dimmer,Position,Color,Beam}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum MergeMode{#[default] Ltp,Htp,Temp}
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
#[serde(default)]
pub struct Matricks{pub groups:u8,pub blocks:u8,pub wings:u8,pub form:u8,pub phase:f32}
impl Default for Matricks{fn default()->Self{Self{groups:0,blocks:1,wings:1,form:0,phase:0.}}}
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq)]
#[serde(default)]
pub struct Program {
    pub rgb:[u8;3],pub dim:f32,pub pan:f32,pub tilt:f32,pub zoom:f32,pub strobe:f32,pub white:u8,pub amber:u8,pub uv:u8,
    pub gobo:u8,pub prism:u8,pub frost:u8,pub focus:u8,pub gobo_rot:u8,pub prism_rot:u8,pub fx:usize,pub beats:f32,pub size:f32,pub spread:f32,
    pub prism_rays:Option<u8>,pub prism_spread:Option<f32>,pub prism_angle:Option<f32>,
    #[serde(skip_serializing_if="Option::is_none")]pub fx_slot:Option<f32>,
    #[serde(skip_serializing_if="Option::is_none")]pub tilt_saw:Option<TiltSaw>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub preset_pos:Option<u32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub preset_color:Option<u32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub preset_beam:Option<u32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub matricks:Option<Matricks>,
}
impl Default for Program{fn default()->Self{Self{rgb:[255;3],dim:1.,pan:0.,tilt:0.,zoom:0.,strobe:0.,white:0,amber:0,uv:0,gobo:0,prism:0,frost:0,focus:128,gobo_rot:0,prism_rot:0,fx:0,beats:4.,size:0.35,spread:0.25,prism_rays:None,prism_spread:None,prism_angle:None,fx_slot:None,tilt_saw:None,preset_pos:None,preset_color:None,preset_beam:None,matricks:None}}}
impl Program{
    pub fn set_fx(&mut self,fx:usize){self.fx=fx;self.fx_slot=None;self.beats=match fx{1..=5|12..=15=>4.,6|7=>8.,_=>1.};self.size=if (1..=5).contains(&fx){0.35}else{1.};self.spread=if fx==8{1.}else if (1..=5).contains(&fx){0.25}else{0.};}
    pub fn blend(self,b:Self,t:f32)->Self{self.blend_parts(b,t,t,t)}
    pub fn blend_parts(self,b:Self,dim_t:f32,pos_t:f32,col_t:f32)->Self{
        let mix=|a:f32,b:f32,t:f32|a+(b-a)*t;
        let mut p=if dim_t<0.5{self}else{b};
        p.rgb=std::array::from_fn(|i|mix(self.rgb[i] as f32,b.rgb[i] as f32,col_t).round() as u8);
        p.dim=mix(self.dim,b.dim,dim_t);p.pan=mix(self.pan,b.pan,pos_t);p.tilt=mix(self.tilt,b.tilt,pos_t);p.zoom=mix(self.zoom,b.zoom,dim_t);
        p.white=mix(self.white as f32,b.white as f32,col_t) as u8;p.amber=mix(self.amber as f32,b.amber as f32,col_t) as u8;p.uv=mix(self.uv as f32,b.uv as f32,col_t) as u8;p
    }
    pub fn rendered_rgb(self)->[u8;3]{let [r,g,b]=self.rgb.map(f32::from);let (w,a,u)=(self.white as f32,self.amber as f32,self.uv as f32);
        [r+w+a+0.45*u,g+w+0.75*a,b+w+u].map(|x|(x*self.dim).clamp(0.,255.) as u8)}
}
#[derive(Clone,Serialize,Deserialize,Debug,PartialEq)]
pub struct Profile{pub name:String,pub kind:String,pub channels:Vec<String>,pub pan:f32,pub tilt:f32,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub defaults:Vec<u8>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub labels:Vec<String>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub wheel:Vec<(u8,[u8;3])>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub shutter:Vec<ShutterRange>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub gobos:Vec<crate::optics::GoboSlot>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub prism_on:Vec<[u8;2]>,
    /// Imported without a fixture type (GDTF, or QXF/OFL of an unknown type) and with channels the
    /// importer could not identify: those channels could be laser or pyro controls, so the lock holds them.
    #[serde(default,skip_serializing_if="std::ops::Not::not")] pub unverified:bool,
}
#[derive(Clone,Copy,Serialize,Deserialize,Debug,PartialEq)]
#[serde(rename_all="lowercase")]
pub enum ShutterMode { Open, Closed, Strobe }
#[derive(Clone,Copy,Serialize,Deserialize,Debug,PartialEq)]
pub struct ShutterRange { pub from:u8, pub to:u8, pub kind:ShutterMode }
impl Profile{
    /// Effect machines (lasers, fog, haze, confetti, CO2, sparks, flames) fire from the intensity fader instead of emitting a light beam.
    pub fn is_effect(&self)->bool{matches!(self.kind.as_str(),"Laser"|"Fog machine"|"Hazer"|"Confetti"|"CO2 jet"|"Spark machine"|"Flame machine")}
    /// Pyro and laser machines (flame, CO2, spark, confetti, laser), which the pyro lock holds at zero.
    /// The bundled library, GDTF/QXF imports and CSV patches do not always set an effect kind, so the
    /// kind (any case), the profile name, channel labels and the safety-arm / laser-mode channels all
    /// count. It errs toward locking: a light whose name says "laser" or "spark" is locked too.
    pub fn is_pyro(&self)->bool{
        self.channels.iter().any(|c|c=="arm"||c=="laserMode")
            ||hazard_text(&self.kind)||hazard_text(&self.name)||self.labels.iter().any(|l|hazard_text(l))
            ||self.unverified&&self.channels.iter().any(|c|c=="unused")
    }
    /// A pyro/laser machine as a whole: an effect kind (any case), or a safety/arm channel.
    pub fn pyro_whole(&self)->bool{
        ["laser","flame machine","co2 jet","spark machine","confetti"].iter().any(|k|self.kind.eq_ignore_ascii_case(k))
            ||self.channels.iter().any(|c|c=="arm")||self.labels.iter().any(|l|has_word(l,"arm")||has_word(l,"safety"))
    }

    pub fn new(name:&str,kind:&str,attrs:&str)->Self{Self{name:name.into(),kind:kind.into(),channels:attrs.split_whitespace().map(String::from).collect(),pan:540.,tilt:270.,defaults:vec![],labels:vec![],wheel:vec![],shutter:vec![],gobos:vec![],prism_on:vec![],unverified:false}}
    pub fn default_byte(&self,attr:&str)->Option<u8>{
        self.channels.iter().position(|a|a==attr).and_then(|i|self.defaults.get(i).copied())
    }
    pub fn look(&self,value:impl Fn(&str)->Option<u8>,intensity:u8)->Program{
        let byte=|key:&str,fallback|value(key).or_else(||self.default_byte(key)).unwrap_or(fallback);
        let axis=|key,fine,range|((u16::from_be_bytes([byte(key,128),byte(fine,0)]) as f32/65535.)-0.5)*range;
        let mut rgb=[byte("red",255),byte("green",255),byte("blue",255)];
        if !self.channels.iter().any(|a|matches!(a.as_str(),"red"|"green"|"blue"|"white")){
            rgb=self.wheel_color(byte("colorWheel",0));
            for (i,key) in ["cyan","magenta","yellow"].iter().enumerate(){rgb[i]=(rgb[i] as u16*(255-byte(key,0)) as u16/255) as u8;}
        }
        Program{rgb,dim:value("dimmer").unwrap_or(intensity) as f32/255.,pan:axis("pan","panFine",self.pan),tilt:axis("tilt","tiltFine",self.tilt),
            white:byte("white",0),amber:byte("amber",0),uv:byte("uv",0),zoom:byte("zoom",0) as f32/255.,gobo:byte("gobo",0),
            prism:byte("prism",0),frost:byte("frost",0),focus:byte("focus",128),gobo_rot:byte("goboRotation",0),prism_rot:byte("prismRotation",0),strobe:byte("strobe",0) as f32/255.,..Default::default()}
    }
    pub fn wheel_color(&self,byte:u8)->[u8;3]{
        self.wheel.iter().min_by_key(|(v,_)|v.abs_diff(byte)).map_or([255;3],|(_,c)|*c)
    }
    pub fn shutter_lit(&self,level:f32,time:f32)->bool{
        let byte=(level*255.).round() as u8;
        let rate=if self.shutter.is_empty(){
            if byte<=10{return true}1.+level*19.
        }else{match self.shutter.iter().find(|r|(r.from..=r.to).contains(&byte)){
            Some(r) if r.kind==ShutterMode::Closed=>return false,
            Some(r) if r.kind==ShutterMode::Strobe=>1.+19.*(byte-r.from) as f32/(r.to-r.from).max(1) as f32,
            _=>return true,
        }};
        (time*rate).fract()<0.35
    }
}
/// True when a name or label names a pyro or laser effect. Case-insensitive, no allocation.
pub fn hazard_text(s:&str)->bool{
    let b=s.as_bytes();
    let has=|n:&str|b.windows(n.len()).any(|w|w.eq_ignore_ascii_case(n.as_bytes()));
    if ["flame","laser","pyro","co2","co₂","confetti","cryo","streamer","firework","gerb"].iter().any(|n|has(n)){return true}
    // "spark" but not "sparkle" (an effect wheel or LED glitter); "fire" only as its own word ("Fireball" is a PAR).
    b.windows(5).enumerate().any(|(i,w)|w.eq_ignore_ascii_case(b"spark")&&!b.get(i+5..i+7).is_some_and(|t|t.eq_ignore_ascii_case(b"le")))
        ||has_word(s,"fire")
}
/// Case-insensitive whole-word match (ASCII letters delimit words).
fn has_word(s:&str,w:&str)->bool{
    let b=s.as_bytes();let n=w.len();
    b.windows(n).enumerate().any(|(i,x)|x.eq_ignore_ascii_case(w.as_bytes())&&(i==0||!b[i-1].is_ascii_alphabetic())&&b.get(i+n).is_none_or(|c|!c.is_ascii_alphabetic()))
}
/// What the pyro lock holds at zero for one fixture.
pub struct PyroMask{
    /// The whole fixture is a pyro/laser machine (its preview is dark and freeze skips it).
    pub whole:bool,
    /// Channel offsets held at zero.
    pub channels:Vec<usize>,
}
fn profiles()->Vec<Profile>{[
    ("Moving wash · 11","Moving head","pan panFine tilt tiltFine speed dimmer strobe red green blue white"),
    ("Wash PAR · 6","Wash","dimmer red green blue white strobe"),("Backlight · 6","Wash","red green blue white amber uv"),
    ("Conventional · 1","Spot","dimmer"),("Color PAR · 3","Wash","red green blue"),("RGBW PAR · 4","Wash","red green blue white"),
    ("Profile spot · 16","Moving head","pan panFine tilt tiltFine speed dimmer strobe red green blue white zoom gobo prism frost focus"),
    ("Pixel bar · 24","Pixel bar","red green blue red green blue red green blue red green blue red green blue red green blue red green blue red green blue"),
    ("Amber wash · 7","Wash","dimmer red green blue white amber uv"),("Blinder · 2","Spot","dimmer strobe")
].into_iter().map(|(a,b,c)|Profile::new(a,b,c)).collect()}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
pub struct Fixture{pub id:u32,pub name:String,pub profile:usize,pub universe:u16,pub address:u16,pub pos:V,pub rot:V,pub home:Program,#[serde(default)] pub invert_pan:bool,#[serde(default)] pub invert_tilt:bool,#[serde(default,skip_serializing_if="BTreeMap::is_empty")] pub channels:BTreeMap<usize,u8>}
fn triangles_empty(t:&Arc<Vec<[V;3]>>)->bool{t.is_empty()}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
pub struct Object{pub id:u32,pub kind:String,pub name:String,pub pos:V,pub size:V,pub rot:V,pub color:[u8;3],#[serde(default,skip_serializing_if="triangles_empty")] pub triangles:Arc<Vec<[V;3]>>,
    #[serde(flatten)] pub surface:crate::stage_tools::Finish,
}
pub const OBJECTS:&[(&str,V)]=&[
    ("Truss",v(3.,0.29,0.29)),("Truss ring",v(4.29,0.29,4.29)),("Corner",v(0.29,0.29,0.29)),("Tower",v(0.29,5.,0.29)),("LED wall",v(4.,2.,0.08)),("Case",v(1.2,0.6,0.6)),("Riser",v(2.,0.4,1.)),("Speaker",v(0.439,0.736,0.44)),("Booth",v(2.,1.05,0.8)),("Audience",v(10.,1.8,8.)),("Scaffold",v(10.28,4.,4.14)),("Hoist",v(2.6,5.,2.6)),("Barrier",v(10.,1.1,0.55)),("Platform",v(6.,1.2,4.)),("Runway",v(2.,1.2,8.)),("Round stage",v(6.,1.2,6.)),("Floor plan",v(30.,0.01,21.)),("Pool",v(10.,1.4,5.)),("Garden",v(20.,0.03,15.)),("Stairs",v(1.2,1.,1.68)),("Pillar",v(0.4,4.,0.4)),("Wall",v(10.,4.,0.2)),("Roof",v(20.,0.3,15.)),("Pagoda tent",v(5.,4.75,5.)),("Frame tent",v(15.,5.7,20.)),("Round tent",v(15.,8.25,15.)),("Stretch tent",v(12.,5.,18.)),("Floor",v(10.,0.02,10.)),("Drape",v(6.,4.,0.05)),("Mirror ball",v(0.4,0.4,0.4)),("Dance floor",v(6.,0.05,6.)),("LED floor",v(4.,0.08,2.)),("Line array",v(0.72,1.80,0.52)),("Double subwoofer",v(1.20,0.60,0.80)),("Single subwoofer",v(0.60,0.60,0.70)),("Speaker on stand",v(0.65,1.90,0.65)),("Wedge monitor",v(0.55,0.34,0.47))
];
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct Stage{pub width:f32,pub depth:f32,pub height:f32,pub rig:f32,pub haze:f32,pub platform:bool,pub backdrop:bool,pub objects:Vec<Object>}
impl Default for Stage{fn default()->Self{Self{width:12.,depth:8.,height:1.,rig:6.,haze:0.5,platform:true,backdrop:false,objects:vec![]}}}
pub type Looks=BTreeMap<u32,Program>;
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
pub struct Preset{pub id:u32,pub name:String,pub kind:PresetKind,pub looks:Looks,#[serde(default,skip_serializing_if="Option::is_none")]pub universal:Option<Program>}
#[derive(Clone,Default,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct Scene{pub id:u32,pub name:String,pub color:[u8;3],pub page:usize,pub flash:bool,pub fade:f32,pub looks:Looks,#[serde(default="full_level")]pub level:f32,#[serde(default)]pub chase:crate::playback::Chase,#[serde(default)]pub merge:MergeMode}
fn full_level()->f32{1.}
#[derive(Clone,Default,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct Cue{pub scene:u32,pub name:String,pub at:f32,pub fade:f32,pub hold:f32,pub follow:bool,
    #[serde(default)]pub track:usize,#[serde(default="timed")]pub timed:bool,#[serde(default)]pub action:CueAction,
    #[serde(default)]pub delay:f32,#[serde(default,skip_serializing_if="Option::is_none")]pub pos_fade:Option<f32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub color_fade:Option<f32>,#[serde(default)]pub mib:bool}
fn timed()->bool{true}
#[derive(Clone,Copy,Debug,Default,PartialEq,Serialize,Deserialize)]
pub enum CueAction{#[default] Look,Blackout{all:bool},Strobe{duration:f32,rate:f32,mode:usize,white:bool}}
fn is_full_level(v:&f32)->bool{(*v-1.).abs()<1e-6}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
pub struct Group{pub name:String,pub fixtures:Vec<u32>,#[serde(default="full_level",skip_serializing_if="is_full_level")]pub level:f32,
    /// Stable identity for references such as MIDI mappings; 0 until assigned (older files have none).
    #[serde(default,skip_serializing_if="is_zero")]pub id:u32}
fn is_zero(v:&u32)->bool{*v==0}
impl Default for Group{fn default()->Self{Self{name:String::new(),fixtures:Vec::new(),level:1.,id:0}}}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct Pixels{pub cols:usize,pub rows:usize,pub mode:usize,pub colors:[[u8;3];2],pub speed:f32,pub scale:f32,pub mirrored:bool,pub image:Vec<[u8;3]>,pub image_w:usize,pub image_h:usize}
impl Default for Pixels{fn default()->Self{Self{cols:16,rows:8,mode:0,colors:[[86,233,224],[181,67,250]],speed:1.,scale:1.,mirrored:false,image:vec![],image_w:0,image_h:0}}}
impl Pixels{
    pub fn sample(&self,mode:usize,mut x:f32,y:f32,t:f32)->[u8;3]{
        if self.mirrored{x=(x*2.-1.).abs()}
        let phase=t*self.speed*0.15;
        if mode==3 && self.image_w>0 && self.image_h>0 {
            let i=((x-phase).rem_euclid(1.)*self.image_w as f32) as usize;let j=(y.clamp(0.,0.99999)*self.image_h as f32) as usize;
            if let Some(c)=self.image.get(j*self.image_w+i){return *c}
        }
        let k=match mode{1=>((x-0.5).hypot(y-0.5)*5.*self.scale-phase)*TAU,2=>return self.colors[(((x*8.*self.scale+phase).floor() as i32+(y*4.*self.scale).floor() as i32)&1) as usize],_=>((x+0.35*y)*self.scale-phase)*TAU};
        let g=k.sin()*0.5+0.5;std::array::from_fn(|i|((1.-g)*self.colors[0][i] as f32+g*self.colors[1][i] as f32) as u8)
    }
}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct Show{
    pub version:u32,pub name:String,pub music:Option<crate::music::Track>,pub midi:Vec<crate::midi::Mapping>,pub stage:Stage,pub profiles:Vec<Profile>,pub fixtures:Vec<Fixture>,pub scenes:Vec<Scene>,pub cues:Vec<Cue>,
    pub on_air:Vec<u32>,pub programmer:Looks,pub groups:Vec<Group>,pub pages:Vec<String>,pub palettes:Vec<(String,Program)>,#[serde(default,skip_serializing_if="Vec::is_empty")]pub presets:Vec<Preset>,pub pixels:Pixels,
    pub bpm:f32,pub fps:u32,pub master:f32,pub exclusive:bool,pub next_id:u32,pub tracks:Vec<String>,
}
impl Default for Show{fn default()->Self{Self{version:1,name:"Untitled show".into(),music:None,midi:vec![],stage:Stage::default(),profiles:profiles(),fixtures:vec![],scenes:vec![],cues:vec![],on_air:vec![],programmer:Looks::new(),groups:vec![],pages:vec!["Main".into()],palettes:vec![],presets:vec![],pixels:Pixels::default(),bpm:120.,fps:30,master:1.,exclusive:false,next_id:1,tracks:vec!["Main".into()]}}}
impl Show{
    pub fn id(&mut self)->u32{let n=self.next_id;self.next_id+=1;n}
    /// Gives every group a unique stable id. Older files have none.
    pub fn ensure_group_ids(&mut self){
        let mut seen=BTreeSet::new();
        for i in 0..self.groups.len(){let id=self.groups[i].id;if id==0||!seen.insert(id){let n=self.id();self.groups[i].id=n;seen.insert(n);}}
    }
    /// Older "Group master" mappings stored the group's position; bind them to that group's id once.
    pub fn migrate_midi_groups(&mut self){
        for m in &mut self.midi{if m.target=="Group master"&&m.group==0{if let Some(g)=self.groups.get(m.scene as usize){m.group=g.id;}}}
    }
    pub fn fixture(&self,id:u32)->Option<&Fixture>{self.fixtures.iter().find(|f|f.id==id)}
    /// The single pyro/laser classification used by the lock (DMX, preview and triggers).
    /// A fixture patched with a generic profile still counts when its own name says flame, laser and so on.
    pub fn is_pyro(&self,f:&Fixture)->bool{hazard_text(&f.name)||self.profiles.get(f.profile).is_none_or(Profile::is_pyro)}
    /// None for an ordinary light. A pyro/laser machine (effect kind or safety/arm channel) is held whole.
    /// Any other flagged fixture (a light with a laser module, say) loses only the channels that can be
    /// identified as hazards: laser-mode, a hazard label, or an unidentified channel of an unverified import.
    /// If none can be identified, every channel except pan/tilt is held: a moving light never has its
    /// position forced to zero.
    pub fn pyro_mask(&self,f:&Fixture)->Option<PyroMask>{
        if !self.is_pyro(f){return None}
        let Some(p)=self.profiles.get(f.profile)else{return Some(PyroMask{whole:true,channels:(0..512).collect()})};
        if p.pyro_whole(){return Some(PyroMask{whole:true,channels:(0..p.channels.len()).collect()})}
        let motion=|i:usize|matches!(p.channels[i].as_str(),"pan"|"panFine"|"tilt"|"tiltFine");
        let hazard:Vec<usize>=(0..p.channels.len()).filter(|&i|!motion(i)&&(p.channels[i]=="laserMode"
            ||p.labels.get(i).is_some_and(|l|hazard_text(l))||p.unverified&&p.channels[i]=="unused")).collect();
        // Every channel a hazard: it is a pyro/laser machine, so it is held (and dark in the preview) as a whole.
        let lights=(0..p.channels.len()).filter(|&i|!motion(i)).count();
        if !hazard.is_empty(){return Some(PyroMask{whole:hazard.len()==lights,channels:hazard})}
        Some(PyroMask{whole:true,channels:(0..p.channels.len()).filter(|&i|!motion(i)).collect()})
    }
    pub fn scene(&self,id:u32)->Option<&Scene>{self.scenes.iter().find(|s|s.id==id)}
    pub fn preset(&self,id:u32)->Option<&Preset>{self.presets.iter().find(|p|p.id==id)}
    pub fn resolve_presets(&self,fixture_id:u32,mut p:Program)->Program{
        if let Some(pid)=p.preset_pos{
            if let Some(pr)=self.preset(pid).and_then(|pr|pr.looks.get(&fixture_id).or(pr.universal.as_ref())){
                p.pan=pr.pan;p.tilt=pr.tilt;
            }
        }
        if let Some(pid)=p.preset_color{
            if let Some(pr)=self.preset(pid).and_then(|pr|pr.looks.get(&fixture_id).or(pr.universal.as_ref())){
                p.rgb=pr.rgb;p.white=pr.white;p.amber=pr.amber;p.uv=pr.uv;
            }
        }
        if let Some(pid)=p.preset_beam{
            if let Some(pr)=self.preset(pid).and_then(|pr|pr.looks.get(&fixture_id).or(pr.universal.as_ref())){
                p.gobo=pr.gobo;p.gobo_rot=pr.gobo_rot;p.prism=pr.prism;p.prism_rot=pr.prism_rot;
                p.prism_rays=pr.prism_rays;p.prism_spread=pr.prism_spread;p.prism_angle=pr.prism_angle;
                p.frost=pr.frost;p.zoom=pr.zoom;p.focus=pr.focus;
            }
        }
        p
    }
    pub fn free_address(&self,universe:u16,profile:usize,count:usize)->Option<u16>{
        let span=self.profiles.get(profile)?.channels.len().checked_mul(count)?;if span==0||span>512{return None}
        (1..=(513-span) as u16).find(|&a|self.patch_ok(universe,a,span,None))
    }
    pub fn patch_ok(&self,u:u16,a:u16,span:usize,except:Option<u32>)->bool{
        if u==0||u>63999||a==0||span==0||a as usize-1+span>512{return false}
        self.fixtures.iter().filter(|f|f.universe==u&&Some(f.id)!=except).all(|f|{let b=f.address as usize;
            a as usize+span<=b || b+self.profiles[f.profile].channels.len()<=a as usize})
    }
    pub fn patch(&mut self,profile:usize,name:&str,u:u16,a:u16,count:usize,floor:bool)->Result<Vec<u32>,String>{
        let p=self.profiles.get(profile).ok_or("Choose a fixture profile")?;let span=p.channels.len();
        if count==0||count>512||!self.patch_ok(u,a,span*count,None){return Err("The address range overlaps another fixture or crosses channel 512.".into())}
        let home=if p.defaults.is_empty(){Program{dim:0.,..Default::default()}}else{p.look(|_|None,0)};
        let s=&self.stage;let rows=[-1.,1.5,-3.,3.5,-2.,0.5,-4.,2.5];
        let row=rows.into_iter().min_by_key(|z|self.fixtures.iter().filter(|f|(f.pos.z-z).abs()<0.3).count()).unwrap();
        let floor_count=self.fixtures.iter().filter(|f|(f.pos.y-(s.height+0.01)).abs()<0.004).count();
        let side=((floor_count+count) as f32).sqrt().ceil() as usize;
        let mut ids=vec![];
        for i in 0..count{
            let s=&self.stage;let pos=if floor{let j=floor_count+i;v(((j%side) as f32-(side-1) as f32/2.)*0.6,s.height+0.01,(j/side) as f32*0.6-0.5)}else{
                let x=if count==1{0.}else{(i as f32/(count-1) as f32-0.5)*s.width*0.85};v(x,s.rig-0.35,row.clamp(-s.depth/2.+0.5,s.depth/2.+2.))};
            let id=self.id();ids.push(id);
            self.fixtures.push(Fixture{id,name:format!("{} {:02}",name.trim(),i+1),profile,universe:u,address:a+(i*span) as u16,pos,rot:v(if floor{180.}else{0.},0.,0.),home,invert_pan:false,invert_tilt:false,channels:BTreeMap::new()});
        } Ok(ids)
    }
    pub fn add_object(&mut self,kind:usize)->Option<u32>{
        if self.stage.objects.len()>=300{return None}
        let (name,size)=*OBJECTS.get(kind)?;
        let count=self.stage.objects.iter().filter(|o|o.kind==name).count();
        let id=self.id();
        self.stage.objects.push(crate::stage_tools::place(id,name,size,&self.stage,count));
        Some(id)
    }
    pub fn remove_fixtures(&mut self,ids:&BTreeSet<u32>){self.fixtures.retain(|f|!ids.contains(&f.id));self.programmer.retain(|i,_|!ids.contains(i));for s in &mut self.scenes{s.looks.retain(|i,_|!ids.contains(i));for step in &mut s.chase.steps{step.looks.retain(|id,_|!ids.contains(id));}}for pr in &mut self.presets{pr.looks.retain(|i,_|!ids.contains(i));}for g in &mut self.groups{g.fixtures.retain(|i|!ids.contains(i))}}
    #[cfg_attr(not(test),allow(dead_code))]
    pub fn resolved(&self,active:&[u32],time:f32,beat:f32,starts:&BTreeMap<u32,(f32,f32)>)->Looks{
        self.resolved_with(active,time,beat,starts,true)
    }
    pub fn resolved_scenes_only(&self,active:&[u32],time:f32,beat:f32,starts:&BTreeMap<u32,(f32,f32)>)->Looks{
        self.resolved_with(active,time,beat,starts,false)
    }
    fn resolved_with(&self,active:&[u32],time:f32,beat:f32,starts:&BTreeMap<u32,(f32,f32)>,include_programmer:bool)->Looks{
        let mut states:Looks=self.fixtures.iter().map(|f|(f.id,f.home)).collect();
        let mut touched=BTreeSet::new();
        for sid in active{if let Some(s)=self.scene(*sid){
            let (start,first_beat)=starts.get(sid).copied().unwrap_or_default();
            let chase=s.chase.blend(time-start,beat-first_beat).map(|(a,b,t)|crate::playback::faded(a,b,t));
            for (&id,&raw_look) in chase.as_ref().unwrap_or(&s.looks){
                let look=self.resolve_presets(id,raw_look);
                let scaled=Program{dim:look.dim*s.level,..look};
                if self.exclusive || !touched.contains(&id) || s.merge==MergeMode::Ltp {
                    states.insert(id,scaled);
                    touched.insert(id);
                } else if s.merge==MergeMode::Htp {
                    if let Some(cur)=states.get_mut(&id){
                        let htp_dim=cur.dim.max(scaled.dim);
                        if s.level>0.001 { *cur=Program{dim:htp_dim,..scaled}; }
                        else { cur.dim=htp_dim; }
                    } else {
                        states.insert(id,scaled);
                    }
                } else if let Some(cur)=states.get_mut(&id){
                    *cur=cur.blend(look,s.level.clamp(0.,1.));
                }
            }
        }}
        if include_programmer{
            for (&id,&p) in &self.programmer{
                states.insert(id,self.resolve_presets(id,p));
            }
        }
        states
    }
    pub fn demo()->Self{
        let mut s=Self{name:"Nightfall".into(),stage:Stage{width:14.,depth:9.,rig:6.5,haze:0.6,..Default::default()},exclusive:true,..Default::default()};
        let beam=crate::optics::templates().into_iter().map(|(_,p)|p).find(|p|p.name.starts_with("Moving beam 7R")).expect("beam model");
        s.profiles.push(beam);let beam=s.profiles.len()-1;
        for (profile,name,u,a,n) in [(0,"Moving wash",1,1,6),(1,"Front wash",1,101,8),(2,"Backlight",2,1,6),(beam,"Beam",2,101,4)]{
            let ids=s.patch(profile,name,u,a,n,false).unwrap();s.groups.push(Group{name:name.into(),fixtures:ids,..Default::default()});
        }
        let cyan=[72,230,238];let orchid=[193,90,254];
        for (i,f) in s.fixtures.iter_mut().enumerate(){
            let (x,y,z,t)=match i{0..=5=>(-5.75+i as f32*2.3,6.15,-2.9,v([-4.8,0.7,-2.8,3.1,-0.8,4.9][i],1.,[2.8,3.3,2.2,2.6,3.3,2.8][i])),
                6..=13=>{let j=(i-6) as f32;(-5.8+j*1.66,6.15,2.9,v(-6.+j*1.7,1.,0.2))},
                14..=19=>{let j=(i-14) as f32;(-5.5+j*2.2,1.3,-3.8,v(-5.0+j*2.,6.,-2.5))},
                _=>{let j=(i-20) as f32;(-4.5+j*3.,6.15,5.5,v(-4.5+j*3.,1.,0.))}};
            f.pos=v(x,y,z);let color=if i%6<3{cyan}else{orchid};
            f.home=Program{rgb:color,dim:if i<6{0.94}else if i<14{0.22}else if i<20{0.38}else{0.08},zoom:if i<6{0.1}else{0.25},..Default::default()};
            if f.profile==beam{f.home=Program{rgb:if i%2==0{[0,229,255]}else{[160,0,255]},dim:0.85,gobo:66,prism:200,prism_rot:40,..Default::default()};}
            let (pan,tilt)=aim(f.pos,t,V::default(),540.,270.,0.,0.);
            if f.profile==0||f.profile==beam{f.home.pan=pan;f.home.tilt=tilt}else{f.rot=v(-tilt,pan,0.)}
        }
        let add=|s:&mut Show,kind:usize,name:&str,p:V,size:V,rot:V,col:[u8;3]|{s.add_object(kind);let o=s.stage.objects.last_mut().unwrap();o.name=name.into();o.pos=p;o.size=size;o.rot=rot;o.color=col;};
        for z in [-2.9,2.9]{add(&mut s,0,"Overhead truss",v(0.,6.55,z),v(12.5,0.29,0.29),V::default(),[152,168,185]);}
        add(&mut s,0,"Front light pipe",v(0.,6.44,5.5),v(10.,0.18,0.18),V::default(),[111,122,145]);
        for x in [-4.7,4.7]{add(&mut s,0,"Front outrigger",v(x,6.48,4.2),v(2.6,0.18,0.18),v(0.,90.,0.),[92,102,120]);}
        for x in [-6.1,6.1]{add(&mut s,0,"Side truss",v(x,6.55,0.),v(5.8,0.29,0.29),v(0.,90.,0.),[138,148,168]);for z in [-2.9,2.9]{add(&mut s,3,"Ground support",v(x,3.7,z),v(0.3,5.5,0.3),V::default(),[125,136,153]);}}
        add(&mut s,4,"Upstage LED",v(0.,3.53,-3.52),v(7.7,3.6,0.16),V::default(),[132,72,215]);
        for x in [-5.1,5.1]{add(&mut s,7,"Line array",v(x,4.75,-2.75),v(0.55,1.7,0.5),V::default(),[39,43,55]);}
        add(&mut s,19,"Downstage steps",v(0.,0.49,5.05),v(2.7,0.98,1.12),V::default(),[56,61,76]);
        let names=["Aurora","Blue hour","Ember","Violet sweep","Spectrum","Pulse chase","Open white","Flash"];
        let colors=[cyan,[67,122,255],[249,123,68],orchid,[237,117,185],[127,219,145],[221,224,242],[251,193,98]];
        for (j,name) in names.iter().enumerate(){
            let id=s.id();let looks=s.fixtures.iter().enumerate().map(|(i,f)|{let mut p=f.home;if j>0{p.rgb=colors[j];p.dim=if i<14{0.9}else{0.6};match j{3=>p.set_fx(3),4=>{p.set_fx(6);p.spread=1.},5=>p.set_fx(8),_=>{}}
                if f.profile==beam{p.dim=0.85;if j%2==1{p.gobo=28;p.prism=0;}}} (f.id,p)}).collect();
            s.scenes.push(Scene{id,name:(*name).into(),color:colors[j],page:0,flash:j==7,fade:0.6,looks,level:1.,chase:Default::default(),merge:MergeMode::Ltp});
            if j<6{s.cues.push(Cue{scene:id,name:(*name).into(),at:(j*5) as f32,fade:0.6,hold:5.,follow:false,track:0,timed:true,action:CueAction::Look,..Default::default()})}
        }
        s.on_air.push(s.scenes[0].id);for f in &mut s.fixtures{f.home.dim=0.;}s
    }
}
pub fn aim(from:V,to:V,rot:V,pan_range:f32,tilt_range:f32,old_pan:f32,old_tilt:f32)->(f32,f32){
    let d=(to-from).unrotate(rot).unit();let tilt=(-d.y).clamp(-1.,1.).acos();let old=old_pan.to_radians(); let limits=(pan_range.to_radians()/2.,tilt_range.to_radians()/2.);
    let mut best=(f32::MAX,0.,0.);
    for sign in [-1.,1.]{let t=sign*tilt;let a=if t.sin().abs()<0.000001 {old}else{(sign*d.x).atan2(sign*d.z)};
        for turn in -2..=2{let p=a+turn as f32*TAU;
            let cost=100.*((p.abs()-limits.0).max(0.)+(t.abs()-limits.1).max(0.))+(p-old).abs()+(t-old_tilt.to_radians()).abs()+0.25*p.abs();
            if cost<best.0{best=(cost,p,t)}
        }}
    (best.1.clamp(-limits.0,limits.0).to_degrees(),best.2.clamp(-limits.1,limits.1).to_degrees())
}
pub fn direction(f:&Fixture,p:Program)->V{
    let a=(if f.invert_pan{-p.pan}else{p.pan}).to_radians();let b=(if f.invert_tilt{-p.tilt}else{p.tilt}).to_radians();
    v(a.sin()*b.sin(),-b.cos(),a.cos()*b.sin()).rotate(f.rot).unit()
}
pub fn hsv(h:f32)->[u8;3]{let x=h.rem_euclid(1.)*6.;let i=x.floor() as usize;let f=x-i as f32;let a=(f*255.) as u8;[[255,a,0],[255-a,255,0],[0,255,a],[0,255-a,255],[a,0,255],[255,0,255-a]][i%6]}
pub fn evaluate(mut p:Program,slot:usize,count:usize,beats:f32,show:&Show,fixture:&Fixture)->Program{
    if let Some(m)=p.matricks{
        let blocks=(m.blocks as usize).max(1);
        let eff_count=count.div_ceil(blocks).max(1);
        let eff_slot=slot/blocks;
        let group_count=if m.groups>=2{(m.groups as usize).min(eff_count)}else{eff_count};
        let g_slot=eff_slot%group_count;
        let (pos_norm,mirror_sign)=if m.wings>=2{
            let half=group_count as f32*0.5;
            let dist=(g_slot as f32+0.5-half).abs()/half.max(0.5);
            let sign=if (g_slot as f32+0.5)>=half{-1.}else{1.};
            (dist*0.5,sign)
        }else{(g_slot as f32/group_count.max(1) as f32,1.)};
        let position=p.fx_slot.unwrap_or(pos_norm);
        let f=(beats/p.beats.max(0.0625)-p.spread*position+m.phase/360.).rem_euclid(1.);
        let wave=match m.form{1=>1.-4.*(f-0.5).abs(),2=>if f<0.5{1.}else{-1.},3=>2.*f-1.,4=>1.-2.*f,_=>(f*TAU).sin()};
        let cos_wave=((f+0.25).rem_euclid(1.)*TAU).sin();
        let s=p.size;
        match p.fx{
            1=>{p.pan+=wave*65.*s*mirror_sign;p.tilt+=cos_wave*36.*s},2=>{p.pan+=wave*65.*s*mirror_sign;p.tilt+=((f*2.).rem_euclid(1.)*TAU).sin()*36.*s},
            3=>p.pan+=wave*80.*s*mirror_sign,4=>p.tilt+=wave*50.*s,5=>p.pan+=(g_slot as f32/group_count.max(1) as f32-0.5)*wave*140.*s,
            6=>p.rgb=hsv(f),7=>p.rgb=hsv(f*0.22+0.43),8=>p.dim*=if f<0.25{1.}else{1.-s},
            9=>p.dim*=1.-s+s*(0.5+0.5*wave),10=>p.dim*=1.-s+s*(1.-f).powi(3),11=>p.dim*=if f<0.35{1.}else{0.},
            12..=15=>p.rgb=show.pixels.sample(p.fx-12,fixture.pos.x/show.stage.width+0.5,fixture.pos.z/show.stage.depth+0.5,beats),_=>{}}
    }else{
        let position=p.fx_slot.unwrap_or(slot as f32/count.max(1) as f32);
        let f=(beats/p.beats.max(0.0625)-p.spread*position).rem_euclid(1.);let phase=f*TAU;let s=p.size;match p.fx{
            1=>{p.pan+=phase.sin()*65.*s;p.tilt+=phase.cos()*36.*s},2=>{p.pan+=phase.sin()*65.*s;p.tilt+=(phase*2.).sin()*36.*s},
            3=>p.pan+=phase.sin()*80.*s,4=>p.tilt+=phase.sin()*50.*s,5=>p.pan+=(slot as f32/count.max(1) as f32-0.5)*phase.sin()*140.*s,
            6=>p.rgb=hsv(f),7=>p.rgb=hsv(f*0.22+0.43),8=>p.dim*=if f<0.25{1.}else{1.-s},
            9=>p.dim*=1.-s+s*(0.5+0.5*phase.cos()),10=>p.dim*=1.-s+s*(1.-f).powi(3),11=>p.dim*=if f<0.35{1.}else{0.},
            12..=15=>p.rgb=show.pixels.sample(p.fx-12,fixture.pos.x/show.stage.width+0.5,fixture.pos.z/show.stage.depth+0.5,beats),_=>{}}
    }
    if let Some(saw)=p.tilt_saw{
        let phase=(beats/saw.beats.max(0.0625)-saw.phase).rem_euclid(1.);
        let range=show.profiles[fixture.profile].tilt;
        p.tilt=(p.tilt+(2.*phase-1.)*saw.size*range*32768./65535.).clamp(-range/2.,range/2.);
    }
    p
}
pub fn tc(seconds:f32,fps:u32)->String{let frames=(seconds.max(0.)*fps as f32+0.000001).floor() as u32;let s=frames/fps.max(1);
    format!("{:02}:{:02}:{:02}:{:02}",s/3600,(s/60)%60,s%60,frames%fps.max(1))}
pub fn snap(t:f32,bpm:f32,mode:usize)->f32{let step=60./bpm*match mode{1=>0.25,2=>1.,3=>4.,_=>return t};((t/step).round()*step*1000.).round()/1000.}
pub fn normalized_axis(v:f32,range:f32)->u16{((v/range.max(1.)+0.5).clamp(0.,1.)*65535.).round() as u16}

