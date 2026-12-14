use serde::{Deserialize,Serialize};
use std::{f32::consts::TAU,path::{Path,PathBuf},process::{Command,Stdio,Child}};
const SR:usize=11025;
const WINDOW:usize=1024;
const HOP:usize=128;
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
pub struct Track{pub path:String,pub bpm:f32,pub first:f32,pub duration:f32,pub sections:Vec<f32>,pub waveform:Vec<f32>,#[serde(default,skip_serializing_if="Vec::is_empty")]pub spectrum:Vec<[u8;16]>}
fn fft(re:&mut [f32;WINDOW],im:&mut [f32;WINDOW]){
    let mut j=0;for i in 1..WINDOW{let mut bit=WINDOW>>1;while j&bit!=0{j^=bit;bit>>=1;}j^=bit;if i<j{re.swap(i,j);im.swap(i,j)}}
    let mut len=2;while len<=WINDOW{let (si,co)=(-TAU/len as f32).sin_cos();for start in (0..WINDOW).step_by(len){let (mut wr,mut wi)=(1.,0.);
        for i in start..start+len/2{let k=i+len/2;let (tr,ti)=(re[k]*wr-im[k]*wi,re[k]*wi+im[k]*wr);re[k]=re[i]-tr;im[k]=im[i]-ti;re[i]+=tr;im[i]+=ti;(wr,wi)=(wr*co-wi*si,wr*si+wi*co);}}len*=2;}
}
const BANDS:usize=20;
const RATE:f64=SR as f64/HOP as f64;
const OFFSET:f64=WINDOW as f64/(2.*SR as f64)+0.028;
fn interp(values:&[f32],x:f64)->f64{
    if x<0. || x>=values.len().saturating_sub(1) as f64{return 0.}
    let i=x as usize;values[i] as f64+(values[i+1]-values[i]) as f64*(x-i as f64)
}
fn remove_baseline(flux:&mut[f32]){
    let radius=(RATE*0.4).round() as usize;let mut sums=vec![0.;flux.len()+1];
    for (i,&v) in flux.iter().enumerate(){sums[i+1]=sums[i]+v as f64;}
    let n=flux.len();let mut peak=0f32;
    for(i,v)in flux.iter_mut().enumerate(){let a=i.saturating_sub(radius);let b=n.min(i+radius+1);
        *v=(*v-((sums[b]-sums[a])/(b-a) as f64) as f32).max(0.);peak=peak.max(*v);}
    if peak>0.{for v in flux{*v/=peak;}}
}
fn estimate_bpm(flux:&[f32])->f64{
    let n=flux.len();let mean=flux.iter().map(|&x|x as f64).sum::<f64>()/n as f64;
    let max_lag=(((60.*RATE/55.).ceil() as usize)*2+2).min(n-1);let mut ac=vec![0.;max_lag+1];
    for (lag,score) in ac.iter_mut().enumerate().skip((60.*RATE/200.).floor() as usize){
        *score=(flux[..n-lag].iter().zip(&flux[lag..]).map(|(&a,&b)|(a as f64-mean)*(b as f64-mean)).sum::<f64>()/(n-lag) as f64) as f32;
    }
    let merit=|bpm:f64|{let lag=60.*RATE/bpm;(interp(&ac,lag)+0.5*interp(&ac,lag*2.))*(-0.5*((bpm/118.).log2()/0.85).powi(2)).exp()};
    (0..=520).map(|i|60.+i as f64*0.25).max_by(|a,b|merit(*a).total_cmp(&merit(*b))).unwrap_or(120.)
}
fn beat_grid(flux:&[f32],bpm:f64)->(f64,f64){
    let kernel:Vec<_>=(-5..=5).map(|i|(-0.5*(i as f64/1.5).powi(2)).exp()).collect();let norm=kernel.iter().sum::<f64>();
    let blurred:Vec<_>=(0..flux.len()).map(|i|kernel.iter().enumerate().filter_map(|(j,&k)|flux.get((i+j).wrapping_sub(5)).map(|&v|k*v as f64)).sum::<f64>() as f32/norm as f32).collect();
    let mut best=f64::NEG_INFINITY;let (mut period,mut phase)=(RATE*60./bpm,0.);
    for i in -20..=20{let p=60.*RATE/bpm*(1.+i as f64*0.001);
        for j in 0..(p*4.).ceil() as usize{let start=j as f64*0.25;let mut t=start;let mut score=0.;
            while t<flux.len() as f64{score+=interp(&blurred,t);t+=p;}
            if score>best{best=score;period=p;phase=start;}
        }
    }
    for _ in 0..3 {
        let (mut w,mut x,mut y,mut xx,mut xy)=(0.,0.,0.,0.,0.);let mut hits=0;
        for k in 0..((flux.len() as f64-phase)/period).ceil() as usize{
            let t=phase+k as f64*period;let a=(t-period*0.12).floor().max(0.) as usize;let b=((t+period*0.12).ceil() as usize+1).min(flux.len());
            let (mut max,mut mass,mut centroid)=(0f64,0.,0.);
            for (i,&v) in flux[a..b].iter().enumerate(){let v=v as f64;max=max.max(v);mass+=v*v;centroid+=(a+i) as f64*v*v;}
            if max>0.15 && mass>0.{let k=k as f64;let t=centroid/mass;hits+=1;w+=max;x+=k*max;y+=t*max;xx+=k*k*max;xy+=k*t*max;}
        }
        let det=w*xx-x*x;if hits<8||det.abs()<1e-9{break}let slope=(w*xy-x*y)/det;
        if !slope.is_finite()||(slope/period-1.).abs()>0.03{break}period=slope;phase=(y-period*x)/w;
    }
    (period,phase.rem_euclid(period))
}
fn band_mean(frames:&[[f32;BANDS+1]],a:usize,b:usize)->[f32;BANDS+1]{
    let slice=&frames[a.min(frames.len())..b.min(frames.len()).max(a.min(frames.len()))];
    let mut sum=[0.;BANDS+1];for x in slice{for (total,v) in sum.iter_mut().zip(x){*total+=v;}}let d=slice.len().max(1) as f32;sum.map(|v|v/d)
}
fn meter(bass:&[f32],positions:&[f64],beats:&[[f32;BANDS+1]])->usize{
    if beats.len()<=8{return 0}
    let n=beats.len();let mut strengths=vec![[0f32;2];n];
    for (j,s) in strengths.iter_mut().enumerate(){let a=(positions[j].round() as usize).min(bass.len());
        let span=(RATE*0.08).round() as usize;s[0]=bass[a..(a+span).min(bass.len())].iter().sum::<f32>()/span as f32;
        if j>=2&&j+1<n{s[1]=(0..BANDS).map(|k|(0.5*(beats[j-2][k]+beats[j-1][k]-beats[j][k]-beats[j+1][k])).powi(2)).sum::<f32>().sqrt();}
    }
    let peak=std::array::from_fn::<_,2,_>(|k|strengths.iter().map(|s|s[k]).fold(0.,f32::max).max(1e-10));
    let mut scores=[0.;4];for(j,x)in strengths.iter().enumerate(){scores[j%4]+=x[0]/peak[0]+0.7*x[1]/peak[1];}
    (0..4).max_by(|&a,&b|(scores[a]/(n-a).div_ceil(4) as f32).total_cmp(&(scores[b]/(n-b).div_ceil(4) as f32))).unwrap()
}
fn sections(bars:&[[f32;BANDS+1]],first:f64,bar:f64,start:f64,duration:f64)->Vec<f32>{
    if bars.len()<6{return vec![]}
    let avg=band_mean(bars,0,bars.len());let deviation=std::array::from_fn::<_,{BANDS+1},_>(|j|{
        (bars.iter().map(|v|(v[j]-avg[j]).powi(2)).sum::<f32>()/bars.len() as f32).sqrt().max(1e-8)});
    let unit:Vec<_>=bars.iter().map(|v|{let a=std::array::from_fn::<_,{BANDS+1},_>(|j|(v[j]-avg[j])/deviation[j]);let mag=a.iter().map(|n|n*n).sum::<f32>().sqrt().max(1e-8);a.map(|x|x/mag)}).collect();
    let mut novelty=vec![0.;bars.len()];
    for (split,score) in novelty.iter_mut().enumerate().skip(1){let mut total=0.;let mut weights=0.;
        for i in split.saturating_sub(4)..(split+4).min(bars.len()){for j in split.saturating_sub(4)..(split+4).min(bars.len()){
            let a=(i as f32+0.5-split as f32)/4.;let b=(j as f32+0.5-split as f32)/4.;let weight=(-a*a-b*b).exp();
            let similarity=unit[i].iter().zip(unit[j]).map(|(x,y)|x*y).sum::<f32>();
            total+=if (i<split)==(j<split){weight*similarity}else{-weight*similarity};weights+=weight;
        }}
        let before=band_mean(bars,split.saturating_sub(2),split)[BANDS];let after=band_mean(bars,split,split+2)[BANDS];
        *score=(total/weights).max(0.)+0.35*((after+1e-4)/(before+1e-4)).ln().abs();
    }
    let v=&novelty[1..];let m=v.iter().sum::<f32>()/v.len() as f32;let threshold=m+0.25*(v.iter().map(|s|(s-m).powi(2)).sum::<f32>()/v.len() as f32).sqrt();
    let mut peaks=vec![];
    for i in 2..bars.len()-1{let t=first+i as f64*bar;let score=novelty[i];
        if t>start+1.5*bar&&t<duration-bar&&score>=threshold&&novelty[i.saturating_sub(2).max(1)..(i+3).min(bars.len())].iter().all(|&x|x<=score){
            let bonus=if i%8==0{1.3}else if i%4==0{1.15}else{1.};peaks.push((score*bonus,t as f32));}}
    peaks.sort_by(|a,b|b.0.total_cmp(&a.0));peaks.into_iter().map(|(_,t)|t).collect()
}
pub fn analyze(samples:&[f32])->Result<Track,String>{
    if samples.len()<SR*2{return Err("Choose a reference track at least two seconds long.".into())}
    let n=(samples.len()-WINDOW)/HOP+1;let mut prev=[0f32;WINDOW/2];let mut flux=vec![];let mut bass=vec![];let mut spectral=Vec::with_capacity(n);
    let bin=|hz:f64|((hz*WINDOW as f64/SR as f64).round() as usize).clamp(1,WINDOW/2-1);
    let edges:Vec<_>=(0..=BANDS).map(|j|bin(60.*(5000f64/60.).powf(j as f64/BANDS as f64))).collect();
    let window=std::array::from_fn::<_,WINDOW,_>(|i|0.5-0.5*(TAU*i as f32/WINDOW as f32).cos());
    for (j,chunk) in samples.windows(WINDOW).step_by(HOP).enumerate(){let mut re=std::array::from_fn(|i|chunk[i]*window[i]);let mut im=[0.;WINDOW];fft(&mut re,&mut im);
        let mut change=0.;let mut low=0.;for k in 1..WINDOW/2{let mag=re[k].hypot(im[k]);if (bin(30.)..=bin(160.)).contains(&k){low+=mag*mag;}
            let v=(mag*100.).ln_1p();change+=(v-prev[k]).max(0.);prev[k]=v;}
        let mut vec=[0.;BANDS+1];for k in 0..BANDS{let a=edges[k];let b=edges[k+1].max(a+1);vec[k]=prev[a..b].iter().sum::<f32>()/(b-a) as f32;}
        vec[BANDS]=(chunk.iter().map(|n|n*n).sum::<f32>()/WINDOW as f32).sqrt();spectral.push(vec);bass.push(low.sqrt());flux.push(if j==0{0.}else{change});
    }
    let peak=spectral.iter().map(|b|b[BANDS]).fold(0.,f32::max);
    if peak<0.0001{return Err("The reference contains no measurable sound.".into())}
    remove_baseline(&mut flux);let (period,phase)=beat_grid(&flux,estimate_bpm(&flux));let beat=period/RATE;
    let positions:Vec<_>=(0..).map(|k|phase+k as f64*period).take_while(|&p|p<n as f64).collect();
    let vectors:Vec<_>=positions.iter().map(|t|band_mean(&spectral,t.round() as usize,(t+period).round() as usize)).collect();
    let down=meter(&bass,&positions,&vectors);let bar=4.*beat;let mut first=positions.get(down).copied().unwrap_or(0.)/RATE+OFFSET;
    while first-bar>=-0.02{first-=bar}if first<0.{first+=bar;}
    let onset=spectral.iter().position(|b|b[BANDS]>=peak*0.06).unwrap_or(0) as f64/RATE+OFFSET;
    let mut start=first;while start<onset-beat*0.5{start+=bar;}
    let duration=samples.len() as f64/SR as f64;
    let bars:Vec<_>=(0..).map(|j|first+j as f64*bar).take_while(|t|*t<duration).map(|t|{
        let a=(((t-OFFSET)*RATE-phase)/period).round().max(0.) as usize;band_mean(&vectors,a,a+4)}).collect();
    let sections=sections(&bars,first,bar,start,duration);
    let mut waveform=vec![0.;240];for(i,part)in spectral.chunks(n.div_ceil(240)).enumerate(){waveform[i]=part.iter().map(|x|x[BANDS]).fold(0.,f32::max)/peak;}
    let spec_frames=(duration*20.).round().max(1.) as usize;
    let spec_peak=spectral.iter().flat_map(|f|f[..BANDS].iter().copied()).fold(0f32,f32::max).max(1e-6);
    let mut spectrum=Vec::with_capacity(spec_frames);
    for i in 0..spec_frames{
        let a=(i*n)/spec_frames;
        let b=(((i+1)*n)/spec_frames).max(a+1).min(n);
        let avg=band_mean(&spectral,a,b);
        let mut out=[0u8;16];
        for (band,slot) in out.iter_mut().enumerate(){
            let pos=band as f32*(BANDS-1) as f32/15.;
            let lo=(pos.floor() as usize).min(BANDS-1);
            let hi=(lo+1).min(BANDS-1);
            let frac=pos-lo as f32;
            let val=avg[lo]+(avg[hi]-avg[lo])*frac;
            *slot=((val/spec_peak).clamp(0.,1.)*255.).round() as u8;
        }
        spectrum.push(out);
    }
    Ok(Track{path:String::new(),bpm:(60./beat) as f32,first:start as f32,duration:duration as f32,sections,waveform,spectrum})
}
fn tool(name:&str)->PathBuf{for parent in ["/opt/homebrew/bin","/usr/local/bin","/usr/bin"]{let path=Path::new(parent).join(name);if path.is_file(){return path}}PathBuf::from(name)}
pub fn load(path:&Path)->Result<Track,String>{
    let r=Command::new(tool("ffmpeg")).args(["-nostdin","-v","error","-i"]).arg(path).args(["-vn","-t","1801","-ac","1","-ar","11025","-f","f32le","pipe:1"]).output().map_err(|_|"Reference audio needs FFmpeg.")?;
    if !r.status.success(){return Err("The reference audio could not be decoded.".into())}
    if r.stdout.len()>1800*SR*4{return Err("Choose a reference track shorter than 30 minutes.".into())}
    let audio:Vec<f32>=r.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();let mut track=analyze(&audio)?;track.path=path.to_string_lossy().into_owned();Ok(track)
}
impl Track{
    pub fn assign(&self, existing:&[Option<f32>], sections:bool, every:usize, only_empty:bool)->Vec<Option<f32>>{
        let mut out=vec![None;existing.len()];let mut index=0;
        while index<out.len(){
            if only_empty&&existing[index].is_some(){index+=1;continue}
            let start=index;while index<out.len()&&(!only_empty||existing[index].is_none()){index+=1}
            let hi=existing.get(index).and_then(|v|*v).unwrap_or(self.duration);
            let lo=if start==0{self.first}else{existing[start-1].unwrap_or(self.first)};
            let mut first=start;if first==0{out[0]=Some(self.first);first+=1;}
            if first>=index||hi<=lo{continue}
            let count=index-first;let bar=240./self.bpm;let gap=bar*0.99;
            let mut places=Vec::with_capacity(count);
            if sections{
                places.extend(self.sections.iter().copied().filter(|v|*v>lo+gap/2.&&*v<hi-gap/2.).take(count));
                while places.len()<count{
                    places.sort_by(f32::total_cmp);let mut last=lo;let mut best=(lo,lo);
                    for end in places.iter().copied().chain(std::iter::once(hi)){if end-last>best.1-best.0{best=(last,end)}last=end;}
                    let mid=(best.0+best.1)/2.;
                    let snapped=[8.,4.,2.,1.].into_iter().map(|n|{let step=n*bar;self.first+((mid-self.first)/step).round()*step})
                        .find(|v|*v>best.0+gap/2.&&*v<best.1-gap/2.).unwrap_or(mid);
                    places.push(snapped);
                }
                places.sort_by(f32::total_cmp);
            }else{
                let step=bar*every.max(1) as f32;let begin=self.first+(((lo+gap).max(self.first)-self.first)/step-0.000001).ceil()*step;
                places.extend((0..count).map(|k|begin+k as f32*step).take_while(|v|*v<=hi.min(self.duration)-bar/2.));
            }
            for (item,t) in out[first..index].iter_mut().zip(places){*item=Some(t);}
        }
        for value in out.iter_mut().flatten(){*value=(*value*1000.).round()/1000.;}
        out
    }

