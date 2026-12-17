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

pub const FX:&[&str]=&[
    "Static","Circle","Figure eight","Pan sweep","Tilt sweep","Fan","Rainbow","Color wave","Chase","Pulse","Saw","Strobe","Pixel bands","Pixel ripple","Pixel checker","Pixel image",
    "Spiral","Heart","Scissors","Star","Flower","Letter V","Letter Z","Letter Y","Letter S","Four colors + strobe","Ballyhoo","Wave"
];
pub const WAVE_ATTRS:&[&str]=&["Pan","Tilt","Dimmer","Zoom","Focus","Iris","Frost","Red","Green","Blue","White","Amber","UV","CTO","CTB","Strobe","Gobo","Gobo rotation","Prism","Prism rotation","Animation","Pan/Tilt Speed","Blade 1","Blade 2","Blade 3","Blade 4","Blade rotation"];
pub const KEYS:&str="1234567890qwertyuiopasdfghjklzxcvbnm";
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq)]
pub struct TiltSaw{pub beats:f32,pub size:f32,pub phase:f32}

/// Concert Flyout: sweeps tilt upward while lit, fades out at the peak, and returns
/// in the dark (Move-in-Black) so fixtures never visibly whip downward.
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq)]
pub struct FlyoutFx{
    pub beats:f32,
    pub tilt_deg:f32,
    pub phase:f32,
    pub duty:f32,
}

impl FlyoutFx{
    fn apply(self,p:&mut Program,beats:f32,show:&Show,fixture:&Fixture){
        let f=(beats/self.beats.max(0.25)-self.phase).rem_euclid(1.);
        let duty=self.duty.clamp(0.25,0.85);
        let smooth=|u:f32|{let u=u.clamp(0.,1.);u*u*(3.-2.*u)};
        let pos=if f<duty{
            let u=f/duty;
            let env=if u<0.12{smooth(u/0.12)}else if u>0.78{smooth((1.-u)/0.22)}else{1.};
            p.dim*=env;
            smooth(u)
        }else{
            let u=(f-duty)/(1.-duty);
            p.dim=0.;
            1.-smooth(u)
        };
        let range=show.profiles[fixture.profile].tilt.max(1.);
        let dir_sign=if p.tilt<0.{-1.}else{1.};
        p.tilt=(p.tilt+dir_sign*self.tilt_deg*pos).clamp(-range*0.5,range*0.5);
    }
}

#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq)]
pub struct PrismSync {
    pub at: f32,
    pub phase: f32,
    pub from: f32,
    pub to: f32,
    pub span: f32,
    pub pulse: bool,
}

impl PrismSync {
    // Integrate in beats so a seek and continuous playback land on the same facet.
    pub fn sample(self, beat: f32) -> (f32, f32) {
        let clock = |b: f32| if self.pulse { b + 0.18 * (TAU * b).sin() / TAU } else { b };
        let x = clock(beat) - clock(self.at);
        let length = (clock(self.at + self.span) - clock(self.at)).max(0.001);
        let ramp = x.clamp(0., length);
        let rate = self.from + (self.to - self.from) * (ramp / length);
        let turns = self.phase + 0.5 * (self.from + rate) * ramp + rate * (x - ramp);
        (turns.rem_euclid(1.), rate)
    }

