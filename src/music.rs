use serde::{Deserialize, Serialize};
use std::{
    f32::consts::TAU,
    ffi::CString,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Instant,
};

const SR: usize = 11025;
const WINDOW: usize = 1024;
const HOP: usize = 128;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SectionKind {
    #[default]
    Intro,
    Verse,
    Build,
    Drop,
    Chorus,
    Breakdown,
    Bridge,
    Outro,
}

impl SectionKind {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            SectionKind::Intro => "Intro",
            SectionKind::Verse => "Verse",
            SectionKind::Build => "Build",
            SectionKind::Drop => "Drop",
            SectionKind::Chorus => "Chorus",
            SectionKind::Breakdown => "Breakdown",
            SectionKind::Bridge => "Bridge",
            SectionKind::Outro => "Outro",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackSection {
    pub start_s: f32,
    pub end_s: f32,
    pub kind: SectionKind,
    pub energy: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioFingerprint {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hashes: Vec<(u32, u16)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub ending: Option<MusicEnd>,
    pub path: String,
    pub bpm: f32,
    pub first: f32,
    pub duration: f32,
    pub sections: Vec<f32>,
    pub waveform: Vec<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum: Vec<[u8; 16]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labeled_sections: Vec<TrackSection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beats: Vec<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drops: Vec<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hits: Vec<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands4: Vec<[u8; 4]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_video: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_timeline: Option<crate::visual_sync::VisualTimeline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<AudioFingerprint>,
}
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
pub struct MusicEnd {
    pub at:f32,
    pub fade_s:f32,
}

// Measure the last audible sample group independently of file length. A rest
// before a final accent must not terminate playback.
fn musical_end(samples:&[f32], peak:f32)->MusicEnd{
    const FRAME:usize=SR/100;
    let rms=|s:&[f32]|(s.iter().map(|v|v*v).sum::<f32>()/s.len().max(1) as f32).sqrt();
    let tail=samples.chunks(FRAME).rposition(|s|rms(s)>(peak*0.002).max(0.00002))
        .map_or(samples.len(),|i|((i+1)*FRAME).min(samples.len()));
    let level=|back:usize,span:usize|rms(&samples[tail.saturating_sub(back+span)..tail.saturating_sub(back)]);
    let final_level=level(0,SR/8);
    let recent=level(SR/4,SR/2);
    let prior=level(SR,SR);
    let fading=final_level<recent*0.72 && recent<prior*0.95 && prior>peak*0.003;
    MusicEnd{at:tail as f32/SR as f32,fade_s:if fading{(tail as f32/SR as f32).min(2.)}else{0.}}
}

// A run of regular transients can supersede a single global tempo. Reject
// isolated fills, sustained notes and doubled subdivisions in sparse sections.
fn local_beats(flux:&[f32], mut grid:Vec<f32>, nominal:f32, duration:f32)->Vec<f32>{
    let mut hits:Vec<usize>=vec![];
    for i in 1..flux.len().saturating_sub(1){
        if flux[i]<0.11 || flux[i]<flux[i-1] || flux[i]<=flux[i+1] {continue;}
        if let Some(last)=hits.last_mut().filter(|last|i-**last < (RATE*0.20) as usize) {
            if flux[i]>flux[*last]{*last=i;}
        }else{hits.push(i);}
    }
    let hit=|i:usize|(hits[i] as f64/RATE+OFFSET) as f32;
    let mut j=0;
    while j+5<hits.len(){
        let step=(hit(j+5)-hit(j))/5.;
        let consistent=|i:usize|(hit(i+1)-hit(i)-step).abs()<=0.075*step;
        if !(0.32..=1.).contains(&step) || !(0.64..1.55).contains(&(step/nominal)) ||
            !(j..j+5).all(consistent) {j+=1;continue;}
        let mut k=j+5;
        while k+1<hits.len() && consistent(k){k+=1;}
        let first=hit(j);
        let last=hit(k);
        let step=(last-first)/(k-j) as f32;
        let offset=grid.iter().map(|&t|(t-first).abs()).fold(f32::MAX,f32::min);
        if (step/nominal-1.).abs()>0.035 || offset>nominal*0.2 {
            let start=grid.partition_point(|&t|t<first-step*0.6);
            let end=grid.partition_point(|&t|t<=last+step*0.6);
            grid.splice(start..end,(0..=k-j).map(|i|first+step*i as f32).take_while(|&t|t<duration));
        }
        j=k;
    }
    grid
}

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
// Positive spectral changes after local baseline removal. Keep the strongest transient per cluster.
fn detect_hits(flux: &[f32], end: f32) -> Vec<f32> {
    let mut peaks: Vec<usize> = Vec::new();
    for (i,w) in flux.windows(3).enumerate() {
        let j=i+1;
        if w[1]<0.09 || w[1]<=w[0] || w[1]<w[2] {continue;}
        if let Some(last)=peaks.last_mut().filter(|last| j-**last < (RATE*0.14) as usize) {
            if w[1]>flux[*last] {*last=j;}
        } else { peaks.push(j); }
    }
    peaks.into_iter().map(|i|(i as f64/RATE+OFFSET) as f32).take_while(|t|*t<end).collect()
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
#[cfg(target_os = "macos")]
extern "C" {
    fn lumora_audio_extract_pcm(
        path: *const std::ffi::c_char,
        max_seconds: std::ffi::c_int,
        out_samples: *mut *mut f32,
        out_count: *mut usize,
    ) -> std::ffi::c_int;
    fn lumora_audio_free_pcm(samples: *mut f32);
    fn lumora_video_extract_thumbs(
        path: *const std::ffi::c_char,
        sample_fps: std::ffi::c_int,
        max_seconds: std::ffi::c_int,
        out_rgb: *mut *mut u8,
        out_frames: *mut std::ffi::c_int,
        out_duration: *mut f64,
    ) -> std::ffi::c_int;
    fn lumora_video_free_thumbs(rgb: *mut u8);
    fn lumora_audio_player_open(
        path: *const std::ffi::c_char,
        offset_s: f64,
    ) -> *mut std::ffi::c_void;
    fn lumora_audio_player_time(handle: *mut std::ffi::c_void) -> f64;
    fn lumora_audio_player_playing(handle: *mut std::ffi::c_void) -> std::ffi::c_int;
    fn lumora_audio_player_close(handle: *mut std::ffi::c_void);
}

pub(crate) fn fingerprint_from_16bands(frames: &[[u8; 16]]) -> AudioFingerprint {
    let mut hashes = Vec::with_capacity(frames.len());
    for (t, f) in frames.iter().enumerate() {
        let mut b1 = 0usize;
        let mut v1 = 0u8;
        let mut b1_2 = 0usize;
        let mut v2 = 0u8;
        for (idx, &val) in f.iter().enumerate() {
            if val > v1 {
                v2 = v1;
                b1_2 = b1;
                v1 = val;
                b1 = idx;
            } else if val > v2 {
                v2 = val;
                b1_2 = idx;
            }
        }
        if v1 < 8 {
            continue;
        }
        if t + 3 < frames.len() {
            let fut = &frames[t + 3];
            let mut b2 = 0usize;
            let mut fv = 0u8;
            for (idx, &val) in fut.iter().enumerate() {
                if val > fv {
                    fv = val;
                    b2 = idx;
                }
            }
            if fv >= 8 {
                let hash = ((b1 as u32) << 12)
                    | ((b1_2 as u32) << 8)
                    | ((b2 as u32) << 4)
                    | 3u32;
                let time_ds = (t / 2).min(u16::MAX as usize) as u16;
                hashes.push((hash, time_ds));
            }
        }
    }
    AudioFingerprint { hashes }
}

fn window_rms(samples:&[f32],start:f32,end:f32)->f32{
    let at=|t:f32| ((t*SR as f32) as usize).min(samples.len());
    let part=&samples[at(start)..at(end.max(start))];
    (part.iter().map(|x|x*x).sum::<f32>()/part.len().max(1) as f32).sqrt()
}

// Compare the level after each local beat to loud phrases. A returning
// kick on its own is often just the verse entrance.
fn detect_drops(samples:&[f32],bands:&[[u8;4]],beats:&[f32],end:f32)->Vec<f32>{
    if beats.len()<5 || bands.is_empty(){return vec![];}
    let fps=bands.len() as f32*SR as f32/samples.len() as f32;
    let levels:Vec<_>=beats.windows(2).take_while(|w|w[1]<=end+0.05).map(|w|{
        let a=((w[0]*fps).round() as usize).min(bands.len()-1);
        let b=((w[1]*fps).round() as usize).clamp(a+1,bands.len());
        let low=bands[a..b].iter().map(|frame|frame[0] as f32).sum::<f32>()/(255.*(b-a) as f32);
        (window_rms(samples,w[0],w[1]),low)
    }).collect();
    if levels.len()<4{return vec![];}
    let mut ranked:Vec<_>=levels.iter().map(|x|x.0).collect();
    ranked.sort_by(f32::total_cmp);
    let loud=ranked[ranked.len()*9/10].max(0.0001);
    let mut hits:Vec<(usize,f32)>=vec![];
    for i in 2..levels.len()-1{
        let (prev,sub)=levels[i-1];
        let prior=levels[i-2];
        let (now,low)=levels[i];
        let after=levels[i+1];
        let post=now.min(after.0);
        let pre=(prev+prior.0)*0.5;
        let bass=(low+after.1)*0.5;
        let rise=bass-(sub+prior.1)*0.5;
        if beats[i]<1. || post<0.70*loud || bass<0.26 || rise<0.08 || low<sub+0.05 {continue;}
        if post<pre*1.35 && (rise<0.25 || post<pre*1.08){continue;}
        let score=(post-pre)/loud+rise;
        if let Some(last)=hits.last_mut().filter(|(j,_)|i-*j<8){
            if score>last.1{*last=(i,score);}
        }else{hits.push((i,score));}
    }
    hits.into_iter().map(|(i,_)|beats[i]).collect()
}

fn classify_sections(
    sections: &[f32],
    drops: &[f32],
    bands4: &[[u8; 4]],
    samples:&[f32],
    end:f32,
) -> Vec<TrackSection> {
    let duration=samples.len() as f32/SR as f32;
    if duration <= 0.0 {
        return Vec::new();
    }
    let mut bounds = Vec::with_capacity(sections.len() + drops.len() + 8);
    bounds.push(0.0f32);
    for &d in drops {
        if d.is_finite() && d > 0.8 && d < duration - 0.5 {
            bounds.push(d);
        }
    }
    for &t in sections {
        if t.is_finite()
            && t > 0.8
            && t < duration - 0.5
            && drops.iter().all(|&d| (d - t).abs() >= 1.2)
        {
            bounds.push(t);
        }
    }
    // Also detect clear 4-band structural transitions (e.g. Intro->Verse, Verse->Build, Breakdown->Outro)
    if !bands4.is_empty() && duration > 8.0 {
        let fps = bands4.len() as f32 / duration;
        let win = (2.0 * fps).round().max(1.0) as usize;
        let step = (1.0 * fps).round().max(1.0) as usize;
        let mean_b4 = |a: usize, b: usize| -> [f32; 4] {
            let a = a.min(bands4.len().saturating_sub(1));
            let b = b.max(a + 1).min(bands4.len());
            let mut s = [0.0f32; 4];
            for f in &bands4[a..b] {
                for k in 0..4 {
                    s[k] += f[k] as f32 / 255.0;
                }
            }
            let d = (b - a) as f32;
            s.map(|v| v / d)
        };
        let mut idx = win;
        let mut changes = vec![];
        while idx + win <= bands4.len() {
            let pre = mean_b4(idx - win, idx);
            let post = mean_b4(idx, idx + win);
            let pre_e = (pre[0] + pre[1] + pre[2] + pre[3]) * 0.25;
            let post_e = (post[0] + post[1] + post[2] + post[3]) * 0.25;
            let max_e = pre_e.max(post_e).max(1e-4);
            let rel_diff = (post_e - pre_e).abs() / max_e;
            let band_diff = (0..4).map(|k| (post[k] - pre[k]).abs()).fold(0.0f32, f32::max);
            if rel_diff > 0.35 || band_diff > 0.22 {
                let t = idx as f32 / fps;
                if t > 1.5 && t <= end - 1.5 {
                    changes.push((rel_diff + band_diff, t));
                }
            }
            idx += step;
        }
        // The first threshold crossing often precedes the real phrase by a beat or two.
        changes.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, t) in changes {
            if bounds.iter().all(|&b| (b - t).abs() >= 2.0) {
                bounds.push(t);
            }
        }
    }
    // Padding after the last musical note cannot create an extra section.
    bounds.retain(|&t|t==0. || t<=end-1.5);
    bounds.push(end);
    bounds.sort_by(f32::total_cmp);
    let mut dedup: Vec<f32> = Vec::with_capacity(bounds.len());
    for t in bounds {
        if dedup.last().map_or(true, |&prev| (t - prev) >= 1.0) {
            dedup.push(t);
        }
    }
    if dedup.len() < 2 {
        return Vec::new();
    }

    struct SegStats {
        start_s: f32,
        end_s: f32,
        energy: f32,
        sub_bass: f32,
        slope: f32,
        is_drop_start: bool,
    }

    let mut segs = Vec::with_capacity(dedup.len() - 1);
    let mut max_e = 1e-6f32;
    for win in dedup.windows(2) {
        let (s, e) = (win[0], win[1]);
        let (spectral_level, sub_bass, slope) = if !bands4.is_empty() {
            let len = bands4.len();
            let a = (((s / duration).clamp(0.0, 1.0) * len as f32).floor() as usize).min(len - 1);
            let b = (((e / duration).clamp(0.0, 1.0) * len as f32).ceil() as usize)
                .max(a + 1)
                .min(len);
            let mid = (a + b) / 2;
            let mut sum_e = 0.0f32;
            let mut sum_sub = 0.0f32;
            let mut first_half = 0.0f32;
            let mut second_half = 0.0f32;
            for (idx, frame) in bands4[a..b].iter().enumerate() {
                let fe = (frame[0] as f32 + frame[1] as f32 + frame[2] as f32 + frame[3] as f32)
                    / (4.0 * 255.0);
                sum_e += fe;
                sum_sub += frame[0] as f32 / 255.0;
                if a + idx < mid {
                    first_half += fe;
                } else {
                    second_half += fe;
                }
            }
            let cnt = (b - a) as f32;
            let n1 = (mid - a).max(1) as f32;
            let n2 = (b - mid).max(1) as f32;
            (sum_e / cnt, sum_sub / cnt, (second_half / n2) - (first_half / n1))
        }else{(0.,0.,0.)};
        let energy=window_rms(samples,s,e)*0.8+spectral_level*0.025;
        max_e = max_e.max(energy);
        let is_drop_start = drops.iter().any(|&d| (d - s).abs() <= 0.6);
        segs.push(SegStats {
            start_s: s,
            end_s: e,
            energy,
            sub_bass,
            slope,
            is_drop_start,
        });
    }

    for seg in &mut segs {
        seg.energy = (seg.energy / max_e).clamp(0.0, 1.0);
    }

    let n = segs.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let seg = &segs[i];
        let prev_e = if i > 0 { segs[i - 1].energy } else { 0.0 };
        let next_is_drop = i + 1 < n && segs[i + 1].is_drop_start;
        let kind = if seg.is_drop_start {
            SectionKind::Drop
        } else if i == 0 && seg.energy < 0.62 && n > 2 {
            SectionKind::Intro
        } else if i + 1 == n && seg.energy < 0.62 && n > 2 {
            SectionKind::Outro
        } else if seg.energy<0.42 && prev_e>=0.62 && seg.sub_bass<0.32 {
            SectionKind::Breakdown
        } else if (next_is_drop && seg.energy < 0.85)
            || (seg.slope > 0.06 && seg.energy >= 0.18 && seg.energy < 0.82 && i > 0)
        {
            SectionKind::Build
        } else if seg.energy < 0.42 && prev_e >= 0.62 {
            SectionKind::Breakdown
        } else if seg.energy >= 0.72 && (seg.sub_bass>=0.32 || (i>0 && seg.energy>=1.25*prev_e)) {
            SectionKind::Chorus
        } else if i > 0 && i + 1 < n && seg.energy < 0.48 && seg.sub_bass < 0.35 {
            SectionKind::Bridge
        } else {
            SectionKind::Verse
        };
        out.push(TrackSection {
            start_s: seg.start_s,
            end_s: seg.end_s,
            kind,
            energy: seg.energy,
        });
    }
    out
}

pub fn analyze(samples:&[f32])->Result<Track,String>{
    if samples.len()<SR*2{return Err("Choose a reference track at least two seconds long.".into())}
    let n=(samples.len()-WINDOW)/HOP+1;let mut prev=[0f32;WINDOW/2];let mut flux=vec![];let mut bass=vec![];let mut spectral=Vec::with_capacity(n);
    let mut raw_bands4: Vec<[f32; 4]> = Vec::with_capacity(n);
    let bin=|hz:f64|((hz*WINDOW as f64/SR as f64).round() as usize).clamp(1,WINDOW/2-1);
    let edges:Vec<_>=(0..=BANDS).map(|j|bin(60.*(5000f64/60.).powf(j as f64/BANDS as f64))).collect();
    let b4_edges = [bin(25.), bin(140.), bin(500.), bin(2200.), bin(5500.)];
    let window=std::array::from_fn::<_,WINDOW,_>(|i|0.5-0.5*(TAU*i as f32/WINDOW as f32).cos());
    for (j,chunk) in samples.windows(WINDOW).step_by(HOP).enumerate(){let mut re=std::array::from_fn(|i|chunk[i]*window[i]);let mut im=[0.;WINDOW];fft(&mut re,&mut im);
        let mut change=0.;let mut low=0.;
        let mut b4_sum = [0.0f32; 4];
        let mut b4_cnt = [0usize; 4];
        for k in 1..WINDOW/2{let mag=re[k].hypot(im[k]);if (bin(30.)..=bin(160.)).contains(&k){low+=mag*mag;}
            let v=(mag*100.).ln_1p();change+=(v-prev[k]).max(0.);prev[k]=v;
            for b in 0..4 {
                if k >= b4_edges[b] && k < b4_edges[b + 1].max(b4_edges[b] + 1) {
                    b4_sum[b] += v;
                    b4_cnt[b] += 1;
                }
            }
        }
        let b4_frame = std::array::from_fn(|b| b4_sum[b] / b4_cnt[b].max(1) as f32);
        raw_bands4.push(b4_frame);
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
    // Use proportional bins so the waveform and playhead still agree at the final peak.
    let columns=n.min(24000);
    let waveform=(0..columns).map(|i|spectral[i*n/columns..(i+1)*n/columns].iter()
        .map(|x|x[BANDS]).fold(0.,f32::max)/peak).collect();
    let spec_frames=(duration*20.).round().max(1.) as usize;
    let spec_peak=spectral.iter().flat_map(|f|f[..BANDS].iter().copied()).fold(0f32,f32::max).max(1e-6);
    let b4_peak = raw_bands4
        .iter()
        .flat_map(|f| f.iter().copied())
        .fold(0f32, f32::max)
        .max(1e-6);
    let mut spectrum=Vec::with_capacity(spec_frames);
    let mut bands4 = Vec::with_capacity(spec_frames);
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

        let mut b4_avg = [0.0f32; 4];
        for frame in &raw_bands4[a..b] {
            for k in 0..4 {
                b4_avg[k] += frame[k];
            }
        }
        let d = (b - a).max(1) as f32;
        bands4.push(std::array::from_fn(|k| {
            (((b4_avg[k] / d) / b4_peak).clamp(0.0, 1.0) * 255.0).round() as u8
        }));
    }
    let beats: Vec<f32> = positions
        .iter()
        .map(|&p| (p / RATE + OFFSET) as f32)
        .filter(|&t| t >= 0.0 && t < duration as f32)
        .collect();
    let beats=local_beats(&flux,beats,beat as f32,duration as f32);
    let nearby=|at:f32| {
        let i=beats.partition_point(|&t| t<at);
        beats[i.saturating_sub(1)..(i+1).min(beats.len())].iter()
            .copied().min_by(|a,b|(a-at).abs().total_cmp(&(b-at).abs()))
            .filter(|t|(t-at).abs()<0.24).unwrap_or(at)
    };
    let ending=musical_end(samples,peak);
    let mut sections:Vec<f32>=sections.into_iter().map(nearby).filter(|&s|s<ending.at).collect();
    let drops=detect_drops(samples,&bands4,&beats,ending.at);
    let mut labeled_sections=classify_sections(&sections,&drops,&bands4,samples,ending.at);
    for section in &mut labeled_sections{
        if section.start_s>0.{section.start_s=nearby(section.start_s);}
        if section.end_s<ending.at{section.end_s=nearby(section.end_s);}
    }
    sections.sort_by(f32::total_cmp);
    sections.dedup();
    let fingerprint = Some(fingerprint_from_16bands(&spectrum));
    Ok(Track{
        ending:Some(ending),
        path:String::new(),
        bpm:(60./beat) as f32,
        first:start as f32,
        duration:duration as f32,
        sections,
        waveform,
        spectrum,
        labeled_sections,
        beats,
        drops,
        hits:detect_hits(&flux,ending.at),
        bands4,
        has_video: false,
        visual_timeline: None,
        fingerprint,
    })
}
fn tool(name:&str)->PathBuf{for parent in ["/opt/homebrew/bin","/usr/local/bin","/usr/bin"]{let path=Path::new(parent).join(name);if path.is_file(){return path}}PathBuf::from(name)}

#[cfg(target_os = "macos")]
fn load_avfoundation_pcm(path: &Path) -> Option<Vec<f32>> {
    let c_path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let mut ptr: *mut f32 = std::ptr::null_mut();
    let mut count: usize = 0;
    let ok = unsafe { lumora_audio_extract_pcm(c_path.as_ptr(), 1801, &mut ptr, &mut count) };
    if ok != 0 && !ptr.is_null() && count > 0 {
        let slice = unsafe { std::slice::from_raw_parts(ptr, count) };
        let out = slice.to_vec();
        unsafe { lumora_audio_free_pcm(ptr) };
        Some(out)
    } else {
        if !ptr.is_null() {
            unsafe { lumora_audio_free_pcm(ptr) };
        }
        None
    }
}

#[cfg(target_os = "macos")]
fn load_avfoundation_thumbs(path: &Path) -> Option<crate::visual_sync::VisualTimeline> {
    let c_path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut frames: std::ffi::c_int = 0;
    let mut dur: f64 = 0.0;
    let ok = unsafe { lumora_video_extract_thumbs(c_path.as_ptr(), 5, 1800, &mut ptr, &mut frames, &mut dur) };
    if ok != 0 && !ptr.is_null() && frames > 0 {
        let bytes = (frames as usize) * 32 * 18 * 3;
        let slice = unsafe { std::slice::from_raw_parts(ptr, bytes) };
        let vt = crate::visual_sync::VisualTimeline::from_thumbs(
            slice,
            32,
            18,
            frames as usize,
            5.0,
            dur.max(0.1) as f32,
        );
        unsafe { lumora_video_free_thumbs(ptr) };
        Some(vt)
    } else {
        if !ptr.is_null() {
            unsafe { lumora_video_free_thumbs(ptr) };
        }
        None
    }
}

fn track_from_visual_timeline(path: &Path, vt: crate::visual_sync::VisualTimeline) -> Track {
    let duration = vt.duration_s.max(0.5);
    let flux: Vec<f32> = vt.frames.iter().map(|f| f.flux as f32 / 255.0).collect();
    let bpm = if flux.len() >= 10 {
        // Estimate BPM from visual flux at sample_fps
        let fps = vt.sample_fps.max(1.0) as f64;
        let n = flux.len();
        let mean = flux.iter().map(|&x| x as f64).sum::<f64>() / n as f64;
        let min_lag = ((60.0 * fps / 180.0).floor() as usize).max(1);
        let max_lag = ((60.0 * fps / 60.0).ceil() as usize).min(n.saturating_sub(1));
        let mut best_bpm = 120.0f32;
        let mut best_score = f64::NEG_INFINITY;
        for lag in min_lag..=max_lag {
            let s: f64 = flux[..n - lag]
                .iter()
                .zip(&flux[lag..])
                .map(|(&a, &b)| (a as f64 - mean) * (b as f64 - mean))
                .sum::<f64>()
                / (n - lag) as f64;
            if s > best_score {
                best_score = s;
                best_bpm = (60.0 * fps / lag as f64) as f32;
            }
        }
        if best_score > 0.001 {
            best_bpm.clamp(60.0, 180.0)
        } else {
            120.0
        }
    } else {
        120.0
    };
    let beat = 60.0 / bpm;
    let mut beats = Vec::new();
    let mut t = 0.0f32;
    while t < duration {
        beats.push(t);
        t += beat;
    }
    let sections = vt.scene_cuts.clone();
    let mut waveform = vec![0.0f32; 240];
    if !vt.frames.is_empty() {
        for (i, slot) in waveform.iter_mut().enumerate() {
            let idx = (i * vt.frames.len() / 240).min(vt.frames.len() - 1);
            *slot = vt.frames[idx].luma as f32 / 255.0;
        }
    }
    let mut labeled_sections = Vec::new();
    let mut bounds = vec![0.0f32];
    bounds.extend(sections.iter().copied().filter(|&s| s > 0.5 && s < duration - 0.5));
    bounds.push(duration);
    bounds.sort_by(f32::total_cmp);
    bounds.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    for (idx, win) in bounds.windows(2).enumerate() {
        let (s, e) = (win[0], win[1]);
        let kind = if idx == 0 && bounds.len() > 2 {
            SectionKind::Intro
        } else if idx + 2 == bounds.len() && bounds.len() > 2 {
            SectionKind::Outro
        } else {
            SectionKind::Chorus
        };
        labeled_sections.push(TrackSection {
            start_s: s,
            end_s: e,
            kind,
            energy: 0.7,
        });
    }
    Track {
        ending:None,
        path: path.to_string_lossy().into_owned(),
        bpm,
        first: 0.0,
        duration,
        sections,
        waveform,
        spectrum: Vec::new(),
        labeled_sections,
        beats,
        drops: Vec::new(),
        hits: Vec::new(),
        bands4: Vec::new(),
        has_video: true,
        visual_timeline: Some(vt),
        fingerprint: None,
    }
}

pub fn load(path:&Path)->Result<Track,String>{
    #[cfg(target_os = "macos")]
    {
        let vt = load_avfoundation_thumbs(path);
        if let Some(audio) = load_avfoundation_pcm(path) {
            if audio.len() > 1800 * SR {
                return Err("Choose a reference track shorter than 30 minutes.".into());
            }
            if let Ok(mut track) = analyze(&audio) {
                track.path = path.to_string_lossy().into_owned();
                if let Some(vt) = vt {
                    track.has_video = true;
                    track.visual_timeline = Some(vt);
                }
                return Ok(track);
            }
        }
        if let Some(vt) = vt {
            return Ok(track_from_visual_timeline(path, vt));
        }
    }
    let r=Command::new(tool("ffmpeg")).args(["-nostdin","-v","error","-i"]).arg(path).args(["-vn","-t","1801","-ac","1","-ar","11025","-f","f32le","pipe:1"]).output().map_err(|_|"Reference audio needs FFmpeg.")?;
    if !r.status.success(){return Err("The reference audio could not be decoded.".into())}
    if r.stdout.len()>1800*SR*4{return Err("Choose a reference track shorter than 30 minutes.".into())}
    let audio:Vec<f32>=r.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();let mut track=analyze(&audio)?;track.path=path.to_string_lossy().into_owned();Ok(track)
}
impl Track{
    pub fn beat_at(&self, at:f32)->f32{
        let n=self.beats.len();
        if n<2{return at*self.bpm/60.;}
        let i=self.beats.partition_point(|&t|t<=at).clamp(1,n-1);
        let a=self.beats[i-1];let b=self.beats[i];
        if b<=a {return at*self.bpm/60.;}
        (i-1) as f32+(at-a)/(b-a)
    }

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