    pub fn spectrum_at(&self, time_s:f32)->[f32;16]{
        if self.spectrum.is_empty()||self.duration<=0.{return [0.;16];}
        let frac=(time_s/self.duration).clamp(0.,1.);
        let max_idx=self.spectrum.len()-1;
        let pos=frac*max_idx as f32;
        let lo=(pos.floor() as usize).min(max_idx);
        let hi=(lo+1).min(max_idx);
        let t=pos-lo as f32;
        std::array::from_fn(|b|{
            let a=self.spectrum[lo][b] as f32/255.;
            let c=self.spectrum[hi][b] as f32/255.;
            (a+(c-a)*t).clamp(0.,1.)
        })
    }

    #[allow(dead_code)]
    pub fn section_energies(&self)->Vec<(f32,f32,f32)>{
        if self.duration<=0.{return vec![];}
        let mut bounds=Vec::with_capacity(self.sections.len()+2);
        bounds.push(0.0f32);
        for &t in &self.sections{
            if t.is_finite()&&t>0.05&&t<self.duration-0.05{bounds.push(t);}
        }
        bounds.push(self.duration);
        bounds.sort_by(f32::total_cmp);
        let mut dedup:Vec<f32>=Vec::with_capacity(bounds.len());
        for t in bounds{
            if dedup.last().map_or(true,|&prev|(t-prev)>=0.05){dedup.push(t);}
        }
        if dedup.last().copied().unwrap_or(0.)<self.duration{
            if let Some(last)=dedup.last_mut(){*last=self.duration;}
        }
        if dedup.len()<2{return vec![];}
        let mut raw=Vec::with_capacity(dedup.len()-1);
        let mut peak=0f32;
        for win in dedup.windows(2){
            let (start_s,end_s)=(win[0],win[1]);
            let energy=if !self.spectrum.is_empty(){
                let len=self.spectrum.len();
                let a=((start_s/self.duration).clamp(0.,1.)*len as f32).floor() as usize;
                let b=((end_s/self.duration).clamp(0.,1.)*len as f32).ceil() as usize;
                let a=a.min(len-1);
                let b=b.max(a+1).min(len);
                let sum:f32=self.spectrum[a..b].iter().map(|f|f.iter().map(|&v|v as f32/255.).sum::<f32>()/16.).sum();
                sum/(b-a) as f32
            }else if !self.waveform.is_empty(){
                let len=self.waveform.len();
                let a=((start_s/self.duration).clamp(0.,1.)*len as f32).floor() as usize;
                let b=((end_s/self.duration).clamp(0.,1.)*len as f32).ceil() as usize;
                let a=a.min(len-1);
                let b=b.max(a+1).min(len);
                self.waveform[a..b].iter().sum::<f32>()/(b-a) as f32
            }else{0.};
            peak=peak.max(energy);
            raw.push((start_s,end_s,energy));
        }
        if peak>0.{
            for item in &mut raw{item.2=(item.2/peak).clamp(0.,1.);}
        }
        raw
    }

}
#[derive(Default)]
pub struct Player{child:Option<Child>,pub origin:f32}
impl Player{
    pub fn start(&mut self,path:&str,offset:f32)->Result<(),String>{self.stop();if !Path::new(path).is_file(){return Err("Locate the reference audio again before playback.".into())}
        let child=Command::new(tool("ffplay")).args(["-nostats","-loglevel","error","-nodisp","-autoexit","-ss",&format!("{offset:.3}"),"-i"]).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|format!("Audio playback needs ffplay. {e}"))?;
        self.child=Some(child);self.origin=offset;Ok(())
    }
    pub fn stop(&mut self){if let Some(mut child)=self.child.take(){let _=child.kill();let _=child.wait();}}
    pub fn active(&self)->bool{self.child.is_some()}
}
impl Drop for Player{fn drop(&mut self){self.stop()}}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyze_populates_spectrum_and_section_energies() {
        let dur_s = 6usize;
        let n = SR * dur_s;
        let samples: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR as f32;
                let amp = if t < 3.0 { 0.25 } else { 0.85 };
                amp * (TAU * 110.0 * t).sin() + 0.15 * amp * (TAU * 880.0 * t).sin()
            })
            .collect();
        let mut track = analyze(&samples).expect("analyze synthetic track");
        assert!(!track.spectrum.is_empty());
        assert!(track.spectrum.len() >= dur_s * 18 && track.spectrum.len() <= dur_s * 22);

        let mid = track.spectrum_at(4.0);
        assert!(mid.iter().any(|&v| v > 0.2), "expected active spectrum bands: {mid:?}");
        assert!(mid.iter().all(|&v| (0.0..=1.0).contains(&v)));

        // Force two sections (unsorted order) to verify chronological sorting & normalization.
        track.sections = vec![4.5, 2.0];
        let energies = track.section_energies();
        assert_eq!(energies.len(), 3);
        assert!((energies[0].0 - 0.0).abs() < 0.01);
        assert!((energies[0].1 - 2.0).abs() < 0.01);
        assert!((energies[1].0 - 2.0).abs() < 0.01);
        assert!((energies[1].1 - 4.5).abs() < 0.01);
        assert!((energies[2].0 - 4.5).abs() < 0.01);
        assert!((energies[2].1 - track.duration).abs() < 0.01);
        assert!(energies[2].2 > energies[0].2, "louder second half should have higher energy");
        assert!((energies.iter().map(|e| e.2).fold(0.0f32, f32::max) - 1.0).abs() < 0.01);
    }

    #[test]
    fn track_serde_backward_compatible_without_spectrum() {
        let json = r#"{"path":"a.wav","bpm":120.0,"first":0.0,"duration":10.0,"sections":[],"waveform":[]}"#;
        let track: Track = serde_json::from_str(json).expect("deserialize legacy track");
        assert!(track.spectrum.is_empty());
        assert_eq!(track.spectrum_at(1.0), [0.0; 16]);
    }
}

