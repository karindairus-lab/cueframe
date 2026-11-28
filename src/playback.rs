use crate::model::{Looks,Program};
use serde::{Deserialize,Serialize};

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(default)]
pub struct Step { pub looks:Looks, pub length:f32 }
impl Default for Step{fn default()->Self{Self{looks:Looks::new(),length:1.}}}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(default)]
pub struct Chase{pub steps:Vec<Step>,pub sync:bool,pub seconds:f32,pub beats:f32,pub crossfade:f32,pub mode:usize,pub speed:f32}
impl Default for Chase{fn default()->Self{Self{steps:vec![],sync:false,seconds:1.,beats:1.,crossfade:0.5,mode:0,speed:1.}}}
pub fn smooth(t:f32)->f32{let t=t.clamp(0.,1.);t*t*(3.-2.*t)}
impl Chase{
    pub fn blend(&self,seconds:f32,beats:f32)->Option<(&Looks,&Looks,f32)>{
        let n=self.steps.len();if n<2{return None}
        let elapsed=(if self.sync{beats/self.beats.max(0.0625)}else{seconds/self.seconds.max(0.05)}*self.speed).max(0.);
        if self.mode==3{
            let index=|i:u32|{let hash=|k:u32|((k as f64*12.9898+78.233).sin().abs()*43758.5453) as usize%n;
                let pick=hash(i);if i>0&&pick==hash(i-1){(pick+1)%n}else{pick}};
            let t=elapsed.floor() as u32;let a=index(t.saturating_sub(1));let b=index(t);
            return Some((&self.steps[a].looks,&self.steps[b].looks,if self.crossfade>0.{smooth(elapsed.fract()/self.crossfade)}else{1.}));
        }
        let count=if self.mode==2{2*n-2}else{n};
        let at=|i:usize|if i<n{i}else{2*n-2-i};
        let length=|i:usize|self.steps[at(i)].length.max(0.05);
        let period=(0..count).map(length).sum::<f32>();
        if self.mode==1&&elapsed>=period{let last=&self.steps[n-1].looks;return Some((last,last,1.))}
        let mut remainder=elapsed%period;
        let mut slot=0;
        while slot+1<count&&remainder>=length(slot){remainder-=length(slot);slot+=1}
        let prev=if slot>0{slot-1}else if elapsed>=period{count-1}else{0};
        let amount=if self.crossfade>0.{smooth(remainder/(length(slot)*self.crossfade))}else{1.};
        Some((&self.steps[at(prev)].looks,&self.steps[at(slot)].looks,amount))
    }
}
pub fn faded(left:&Looks,right:&Looks,t:f32)->Looks {
    let mut out=left.clone();
    for (&id,&p) in right{out.insert(id,left.get(&id).copied().unwrap_or(Program{dim:0.,..p}).blend(p,t));}
    for (&id,p) in &mut out{if !right.contains_key(&id){p.dim*=1.-t;}}
    out
}
pub fn strobe_lit(mode:usize,time:f32,rate:f32,slot:usize,count:usize)->bool{
    let cycles=time.max(0.)*rate;let phase=cycles.fract();let step=cycles.floor() as usize;let n=count.max(1);
    if mode==0{return phase<0.35}if phase>=0.6{return false}
    match mode{
        1=>step%n==slot,
        2=>{let period=(2*n-2).max(1);let k=step%period;slot==if k<n{k}else{period-k}},
        _=>{let noise=|v:f64|{let a=(step as f64*127.1+v*311.7).sin()*43758.5453;a-a.floor()};
            slot==(noise(-1.)*n as f64) as usize||noise(slot as f64)<(1.2/n as f64).max(0.3)}
    }
}