    #[allow(dead_code)]
    pub fn section_at(&self, time_s: f32) -> Option<&TrackSection> {
        if self.labeled_sections.is_empty() {
            return None;
        }
        let t = time_s.clamp(0.0, self.duration.max(0.0));
        self.labeled_sections
            .iter()
            .find(|s| t >= s.start_s && t < s.end_s)
            .or_else(|| self.labeled_sections.last())
    }

    #[allow(dead_code)]
    pub fn bands4_at(&self, time_s: f32) -> [f32; 4] {
        if self.bands4.is_empty() || self.duration <= 0.0 {
            return [0.0; 4];
        }
        let frac = (time_s / self.duration).clamp(0.0, 1.0);
        let max_idx = self.bands4.len() - 1;
        let pos = frac * max_idx as f32;
        let lo = (pos.floor() as usize).min(max_idx);
        let hi = (lo + 1).min(max_idx);
        let t = pos - lo as f32;
        std::array::from_fn(|b| {
            let a = self.bands4[lo][b] as f32 / 255.0;
            let c = self.bands4[hi][b] as f32 / 255.0;
            (a + (c - a) * t).clamp(0.0, 1.0)
        })
    }

}
#[derive(Default)]
pub struct Player {
    child: Option<Child>,
    #[cfg(target_os = "macos")]
    av_handle: usize,
    started_at: Option<Instant>,
    pub origin: f32,
}

impl Player {
    pub fn start(&mut self, path: &str, offset: f32) -> Result<(), String> {
        self.stop();
        if !Path::new(path).is_file() {
            return Err("Locate the reference audio again before playback.".into());
        }
        #[cfg(target_os = "macos")]
        if let Ok(c_path) = CString::new(path.as_bytes()) {
            let handle = unsafe { lumora_audio_player_open(c_path.as_ptr(), offset as f64) };
            if !handle.is_null() {
                self.av_handle = handle as usize;
                self.origin = offset;
                self.started_at = Some(Instant::now());
                return Ok(());
            }
        }
        let child = Command::new(tool("ffplay"))
            .args(["-nostats", "-loglevel", "error", "-nodisp", "-autoexit", "-ss", &format!("{offset:.3}"), "-i"])
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Audio playback needs ffplay. {e}"))?;
        self.child = Some(child);
        self.origin = offset;
        self.started_at = Some(Instant::now());
        Ok(())
    }