    fn apply(self, p: &mut Program, beat: f32, show: &Show, f: &Fixture) {
        let (turns, rate) = self.sample(beat);
        if !turns.is_finite() || !rate.is_finite() { return; }
        let side = if f.pos.x < 0. { -1. } else { 1. };
        p.prism_angle = Some((side * turns * 360.).rem_euclid(360.));
        let beat_s = show.music.as_ref().and_then(|t| {
            let i = (beat as usize).min(t.beats.len().saturating_sub(2));
            Some(*t.beats.get(i + 1)? - t.beats[i])
        }).filter(|s| *s > 0.).unwrap_or_else(|| 60. / show.bpm.max(1.));
        let pulse = if self.pulse { 1. + 0.18 * (TAU * beat).cos() } else { 1. };
        // Match the existing 1.5π rad/s preview motor scale. Real wheels retain their own calibration.
        let speed = (rate * pulse / (beat_s * 0.75)).clamp(0., 1.);
        p.prism_rot = if show.profiles[f.profile].physics.bidirectional_prism {
            (128. + side * 127. * speed).round() as u8
        } else {
            (255. * speed).round() as u8
        };
    }
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum PresetKind{#[default] All,Dimmer,Position,Color,Beam}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum MergeMode{#[default] Ltp,Htp,Temp}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum DimmerCurve{#[default] Linear,Square,SCurve,Halogen}
impl DimmerCurve{
    #[allow(dead_code)]
    pub fn apply(self,x:f32)->f32{
        let x=x.clamp(0.,1.);
        match self{
            Self::Linear=>x,
            Self::Square=>x*x,
            Self::SCurve=>x*x*(3.-2.*x),
            Self::Halogen=>x.powf(2.2),
        }
    }
}
#[allow(dead_code)]
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum DmxInMode{#[default] Htp,Ltp,Hybrid,VisualizerOnly}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum SpreadMode{#[default] Linear,Reverse,CenterOut,EdgesIn,OddEven,Random}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum FxDir{#[default] Forward,Reverse,Bounce}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
pub enum AlignMode{#[default] Off,Left,Right,CenterOut,EdgesIn}
#[allow(dead_code)]
pub mod attr_mask{
    pub const ALL:u16=0;
    pub const DIMMER:u16=1<<0;
    pub const POS:u16=1<<1;
    pub const COLOR:u16=1<<2;
    pub const GOBO:u16=1<<3;
    pub const BEAM:u16=1<<4;
    pub const FX:u16=1<<5;
    pub const CONTROL:u16=1<<6;
}
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
#[serde(default)]
pub struct Matricks{pub groups:u8,pub blocks:u8,pub wings:u8,pub form:u8,pub phase:f32}
impl Default for Matricks{fn default()->Self{Self{groups:0,blocks:1,wings:1,form:0,phase:0.}}}
fn default_aperture_cycles()->f32{4.0}
pub fn default_prism_rays()->u8{8}
fn default_iris()->u8{255}
fn default_shutter_rot()->u8{128}
fn default_fx_width()->f32{0.5}
fn default_fx_aspect()->f32{1.0}
fn is_default_fx_width(v:&f32)->bool{(*v-0.5).abs()<1e-5}
fn is_default_fx_aspect(v:&f32)->bool{(*v-1.0).abs()<1e-5}
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq)]
#[serde(default)]
pub struct Program {
    #[serde(default)]pub ctb:u8,
    #[serde(default)]pub animation:u8,
    #[serde(default)]pub wave_attr:u8,
    #[serde(skip)]pub from_dmx:bool,
    #[serde(skip)]pub signal_lost:bool,
    #[serde(skip)]pub device_macro:u8,
    #[serde(skip)]pub lamp_power:Option<bool>,
    #[serde(skip)]pub prism_mix:Option<f32>,
    #[serde(skip)]pub gobo_transit:Option<(u8,u8,f32)>,
    pub rgb:[u8;3],pub dim:f32,pub pan:f32,pub tilt:f32,pub zoom:f32,pub strobe:f32,pub white:u8,pub amber:u8,pub uv:u8,
    pub gobo:u8,pub prism:u8,pub frost:u8,pub focus:u8,pub gobo_rot:u8,pub prism_rot:u8,pub fx:usize,pub beats:f32,pub size:f32,pub spread:f32,
    pub prism_rays:Option<u8>,pub prism_spread:Option<f32>,pub prism_angle:Option<f32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub prism_sync:Option<PrismSync>,
    #[serde(skip_serializing_if="Option::is_none")]pub fx_slot:Option<f32>,
    #[serde(skip_serializing_if="Option::is_none")]pub tilt_saw:Option<TiltSaw>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub flyout:Option<FlyoutFx>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub preset_pos:Option<u32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub preset_color:Option<u32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub preset_beam:Option<u32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub matricks:Option<Matricks>,
    #[serde(default)]pub fx_angle:f32,
    #[serde(default,skip_serializing_if="Option::is_none")]pub aperture_min:Option<f32>,
    #[serde(default="default_aperture_cycles")]pub aperture_cycles:f32,
    #[serde(default)]pub pixel_bar_mode:u8,
    #[serde(default="default_iris")]pub iris:u8,
    #[serde(default)]pub cto:u8,
    #[serde(default)]pub pt_speed:u8,
    #[serde(default)]pub shutter_blades:[u8;4],
    #[serde(default="default_shutter_rot")]pub shutter_rot:u8,
    #[serde(default)]pub active_mask:u16,
    #[serde(default)]pub color_split:f32,
    #[serde(default,skip_serializing_if="Option::is_none")]pub color_secondary:Option<[u8;3]>,
    #[serde(default)]pub fx_spread_mode:SpreadMode,
    #[serde(default)]pub fx_dir:FxDir,
    #[serde(default)]pub fx_phase_from:f32,
    #[serde(default)]pub fx_phase_to:f32,
    #[serde(default="default_fx_width",skip_serializing_if="is_default_fx_width")]pub fx_width:f32,
    #[serde(default="default_fx_aspect",skip_serializing_if="is_default_fx_aspect")]pub fx_aspect:f32,
    #[serde(default)]pub fx_smooth:f32,
}
impl Default for Program{fn default()->Self{Self{ctb:0,animation:0,wave_attr:0,from_dmx:false,signal_lost:false,device_macro:0,lamp_power:None,prism_mix:None,gobo_transit:None,rgb:[255;3],dim:1.,pan:0.,tilt:0.,zoom:0.,strobe:0.,white:0,amber:0,uv:0,gobo:0,prism:0,frost:0,focus:128,gobo_rot:0,prism_rot:0,fx:0,beats:4.,size:0.35,spread:0.25,prism_rays:None,prism_spread:None,prism_angle:None,prism_sync:None,fx_slot:None,tilt_saw:None,flyout:None,preset_pos:None,preset_color:None,preset_beam:None,matricks:None,fx_angle:0.,aperture_min:None,aperture_cycles:4.,pixel_bar_mode:0,iris:255,cto:0,pt_speed:0,shutter_blades:[0;4],shutter_rot:128,active_mask:0,color_split:0.,color_secondary:None,fx_spread_mode:SpreadMode::Linear,fx_dir:FxDir::Forward,fx_phase_from:0.,fx_phase_to:0.,fx_width:0.5,fx_aspect:1.0,fx_smooth:0.}}}
impl Program{
    pub fn pause_prism(&mut self,profile:&Profile){
        if self.prism_sync.is_some(){self.prism_rot=if profile.physics.bidirectional_prism{128}else{0};}
    }
    pub fn has_fx(&self)->bool{self.fx!=0 || self.tilt_saw.is_some() || self.flyout.is_some() || self.prism_sync.is_some()}
    pub fn has_attr(self,bit:u16)->bool{self.active_mask==0||(self.active_mask&bit)!=0}
    pub fn set_fx(&mut self,fx:usize){
        let is_move=(1..=5).contains(&fx)||(16..=24).contains(&fx);
        self.fx=fx;self.fx_slot=None;
        self.beats=match fx{1..=5|12..=25=>4.,6|7=>8.,_=>1.};
        self.size=if is_move{0.35}else{1.};
        self.spread=if fx==8{1.}else if is_move||fx==25{0.25}else{0.};
    }
    pub fn blend(self,b:Self,t:f32)->Self{self.blend_parts(b,t,t,t)}
    pub fn blend_parts(self,b:Self,dim_t:f32,pos_t:f32,col_t:f32)->Self{
        self.blend_split(b,dim_t,dim_t,pos_t,col_t)
    }
    pub fn blend_split(self,b:Self,dim_in_t:f32,dim_out_t:f32,pos_t:f32,col_t:f32)->Self{
        let dim_t=if b.dim>=self.dim{dim_in_t}else{dim_out_t};
        self.blend_split_beam(b,dim_in_t,dim_out_t,pos_t,col_t,dim_t)
    }
    pub fn blend_split_beam(self,b:Self,dim_in_t:f32,dim_out_t:f32,pos_t:f32,col_t:f32,beam_t:f32)->Self{
        let dim_t=if b.dim>=self.dim{dim_in_t}else{dim_out_t};
        let mix=|a:f32,b:f32,t:f32|a+(b-a)*t;
        let mix_u8=|a:u8,b:u8,t:f32|mix(a as f32,b as f32,t).round().clamp(0.,255.) as u8;
        let mut p=if dim_t<0.5{self}else{b};
        if self.prism_sync.is_some() && b.prism_sync.is_some(){p.prism_sync=b.prism_sync;}
        p.rgb=std::array::from_fn(|i|mix_u8(self.rgb[i],b.rgb[i],col_t));
        p.dim=mix(self.dim,b.dim,dim_t);p.pan=mix(self.pan,b.pan,pos_t);p.tilt=mix(self.tilt,b.tilt,pos_t);p.zoom=mix(self.zoom,b.zoom,beam_t);
        p.white=mix_u8(self.white,b.white,col_t);p.amber=mix_u8(self.amber,b.amber,col_t);p.uv=mix_u8(self.uv,b.uv,col_t);p.cto=mix_u8(self.cto,b.cto,col_t);p.ctb=mix_u8(self.ctb,b.ctb,col_t);
        p.animation=mix_u8(self.animation,b.animation,beam_t);p.iris=mix_u8(self.iris,b.iris,beam_t);p.focus=mix_u8(self.focus,b.focus,beam_t);p.frost=mix_u8(self.frost,b.frost,beam_t);
        p
    }
    pub fn rendered_rgb(self)->[u8;3]{let [r,g,b]=self.rgb.map(f32::from);let (w,a,u)=(self.white as f32,self.amber as f32,self.uv as f32);
        [r+w+a+0.45*u,g+w+0.75*a,b+w+u].map(|x|(x*self.dim).clamp(0.,255.) as u8)}
}
fn is_zero_u8(v: &u8) -> bool { *v == 0 }
#[allow(dead_code)]
pub const IDENTITY_MAT3X4: [f32; 12] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.];
fn default_mat3x4() -> [f32; 12] { IDENTITY_MAT3X4 }
fn is_identity_mat3x4(m: &[f32; 12]) -> bool { *m == IDENTITY_MAT3X4 }
fn default_cell_dir() -> V { v(0., -1., 0.) }
fn default_cell_radius() -> f32 { 0.03 }

/// Multiply two row-major 3x4 affine matrices `[r00,r01,r02,tx, r10,r11,r12,ty, r20,r21,r22,tz]`.
#[allow(dead_code)]
pub fn mat3x4_mul(a: [f32; 12], b: [f32; 12]) -> [f32; 12] {
    let mut c = [0.0f32; 12];
    for r in 0..3 {
        let ra = r * 4;
        for col in 0..3 {
            c[ra + col] = a[ra] * b[col] + a[ra + 1] * b[4 + col] + a[ra + 2] * b[8 + col];
        }
        c[ra + 3] = a[ra] * b[3] + a[ra + 1] * b[7] + a[ra + 2] * b[11] + a[ra + 3];
    }
    c
}

/// Convert a GDTF Z-up row-major 4x4 (16 floats) or 3x4 (12 floats) affine matrix into Lumora local Y-up 3x4.
/// Basis change `P = [[1,0,0],[0,0,1],[0,-1,0]]` (`x_l = x_g`, `y_l = z_g`, `z_l = -y_g`).
#[allow(dead_code)]
pub fn gdtf_mat4_to_lumora_mat3x4(g: &[f32]) -> [f32; 12] {
    if g.len() < 12 || !g[..12].iter().all(|x| x.is_finite()) {
        return IDENTITY_MAT3X4;
    }
    let (a00, a01, a02, tx) = (g[0], g[1], g[2], g[3]);
    let (a10, a11, a12, ty) = (g[4], g[5], g[6], g[7]);
    let (a20, a21, a22, tz) = (g[8], g[9], g[10], g[11]);
    [
        a00,  a02, -a01,  tx,
        a20,  a22, -a21,  tz,
       -a10, -a12,  a11, -ty,
    ]
}

/// Convert a Lumora local Y-up 3x4 affine matrix back into a GDTF Z-up row-major 4x4 matrix.
#[allow(dead_code)]
pub fn lumora_mat3x4_to_gdtf_mat4(m: [f32; 12]) -> [f32; 16] {
    let (b00, b01, b02, tx) = (m[0], m[1], m[2], m[3]);
    let (b10, b11, b12, ty) = (m[4], m[5], m[6], m[7]);
    let (b20, b21, b22, tz) = (m[8], m[9], m[10], m[11]);
    [
        b00, -b02,  b01,  tx,
       -b20,  b22, -b21, -tz,
        b10, -b12,  b11,  ty,
        0.0,  0.0,  0.0,  1.0,
    ]
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModeMasterRule {
    /// 0-based channel offsets (MSB-first) of the controlling master channel (supports 8/16/24/32-bit).
    #[serde(default, alias = "control_offsets", skip_serializing_if = "Vec::is_empty")]
    pub target_offsets: Vec<u16>,
    /// Inclusive lower DMX value in the master channel's resolution.
    #[serde(default)]
    pub from: u32,
    /// Inclusive upper DMX value in the master channel's resolution.
    #[serde(default)]
    pub to: u32,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelSet {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default)]
    pub dmx_from: u32,
    #[serde(default)]
    pub dmx_to: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phys_from: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phys_to: Option<f32>,
    /// 1-based GDTF WheelSlotIndex (None or Some(0) means no wheel slot bound).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheel_slot_index: Option<u16>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelFunction {
    /// 0-based channel indices into `Profile.channels`, MSB-first (supports normal `[0,1]` and reversed `[1,0]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offsets: Vec<u16>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub geometry: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub attribute: String,
    #[serde(default)]
    pub dmx_from: u32,
    #[serde(default)]
    pub dmx_to: u32,
    #[serde(default)]
    pub default_dmx: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phys_from: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phys_to: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub real_fade: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub real_accel: Option<f32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wheel: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_master: Option<ModeMasterRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<ChannelSet>,
}
impl ChannelFunction {
    #[allow(dead_code)]
    pub fn byte_width(&self) -> usize {
        self.offsets.len().clamp(1, 4)
    }
    #[allow(dead_code)]
    pub fn max_dmx(&self) -> u32 {
        match self.offsets.len() {
            0 | 1 => 255,
            2 => 65_535,
            3 => 16_777_215,
            _ => u32::MAX,
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WheelSlot {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_xyy: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub media_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Arc<crate::optics::GoboImage>>,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub facets: u8,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wheel {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<WheelSlot>,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeometryKind {
    #[default]
    Normal,
    Axis,
    Head,
    Beam,
    Filter,
    FilterBeam,
    FilterColor,
    FilterGobo,
    FilterShaper,
    Reference,
    Media,
    Display,
    Laser,
    #[serde(other)]
    Other,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DmxBreakOffset {
    /// 1-based GDTF DMXBreak (0 or 1 for primary break).
    #[serde(default)]
    pub dmx_break: u16,
    /// 1-based GDTF DMXOffset within the break (1 means +0 shift).
    #[serde(default)]
    pub dmx_offset: u16,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BeamMeta {
    #[serde(default, alias = "beam_angle")]
    pub beam_angle_deg: f32,
    #[serde(default, alias = "field_angle")]
    pub field_angle_deg: f32,
    #[serde(default, alias = "luminous_flux")]
    pub luminous_flux_lm: f32,
    #[serde(default, alias = "color_temp")]
    pub color_temp_k: f32,
    #[serde(default)]
    pub beam_radius_m: f32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lamp_type: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub beam_type: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeometryNode {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default)]
    pub kind: GeometryKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<usize>,
    /// Row-major 3x4 affine transform in Lumora local Y-up meters (`[r00,r01,r02,tx, r10,r11,r12,ty, r20,r21,r22,tz]`).
    #[serde(default = "default_mat3x4", skip_serializing_if = "is_identity_mat3x4")]
    pub matrix: [f32; 12],
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ref_geometry: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breaks: Vec<DmxBreakOffset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam: Option<BeamMeta>,
}
impl Default for GeometryNode {
    fn default() -> Self {
        Self {
            name: String::new(),
            model: String::new(),
            kind: GeometryKind::Normal,
            parent: None,
            matrix: IDENTITY_MAT3X4,
            ref_geometry: String::new(),
            breaks: vec![],
            beam: None,
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellMount {
    #[default]
    Static,
    MovingHead,
    SubHead,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CellChannels {
    #[serde(default, skip_serializing_if = "Option::is_none")] pub dimmer: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub dimmer_fine: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub red: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub red_fine: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub green: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub green_fine: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub blue: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub blue_fine: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub white: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub white_fine: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub amber: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub uv: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub cyan: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub magenta: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub yellow: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub strobe: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub pan: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub pan_fine: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub tilt: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub tilt_fine: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub zoom: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub zoom_fine: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub extra: Vec<(String, u16)>,
}
impl CellChannels {
    #[allow(dead_code)]
    pub fn first_channel(&self) -> Option<u16> {
        let fixed = [
            self.dimmer, self.dimmer_fine, self.red, self.red_fine, self.green, self.green_fine,
            self.blue, self.blue_fine, self.white, self.white_fine, self.amber, self.uv,
            self.cyan, self.magenta, self.yellow, self.strobe, self.pan, self.pan_fine,
            self.tilt, self.tilt_fine, self.zoom, self.zoom_fine,
        ];
        fixed.into_iter().flatten().chain(self.extra.iter().map(|(_, o)| *o)).min()
    }
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.first_channel().is_none()
    }
    #[allow(dead_code)]
    pub fn assign(&mut self, attr: &str, offsets: &[u16]) {
        let Some(&c) = offsets.first() else { return };
        let f = offsets.get(1).copied();
        let low = attr.to_ascii_lowercase();
        match low.as_str() {
            "dimmer" => { self.dimmer.get_or_insert(c); if let Some(v) = f { self.dimmer_fine.get_or_insert(v); } }
            "dimmerfine" => { self.dimmer_fine.get_or_insert(c); }
            "red" | "coloradd_r" | "colorrgb_r" | "colorrgb1" => { self.red.get_or_insert(c); if let Some(v) = f { self.red_fine.get_or_insert(v); } }
            "redfine" => { self.red_fine.get_or_insert(c); }
            "green" | "coloradd_g" | "colorrgb_g" | "colorrgb2" => { self.green.get_or_insert(c); if let Some(v) = f { self.green_fine.get_or_insert(v); } }
            "greenfine" => { self.green_fine.get_or_insert(c); }
            "blue" | "coloradd_b" | "colorrgb_b" | "colorrgb3" => { self.blue.get_or_insert(c); if let Some(v) = f { self.blue_fine.get_or_insert(v); } }
            "bluefine" => { self.blue_fine.get_or_insert(c); }
            "white" | "coloradd_w" | "colorrgb_w" | "colorrgb5" | "coloradd_cw" | "coloradd_ww" => { self.white.get_or_insert(c); if let Some(v) = f { self.white_fine.get_or_insert(v); } }
            "whitefine" => { self.white_fine.get_or_insert(c); }
            "amber" | "coloradd_ry" | "coloradd_a" | "colorrgb_a" | "colorrgb4" => { self.amber.get_or_insert(c); }
            "uv" | "coloradd_uv" | "colorrgb_uv" => { self.uv.get_or_insert(c); }
            "cyan" | "colorsub_c" => { self.cyan.get_or_insert(c); }
            "magenta" | "colorsub_m" => { self.magenta.get_or_insert(c); }
            "yellow" | "colorsub_y" => { self.yellow.get_or_insert(c); }
            "strobe" | "shutter" | "shutter1" | "shutter1strobe" => { self.strobe.get_or_insert(c); }
            "pan" => { self.pan.get_or_insert(c); if let Some(v) = f { self.pan_fine.get_or_insert(v); } }
            "panfine" => { self.pan_fine.get_or_insert(c); }
            "tilt" => { self.tilt.get_or_insert(c); if let Some(v) = f { self.tilt_fine.get_or_insert(v); } }
            "tiltfine" => { self.tilt_fine.get_or_insert(c); }
            "zoom" => { self.zoom.get_or_insert(c); if let Some(v) = f { self.zoom_fine.get_or_insert(v); } }
            "zoomfine" => { self.zoom_fine.get_or_insert(c); }
            _ if !attr.is_empty() && !self.extra.iter().any(|(a, o)| a == attr && *o == c) => {
                self.extra.push((attr.to_string(), c));
            }
            _ => {}
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeometryCell {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default)]
    pub order: u16,
    #[serde(default)]
    pub local_pos: V,
    #[serde(default = "default_cell_dir")]
    pub local_dir: V,
    #[serde(default = "default_cell_radius")]
    pub radius: f32,
    #[serde(default)]
    pub mount: CellMount,
    #[serde(default)]
    pub dmx_break: u16,
    #[serde(default)]
    pub channel_offsets: CellChannels,
}
impl Default for GeometryCell {
    fn default() -> Self {
        Self {
            name: String::new(),
            order: 0,
            local_pos: V::default(),
            local_dir: default_cell_dir(),
            radius: default_cell_radius(),
            mount: CellMount::Static,
            dmx_break: 0,
            channel_offsets: CellChannels::default(),
        }
    }
}

#[allow(dead_code)]
pub type CellSpec = GeometryCell;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CellState {
    pub rgb: [u8; 3],
    pub dim: f32,
    pub white: u8,
    pub amber: u8,
    pub uv: u8,
    pub strobe: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pan: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f32>,
}
impl Default for CellState {
    fn default() -> Self {
        Self {
            rgb: [255, 255, 255],
            dim: 0.,
            white: 0,
            amber: 0,
            uv: 0,
            strobe: 0.,
            pan: None,
            tilt: None,
            zoom: None,
        }
    }
}
impl CellState {
    #[allow(dead_code)]
    pub fn rendered_rgb(self) -> [u8; 3] {
        let [r, g, b] = self.rgb.map(f32::from);
        let (w, a, u) = (self.white as f32, self.amber as f32, self.uv as f32);
        [r + w + a + 0.45 * u, g + w + 0.75 * a, b + w + u]
            .map(|x| (x * self.dim).clamp(0., 255.) as u8)
    }
}

pub const MAX_GDTF_PROFILE_TRIS: usize = 4_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FixtureModelMesh {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Width (X), height (Y), depth (Z) in local metres.
    #[serde(default)]
    pub dims: [f32; 3],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tris: Vec<[[f32; 3]; 3]>,
}

#[derive(Clone,Serialize,Deserialize,Debug,PartialEq)]
pub struct Profile{
    #[serde(default,skip_serializing_if="Vec::is_empty")]pub mode_masters:Vec<[u16;6]>,
    #[serde(default)]pub dmx_break:u16,
    #[serde(default,skip_serializing_if="crate::physics::Calibration::is_default")]pub physics:crate::physics::Calibration,pub name:String,pub kind:String,pub channels:Vec<String>,pub pan:f32,pub tilt:f32,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub defaults:Vec<u8>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub labels:Vec<String>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub wheel:Vec<(u8,[u8;3])>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub shutter:Vec<ShutterRange>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub gobos:Vec<crate::optics::GoboSlot>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub prism_on:Vec<[u8;2]>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub frost_range:Option<[u8;2]>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub lamp_on:Option<u8>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub lamp_off:Option<u8>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub reset_val:Option<u8>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub rainbow_vals:Vec<(String,u16,u8)>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub ring_slots:Vec<(u8,String)>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub auto_programs:Vec<(u8,u8)>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub speed_links:Vec<(u16,u16)>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub macros:Vec<(u8,String)>,
    /// Imported without a fixture type (GDTF, or QXF/OFL of an unknown type) and with channels the
    /// importer could not identify: those channels could be laser or pyro controls, so the lock holds them.
    #[serde(default,skip_serializing_if="std::ops::Not::not")] pub unverified:bool,
    #[serde(default)] pub pan_speed_dps:f32,
    #[serde(default)] pub tilt_speed_dps:f32,
    #[serde(default)] pub luminous_flux_lm:f32,
    #[serde(default)] pub beam_angle_deg:f32,
    #[serde(default)] pub field_angle_deg:f32,
    #[serde(default)] pub color_temp_k:f32,
    #[serde(default)] pub zoom_min_deg:f32,
    #[serde(default)] pub zoom_max_deg:f32,
    #[serde(default,skip_serializing_if="String::is_empty")] pub manufacturer:String,
    #[serde(default,skip_serializing_if="String::is_empty")] pub model_name:String,
    #[serde(default,skip_serializing_if="String::is_empty")] pub gdtf_mode:String,
    #[serde(default,skip_serializing_if="String::is_empty")] pub fixture_type_id:String,
    #[serde(default,skip_serializing_if="String::is_empty")] pub gdtf_spec:String,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub channel_functions:Vec<ChannelFunction>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub wheels:Vec<Wheel>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub geometries:Vec<GeometryNode>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub models:Vec<FixtureModelMesh>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] pub cells:Vec<GeometryCell>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub photometry:Option<PhotometryLut>,
}

fn default_photometry_source_tag() -> String {
    "giá trị giả định — cần đo/kiểm tra với datasheet".to_string()
}

/// 64-sample normalized radial candela curve (`0..=field_half_deg`) for P5.1 IES/GDTF photometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PhotometryLut {
    pub samples: Vec<f32>,
    #[serde(default)]
    pub lumens: f32,
    #[serde(default)]
    pub beam_angle_deg: f32,
    #[serde(default)]
    pub field_angle_deg: f32,
    #[serde(default = "default_photometry_source_tag")]
    pub source_tag: String,
}
impl Default for Profile{fn default()->Self{Self::new("","Moving head","")}}
#[derive(Clone,Copy,Serialize,Deserialize,Debug,PartialEq)]
#[serde(rename_all="lowercase")]
pub enum ShutterMode { Open, Closed, Strobe, PulseUp, PulseDown, Random }
#[derive(Clone,Copy,Serialize,Deserialize,Debug,PartialEq)]
pub struct ShutterRange { pub from:u8, pub to:u8, pub kind:ShutterMode }
impl Profile{
    /// Effect machines (lasers, fog, haze, confetti, CO2, sparks, flames) fire from the intensity fader instead of emitting a light beam.
    pub fn is_effect(&self)->bool{matches!(self.kind.as_str(),"Laser"|"Fog machine"|"Hazer"|"Confetti"|"CO2 jet"|"Spark machine"|"Flame machine")}
    fn cf_is_hazard(cf: &ChannelFunction) -> bool {
        cf.attribute.eq_ignore_ascii_case("arm")
            || cf.attribute.eq_ignore_ascii_case("laserMode")
            || hazard_text(&cf.name)
            || hazard_text(&cf.attribute)
            || cf.sets.iter().any(|s| hazard_text(&s.name))
    }
    fn cf_is_arm_or_safety(cf: &ChannelFunction) -> bool {
        cf.attribute.eq_ignore_ascii_case("arm")
            || has_word(&cf.name, "arm")
            || has_word(&cf.name, "safety")
            || has_word(&cf.attribute, "arm")
            || has_word(&cf.attribute, "safety")
            || cf.sets.iter().any(|s| has_word(&s.name, "arm") || has_word(&s.name, "safety"))
    }
    /// Pyro and laser machines (flame, CO2, spark, confetti, laser), which the pyro lock holds at zero.
    /// The bundled library, GDTF/QXF imports and CSV patches do not always set an effect kind, so the
    /// kind (any case), the profile name, channel labels, channel functions/sets and the safety-arm /
    /// laser-mode channels all count. It errs toward locking: a light whose name says "laser" or "spark" is locked too.
    pub fn is_pyro(&self)->bool{
        self.channels.iter().any(|c|c=="arm"||c=="laserMode")
            ||hazard_text(&self.kind)||hazard_text(&self.name)||self.labels.iter().any(|l|hazard_text(l))
            ||self.channel_functions.iter().any(Self::cf_is_hazard)
            ||self.unverified
    }
    /// A pyro/laser machine as a whole: an effect kind (any case), or a safety/arm channel.
    pub fn pyro_whole(&self)->bool{
        self.unverified||["laser","flame machine","co2 jet","spark machine","confetti"].iter().any(|k|self.kind.eq_ignore_ascii_case(k))
            ||self.channels.iter().any(|c|c=="arm")||self.labels.iter().any(|l|has_word(l,"arm")||has_word(l,"safety"))
            ||self.channel_functions.iter().any(Self::cf_is_arm_or_safety)
    }

    pub fn new(name:&str,kind:&str,attrs:&str)->Self{Self{mode_masters:vec![],dmx_break:0,physics:Default::default(),name:name.into(),kind:kind.into(),channels:attrs.split_whitespace().map(String::from).collect(),pan:540.,tilt:270.,defaults:vec![],labels:vec![],wheel:vec![],shutter:vec![],gobos:vec![],prism_on:vec![],frost_range:None,lamp_on:None,lamp_off:None,reset_val:None,rainbow_vals:vec![],ring_slots:vec![],auto_programs:vec![],speed_links:vec![],macros:vec![],unverified:false,pan_speed_dps:0.,tilt_speed_dps:0.,luminous_flux_lm:0.,beam_angle_deg:0.,field_angle_deg:0.,color_temp_k:0.,zoom_min_deg:0.,zoom_max_deg:0.,manufacturer:String::new(),model_name:String::new(),gdtf_mode:String::new(),fixture_type_id:String::new(),gdtf_spec:String::new(),channel_functions:vec![],wheels:vec![],geometries:vec![],models:vec![],cells:vec![],photometry:None}}
    /// Deterministic multi-cell expansion from `cells` or the `geometries` arena (`GeometryReference` + `Break` +
    /// `ChannelFunction.geometry`). Returns an empty `Vec` for legacy profiles without geometry/cell definitions.
    #[allow(dead_code)]
    pub fn cells(&self) -> Vec<CellSpec> {
        if !self.cells.is_empty() {
            let mut out = self.cells.clone();
            out.sort_by_key(|c| c.order);
            return out;
        }
        let mut cells = self.geometry_cells(&mut |_, _, _| {});
        for (i, c) in cells.iter_mut().enumerate() { c.order = i as u16; }
        cells
    }

    /// Visit instantiated nodes (including references) in parent-first order. The
    /// sorted cells retain their visit index until the caller assigns DMX order.
    pub(crate) fn geometry_cells(
        &self, visit_node: &mut dyn FnMut(&GeometryNode, [f32; 12], usize),
    ) -> Vec<CellSpec> {
        if self.geometries.is_empty() {
            return vec![];
        }
        let n = self.geometries.len();
        let mut children: Vec<Vec<usize>> = vec![vec![]; n];
        let mut roots = Vec::new();
        let mut name_to_idx: BTreeMap<&str, usize> = BTreeMap::new();
        let mut referenced_templates: BTreeSet<&str> = BTreeSet::new();
        for (i, g) in self.geometries.iter().enumerate() {
            if !g.name.is_empty() {
                name_to_idx.entry(g.name.as_str()).or_insert(i);
            }
            if g.kind == GeometryKind::Reference && !g.ref_geometry.is_empty() {
                referenced_templates.insert(g.ref_geometry.as_str());
            }
            match g.parent {
                Some(p) if p < n && p != i => children[p].push(i),
                _ => roots.push(i),
            }
        }
        let non_template_roots: Vec<usize> = roots
            .iter()
            .copied()
            .filter(|&r| !referenced_templates.contains(self.geometries[r].name.as_str()))
            .collect();
        let start_roots = if non_template_roots.is_empty() { roots } else { non_template_roots };
        let has_pan_tilt = self.channels.iter().any(|c| matches!(c.as_str(), "pan" | "tilt"));
        let ch_len = self.channels.len();

        struct ExpandCtx<'a> {
            visit_node: &'a mut dyn FnMut(&GeometryNode, [f32; 12], usize),
            pf: &'a Profile,
            children: &'a [Vec<usize>],
            name_to_idx: &'a BTreeMap<&'a str, usize>,
            has_pan_tilt: bool,
            ch_len: usize,
            out: Vec<(u16, u16, usize, GeometryCell)>,
        }
        impl<'a> ExpandCtx<'a> {
            fn collect_channels(&self, geom_names: &[&str], shift: u16, active_break: u16) -> CellChannels {
                let mut ch = CellChannels::default();
                let break_matches = self.pf.dmx_break == 0 || active_break == 0 || active_break == self.pf.dmx_break;
                if !break_matches {
                    return ch;
                }
                for cf in &self.pf.channel_functions {
                    if cf.offsets.is_empty() || cf.geometry.is_empty() {
                        continue;
                    }
                    if !geom_names.iter().any(|&g| !g.is_empty() && cf.geometry == g) {
                        continue;
                    }
                    let mut shifted = Vec::with_capacity(cf.offsets.len());
                    let mut ok = true;
                    for &o in &cf.offsets {
                        let Some(s) = o.checked_add(shift) else { ok = false; break };
                        if self.ch_len > 0 && (s as usize) >= self.ch_len {
                            ok = false;
                            break;
                        }
                        shifted.push(s);
                    }
                    if ok {
                        let attr = if !cf.attribute.is_empty() { cf.attribute.as_str() } else { cf.name.as_str() };
                        ch.assign(attr, &shifted);
                    }
                }
                ch
            }
            #[allow(clippy::too_many_arguments)]
            fn visit(
                &mut self,
                idx: usize,
                parent_mat: [f32; 12],
                dmx_break: u16,
                dmx_shift: u16,
                axis_depth: u8,
                axis_under_ref: u8,
                under_ref: bool,
                ref_name: Option<&'a str>,
                ancestor_names: &mut Vec<&'a str>,
                stack: &mut Vec<usize>,
            ) {
                if self.out.len() >= 512 || stack.len() >= 32 || stack.contains(&idx) {
                    return;
                }
                let node = &self.pf.geometries[idx];
                let mat = mat3x4_mul(parent_mat, node.matrix);
                (self.visit_node)(node, mat, stack.len());
                let is_axis = matches!(node.kind, GeometryKind::Axis | GeometryKind::Head);
                let next_axis = axis_depth.saturating_add(u8::from(is_axis));
                let next_axis_ref = if under_ref {
                    axis_under_ref.saturating_add(u8::from(is_axis))
                } else {
                    axis_under_ref
                };
                stack.push(idx);
                if !node.name.is_empty() {
                    ancestor_names.push(node.name.as_str());
                }
                match node.kind {
                    GeometryKind::Reference => {
                        if let Some(&tpl_idx) = self.name_to_idx.get(node.ref_geometry.as_str()) {
                            let chosen_break = if self.pf.dmx_break > 0 {
                                node.breaks.iter().find(|b| b.dmx_break == self.pf.dmx_break).copied()
                            } else {
                                node.breaks.iter().find(|b| b.dmx_break <= 1).copied().or_else(|| node.breaks.first().copied())
                            };
                            let (br, add_shift) = match chosen_break {
                                Some(b) => (b.dmx_break, b.dmx_offset.saturating_sub(1)),
                                None => (dmx_break, 0),
                            };
                            let next_shift = dmx_shift.saturating_add(add_shift);
                            let rname = if !node.name.is_empty() { Some(node.name.as_str()) } else { ref_name };
                            self.visit(tpl_idx, mat, br, next_shift, next_axis, next_axis_ref, true, rname, ancestor_names, stack);
                        }
                    }
                    GeometryKind::Beam => {
                        let local_pos = v(mat[3], mat[7], mat[11]);
                        let raw_dir = v(-mat[1], -mat[5], -mat[9]);
                        let local_dir = if raw_dir.len() > 1e-5 { raw_dir.unit() } else { default_cell_dir() };
                        let radius = node.beam.as_ref().map(|b| b.beam_radius_m).filter(|&r| r.is_finite() && r > 0.0).unwrap_or_else(default_cell_radius);
                        let mut ch = CellChannels::default();
                        // Prefer direct functions bound to the GeometryReference instance name (already shifted).
                        if let Some(rn) = ref_name {
                            ch = self.collect_channels(&[rn], 0, dmx_break);
                        }
                        // Otherwise resolve template/beam functions with accumulated DMX shift.
                        if ch.is_empty() {
                            let mut names: Vec<&str> = Vec::new();
                            if !node.name.is_empty() { names.push(node.name.as_str()); }
                            if under_ref {
                                if let Some(&parent_n) = ancestor_names.iter().rev().nth(1) {
                                    names.push(parent_n);
                                }
                            }
                            ch = self.collect_channels(&names, dmx_shift, dmx_break);
                        }
                        if ch.is_empty() && !under_ref {
                            ch = self.collect_channels(ancestor_names, dmx_shift, dmx_break);
                        }
                        let mount = if under_ref && (ch.pan.is_some() || ch.tilt.is_some() || (next_axis_ref > 0 && self.has_pan_tilt)) {
                            CellMount::SubHead
                        } else if self.has_pan_tilt && next_axis > 0 {
                            CellMount::MovingHead
                        } else {
                            CellMount::Static
                        };
                        let cell_name = match (ref_name, node.name.is_empty()) {
                            (Some(rn), false) if rn != node.name => format!("{rn}.{}", node.name),
                            (Some(rn), _) => rn.to_string(),
                            (None, false) => node.name.clone(),
                            (None, true) => format!("Cell {}", self.out.len() + 1),
                        };
                        let visit_ord = self.out.len();
                        let sort_ch = ch.first_channel().unwrap_or(u16::MAX);
                        let cell_break = if dmx_break > 0 { dmx_break } else { self.pf.dmx_break };
                        self.out.push((
                            cell_break,
                            sort_ch,
                            visit_ord,
                            GeometryCell {
                                name: cell_name,
                                order: visit_ord as u16,
                                local_pos,
                                local_dir,
                                radius,
                                mount,
                                dmx_break: cell_break,
                                channel_offsets: ch,
                            },
                        ));
                    }
                    _ => {}
                }
                for &child in &self.children[idx] {
                    self.visit(child, mat, dmx_break, dmx_shift, next_axis, next_axis_ref, under_ref, ref_name, ancestor_names, stack);
                }
                if !node.name.is_empty() {
                    ancestor_names.pop();
                }
                stack.pop();
            }
        }

        let mut ctx = ExpandCtx {
            visit_node,
            pf: self,
            children: &children,
            name_to_idx: &name_to_idx,
            has_pan_tilt,
            ch_len,
            out: Vec::new(),
        };
        let mut ancestor_names = Vec::new();
        let mut stack = Vec::new();
        for r in start_roots {
            ctx.visit(r, IDENTITY_MAT3X4, self.dmx_break, 0, 0, 0, false, None, &mut ancestor_names, &mut stack);
        }
        ctx.out.sort_by_key(|(br, ch, ord, _)| (*br, *ch, *ord));
        ctx.out.into_iter().map(|(_, _, _, c)| c).collect()
    }
    #[allow(dead_code)]
    pub fn validate_extensions(&self) -> Result<(), String> {
        let ch_len = self.channels.len();
        if self.channel_functions.len() > 4096 {
            return Err("Too many channel functions in profile.".into());
        }
        for cf in &self.channel_functions {
            if cf.offsets.len() > 4 {
                return Err(format!("Channel function '{}' exceeds 32-bit DMX width.", cf.name));
            }
            if ch_len > 0 && cf.offsets.iter().any(|&o| (o as usize) >= ch_len) {
                return Err(format!("Channel function '{}' references an out-of-range channel offset.", cf.name));
            }
            if cf.dmx_from > cf.dmx_to {
                return Err(format!("Channel function '{}' has inverted DMX range.", cf.name));
            }
            for opt in [cf.phys_from, cf.phys_to, cf.real_fade, cf.real_accel] {
                if let Some(v) = opt {
                    if !v.is_finite() {
                        return Err(format!("Channel function '{}' contains a non-finite physical value.", cf.name));
                    }
                }
            }
            if let Some(mm) = &cf.mode_master {
                if mm.target_offsets.len() > 4 || (ch_len > 0 && mm.target_offsets.iter().any(|&o| (o as usize) >= ch_len)) || mm.from > mm.to {
                    return Err(format!("Channel function '{}' has an invalid ModeMaster rule.", cf.name));
                }
            }
            for s in &cf.sets {
                if s.dmx_from > s.dmx_to
                    || s.phys_from.is_some_and(|v| !v.is_finite())
                    || s.phys_to.is_some_and(|v| !v.is_finite())
                {
                    return Err(format!("Channel set '{}' has invalid DMX or physical bounds.", s.name));
                }
            }
        }
        if self.wheels.len() > 64 {
            return Err("Too many wheels in profile.".into());
        }
        for w in &self.wheels {
            for sl in &w.slots {
                if sl.color_xyy.is_some_and(|c| !c.iter().all(|x| x.is_finite())) {
                    return Err(format!("Wheel '{}' slot '{}' has non-finite CIE xyY color.", w.name, sl.name));
                }
            }
        }
        if self.geometries.len() > 2048 {
            return Err("Too many geometry nodes in profile.".into());
        }
        if self.models.iter().map(|m| m.tris.len()).sum::<usize>() > MAX_GDTF_PROFILE_TRIS {
            return Err("Too many triangles in fixture models.".into());
        }
        for model in &self.models {
            if !model.dims.iter().all(|&d| d.is_finite() && d >= 0.)
                || !model.tris.iter().flatten().flatten().all(|x| x.is_finite())
            {
                return Err(format!("Invalid fixture model '{}'.", model.name));
            }
        }
        let gn = self.geometries.len();
        for (i, g) in self.geometries.iter().enumerate() {
            if !g.matrix.iter().all(|x| x.is_finite()) {
                return Err(format!("Geometry '{}' contains a non-finite matrix.", g.name));
            }
            if let Some(b) = &g.beam {
                if ![b.beam_angle_deg, b.field_angle_deg, b.luminous_flux_lm, b.color_temp_k, b.beam_radius_m].iter().all(|x| x.is_finite()) {
                    return Err(format!("Geometry '{}' contains non-finite beam metadata.", g.name));
                }
            }
            let mut cur = g.parent;
            let mut steps = 0usize;
            while let Some(p) = cur {
                if p >= gn || p == i || steps >= gn {
                    return Err(format!("Geometry '{}' has an invalid or cyclic parent link.", g.name));
                }
                cur = self.geometries[p].parent;
                steps += 1;
            }
        }
        if self.cells.len() > 512 {
            return Err("Too many geometry cells in profile.".into());
        }
        for c in &self.cells {
            if !c.local_pos.finite() || !c.local_dir.finite() || !c.radius.is_finite() || c.radius < 0.0 {
                return Err(format!("Geometry cell '{}' has non-finite transform or radius.", c.name));
            }
        }
        Ok(())
    }
    #[allow(dead_code)]
    pub fn effective_pan_speed(&self)->f32{
        if self.pan_speed_dps>0.0{return self.pan_speed_dps}
        match self.kind.as_str(){"Beam"=>360.,"Scanner"=>720.,"Wash"=>260.,"Spot"=>220.,_=>240.}
    }
    #[allow(dead_code)]
    pub fn effective_tilt_speed(&self)->f32{
        if self.tilt_speed_dps>0.0{return self.tilt_speed_dps}
        match self.kind.as_str(){"Beam"=>280.,"Scanner"=>600.,"Wash"=>200.,"Spot"=>170.,_=>180.}
    }
    #[allow(dead_code)]
    pub fn effective_lumens(&self)->f32{
        if self.luminous_flux_lm>0.0{return self.luminous_flux_lm}
        match self.kind.as_str(){"Beam"=>28000.,"Blinder"|"Strobe"=>35000.,"Spot"|"Moving head"=>18000.,"Wash"=>12000.,"Scanner"=>10000.,"Pixel bar"=>6000.,_=>12000.}
    }
    #[allow(dead_code)]
    pub fn effective_beam_field_deg(&self)->(f32,f32){
        if self.beam_angle_deg>0.0&&self.field_angle_deg>0.0{return (self.beam_angle_deg,self.field_angle_deg.max(self.beam_angle_deg))}
        if self.beam_angle_deg>0.0{return (self.beam_angle_deg,(self.beam_angle_deg*1.45).min(120.))}
        match self.kind.as_str(){"Beam"=>(2.5,4.0),"Scanner"=>(12.,16.),"Profile"=>(16.,18.),"Spot"|"Moving head"=>(14.,22.),"Wash"=>(25.,48.),"Pixel bar"=>(30.,60.),"Blinder"|"Strobe"=>(45.,85.),_=>(18.,30.)}
    }
    pub fn validate_axes(&self)->Result<(),String>{
        for (name,functions) in [("panFine",&self.physics.pan_functions),("tiltFine",&self.physics.tilt_functions)]{
            let max=if self.channels.iter().any(|a|a==name){65535}else{255};
            if functions.len()>512 || functions.windows(2).any(|w| w[0].1>=w[1].0)
                || functions.iter().any(|&(lo,hi,a,b)|lo>hi||hi>max||!(-1080.0..=1080.).contains(&a)||!(-1080.0..=1080.).contains(&b)){
                return Err(format!("Invalid channel function for {name}"))
            }
        }
        Ok(())
    }
    pub fn validate_startup_safety(&self)->Result<(),String>{
        self.validate_axes()?;
        self.validate_extensions()?;
        self.physics.validate()?;
        if let Some(rv)=self.reset_val{
            for (i,attr) in self.channels.iter().enumerate(){
                if matches!(attr.as_str(),"reset"|"lamp"){
                    let d=self.defaults.get(i).copied().unwrap_or(0);
                    if rv.abs_diff(d)<=5{
                        return Err(format!("Profile '{}' channel {} ('{}') default {} is within ±5 of reset value {}.",self.name,i+1,attr,d,rv));
                    }
                }
            }
        }
        Ok(())
    }
    pub fn default_byte(&self,attr:&str)->Option<u8>{
        self.channels.iter().position(|a|a==attr).and_then(|i|self.defaults.get(i).copied())
    }
    pub fn look(&self,value:impl Fn(&str)->Option<u8>,intensity:u8)->Program{
        let byte=|key:&str,fallback|value(key).or_else(||self.default_byte(key)).unwrap_or(fallback);
        let has_ch=|key:&str|self.channels.iter().any(|a|a==key);
        let axis=|key,fine,range|((u16::from_be_bytes([byte(key,128),byte(fine,0)]) as f32/65535.)-0.5)*range;
        let mut rgb=[byte("red",255),byte("green",255),byte("blue",255)];
        if !self.channels.iter().any(|a|matches!(a.as_str(),"red"|"green"|"blue"|"white")){
            rgb=self.wheel_color(byte("colorWheel",0));
            for (i,key) in ["cyan","magenta","yellow"].iter().enumerate(){rgb[i]=(rgb[i] as u16*(255-byte(key,0)) as u16/255) as u8;}
        }
        let dim_coarse=value("dimmer").unwrap_or(intensity);
        let dim=if has_ch("dimmerFine"){u16::from_be_bytes([dim_coarse,byte("dimmerFine",0)]) as f32/65535.}else{dim_coarse as f32/255.};
        let zoom_coarse=byte("zoom",0);
        let zoom=if has_ch("zoomFine"){u16::from_be_bytes([zoom_coarse,byte("zoomFine",0)]) as f32/65535.}else{zoom_coarse as f32/255.};
        let focus_coarse=byte("focus",128);
        let focus=if has_ch("focusFine"){((u16::from_be_bytes([focus_coarse,byte("focusFine",0)]) as f32/65535.)*255.).round() as u8}else{focus_coarse};
        let cto=value("cto").or_else(||value("ctc")).or_else(||self.default_byte("cto")).or_else(||self.default_byte("ctc")).unwrap_or(0);
        Program{rgb,dim,pan:axis("pan","panFine",self.pan),tilt:axis("tilt","tiltFine",self.tilt),
            white:byte("white",0),amber:byte("amber",0),uv:byte("uv",0),zoom,gobo:byte("gobo",0),
            prism:byte("prism",0),frost:byte("frost",0),focus,gobo_rot:byte("goboRotation",0),prism_rot:byte("prismRotation",0),
            strobe:byte("strobe",0) as f32/255.,iris:byte("iris",255),cto,pt_speed:byte("speed",0),..Default::default()}
    }
    pub fn wheel_only(&self)->bool{
        !self.wheel.is_empty() && !self.channels.iter().any(|a|matches!(a.as_str(),"red"|"green"|"blue"|"cyan"|"magenta"|"yellow"))
    }
    /// The encoder, preview and jump mask must choose the same physical slot.
    pub fn nearest_wheel(&self,rgb:[u8;3])->usize{
        self.wheel.iter().enumerate().min_by_key(|(_,(_,swatch))|rgb.iter().zip(swatch)
            .map(|(&a,&b)|(a as i32-b as i32).pow(2)).sum::<i32>()).map_or(0,|(i,_)|i)
    }
    pub fn wheel_color(&self,byte:u8)->[u8;3]{
        self.wheel.iter().min_by_key(|(v,_)|v.abs_diff(byte)).map_or([255;3],|(_,c)|*c)
    }
    pub fn shutter_byte(&self,i:usize,p:&Program)->u8{
        let raw = (p.strobe.clamp(0.0, 1.0) * 255.0).round() as u8;
        if p.from_dmx{return raw}
        let def = self.defaults.get(i).copied().unwrap_or(0);
        if !self.shutter.is_empty() {
            let in_open_or_closed = self.shutter.iter().any(|r| {
                matches!(r.kind, ShutterMode::Open | ShutterMode::Closed) && (r.from..=r.to).contains(&raw)
            });
            if raw == def || in_open_or_closed || self.shutter.iter().any(|r| matches!(r.kind,ShutterMode::PulseUp|ShutterMode::PulseDown|ShutterMode::Random) && (r.from..=r.to).contains(&raw)) {
                raw
            } else if p.strobe > 0.01 {
                if let Some(sr) = self.shutter.iter().find(|r| r.kind == ShutterMode::Strobe) {
                    (sr.from as f32 + sr.to.saturating_sub(sr.from) as f32 * p.strobe.clamp(0.0, 1.0)).round() as u8
                } else {
                    raw
                }
            } else if !self.channels.iter().any(|a|a=="dimmer") && p.dim <= 0.001 {
                if let Some(cr) = self.shutter.iter().find(|r| r.kind == ShutterMode::Closed) {
                    ((cr.from as u16 + cr.to as u16) / 2) as u8
                } else {
                    def
                }
            } else if let Some(or) = self.shutter.iter().find(|r| r.kind == ShutterMode::Open) {
                ((or.from as u16 + or.to as u16) / 2) as u8
            } else {
                def
            }
        } else if self.channels[i]=="shutter" && p.strobe <= 0.01 {
            self.defaults.get(i).copied().unwrap_or(255)
        } else {
            raw
        }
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
pub struct Fixture{#[serde(default,skip_serializing_if="String::is_empty")]pub mvr_uuid:String,pub id:u32,pub name:String,pub profile:usize,pub universe:u16,pub address:u16,pub pos:V,pub rot:V,pub home:Program,#[serde(default)] pub invert_pan:bool,#[serde(default)] pub invert_tilt:bool,#[serde(default,skip_serializing_if="BTreeMap::is_empty")] pub channels:BTreeMap<usize,u8>,#[serde(default,skip_serializing_if="std::ops::Not::not")] pub blackout_color_jump:bool,#[serde(default,skip_serializing_if="std::ops::Not::not")] pub blackout_gobo_jump:bool,#[serde(default,skip_serializing_if="Option::is_none")] pub front_display:Option<[f32;2]>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] pub swap_pan_tilt:bool,
    #[serde(default)] pub pan_offset:f32,
    #[serde(default)] pub tilt_offset:f32,
    #[serde(default,skip_serializing_if="Option::is_none")] pub pan_limit:Option<[f32;2]>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub tilt_limit:Option<[f32;2]>,
    #[serde(default)] pub dimmer_curve:DimmerCurve,
    #[serde(default,skip_serializing_if="String::is_empty")] pub fixture_id:String,
    #[serde(default,skip_serializing_if="String::is_empty")] pub mvr_layer:String,
    #[serde(default,skip_serializing_if="String::is_empty")] pub mvr_class:String,
}
impl Fixture {
    #[allow(dead_code)]
    pub fn is_unpatched(&self) -> bool {
        self.universe == 0 && self.address == 0
    }
}
fn triangles_empty(t:&Arc<Vec<[V;3]>>)->bool{t.is_empty()}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
pub struct Object{
    #[serde(default,skip_serializing_if="String::is_empty")] pub mvr_uuid:String,
    #[serde(default,skip_serializing_if="String::is_empty")] pub mvr_layer:String,
    #[serde(default,skip_serializing_if="String::is_empty")] pub mvr_class:String,
    pub id:u32,pub kind:String,pub name:String,pub pos:V,pub size:V,pub rot:V,pub color:[u8;3],#[serde(default,skip_serializing_if="triangles_empty")] pub triangles:Arc<Vec<[V;3]>>,
    #[serde(flatten)] pub surface:crate::stage_tools::Finish,
}
pub const OBJECTS:&[(&str,V)]=&[
    ("Truss",v(3.,0.29,0.29)),("Truss ring",v(4.29,0.29,4.29)),("Corner",v(0.29,0.29,0.29)),("Tower",v(0.29,5.,0.29)),("LED wall",v(4.,2.,0.08)),("Case",v(1.2,0.6,0.6)),("Riser",v(2.,0.4,1.)),("Speaker",v(0.439,0.736,0.44)),("Booth",v(2.,1.05,0.8)),("Audience",v(10.,1.8,8.)),("Scaffold",v(10.28,4.,4.14)),("Hoist",v(2.6,5.,2.6)),("Barrier",v(10.,1.1,0.55)),("Platform",v(6.,1.2,4.)),("Runway",v(2.,1.2,8.)),("Round stage",v(6.,1.2,6.)),("Floor plan",v(30.,0.01,21.)),("Pool",v(10.,1.4,5.)),("Garden",v(20.,0.03,15.)),("Stairs",v(1.2,1.,1.68)),("Pillar",v(0.4,4.,0.4)),("Wall",v(10.,4.,0.2)),("Roof",v(20.,0.3,15.)),("Pagoda tent",v(5.,4.75,5.)),("Frame tent",v(15.,5.7,20.)),("Round tent",v(15.,8.25,15.)),("Stretch tent",v(12.,5.,18.)),("Floor",v(10.,0.02,10.)),("Drape",v(6.,4.,0.05)),("Mirror ball",v(0.4,0.4,0.4)),("Dance floor",v(6.,0.05,6.)),("LED floor",v(4.,0.08,2.)),("Line array",v(0.72,1.80,0.52)),("Double subwoofer",v(1.20,0.60,0.80)),("Single subwoofer",v(0.60,0.60,0.70)),("Speaker on stand",v(0.65,1.90,0.65)),("Wedge monitor",v(0.55,0.34,0.47)),
    ("Drummer",v(1.8,1.65,1.5)),("Keyboardist",v(1.2,1.72,0.9)),("Guitarist",v(0.7,1.75,0.6)),("Bassist",v(0.7,1.75,0.6)),("Vocalist",v(0.65,1.74,0.6)),("Horn player",v(0.65,1.75,0.65)),("Full band",v(5.0,1.75,2.6)),("DJ booth + DJ",v(2.2,1.75,1.1)),("FOH operator",v(1.8,1.72,1.2)),("Side fill",v(0.9,1.8,0.8)),("Illuminated letters",v(4.2,1.2,0.28)),("LED dance floor",v(6.,0.08,6.)),("L-stairs",v(2.2,1.,2.2)),("Double stairs",v(2.6,1.,1.68)),("Goalpost truss",v(6.,4.5,0.35)),("Arched roof truss",v(8.,5.5,0.35)),("Gable roof truss",v(8.,5.5,0.35))
];
fn default_work_light()->f32{0.18}
fn default_bloom()->f32{0.42}
fn default_floor_gloss()->f32{0.55}
fn default_beam_visibility()->f32{1.}
fn default_lens_flare()->f32{0.65}
fn default_haze_turbulence() -> f32 { 0.65 }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToneMapMode {
    #[default]
    Agx,
    Aces,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShadowQuality {
    Standard,
    #[default]
    High,
}

#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct Stage{pub width:f32,pub depth:f32,pub height:f32,pub rig:f32,pub haze:f32,pub platform:bool,pub backdrop:bool,
    #[serde(default = "f32::default")] pub exposure: f32,
    #[serde(default = "ToneMapMode::default")] pub tone_map: ToneMapMode,
    #[serde(default = "default_haze_turbulence")] pub haze_turbulence: f32,
    #[serde(default = "ShadowQuality::default")] pub shadow_quality: ShadowQuality,
    #[serde(default="default_beam_visibility")]pub beam_visibility:f32,
    #[serde(default="default_work_light")]pub work_light:f32,#[serde(default="default_bloom")]pub bloom:f32,
    #[serde(default="default_floor_gloss")]pub floor_gloss:f32,#[serde(default="default_lens_flare")]pub lens_flare:f32,pub objects:Vec<Object>}
impl Default for Stage {
    fn default() -> Self {
        Self {
            width: 12., depth: 8., height: 1., rig: 6., haze: 0.5, platform: true, backdrop: false,
            exposure: 0., tone_map: ToneMapMode::default(), haze_turbulence: default_haze_turbulence(),
            shadow_quality: ShadowQuality::default(), beam_visibility: default_beam_visibility(),
            work_light: default_work_light(), bloom: default_bloom(), floor_gloss: default_floor_gloss(),
            lens_flare: default_lens_flare(), objects: vec![],
        }
    }
}
pub type Looks=BTreeMap<u32,Program>;
#[allow(dead_code)]
pub type CellLooks=BTreeMap<u32,Vec<CellState>>;
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
pub struct Preset{pub id:u32,pub name:String,pub kind:PresetKind,pub looks:Looks,#[serde(default,skip_serializing_if="Option::is_none")]pub universal:Option<Program>}
fn default_priority()->u8{1}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct Scene{pub id:u32,pub name:String,pub color:[u8;3],pub page:usize,pub flash:bool,pub fade:f32,pub looks:Looks,#[serde(default="full_level")]pub level:f32,#[serde(default)]pub chase:crate::playback::Chase,#[serde(default)]pub merge:MergeMode,#[serde(default,skip_serializing_if="Option::is_none")]pub source_fx:Option<Box<Program>>,#[serde(default="default_priority")]pub priority:u8}
impl Default for Scene{fn default()->Self{Self{id:0,name:String::new(),color:[0;3],page:0,flash:false,fade:0.,looks:Looks::new(),level:0.,chase:Default::default(),merge:MergeMode::default(),source_fx:None,priority:1}}}
fn full_level()->f32{1.}
fn default_tracking()->bool{true}
fn default_mib_fade()->f32{1.0}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct Cue{
    /// Only pinned cues need a persistent identity. The row number can change.
    #[serde(default,skip_serializing_if="Option::is_none")]pub pin:Option<u32>,
    #[serde(default)]pub ending:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]pub generated:Option<bool>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub haze:Option<f32>,pub scene:u32,pub name:String,pub at:f32,pub fade:f32,pub hold:f32,pub follow:bool,
    #[serde(default)]pub track:usize,#[serde(default="timed")]pub timed:bool,#[serde(default)]pub action:CueAction,
    #[serde(default)]pub delay:f32,#[serde(default,skip_serializing_if="Option::is_none")]pub pos_fade:Option<f32>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub color_fade:Option<f32>,#[serde(default,skip_serializing_if="Option::is_none")]pub out_fade:Option<f32>,#[serde(default)]pub mib:bool,
    #[serde(default="default_tracking")]pub tracking:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]pub beam_fade:Option<f32>,
    #[serde(default="default_mib_fade")]pub mib_fade:f32}
impl Default for Cue{fn default()->Self{Self{pin:None,ending:false,generated:None,haze:None,scene:0,name:String::new(),at:0.,fade:0.,hold:0.,follow:false,track:0,timed:false,action:CueAction::default(),delay:0.,pos_fade:None,color_fade:None,out_fade:None,mib:false,tracking:true,beam_fade:None,mib_fade:1.0}}}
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
    pub fn sample(&self,mode:usize,x:f32,y:f32,t:f32)->[u8;3]{
        self.sample_colors(mode,x,y,t,self.colors)
    }
    fn sample_colors(&self,mode:usize,mut x:f32,y:f32,t:f32,colors:[[u8;3];2])->[u8;3]{
        if self.mirrored{x=(x*2.-1.).abs()}
        let phase=t*self.speed*0.15;
        if mode==3 && self.image_w>0 && self.image_h>0 {
            let i=((x-phase).rem_euclid(1.)*self.image_w as f32) as usize;let j=(y.clamp(0.,0.99999)*self.image_h as f32) as usize;
            if let Some(c)=self.image.get(j*self.image_w+i){return *c}
        }
        let k=match mode{1=>((x-0.5).hypot(y-0.5)*5.*self.scale-phase)*TAU,2=>return colors[(((x*8.*self.scale+phase).floor() as i32+(y*4.*self.scale).floor() as i32)&1) as usize],_=>((x+0.35*y)*self.scale-phase)*TAU};
        let g=k.sin()*0.5+0.5;std::array::from_fn(|i|((1.-g)*colors[0][i] as f32+g*colors[1][i] as f32) as u8)
    }
}
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
#[serde(default)]
pub struct Layout2D{pub name:String,pub positions:BTreeMap<u32,[f32;2]>,#[serde(default,skip_serializing_if="BTreeMap::is_empty")]pub grid:BTreeMap<u32,[i32;2]>}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub enum FavoriteKind{Preset,Scene,Cue}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct FavoriteItem{pub kind:FavoriteKind,pub id:u32,pub label:String,
    #[serde(default,skip_serializing_if="Option::is_none")]pub cue_key:Option<u32>}
impl FavoriteItem {
    pub fn cue_index(&self, cues:&[Cue])->Option<usize>{
        if self.kind!=FavoriteKind::Cue {return None;}
        match self.cue_key {
            Some(key) => cues.iter().position(|c| c.pin==Some(key)),
            None => cues.get(self.id as usize).map(|_| self.id as usize),
        }
    }
}
impl Cue {
    pub fn end_time(&self)->f32 {
        let flash=if let CueAction::Strobe{duration,..}=self.action { duration }else{0.};
        self.at + self.delay + self.hold.max(self.fade)
            .max(self.pos_fade.unwrap_or(0.)).max(self.color_fade.unwrap_or(0.))
            .max(self.beam_fade.unwrap_or(0.)).max(self.out_fade.unwrap_or(0.)).max(flash)
    }
    pub fn is_generated(&self)->bool {
        self.generated.unwrap_or_else(||self.name.starts_with(crate::auto_director::AUTO_CUE_PREFIX))
    }
}
fn default_true_val()->bool{true}
fn default_led_weight()->f32{0.45}
fn default_seed_val()->u64{1}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct MediaShowSlot{
    pub id:u32,
    pub name:String,
    pub track:crate::music::Track,
    pub vibe_brief:String,
    #[serde(default)]pub motion_genre:crate::auto_director::MotionGenre,
    #[serde(default)]pub parallel_beams:bool,
    #[serde(default)]pub beam_combo:crate::auto_director::BeamCombo,
    #[serde(default)]pub hit_rate:crate::auto_director::HitRate,
    #[serde(default="default_prism_rays")]pub prism_rays:u8,
    #[serde(default)]pub palette_override:crate::auto_director::PaletteFamily,
    #[serde(default)]pub fan_width:crate::auto_director::FanWidth,
    #[serde(default)]pub prism_mode:crate::auto_director::PrismMode,
    #[serde(default="default_true_val")]pub use_floor_halo:bool,
    #[serde(default)]pub allow_gobo:bool,
    #[serde(default="default_true_val")]pub sync_led_wall:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]pub linked_led_object_id:Option<u32>,
    #[serde(default="default_true_val")]pub allow_strobe:bool,
    #[serde(default="default_true_val")]pub allow_blinder:bool,
    #[serde(default="default_true_val")]pub blackout_before_drop:bool,
    #[serde(default)]pub auto_haze:bool,
    #[serde(default="default_led_weight")]pub led_color_weight:f32,
    #[serde(default="default_seed_val")]pub seed:u64,
    #[serde(default,skip_serializing_if="Vec::is_empty")]pub cues:Vec<Cue>,
}
impl Default for MediaShowSlot{
    fn default()->Self{
        Self{
            id:0,name:String::new(),track:Default::default(),vibe_brief:String::new(),motion_genre:Default::default(),parallel_beams:false,beam_combo:Default::default(),hit_rate:Default::default(),prism_rays:default_prism_rays(),
            palette_override:Default::default(),fan_width:Default::default(),prism_mode:Default::default(),use_floor_halo:true,allow_gobo:false,
            sync_led_wall:true,linked_led_object_id:None,allow_strobe:true,allow_blinder:true,
            blackout_before_drop:true,auto_haze:false,led_color_weight:0.45,seed:1,cues:vec![],
        }
    }
}
#[derive(Clone,Serialize,Deserialize,PartialEq,Debug)]
#[serde(default)]
pub struct Show{
    pub version:u32,pub name:String,pub music:Option<crate::music::Track>,pub midi:Vec<crate::midi::Mapping>,#[serde(default,skip_serializing_if="Vec::is_empty")]pub osc:Vec<crate::osc::OscMapping>,pub stage:Stage,pub profiles:Vec<Profile>,pub fixtures:Vec<Fixture>,pub scenes:Vec<Scene>,pub cues:Vec<Cue>,
    pub on_air:Vec<u32>,pub programmer:Looks,pub groups:Vec<Group>,pub pages:Vec<String>,pub palettes:Vec<(String,Program)>,#[serde(default,skip_serializing_if="Vec::is_empty")]pub presets:Vec<Preset>,pub pixels:Pixels,
    #[serde(default,skip_serializing_if="Vec::is_empty")]pub layouts:Vec<Layout2D>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]pub favorites:Vec<FavoriteItem>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]pub media_slots:Vec<MediaShowSlot>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub active_media_slot:Option<u32>,
    pub bpm:f32,pub fps:u32,pub master:f32,pub exclusive:bool,pub next_id:u32,pub tracks:Vec<String>,
}
impl Default for Show{fn default()->Self{Self{version:1,name:"Untitled show".into(),music:None,midi:vec![],osc:vec![],stage:Stage::default(),profiles:profiles(),fixtures:vec![],scenes:vec![],cues:vec![],on_air:vec![],programmer:Looks::new(),groups:vec![],pages:vec!["Main".into()],palettes:vec![],presets:vec![],pixels:Pixels::default(),layouts:vec![],favorites:vec![],media_slots:vec![],active_media_slot:None,bpm:120.,fps:30,master:1.,exclusive:false,next_id:1,tracks:vec!["Main".into()]}}}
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
    pub fn color_fade(&self,id:u32,t:f32)->f32{
        if t>0. && t<1. && self.fixture(id).and_then(|f|self.profiles.get(f.profile)).is_some_and(Profile::wheel_only){
            // Start the wheel directly to the final slot, never through a chain of RGB targets.
            1.
        }else{t}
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
            ||p.labels.get(i).is_some_and(|l|hazard_text(l))
            ||p.channel_functions.iter().any(|cf|cf.offsets.contains(&(i as u16))&&Profile::cf_is_hazard(cf))
            ||p.unverified&&p.channels[i]=="unused")).collect();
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
                p.rgb=pr.rgb;p.white=pr.white;p.amber=pr.amber;p.uv=pr.uv;p.cto=pr.cto;p.ctb=pr.ctb;p.color_split=pr.color_split;p.color_secondary=pr.color_secondary;
            }
        }
        if let Some(pid)=p.preset_beam{
            if let Some(pr)=self.preset(pid).and_then(|pr|pr.looks.get(&fixture_id).or(pr.universal.as_ref())){
                p.animation=pr.animation;p.gobo=pr.gobo;p.gobo_rot=pr.gobo_rot;p.prism=pr.prism;p.prism_rot=pr.prism_rot;
                p.prism_rays=pr.prism_rays;p.prism_spread=pr.prism_spread;p.prism_angle=pr.prism_angle;
                p.prism_sync=pr.prism_sync;
                p.frost=pr.frost;p.zoom=pr.zoom;p.focus=pr.focus;p.iris=pr.iris;p.shutter_blades=pr.shutter_blades;p.shutter_rot=pr.shutter_rot;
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
    pub fn patch_ok_linked(&self,profile:usize,u:u16,a:u16,count:usize,except:Option<u32>,allow_link:bool)->bool{
        let Some(p)=self.profiles.get(profile) else{return false};
        let unit_span=p.channels.len();
        let Some(total_span)=unit_span.checked_mul(count) else{return false};
        if !allow_link{return self.patch_ok(u,a,total_span,except)}
        if u==0||u>63999||a==0||total_span==0||a as usize-1+total_span>512{return false}
        (0..count).all(|i|{
            let fa=a as usize+i*unit_span;
            self.fixtures.iter().filter(|f|f.universe==u&&Some(f.id)!=except).all(|f|{
                let b=f.address as usize;
                let b_span=self.profiles.get(f.profile).map_or(0,|fp|fp.channels.len());
                fa+unit_span<=b || b+b_span<=fa || (f.profile==profile && b==fa)
            })
        })
    }
    pub fn is_linked_fixture(&self,id:u32)->bool{
        let Some(target)=self.fixture(id) else{return false};
        if target.is_unpatched(){return false}
        self.fixtures.iter().any(|f|f.id!=id && f.universe==target.universe && f.address==target.address && f.profile==target.profile)
    }
    #[allow(dead_code)]
    pub fn linked_peers(&self,id:u32)->Vec<u32>{
        let Some(target)=self.fixture(id) else{return vec![]};
        if target.is_unpatched(){return vec![]}
        self.fixtures.iter().filter(|f|f.id!=id && f.universe==target.universe && f.address==target.address && f.profile==target.profile).map(|f|f.id).collect()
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
            self.fixtures.push(Fixture{mvr_uuid:String::new(),id,name:format!("{} {:02}",name.trim(),i+1),profile,universe:u,address:a+(i*span) as u16,pos,rot:v(if floor{180.}else{0.},0.,0.),home,invert_pan:false,invert_tilt:false,channels:BTreeMap::new(),blackout_color_jump:false,blackout_gobo_jump:false,front_display:None,swap_pan_tilt:false,pan_offset:0.,tilt_offset:0.,pan_limit:None,tilt_limit:None,dimmer_curve:DimmerCurve::Linear,fixture_id:String::new(),mvr_layer:String::new(),mvr_class:String::new()});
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
    pub fn remove_fixtures(&mut self,ids:&BTreeSet<u32>){self.fixtures.retain(|f|!ids.contains(&f.id));self.programmer.retain(|i,_|!ids.contains(i));for s in &mut self.scenes{s.looks.retain(|i,_|!ids.contains(i));for step in &mut s.chase.steps{step.looks.retain(|id,_|!ids.contains(id));}}for pr in &mut self.presets{pr.looks.retain(|i,_|!ids.contains(i));}for g in &mut self.groups{g.fixtures.retain(|i|!ids.contains(i))}for l in &mut self.layouts{l.positions.retain(|i,_|!ids.contains(i));l.grid.retain(|i,_|!ids.contains(i));}}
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
        let mut ordered:Vec<(usize,u8,u32)>=active.iter().enumerate().filter_map(|(i,&sid)|self.scene(sid).map(|s|(i,s.priority,sid))).collect();
        ordered.sort_by_key(|&(i,prio,_)|(prio,i));
        for (_,_,sid) in ordered{if let Some(s)=self.scene(sid){
            let (start,first_beat)=starts.get(&sid).copied().unwrap_or_default();
            let chase=s.chase.blend(time-start,beat-first_beat).map(|(a,b,t)|{
                let mut looks=crate::playback::faded(a,b,t);
                for (&id,p) in &mut looks{
                    if self.color_fade(id,t)>t {if let Some(end)=b.get(&id){p.rgb=end.rgb;}}
                }
                looks
            });
            for (&id,&raw_look) in chase.as_ref().unwrap_or(&s.looks){
                let look=self.resolve_presets(id,raw_look);
                let scaled=Program{dim:look.dim*s.level,..look};
                if self.exclusive || !touched.contains(&id) || s.merge==MergeMode::Ltp {
                    if scaled.active_mask!=attr_mask::ALL {
                        if let Some(cur)=states.get_mut(&id){ *cur=merge_masked(*cur,scaled,false); }
                        else { states.insert(id,scaled); }
                    } else {
                        states.insert(id,scaled);
                    }
                    touched.insert(id);
                } else if s.merge==MergeMode::Htp {
                    if let Some(cur)=states.get_mut(&id){
                        if s.level>0.001 { *cur=merge_masked(*cur,scaled,true); }
                        else if scaled.has_attr(attr_mask::DIMMER) { cur.dim=cur.dim.max(scaled.dim); }
                    } else {
                        states.insert(id,scaled);
                    }
                } else if let Some(cur)=states.get_mut(&id){
                    let target=if look.active_mask!=attr_mask::ALL { merge_masked(*cur,look,false) } else { look };
                    *cur=cur.blend(target,s.level.clamp(0.,1.));
                }
            }
        }}
        if include_programmer{
            for (&id,&p) in &self.programmer{
                let resolved=self.resolve_presets(id,p);
                if resolved.active_mask!=attr_mask::ALL {
                    if let Some(cur)=states.get_mut(&id){ *cur=merge_masked(*cur,resolved,false); }
                    else { states.insert(id,resolved); }
                } else {
                    states.insert(id,resolved);
                }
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
            s.scenes.push(Scene{id,name:(*name).into(),color:colors[j],page:0,flash:j==7,fade:0.6,looks,level:1.,chase:Default::default(),merge:MergeMode::Ltp,source_fx:None,priority:1});
            if j<6{s.cues.push(Cue{scene:id,name:(*name).into(),at:(j*5) as f32,fade:0.6,hold:5.,follow:false,track:0,timed:true,action:CueAction::Look,..Default::default()})}
        }
        s.on_air.push(s.scenes[0].id);for f in &mut s.fixtures{f.home.dim=0.;}s
    }
}
pub fn aim(from:V,to:V,rot:V,pan_range:f32,tilt_range:f32,old_pan:f32,old_tilt:f32)->(f32,f32){
    aim_path(from,to,rot,pan_range,tilt_range,old_pan,old_tilt,false)
}
pub fn aim_path(from:V,to:V,rot:V,pan_range:f32,tilt_range:f32,old_pan:f32,old_tilt:f32,longest:bool)->(f32,f32){
    solve_angles((to-from).unrotate(rot).unit(),[-pan_range/2.,pan_range/2.],[-tilt_range/2.,tilt_range/2.],(old_pan,old_tilt),longest)
}
fn solve_angles(d:V,pan:[f32;2],tilt:[f32;2],old:(f32,f32),longest:bool)->(f32,f32){
    let t=(-d.y).clamp(-1.,1.).acos().to_degrees();
    let mut best=((f32::MAX,f32::MAX,f32::MAX),old);
    for sign in [-1.,1.]{
        let p=if d.x.abs()+d.z.abs()<1e-6{old.0}else{(sign*d.x).atan2(sign*d.z).to_degrees()};
        for turn in -3..=3{
            let a=p+360.*turn as f32;
            let q=a.clamp(pan[0],pan[1]);
            for flip in -3..=3{
                let b=sign*t+360.*flip as f32;
                let r=b.clamp(tilt[0],tilt[1]);
                let error=if q==a && r==b{0.}else{
                    let (sn,cs)=q.to_radians().sin_cos();
                    let (st,ct)=r.to_radians().sin_cos();
                    (v(sn*st,-ct,cs*st)-d).len().max(1e-6)
                };
                let cost=(error,(q-old.0).abs()*if longest{-1.}else{1.},(r-old.1).abs());
                if cost<best.0{best=(cost,(q,r));}
            }
        }
    }
    best.1
}
pub fn aim_program(f:&Fixture,profile:&Profile,p:Program,target:V,longest:bool)->(f32,f32){
    let bounds=|range:[f32;2],limit:Option<[f32;2]>|{
        let [a,b]=limit.unwrap_or(range);
        [a.min(b),a.max(b)].map(|v|v.clamp(range[0],range[1]))
    };
    let c=&profile.physics;
    let pan=bounds(crate::physics::travel(&c.pan_functions,profile.pan),f.pan_limit);
    let tilt=bounds(crate::physics::travel(&c.tilt_functions,profile.tilt),f.tilt_limit);
    let (a,b)=solve_angles((target-f.pos).unrotate(f.rot).unit(),pan,tilt,mechanical_angles(f,p),longest);
    let x=(a-f.pan_offset)*if f.invert_pan{-1.}else{1.};
    let y=(b-f.tilt_offset)*if f.invert_tilt{-1.}else{1.};
    if f.swap_pan_tilt{(y,x)}else{(x,y)}
}
pub fn mechanical_angles(f:&Fixture,p:Program)->(f32,f32){
    let (raw_pan,raw_tilt)=if f.swap_pan_tilt{(p.tilt,p.pan)}else{(p.pan,p.tilt)};
    let mut pan=(if f.invert_pan{-raw_pan}else{raw_pan})+f.pan_offset;
    let mut tilt=(if f.invert_tilt{-raw_tilt}else{raw_tilt})+f.tilt_offset;
    if let Some([lo,hi])=f.pan_limit{let (a,b)=if lo<=hi{(lo,hi)}else{(hi,lo)};pan=pan.clamp(a,b);}
    if let Some([lo,hi])=f.tilt_limit{let (a,b)=if lo<=hi{(lo,hi)}else{(hi,lo)};tilt=tilt.clamp(a,b);}
    (pan,tilt)
}
pub fn direction(f:&Fixture,p:Program)->V{
    let (pan,tilt)=mechanical_angles(f,p);
    let a=pan.to_radians();let b=tilt.to_radians();
    v(a.sin()*b.sin(),-b.cos(),a.cos()*b.sin()).rotate(f.rot).unit()
}
pub(crate) fn merge_masked(base:Program,overlay:Program,htp_dim:bool)->Program{
    if overlay.active_mask==attr_mask::ALL{
        return if htp_dim{Program{dim:base.dim.max(overlay.dim),..overlay}}else{overlay};
    }
    let mut out=base;
    if overlay.has_attr(attr_mask::DIMMER){
        out.dim=if htp_dim{out.dim.max(overlay.dim)}else{overlay.dim};
        out.strobe=overlay.strobe;
    }
    if overlay.has_attr(attr_mask::POS){
        out.pan=overlay.pan;out.tilt=overlay.tilt;out.preset_pos=overlay.preset_pos;out.pt_speed=overlay.pt_speed;
    }
    if overlay.has_attr(attr_mask::COLOR){
        out.ctb=overlay.ctb;out.rgb=overlay.rgb;out.white=overlay.white;out.amber=overlay.amber;out.uv=overlay.uv;
        out.cto=overlay.cto;out.color_split=overlay.color_split;out.color_secondary=overlay.color_secondary;out.preset_color=overlay.preset_color;
    }
    if overlay.has_attr(attr_mask::GOBO){
        out.animation=overlay.animation;out.gobo=overlay.gobo;out.gobo_rot=overlay.gobo_rot;
    }
    if overlay.has_attr(attr_mask::BEAM){
        out.zoom=overlay.zoom;out.focus=overlay.focus;out.frost=overlay.frost;out.iris=overlay.iris;
        out.prism=overlay.prism;out.prism_rot=overlay.prism_rot;out.prism_rays=overlay.prism_rays;
        out.prism_spread=overlay.prism_spread;out.prism_angle=overlay.prism_angle;
        out.prism_sync=overlay.prism_sync;
        out.shutter_blades=overlay.shutter_blades;out.shutter_rot=overlay.shutter_rot;out.preset_beam=overlay.preset_beam;
    }
    if overlay.has_attr(attr_mask::FX){
        out.wave_attr=overlay.wave_attr;out.fx=overlay.fx;out.beats=overlay.beats;out.size=overlay.size;out.spread=overlay.spread;
        out.fx_slot=overlay.fx_slot;out.tilt_saw=overlay.tilt_saw;out.flyout=overlay.flyout;out.matricks=overlay.matricks;
        out.fx_angle=overlay.fx_angle;out.aperture_min=overlay.aperture_min;out.aperture_cycles=overlay.aperture_cycles;out.pixel_bar_mode=overlay.pixel_bar_mode;
        out.fx_spread_mode=overlay.fx_spread_mode;out.fx_dir=overlay.fx_dir;
        out.fx_phase_from=overlay.fx_phase_from;out.fx_phase_to=overlay.fx_phase_to;
        out.fx_width=overlay.fx_width;out.fx_aspect=overlay.fx_aspect;out.fx_smooth=overlay.fx_smooth;
    }
    if overlay.has_attr(attr_mask::CONTROL){
        out.pt_speed=overlay.pt_speed;
    }
    out
}
pub fn hsv(h:f32)->[u8;3]{let x=h.rem_euclid(1.)*6.;let i=x.floor() as usize;let f=x-i as f32;let a=(f*255.) as u8;[[255,a,0],[255-a,255,0],[0,255,a],[0,255-a,255],[a,0,255],[255,0,255-a]][i%6]}
fn sample_polyline_pingpong(pts:&[(f32,f32)],f:f32)->(f32,f32){
    if pts.len()<2{return pts.first().copied().unwrap_or((0.,0.))}
    let f=f.rem_euclid(1.);
    let t=if f<0.5{f*2.}else{(1.-f)*2.};
    let segs=(pts.len()-1) as f32;
    let pos=(t*segs).clamp(0.,segs-1e-6);
    let i=(pos.floor() as usize).min(pts.len()-2);
    let u=pos-i as f32;
    let (x0,y0)=pts[i];let (x1,y1)=pts[i+1];
    (x0+(x1-x0)*u,y0+(y1-y0)*u)
}

fn fan_position(slot:usize,count:usize)->f32{
    if count<2 {0.} else {slot as f32/(count-1) as f32 - 0.5}
}
pub fn fx_trajectory_point(fx:usize,f:f32,slot:usize,count:usize,s:f32,mirror_sign:f32,angle_deg:f32)->Option<(f32,f32)>{
    let f=f.rem_euclid(1.);
    let phase=f*TAU;
    let (dx,dy)=match fx{
        26=>{
            let index=f*8.;
            let k=index.floor() as u32;
            let u=index.fract();
            let point=|i:u32,lane:u32|{
                let mut seed=(slot as u32+1).wrapping_mul(0x9e3779b9)^(i%8).wrapping_mul(0x85ebca6b)^lane;
                seed=(seed^(seed>>16)).wrapping_mul(0xc2b2ae35);
                seed as f32/u32::MAX as f32*2.-1.
            };
            let path=|lane|point(k,lane)+(point(k+1,lane)-point(k,lane))*u*u*(3.-2.*u);
            (path(0)*95.*s*mirror_sign,path(1977)*60.*s)
        }
        1=>(phase.sin()*65.*s*mirror_sign,phase.cos()*36.*s),
        2=>(phase.sin()*65.*s*mirror_sign,(phase*2.).sin()*36.*s),
        3=>(phase.sin()*80.*s*mirror_sign,0.),
        4=>(0.,phase.sin()*50.*s),
        5=>((fan_position(slot,count))*phase.sin()*140.*s,0.),
        16=>{
            let r=0.2+0.8*(0.5-0.5*phase.cos());
            let a=phase*3.;
            (a.sin()*r*65.*s*mirror_sign,a.cos()*r*36.*s)
        }
        17=>{
            let hx=phase.sin().powi(3);
            let hy=(13.*phase.cos()-5.*(2.*phase).cos()-2.*(3.*phase).cos()-(4.*phase).cos())/17.;
            (hx*65.*s*mirror_sign,hy*36.*s)
        }
        18=>{
            let parity=if slot%2==0{1.}else{-1.};
            (phase.sin()*70.*s*parity*mirror_sign,phase.cos()*32.*s)
        }
        19=>{
            let seg=f*5.;
            let i=(seg.floor() as usize)%5;
            let u=seg-seg.floor();
            let a0=(i as f32*0.4)*TAU;
            let a1=(((i+1)%5) as f32*0.4)*TAU;
            let x=a0.sin()+(a1.sin()-a0.sin())*u;
            let y=a0.cos()+(a1.cos()-a0.cos())*u;
            (x*65.*s*mirror_sign,y*36.*s)
        }
        20=>{
            let r=0.4+0.6*(5.*phase).cos();
            (r*phase.sin()*65.*s*mirror_sign,r*phase.cos()*36.*s)
        }
        21=>{
            let (x,y)=sample_polyline_pingpong(&[(-1.,1.),(0.,-1.),(1.,1.)],f);
            (x*65.*s*mirror_sign,y*36.*s)
        }
        22=>{
            let (x,y)=sample_polyline_pingpong(&[(-1.,1.),(1.,1.),(-1.,-1.),(1.,-1.)],f);
            (x*65.*s*mirror_sign,y*36.*s)
        }
        23=>{
            let (x,y)=sample_polyline_pingpong(&[(-1.,1.),(0.,0.),(0.,-1.),(0.,0.),(1.,1.)],f);
            (x*65.*s*mirror_sign,y*36.*s)
        }
        24=>{
            let (x,y)=sample_polyline_pingpong(&[(0.8,1.),(-0.7,0.9),(-0.8,0.3),(0.,0.),(0.8,-0.3),(0.7,-0.9),(-0.8,-1.)],f);
            (x*65.*s*mirror_sign,y*36.*s)
        }
        _=>return None,
    };
    if angle_deg.abs()>1e-4{
        let (sn,cs)=angle_deg.to_radians().sin_cos();
        Some((dx*cs-dy*sn,dx*sn+dy*cs))
    }else{
        Some((dx,dy))
    }
}

fn apply_four_colors_strobe(p:&mut Program,f:f32){
    match ((f.rem_euclid(1.)*5.).floor() as usize)%5{
        0=>p.rgb=[255,220,0],
        1=>p.rgb=[0,235,60],
        2=>p.rgb=[30,110,255],
        3=>p.rgb=[230,40,220],
        _=>{p.rgb=[255,255,255];p.strobe=p.strobe.max(0.85);}
    }
}

pub fn spread_position(mode:SpreadMode,slot:usize,count:usize)->(f32,f32){
    if count<=1{return (0.,1.)}
    let n=count;
    match mode{
        SpreadMode::Linear=>(slot as f32/n as f32,1.),
        SpreadMode::Reverse=>(n.saturating_sub(1).saturating_sub(slot) as f32/n as f32,1.),
        SpreadMode::CenterOut|SpreadMode::EdgesIn=>{
            let half=n as f32*0.5;
            let dist=((slot as f32+0.5-half).abs()/half.max(0.5)).clamp(0.,1.);
            let sign=if (slot as f32+0.5)>=half{-1.}else{1.};
            (if mode==SpreadMode::CenterOut{dist}else{1.-dist},sign)
        }
        SpreadMode::OddEven=>(if slot%2==0{0.}else{0.5},if slot%2==0{1.}else{-1.}),
        SpreadMode::Random=>{
            let h=((slot as u32).wrapping_mul(2654435761)^0x9e3779b9) as f32/u32::MAX as f32;
            (h,1.)
        }
    }
}

fn fx_cycle(beats:f32,period_beats:f32,dir:FxDir)->f32{
    let c=beats/period_beats.max(0.0625);
    match dir{
        FxDir::Forward=>c,
        FxDir::Reverse=>-c,
        FxDir::Bounce=>{
            let u=(c*0.5).rem_euclid(1.);
            if u<0.5{u*2.}else{2.-u*2.}
        }
    }
}

fn scale_aspect((dx,dy):(f32,f32),aspect:f32)->(f32,f32){
    let a=aspect.clamp(0.25,4.);
    if (a-1.).abs()<=1e-4{(dx,dy)}else{let k=a.sqrt();(dx*k,dy/k)}
}

fn pulse_gate(f:f32,width:f32,smooth:f32)->f32{
    let w=width.clamp(0.05,1.);
    let sm=smooth.clamp(0.,1.);
    if sm<=1e-4{return if f<w{1.}else{0.}}
    let edge=(sm*0.25).min(w*0.5).max(1e-4);
    let up=(f/edge).clamp(0.,1.);
    let down=((w-f)/edge+1.).clamp(0.,1.);
    up.min(down)
}

fn apply_wave(p:&mut Program,wave:f32,size:f32){
    let v=wave*size;
    let add=|a:u8|(a as f32+v*127.5).round().clamp(0.,255.) as u8;
    match p.wave_attr{
        0=>p.pan+=v*90.,1=>p.tilt+=v*60.,2=>p.dim=(p.dim+v*0.5).clamp(0.,1.),
        3=>p.zoom=(p.zoom+v*0.5).clamp(0.,1.),4=>p.focus=add(p.focus),
        5=>p.iris=add(p.iris),6=>p.frost=add(p.frost),
        7..=9=>{let i=p.wave_attr as usize-7;p.rgb[i]=add(p.rgb[i]);},
        10=>p.white=add(p.white),11=>p.amber=add(p.amber),12=>p.uv=add(p.uv),
        13=>p.cto=add(p.cto),14=>p.ctb=add(p.ctb),15=>p.strobe=(p.strobe+v*0.5).clamp(0.,1.),
        16=>p.gobo=add(p.gobo),17=>p.gobo_rot=add(p.gobo_rot),18=>p.prism=add(p.prism),
        19=>p.prism_rot=add(p.prism_rot),20=>p.animation=add(p.animation),21=>p.pt_speed=add(p.pt_speed),
        22..=25=>{let i=p.wave_attr as usize-22;p.shutter_blades[i]=add(p.shutter_blades[i]);},
        26=>p.shutter_rot=add(p.shutter_rot),_=>{}
    }
}
pub fn evaluate(mut p:Program,slot:usize,count:usize,beats:f32,show:&Show,fixture:&Fixture)->Program{
    let aperture_scale=if let Some(min_ap)=p.aperture_min{
        let min_ap=min_ap.clamp(0.,1.);
        min_ap+(1.-min_ap)*(0.5+0.5*(beats/(p.beats.max(0.0625)*p.aperture_cycles.max(0.5))*TAU).cos())
    }else{1.};
    let s=p.size*aperture_scale;
    let use_phase_range=p.fx_phase_from.abs()>1e-4||p.fx_phase_to.abs()>1e-4;
    let cycle=fx_cycle(beats,p.beats,p.fx_dir);
    let width=p.fx_width.clamp(0.05,1.);
    let smooth=p.fx_smooth.clamp(0.,1.);
    let phase_offset=|pos:f32|if use_phase_range{(p.fx_phase_from+(p.fx_phase_to-p.fx_phase_from)*pos)/360.}else{p.spread*pos};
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
        }else{spread_position(p.fx_spread_mode,g_slot,group_count)};
        let position=p.fx_slot.unwrap_or(pos_norm);
        let f=(cycle-phase_offset(position)+m.phase/360.).rem_euclid(1.);
        let wave=match m.form{
            1=>1.-4.*(f-0.5).abs(),
            2=>{
                if smooth<=1e-4{if f<width{1.}else{-1.}}
                else{pulse_gate(f,width,smooth)*2.-1.}
            }
            3=>2.*f-1.,
            4=>1.-2.*f,
            _=>(f*TAU).sin(),
        };
        if p.fx==27{apply_wave(&mut p,wave,s);}
        let cos_wave=((f+0.25).rem_euclid(1.)*TAU).sin();
        if m.form!=0 && (1..=5).contains(&p.fx){
            let raw=match p.fx{
                1=>(wave*65.*s*mirror_sign,cos_wave*36.*s),
                2=>(wave*65.*s*mirror_sign,((f*2.).rem_euclid(1.)*TAU).sin()*36.*s),
                3=>(wave*80.*s*mirror_sign,0.),
                4=>(0.,wave*50.*s),
                _=>((fan_position(g_slot,group_count))*wave*140.*s,0.),
            };
            let (dx,dy)=scale_aspect(raw,p.fx_aspect);
            if p.fx_angle.abs()>1e-4{
                let (sn,cs)=p.fx_angle.to_radians().sin_cos();
                p.pan+=dx*cs-dy*sn;p.tilt+=dx*sn+dy*cs;
            }else{p.pan+=dx;p.tilt+=dy;}
        }else if let Some(raw)=fx_trajectory_point(p.fx,f,g_slot,group_count,s,mirror_sign,p.fx_angle){
            let (dx,dy)=scale_aspect(raw,p.fx_aspect);
            p.pan+=dx;p.tilt+=dy;
        }else{
            let chase_w=if (width-0.5).abs()<1e-4{0.25}else{width};
            let strobe_w=if (width-0.5).abs()<1e-4{0.35}else{width};
            match p.fx{
                6=>p.rgb=hsv(f),7=>p.rgb=hsv(f*0.22+0.43),
                8=>{let g=pulse_gate(f,chase_w,smooth);p.dim*=1.-s+s*g;}
                9=>p.dim*=1.-s+s*(0.5+0.5*wave),10=>p.dim*=1.-s+s*(1.-f).powi(3),
                11=>{let g=pulse_gate(f,strobe_w,smooth);p.dim*=g;}
                12..=15=>p.rgb=show.pixels.sample_colors(p.fx-12,fixture.pos.x/show.stage.width+0.5,fixture.pos.z/show.stage.depth+0.5,beats,p.color_secondary.map_or(show.pixels.colors,|color|[p.rgb,color])),
                25=>apply_four_colors_strobe(&mut p,f),
                _=>{}
            }
        }
    }else{
        let (pos_norm,mirror_sign)=spread_position(p.fx_spread_mode,slot,count);
        let position=p.fx_slot.unwrap_or(pos_norm);
        let f=(cycle-phase_offset(position)).rem_euclid(1.);let phase=f*TAU;
        if p.fx==27{apply_wave(&mut p,phase.sin(),s);}
        if let Some(raw)=fx_trajectory_point(p.fx,f,slot,count,s,mirror_sign,p.fx_angle){
            let (dx,dy)=scale_aspect(raw,p.fx_aspect);
            p.pan+=dx;p.tilt+=dy;
        }else{
            let chase_w=if (width-0.5).abs()<1e-4{0.25}else{width};
            let strobe_w=if (width-0.5).abs()<1e-4{0.35}else{width};
            match p.fx{
                6=>p.rgb=hsv(f),7=>p.rgb=hsv(f*0.22+0.43),
                8=>{let g=pulse_gate(f,chase_w,smooth);p.dim*=1.-s+s*g;}
                9=>p.dim*=1.-s+s*(0.5+0.5*phase.cos()),10=>p.dim*=1.-s+s*(1.-f).powi(3),
                11=>{let g=pulse_gate(f,strobe_w,smooth);p.dim*=g;}
                12..=15=>p.rgb=show.pixels.sample_colors(p.fx-12,fixture.pos.x/show.stage.width+0.5,fixture.pos.z/show.stage.depth+0.5,beats,p.color_secondary.map_or(show.pixels.colors,|color|[p.rgb,color])),
                25=>apply_four_colors_strobe(&mut p,f),
                _=>{}
            }
        }
    }
    if let Some(saw)=p.tilt_saw{
        let phase=(beats/saw.beats.max(0.0625)-saw.phase).rem_euclid(1.);
        let range=show.profiles[fixture.profile].tilt;
        p.tilt=(p.tilt+(2.*phase-1.)*saw.size*range*32768./65535.).clamp(-range/2.,range/2.);
    }
    if let Some(fly)=p.flyout{fly.apply(&mut p,beats,show,fixture);}
    if let Some(sync)=p.prism_sync {sync.apply(&mut p,beats,show,fixture);}
    p
}
pub fn tc(seconds:f32,fps:u32)->String{let frames=(seconds.max(0.)*fps as f32+0.000001).floor() as u32;let s=frames/fps.max(1);
    format!("{:02}:{:02}:{:02}:{:02}",s/3600,(s/60)%60,s%60,frames%fps.max(1))}
pub fn snap(t:f32,bpm:f32,mode:usize)->f32{let step=60./bpm*match mode{1=>0.25,2=>1.,3=>4.,_=>return t};((t/step).round()*step*1000.).round()/1000.}
pub fn normalized_axis(v:f32,range:f32)->u16{((v/range.max(1.)+0.5).clamp(0.,1.)*65535.).round() as u16}

#[cfg(test)]
mod model_extension_tests {
    use super::*;

    #[test]
    fn legacy_json_deserializes_with_default_extensions_and_omits_empty() {
        let legacy_profile = r#"{"name":"PAR 3","kind":"Wash","channels":["red","green","blue"],"pan":0.0,"tilt":0.0}"#;
        let p: Profile = serde_json::from_str(legacy_profile).expect("legacy Profile");
        assert!(p.manufacturer.is_empty());
        assert!(p.channel_functions.is_empty());
        assert!(p.wheels.is_empty());
        assert!(p.geometries.is_empty());
        assert!(p.cells().is_empty());
        let saved = serde_json::to_string(&p).unwrap();
        assert!(!saved.contains("channel_functions"));
        assert!(!saved.contains("geometries"));
        assert!(!saved.contains("manufacturer"));

        let legacy_fixture = r#"{"id":1,"name":"F1","profile":0,"universe":1,"address":1,"pos":{"x":0,"y":0,"z":0},"rot":{"x":0,"y":0,"z":0},"home":{}}"#;
        let f: Fixture = serde_json::from_str(legacy_fixture).expect("legacy Fixture");
        assert!(f.fixture_id.is_empty() && f.mvr_layer.is_empty() && f.mvr_class.is_empty());
        assert!(!f.is_unpatched());
        let unpatched = Fixture { universe: 0, address: 0, ..f };
        assert!(unpatched.is_unpatched());
    }

    #[test]
    fn geometry_tree_cells_expand_in_manufacturer_dmx_order_and_detect_mount() {
        let mut p = Profile::new("Pixel Bar 3", "Pixel bar", "red green blue red green blue red green blue");
        p.geometries = vec![
            GeometryNode { name: "Body".into(), kind: GeometryKind::Normal, parent: None, ..Default::default() },
            GeometryNode {
                name: "Pixel".into(),
                kind: GeometryKind::Beam,
                parent: None,
                beam: Some(BeamMeta { beam_radius_m: 0.04, ..Default::default() }),
                ..Default::default()
            },
            // DMX chart reverses physical order: Right cell is DMX 1..3, Middle 4..6, Left 7..9
            GeometryNode {
                name: "Pixel_L".into(),
                kind: GeometryKind::Reference,
                parent: Some(0),
                matrix: [1., 0., 0., -0.4, 0., 1., 0., 0., 0., 0., 1., 0.],
                ref_geometry: "Pixel".into(),
                breaks: vec![DmxBreakOffset { dmx_break: 1, dmx_offset: 7 }],
                ..Default::default()
            },
            GeometryNode {
                name: "Pixel_M".into(),
                kind: GeometryKind::Reference,
                parent: Some(0),
                matrix: IDENTITY_MAT3X4,
                ref_geometry: "Pixel".into(),
                breaks: vec![DmxBreakOffset { dmx_break: 1, dmx_offset: 4 }],
                ..Default::default()
            },
            GeometryNode {
                name: "Pixel_R".into(),
                kind: GeometryKind::Reference,
                parent: Some(0),
                matrix: [1., 0., 0., 0.4, 0., 1., 0., 0., 0., 0., 1., 0.],
                ref_geometry: "Pixel".into(),
                breaks: vec![DmxBreakOffset { dmx_break: 1, dmx_offset: 1 }],
                ..Default::default()
            },
        ];
        p.channel_functions = vec![
            ChannelFunction { offsets: vec![0], geometry: "Pixel".into(), attribute: "ColorAdd_R".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
            ChannelFunction { offsets: vec![1], geometry: "Pixel".into(), attribute: "ColorAdd_G".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
            ChannelFunction { offsets: vec![2], geometry: "Pixel".into(), attribute: "ColorAdd_B".into(), dmx_from: 0, dmx_to: 255, ..Default::default() },
        ];
        let cells = p.cells();
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[0].order, 0);
        assert!((cells[0].local_pos.x - 0.4).abs() < 1e-5);
        assert_eq!((cells[0].channel_offsets.red, cells[0].channel_offsets.green, cells[0].channel_offsets.blue), (Some(0), Some(1), Some(2)));
        assert_eq!(cells[0].mount, CellMount::Static);
        assert!((cells[0].radius - 0.04).abs() < 1e-5);
        assert!((cells[1].local_pos.x - 0.0).abs() < 1e-5);
        assert_eq!(cells[1].channel_offsets.red, Some(3));
        assert!((cells[2].local_pos.x + 0.4).abs() < 1e-5);
        assert_eq!(cells[2].channel_offsets.red, Some(6));
    }

    #[test]
    fn pyro_safe_scans_channel_functions_and_sets_on_control_channels() {
        let mut s = Show::default();
        let mut p = Profile::new("Hybrid Spot", "Spot", "pan tilt dimmer control");
        p.channel_functions.push(ChannelFunction {
            offsets: vec![3],
            name: "Control".into(),
            attribute: "Control1".into(),
            dmx_from: 0,
            dmx_to: 255,
            sets: vec![
                ChannelSet { name: "Normal".into(), dmx_from: 0, dmx_to: 199, ..Default::default() },
                ChannelSet { name: "Laser Enable".into(), dmx_from: 200, dmx_to: 255, ..Default::default() },
            ],
            ..Default::default()
        });
        assert!(p.is_pyro());
        assert!(!p.pyro_whole());
        let pi = s.profiles.len();
        s.profiles.push(p);
        let id = s.patch(pi, "Hybrid", 1, 1, 1, false).unwrap()[0];
        let mask = s.pyro_mask(s.fixture(id).unwrap()).expect("hazard control locked");
        assert!(!mask.whole);
        assert_eq!(mask.channels, vec![3]);

        // Safety arm sub-function escalates to whole-fixture lock
        s.profiles[pi].channel_functions[0].sets.push(ChannelSet {
            name: "Safety Arm".into(),
            dmx_from: 100,
            dmx_to: 120,
            ..Default::default()
        });
        assert!(s.profiles[pi].pyro_whole());
        assert!(s.pyro_mask(s.fixture(id).unwrap()).unwrap().whole);
    }

    #[test]
    fn gdtf_lumora_matrix_conversion_roundtrips() {
        let gdtf = [
            0.0, -1.0, 0.0, 0.5,
            0.0,  0.0, 1.0, -0.25,
           -1.0,  0.0, 0.0, 0.75,
            0.0,  0.0, 0.0, 1.0,
        ];
        let lum = gdtf_mat4_to_lumora_mat3x4(&gdtf);
        let back = lumora_mat3x4_to_gdtf_mat4(lum);
        for i in 0..16 {
            assert!((gdtf[i] - back[i]).abs() < 1e-6, "idx {i}: {} != {}", gdtf[i], back[i]);
        }
    }
}

