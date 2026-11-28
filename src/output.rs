use crate::model::*;
use std::{collections::BTreeMap,io,net::{Ipv4Addr,UdpSocket},time::{Instant,Duration},sync::{Arc,Mutex,atomic::{AtomicBool,AtomicU64,Ordering}},thread};
pub type Frames=BTreeMap<u16,[u8;512]>;
pub fn frames(show:&Show,looks:&Looks,beats:f32)->Frames{
    let mut frames=Frames::new();
    for f in &show.fixtures{
        let p=looks.get(&f.id).copied().unwrap_or(f.home);let profile=&show.profiles[f.profile];let buf=frames.entry(f.universe).or_insert([0;512]);
        let dimmer=profile.channels.iter().any(|s|s=="dimmer");let scale=if dimmer{1.}else{p.dim};
        let pan=normalized_axis(if f.invert_pan{-p.pan}else{p.pan},profile.pan);let tilt=normalized_axis(if f.invert_tilt{-p.tilt}else{p.tilt},profile.tilt);
        let cells=profile.channels.iter().filter(|c|*c=="red").count();let mut cell=0usize;
        for (i,attr) in profile.channels.iter().enumerate(){
            if i+f.address as usize>512 {break}
            let mut rgb=p.rgb;
            if cells>1 && (12..=15).contains(&p.fx){let n=if attr=="red"{cell}else{cell.saturating_sub(1)};rgb=show.pixels.sample(p.fx-12,(n as f32+0.5)/cells as f32,f.pos.z/show.stage.depth+0.5,beats);}
            let value=match attr.as_str(){
                "dimmer"=>(p.dim*255.).round() as u8,"red"=>{cell+=1;(rgb[0] as f32*scale).round() as u8},"green"=>(rgb[1] as f32*scale).round() as u8,"blue"=>(rgb[2] as f32*scale).round() as u8,
                "white"=>(p.white as f32*scale).round() as u8,"amber"=>(p.amber as f32*scale).round() as u8,"uv"=>(p.uv as f32*scale).round() as u8,
                "cyan"=>255-(rgb[0] as f32*scale).round() as u8,"magenta"=>255-(rgb[1] as f32*scale).round() as u8,"yellow"=>255-(rgb[2] as f32*scale).round() as u8,
                "colorWheel" if !profile.wheel.is_empty()=>{
                    let home=profile.defaults.get(i).copied().unwrap_or(0);
                    if rgb==profile.wheel_color(home){home}else{profile.wheel.iter().min_by_key(|(_,swatch)|rgb.iter().zip(swatch).map(|(a,b)|(*a as i32-*b as i32).pow(2)).sum::<i32>()).unwrap().0}
                },
                "pan"=>(pan>>8) as u8,"panFine"=>pan as u8,"tilt"=>(tilt>>8) as u8,"tiltFine"=>tilt as u8,"zoom"=>(p.zoom*255.) as u8,"strobe"=>(p.strobe*255.) as u8,"gobo"=>p.gobo,"prism"=>p.prism,"goboRotation"=>p.gobo_rot,"prismRotation"=>p.prism_rot,"focus"=>p.focus,"frost"=>p.frost,"output"=>(p.dim*255.).round() as u8,"arm"=>if p.dim>0.004{255}else{0},"laserMode"=>if p.dim>0.004{200}else{0},_=>profile.defaults.get(i).copied().unwrap_or(0)};
            buf[f.address as usize-1+i]=f.channels.get(&i).copied().unwrap_or(value);
        }
    }frames
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Protocol{ArtNet,Sacn}
impl Protocol{pub fn name(self)->&'static str{match self{Self::ArtNet=>"Art-Net",Self::Sacn=>"sACN"}}}
pub fn packet(protocol:Protocol,universe:u16,seq:u8,cid:&[u8;16],priority:u8,end:bool,data:&[u8;512])->io::Result<Vec<u8>>{
    if universe==0||universe>if protocol==Protocol::ArtNet{32768}else{63999}{return Err(io::Error::new(io::ErrorKind::InvalidInput,"Universe outside the protocol range"))}
    match protocol{
        Protocol::ArtNet=>{let mut p=vec![0;530];p[..8].copy_from_slice(b"Art-Net\0");p[8..10].copy_from_slice(&0x5000u16.to_le_bytes());p[10..12].copy_from_slice(&14u16.to_be_bytes());p[12]=seq.max(1);p[14..16].copy_from_slice(&(universe-1).to_le_bytes());p[16..18].copy_from_slice(&512u16.to_be_bytes());p[18..].copy_from_slice(data);Ok(p)}
        Protocol::Sacn=>{let mut p=vec![0;638];p[1]=16;p[4..16].copy_from_slice(b"ASC-E1.17\0\0\0");
            for offset in [16,38,115]{p[offset..offset+2].copy_from_slice(&(0x7000|(638-offset as u16)).to_be_bytes());}
            p[21]=4;p[22..38].copy_from_slice(cid);p[43]=2;p[44..52].copy_from_slice(b"Cueframe");p[108]=priority.min(200);p[111]=seq;p[112]=if end{0x40}else{0};p[113..115].copy_from_slice(&universe.to_be_bytes());p[117]=2;p[118]=0xa1;p[122]=1;p[123..125].copy_from_slice(&513u16.to_be_bytes());p[126..].copy_from_slice(data);Ok(p)}
    }
}
struct Sender {
    frames:Arc<Mutex<Frames>>,
    running:Arc<AtomicBool>,
    count:Arc<AtomicU64>,
    thread:thread::JoinHandle<io::Result<()>>,
}
pub struct Output{pub protocol:Protocol,pub dest:String,pub priority:u8,cid:[u8;16],sender:Option<Sender>,pub sent:u64}
impl Default for Output{fn default()->Self{
    let mut cid=[0;16];if getrandom::fill(&mut cid).is_err(){cid=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos().to_be_bytes();}
    cid[6]=(cid[6]&15)|64;cid[8]=(cid[8]&63)|128;Self{protocol:Protocol::ArtNet,dest:"127.0.0.1".into(),priority:100,sender:None,cid,sent:0}
}}
impl Output{
    pub fn enabled(&self)->bool{self.sender.is_some()}
    pub fn start(&mut self)->io::Result<()>{
        if self.sender.is_some(){return Ok(())}
        let protocol=self.protocol;
        let dest=if protocol==Protocol::Sacn&&self.dest.trim().eq_ignore_ascii_case("multicast"){None}else{
            Some(self.dest.trim().parse::<Ipv4Addr>().map_err(|_|io::Error::new(io::ErrorKind::InvalidInput,"Enter a valid IPv4 address"))?)
        };
        let socket=UdpSocket::bind((Ipv4Addr::UNSPECIFIED,0))?;socket.set_broadcast(true)?;socket.set_nonblocking(true)?;
        let frames=Arc::new(Mutex::new(Frames::new()));let running=Arc::new(AtomicBool::new(true));let count=Arc::new(AtomicU64::new(0));
        let (latest,run,packets)=(frames.clone(),running.clone(),count.clone());let cid=self.cid;let priority=self.priority;
        let thread=thread::Builder::new().name("lighting output".into()).spawn(move||{
            let mut sequence=BTreeMap::<u16,u8>::new();
            let mut send=|universe:u16,frame:&[u8;512],end:bool|->io::Result<()>{
                let seq=sequence.entry(universe).or_default();*seq=seq.wrapping_add(1);if protocol==Protocol::ArtNet&&*seq==0{*seq=1;}
                let data=packet(protocol,universe,*seq,&cid,priority,end,frame)?;
                let ip=dest.unwrap_or_else(||Ipv4Addr::new(239,255,(universe>>8) as u8,universe as u8));
                socket.send_to(&data,(ip,if protocol==Protocol::Sacn{5568}else{6454}))?;packets.fetch_add(1,Ordering::Relaxed);Ok(())
            };
            let mut active=Vec::<u16>::new();let mut next=Instant::now();
            loop{
                let live=run.load(Ordering::Acquire);
                let data=if live{latest.lock().map_err(|_|io::Error::other("Lost the lighting frame"))?.clone()}else{Frames::new()};
                for &universe in &active{if !data.contains_key(&universe){for _ in 0..if protocol==Protocol::Sacn{3}else{1}{send(universe,&[0;512],true)?;}}}
                if !live{return Ok(())}
                for (&universe,frame) in &data{send(universe,frame,false)?;}
                active.clear();active.extend(data.keys().copied());next+=Duration::from_millis(25);
                if let Some(delay)=next.checked_duration_since(Instant::now()){thread::park_timeout(delay)}else{next=Instant::now();}
            }
        })?;
        self.sent=0;self.sender=Some(Sender{frames,running,count,thread});Ok(())
    }
    pub fn tick(&mut self,frames:&Frames)->io::Result<()>{
        let Some(s)=&self.sender else{return Ok(())};
        if s.thread.is_finished(){let s=self.sender.take().unwrap();self.sent=s.count.load(Ordering::Relaxed);
            return s.thread.join().unwrap_or_else(|_|Err(io::Error::other("Lighting output stopped unexpectedly")))}
        self.sent=s.count.load(Ordering::Relaxed);
        let mut latest=s.frames.lock().map_err(|_|io::Error::other("Lost the lighting frame"))?;
        if *latest!=*frames{latest.clone_from(frames);}Ok(())
    }
    pub fn stop(&mut self){if let Some(s)=self.sender.take(){s.running.store(false,Ordering::Release);s.thread.thread().unpark();let _=s.thread.join();self.sent=s.count.load(Ordering::Relaxed);}}
}
impl Drop for Output{fn drop(&mut self){self.stop()}}