    pub fn stop(&mut self) {
        #[cfg(target_os = "macos")]
        if self.av_handle != 0 {
            unsafe { lumora_audio_player_close(self.av_handle as *mut std::ffi::c_void) };
            self.av_handle = 0;
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.started_at = None;
    }

    pub fn opened(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.av_handle != 0 {return true;}
        self.child.is_some()
    }

    /// None while AVPlayer is loading or seeking. Never start a second copy just
    /// because the first player has temporarily stopped advancing.
    pub fn read_position(&mut self, duration: f32) -> Result<Option<f32>,String> {
        #[cfg(target_os = "macos")]
        if self.av_handle != 0 {
            let handle = self.av_handle as *mut std::ffi::c_void;
            let state = unsafe { lumora_audio_player_playing(handle) };
            let pos = unsafe { lumora_audio_player_time(handle) } as f32;
            return match state {
                -1 => Err("Audio playback failed. Check the selected file.".into()),
                2 => Ok(Some(duration)),
                1 if pos + 0.005 >= self.origin => Ok(Some(pos)),
                _ if self.started_at.is_some_and(|t| t.elapsed().as_secs() > 10) && pos < self.origin+0.001 => Err("Audio playback did not start.".into()),
                _ => Ok(None),
            };
        }
        if let Some(child) = &mut self.child {
            if let Some(status) = child.try_wait().map_err(|e|e.to_string())? {
                return if status.success() {Ok(Some(duration))} else {Err("Audio playback failed.".into())}
            }
            // shortcut: ffplay has no position feedback. Use elapsed time until a native backend is available.
            return Ok(self.started_at.map(|t|self.origin+t.elapsed().as_secs_f32()));
        }
        Err("No audio player.".into())
    }
}
impl Drop for Player{fn drop(&mut self){self.stop()}}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_keep_the_strongest_attack_and_stop_at_the_song_end() {
        let mut flux = vec![0.;80];
        flux[3]=0.05;
        flux[8]=0.45;
        flux[11]=0.9;
        flux[37]=0.75;
        flux[75]=1.;
        let expected = [11.,37.].map(|i|(i/RATE+OFFSET) as f32);
        assert_eq!(detect_hits(&flux,0.75),expected);
    }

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

    #[test]
    fn music_grid_follows_sustained_tempo_changes_and_ignores_silence(){
        let mut samples=vec![0f32;SR*32];
        for (start,count,step) in [(0.,24,0.5),(12.,20,0.6),(24.,12,0.5)]{
            for j in 0..count{
                let n=((start+j as f32*step)*SR as f32).round() as usize;
                for i in 0..600{
                    samples[n+i]=(-(i as f32)/130.).exp()*(TAU*100.*i as f32/SR as f32).sin();
                }
            }
        }
        let t=analyze(&samples).unwrap();
        for (lo,hi,beats) in [(3.,9.,12.),(15.,21.,10.),(25.,29.,8.)]{
            let span=t.beat_at(hi)-t.beat_at(lo);
            assert!((span-beats).abs()<0.2,"{lo}..{hi}: {span} beats: {:?}",t.beats);
        }
        assert!(t.beats.windows(2).all(|pair|pair[1]>pair[0]));
        assert!(t.ending.unwrap().at<30.);
    }

    #[test]
    fn tail_and_final_hit_end_before_padding(){
        let mut samples=vec![0.;32*SR];
        for (i,s) in samples[..30*SR].iter_mut().enumerate(){
            let t=i as f32/SR as f32;
            *s=(TAU*300.*t).sin()*((30.-t)/4.).clamp(0.,1.);
        }
        let fade=musical_end(&samples,0.7);
        assert!(fade.fade_s>0. && (fade.at-30.).abs()<0.03,"{fade:?}");
        samples[26*SR..30*SR].fill(0.);
        samples[30*SR-SR/5..30*SR].fill(0.6);
        let hit=musical_end(&samples,0.7);
        assert!(hit.fade_s==0. && (hit.at-30.).abs()<0.02,"{hit:?}");
    }

    #[test]
    fn phrase_boundaries_prefer_the_strongest_edge_and_ignore_tail_padding() {
        let beats:Vec<_>=(0..=64).map(|i|i as f32*0.5).collect();
        let mut samples=vec![0.;32*SR];
        let mut bands=vec![[0;4];320];
        for (a,b,level,low) in [(0,4,0.08,10),(4,14,0.25,100),(14,22,0.60,220),(22,26,0.1,20),(26,30,0.6,220)] {
            samples[a*SR..b*SR].fill(level);
            bands[a*10..b*10].fill([low;4]);
        }
        let drops=detect_drops(&samples,&bands,&beats,30.);
        assert_eq!(drops,[14.,26.]);
        let phrases=classify_sections(&[],&drops,&bands,&samples,30.);
        assert_eq!(phrases.iter().map(|s|s.start_s).collect::<Vec<_>>(),[0.,4.,14.,22.,26.]);
        assert_eq!(phrases.last().unwrap().end_s,30.);
    }

    #[test]
    fn music_classifies_intro_verse_build_drop_breakdown_outro() {
        // 30s synthetic 120 BPM track:
        // 0..4s: Intro (soft pad)
        // 4..10s: Verse (medium beat)
        // 10..14s: Build (rising snare/high-perc + dip right before drop)
        // 14..22s: Drop (heavy sub-bass kick + loud lead)
        // 22..26s: Breakdown (quiet atmospheric)
        // 26..30s: Outro (soft fade)
        let dur_s = 30usize;
        let n = SR * dur_s;
        let beat_samples = SR / 2;
        let mut samples = vec![0.0f32; n];
        for i in 0..n {
            let t = i as f32 / SR as f32;
            let pos_in_beat = (i % beat_samples) as f32 / SR as f32;
            let s = if t < 4.0 {
                // Intro
                0.08 * (TAU * 220.0 * t).sin()
            } else if t < 10.0 {
                // Verse
                let kick = if pos_in_beat < 0.08 {
                    0.25 * (-pos_in_beat * 40.0).exp() * (TAU * 80.0 * pos_in_beat).sin()
                } else {
                    0.0
                };
                kick + 0.16 * (TAU * 330.0 * t).sin()
            } else if t < 14.0 {
                // Build: rising 8th-note snare/highs, with sub-bass dip
                let frac = (t - 10.0) / 4.0;
                let sub_pos = (i % (beat_samples / 2)) as f32 / SR as f32;
                let pulse = if sub_pos < 0.04 { 1.0 } else { 0.25 };
                (0.10 + 0.35 * frac) * pulse * (TAU * 1800.0 * t).sin()
            } else if t < 22.0 {
                // Drop: massive sub-bass kick + full lead
                let kick = if pos_in_beat < 0.14 {
                    0.85 * (-pos_in_beat * 22.0).exp() * (TAU * 60.0 * pos_in_beat).sin()
                } else {
                    0.25 * (TAU * 60.0 * t).sin()
                };
                kick + 0.35 * (TAU * 440.0 * t).sin() + 0.20 * (TAU * 2400.0 * t).sin()
            } else if t < 26.0 {
                // Breakdown
                0.09 * (TAU * 260.0 * t).sin()
            } else {
                // Outro
                let fade = (1.0 - (t - 26.0) / 4.0).clamp(0.05, 1.0);
                0.08 * fade * (TAU * 220.0 * t).sin()
            };
            samples[i] = s;
        }

        let track = analyze(&samples).expect("analyze structured track");
        assert!(!track.beats.is_empty(), "expected beats to be populated");
        assert!(!track.bands4.is_empty(), "expected bands4 to be populated");
        assert!(!track.drops.is_empty(), "expected at least 1 drop detected, drops={:?}", track.drops);
        assert!(
            track.drops.iter().any(|&d| (d - 14.0).abs() < 2.0),
            "expected drop near 14s, got {:?}",
            track.drops
        );
        assert!(!track.labeled_sections.is_empty());
        assert!(
            track.labeled_sections.iter().any(|s| s.kind == SectionKind::Drop),
            "expected a Drop section in {:?}",
            track.labeled_sections
        );
        assert!(
            track.labeled_sections.iter().any(|s| s.kind == SectionKind::Intro),
            "expected an Intro section in {:?}",
            track.labeled_sections
        );
        assert!(
            track.labeled_sections.iter().any(|s| s.kind == SectionKind::Outro),
            "expected an Outro section in {:?}",
            track.labeled_sections
        );
        assert!(
            track.labeled_sections.iter().any(|s| s.kind == SectionKind::Breakdown),
            "expected a Breakdown section in {:?}",
            track.labeled_sections
        );
        assert!(track.fingerprint.as_ref().is_some_and(|fp| !fp.hashes.is_empty()));
        assert!(track.section_at(15.0).is_some());
        let b4 = track.bands4_at(15.0);
        assert!(b4[0] > 0.2, "expected strong sub_bass during drop, got {b4:?}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn avfoundation_extracts_pcm_and_video_thumbs_without_ffmpeg() {
        extern "C" {
            fn lumora_movie_start(path: *const std::ffi::c_char, w: std::ffi::c_int, h: std::ffi::c_int) -> *mut std::ffi::c_void;
            fn lumora_movie_frame(opaque: *mut std::ffi::c_void, rgba: *const u8, frame: std::ffi::c_int, fps: std::ffi::c_int) -> std::ffi::c_int;
            fn lumora_movie_close(opaque: *mut std::ffi::c_void, count: std::ffi::c_int, fps: std::ffi::c_int) -> std::ffi::c_int;
        }
        let dir = std::env::temp_dir();
        let pid = std::process::id();

        // 1. Write a 2.5s mono 11025 Hz 16-bit PCM WAV file and decode via AVFoundation
        let wav_path = dir.join(format!("lumora_test_audio_{pid}.wav"));
        let num_samples = SR * 2 + SR / 2;
        let data_bytes = (num_samples * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&(SR as u32).to_le_bytes());
        wav.extend_from_slice(&((SR * 2) as u32).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..num_samples {
            let s = (0.5 * (TAU * 220.0 * i as f32 / SR as f32).sin() * 32767.0) as i16;
            wav.extend_from_slice(&s.to_le_bytes());
        }
        std::fs::write(&wav_path, &wav).expect("write temp wav");
        let pcm = load_avfoundation_pcm(&wav_path).expect("AVFoundation PCM decode");
        assert_eq!(pcm.len(),num_samples);
        assert_eq!(load_avfoundation_pcm(&wav_path).unwrap(),pcm);
        let _ = std::fs::remove_file(&wav_path);

        // 2. Write a 2.0s silent .mov via AVAssetWriter and decode thumbs + silent Track
        let mov_path = dir.join(format!("lumora_test_silent_{pid}.mov"));
        let _ = std::fs::remove_file(&mov_path);
        let c_mov = CString::new(mov_path.to_string_lossy().as_bytes()).unwrap();
        let writer = unsafe { lumora_movie_start(c_mov.as_ptr(), 64, 36) };
        assert!(!writer.is_null(), "lumora_movie_start failed");
        let fps = 5;
        let frame_count = 10;
        let mut rgba = vec![0u8; 64 * 36 * 4];
        for f in 0..frame_count {
            let r = if f < 5 { 240 } else { 20 };
            let b = if f < 5 { 20 } else { 240 };
            for px in rgba.chunks_exact_mut(4) {
                px[0] = r;
                px[1] = 40;
                px[2] = b;
                px[3] = 255;
            }
            let ok = unsafe { lumora_movie_frame(writer, rgba.as_ptr(), f, fps) };
            assert_ne!(ok, 0, "lumora_movie_frame failed at {f}");
        }
        let closed = unsafe { lumora_movie_close(writer, frame_count, fps) };
        assert_ne!(closed, 0, "lumora_movie_close failed");

        let vt = load_avfoundation_thumbs(&mov_path).expect("AVFoundation thumb decode");
        assert!(vt.frames.len() >= 5, "expected >= 5 thumb frames, got {}", vt.frames.len());
        assert!(vt.duration_s >= 1.5, "expected duration >= 1.5s, got {}", vt.duration_s);

        let track = load(&mov_path).expect("load silent video as Track");
        assert!(track.has_video);
        assert!(track.visual_timeline.is_some());
        let _ = std::fs::remove_file(&mov_path);
    }
}

