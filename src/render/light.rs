use super::{optics, v, Color32, Projection, Stage, Surface, V};
use std::sync::OnceLock;

pub(super) struct Housing {pub base:V, pub drop:f32, pub head_radius:f32, pub length:f32, pub lens:f32}
impl Housing {
    pub fn for_profile(kind: optics::Kind, name:&str)->Self {
        use optics::Kind::*;
        let name=name.to_ascii_lowercase();
        let words:Vec<_>=name.split(|c:char|!c.is_ascii_alphanumeric()).filter(|w|!w.is_empty()).collect();
        let wattage=|sizes:&[&str]|words.iter().enumerate().any(|(i,word)|
            word.strip_suffix('w').is_some_and(|n|sizes.contains(&n)) ||
            sizes.contains(word)&&words.get(i+1)==Some(&"w"));
        let small=["mini","pocket","jajaluya"].iter().any(|w|name.contains(w)) || wattage(&["10","15","25","30","40"]);
        let (base,arm,head_radius,length,lens)=match kind {
            Moving|Beam if small => (v(0.17,0.06,0.15),0.13,0.055,0.12,0.035),
            Beam if name.contains("b420") || wattage(&["420"]) => (v(0.42,0.14,0.28),0.45,0.14,0.42,0.0725),
            Beam if words.iter().any(|w|["9r","10r","12r","17r","19r"].contains(w)) || wattage(&["260","280","295","350","380"]) =>
                (v(0.34,0.12,0.27),0.34,0.11,0.34,0.065),
            Beam => (v(0.33,0.11,0.28),0.30,0.10,0.30,0.06),
            Moving => (v(0.30,0.10,0.24),0.26,0.10,0.22,0.075),
            _ => {let length=if kind==ParCan {0.45}else{0.12};
                return Self{base:V::default(), drop:0.115*1.2+length/2.-0.06,head_radius:0.115,length,lens:0.115*0.88};}
        };
        Self{base,drop:base.y+arm*0.85,head_radius,length,lens}
    }
}

#[derive(Default)]
pub(super) struct Solid {pub faces:Vec<[V;3]>, bounds:Option<(V,V)>}
impl Solid {
    pub fn push(&mut self,a:V,b:V,c:V) {
        let (min,max)=self.bounds.get_or_insert((a,a));
        for p in [a,b,c] {
            *min=v(min.x.min(p.x),min.y.min(p.y),min.z.min(p.z));
            *max=v(max.x.max(p.x),max.y.max(p.y),max.z.max(p.z));
        }
        self.faces.push([a,b,c]);
    }
}

#[derive(Clone, Copy, Debug)]
struct Hit {distance:f32, normal:V}
fn slab(origin:V,axis:V,min:V,max:V)->Option<Hit> {
    let mut entry=f32::NEG_INFINITY; let mut exit=f32::INFINITY; let mut normal=V::default();
    for (p,d,lo,hi,n) in [(origin.x,axis.x,min.x,max.x,v(1.,0.,0.)),
        (origin.y,axis.y,min.y,max.y,v(0.,1.,0.)),(origin.z,axis.z,min.z,max.z,v(0.,0.,1.))] {
        if d.abs()<1e-9 {if p<lo||p>hi{return None} continue}
        let a=(lo-p)/d; let b=(hi-p)/d;
        if a.min(b)>entry {entry=a.min(b);normal=n*(-d.signum());}
        exit=exit.min(a.max(b));
        if exit<entry{return None}
    }
    (exit>0.).then_some(Hit{distance:entry,normal})
}

#[derive(Clone,serde::Serialize)]
pub(crate) struct Beam {
    pub origin:V, pub axis:V, pub right:V, pub near:f32, pub slope:f32,
    pub color:[u8;3], pub transmission:f32, pub haze:f32, pub core:bool, pub frost:f32,
    pub gobo:Option<usize>, pub angle:f32, pub pool_gain:f32,
    #[serde(skip)] pub custom:Option<std::sync::Arc<optics::GoboImage>>,
}
impl Beam {
    pub fn mask(&self)->Option<&optics::Mask> {
        self.gobo.map(|g|self.custom.as_ref().and_then(|i|i.mask()).unwrap_or_else(||optics::mask(g)))
    }
    pub fn facet(&self,angle:f32,tilt:f32)->Self {
        let front=self.axis.cross(self.right);
        let (s,c)=angle.sin_cos();let (ts,tc)=tilt.sin_cos();
        Self{axis:self.axis*tc-(self.right*s+front*c)*ts,right:self.right*c-front*s,pool_gain:self.pool_gain*0.6,..self.clone()}
    }
    fn gobo_quad(&self,end:V,normal:V,radius:f32)->[V;4] {
        let front=self.axis.cross(self.right);
        let incidence=self.axis.dot(normal);
        let corners=square(V::default(),self.right*radius,front*radius);
        if corners.iter().all(|d|incidence+self.slope*d.dot(normal)/radius< -0.001){
            corners.map(|d|end+d-(self.axis+d*(self.slope/radius))*
                (d.dot(normal)/(incidence+self.slope*d.dot(normal)/radius)))
        }else{
            // The cone meets the plane at a grazing angle. Bound the finite throw instead.
            let tangent=(self.axis-normal*incidence).unit();
            square(end,tangent*64.,normal.cross(tangent)*64.)
        }
    }
    fn hit(&self,r:&Surface,stage:&Stage)->Option<Hit> {
        let (p,d)=(self.origin,self.axis); let mut hit=None;
        if d.y< -0.0001 {
            let t=-p.y/d.y;
            if t>0.02 && t<30. {hit=Some(Hit{distance:t,normal:v(0.,1.,0.)});}
        }
        if stage.platform && stage.height>0. {
            let extent=v(stage.width*0.5,0.,stage.depth*0.5);
            if let Some(h)=slab(p,d,extent*(-1.),extent+v(0.,stage.height,0.)) {
                if h.distance>0.02 && hit.is_none_or(|old|h.distance<old.distance){hit=Some(h);}
            }
        }
        let mut far=hit.map_or(30.,|h|h.distance);
        for solid in &r.solids {
            let Some((lo,hi))=solid.bounds else {continue};
            if slab(p,d,lo,hi).is_none_or(|h|h.distance>far){continue}
            for &[a,b,c] in &solid.faces {
                let e=b-a;let f=c-a;let cross=d.cross(f);let det=e.dot(cross);
                if det.abs()<1e-7{continue}
                let delta=p-a;let u=delta.dot(cross)/det;
                if !(0.0..=1.).contains(&u){continue}
                let q=delta.cross(e);let w=d.dot(q)/det;
                if w<0.||u+w>1.{continue}
                let t=f.dot(q)/det;
                if t>0.08 && t<far {
                    let n=e.cross(f).unit();hit=Some(Hit{distance:t,normal:if n.dot(d)>0.{n*(-1.)}else{n}});far=t;
                }
            }
        }
        hit
    }
}

fn pool_axes(b:&Beam,normal:V,span:f32)->(V,V) {
    let front=b.axis.cross(b.right);let (s,c)=b.angle.sin_cos();
    let incidence=b.axis.dot(normal);
    // shortcut: cap the footprint at grazing angles, until light is traced per receiver polygon.
    let limit=incidence.min(-0.35);
    let tangent=b.axis-normal*incidence;
    let project=|d:V|{
        let height=d.dot(normal);
        (d-normal*height-tangent*(height/limit))*(span*(-limit).sqrt())
    };
    (project(b.right*c-front*s),project(front*c+b.right*s))
}

fn gobo_uv(right:V,front:V,offset:V,radius:f32,sin:f32,cos:f32)->(f32,f32) {
    let (u,v)=(offset.dot(right),offset.dot(front));
    let scale=0.5/radius;
    ((u*cos-v*sin)*scale,(v*cos+u*sin)*scale)
}

// The hull limits work to scanlines touched by the cone or its receiver.
fn spans(p:Projection, corners:&[V],edges:&[(usize,usize)])->Vec<(usize,usize)> {
    let mut ranges=vec![(p.w,0);p.h];
    let depth=|v:V|(v-p.eye).dot(p.fwd);
    let project=|v:V,z:f32|{
        let d=v-p.eye;let f=p.focal/z;
        (p.w as f32*0.5+d.dot(p.right)*f,p.h as f32*0.5-d.dot(p.up)*f)
    };
    const NEAR:f32=0.1;
    if corners.iter().all(|&v|depth(v)<=NEAR){return ranges}
    if corners.iter().any(|&v|depth(v)<=NEAR) {
        // Include the near-plane intersections so a beam crossing the camera only shades its visible bounds.
        let mut lo=(f32::INFINITY,f32::INFINITY);
        let mut hi=(f32::NEG_INFINITY,f32::NEG_INFINITY);
        let mut include=|(x,y):(f32,f32)|{lo=(lo.0.min(x),lo.1.min(y));hi=(hi.0.max(x),hi.1.max(y));};
        for &v in corners {let z=depth(v);if z>NEAR{include(project(v,z));}}
        for &(i,j) in edges {
            let (a,b)=(corners[i],corners[j]);let (za,zb)=(depth(a),depth(b));
            if (za>NEAR)!=(zb>NEAR) {include(project(a+(b-a)*((NEAR-za)/(zb-za)),NEAR));}
        }
        let x0=lo.0.floor().clamp(0.,p.w as f32) as usize;let x1=hi.0.ceil().clamp(0.,p.w as f32) as usize;
        let y0=lo.1.floor().clamp(0.,p.h as f32) as usize;let y1=hi.1.ceil().clamp(0.,p.h as f32) as usize;
        ranges[y0..y1].fill((x0,x1));
        return ranges;
    }
    let points:Vec<_>=corners.iter().map(|&v|project(v,depth(v))).collect();
    for &(i,j) in edges {
        let (mut a,mut b)=(points[i],points[j]);
        if a.1>b.1 {std::mem::swap(&mut a,&mut b);}
        if b.1-a.1<1e-5 {continue}
        let lo=(a.1-0.5).ceil().clamp(0.,p.h as f32) as usize;
        let hi=(b.1-0.5).ceil().clamp(0.,p.h as f32) as usize;
        let slope=(b.0-a.0)/(b.1-a.1);
        for (i,range) in ranges[lo..hi].iter_mut().enumerate() {
            let x=a.0+(lo as f32+i as f32+0.5-a.1)*slope;
            range.0=range.0.min(x.floor().clamp(0.,p.w as f32) as usize);
            range.1=range.1.max(x.ceil().clamp(0.,p.w as f32) as usize);
        }
    }
    ranges
}

const LUT:usize=1024;
struct Curves {
    along:[Vec<f32>;2],
    display:Vec<u8>, inverse:[f32;256], linear:[f32;256],
}
impl Curves {
    fn get()->&'static Self {
        static CURVES:OnceLock<Curves>=OnceLock::new();
        CURVES.get_or_init(||{
            let tab=|f:fn(f32)->f32|(0..=LUT).map(|i|f(i as f32/LUT as f32)).collect::<Vec<_>>();
            let display:Vec<u8>=(0..=8192).map(|i|{
                let x=i as f32/2048.;
                let mapped=(x*(2.51*x+0.03)/(x*(2.43*x+0.59)+0.14)).min(1.);
                let srgb=if mapped<0.0031308{12.92*mapped}else{1.055*mapped.powf(1./2.4)-0.055};
                (255.*srgb).round() as u8
            }).collect();
            let inverse=std::array::from_fn(|i|display.partition_point(|x|usize::from(*x)<i) as f32/2048.);
            let linear=std::array::from_fn(|i|{let x=i as f32/255.;if x<0.04045{x/12.92}else{((x+0.055)/1.055).powf(2.4)}});
            Self{along:[tab(|t|(1.-t).powf(1.6)+0.35*(1.-t).powi(12)),
                       tab(|t|0.6+0.4*(1.-t).powf(0.7)+0.8*(1.-t).powi(25))],
                display,inverse,linear}
        })
    }
    #[inline]
    fn add(&self,pixel:&mut Color32, color:[f32;3], energy:f32) {
        let base=pixel.to_array();
        let channel=|i:usize|{
            let x=self.inverse[base[i] as usize]+energy*color[i];
            self.display[((x*2048.) as usize).min(self.display.len()-1)]
        };
        *pixel=Color32::from_rgb(channel(0),channel(1),channel(2));
    }
    fn mask_light(&self,mask:&optics::Mask,u:f32,v:f32)->f32 {
        self.linear[(255.*mask.sample(u,v)).round() as usize]
    }
}
fn pool_light(mask:Option<&optics::Mask>,curves:&Curves,u:f32,v:f32,frost:f32)->f32 {
    let radius2=4.*(u*u+v*v);
    let wash=(1.-radius2).max(0.).powi(3)*0.55;
    let sharp=if let Some(mask)=mask {
        let sample=|x,y|curves.mask_light(mask,0.5+x,0.5+y);
        let center=sample(u,v);
        if frost>0. {
            let d=0.12*frost;
            (4.*center+sample(u+d,v)+sample(u-d,v)+sample(u,v+d)+sample(u,v-d))/8.
        } else {center}
    } else {
        let d=radius2.sqrt();
        if d<0.55{1.-d*0.45/0.55}else{((1.-d)*0.55/0.45).max(0.)}
    };
    let pattern=(1.-frost).powi(2);
    sharp*pattern+wash*(1.-pattern)
}
const QUAD:[(usize,usize);4]=[(0,1),(1,2),(2,3),(3,0)];
const BOX:[(usize,usize);12]=[(0,1),(1,2),(2,3),(3,0),(4,5),(5,6),(6,7),(7,4),(0,4),(1,5),(2,6),(3,7)];
fn square(center:V,u:V,w:V)->[V;4]{[center-u-w,center+u-w,center+u+w,center-u+w]}

impl Surface {
    pub(super) fn light(&mut self,b:&Beam,stage:&Stage) {
        let hit=b.hit(self,stage);let len=hit.map_or(30.,|h|h.distance);
        let end=b.origin+b.axis*len;let radius=b.near+b.slope*len;
        let span=hit.map_or(0.,|h|radius*(if b.gobo.is_some(){2.05}else if b.core{1.7}else{2.4})
            /b.axis.dot(h.normal).abs().max(0.35).sqrt());
        let gobo_quad=hit.filter(|_|b.gobo.is_some()).map(|h|b.gobo_quad(end,h.normal,radius));
        if let Some(d)=&mut self.drawing {
            d.optical_beam(b,end,radius,hit.map(|h|h.normal),span,gobo_quad);return;
        }
        let peak=b.color.into_iter().max().unwrap_or(1).max(1) as f32;
        let color=b.color.map(|c|c as f32/peak);let intensity=peak/255.*b.transmission;
        if b.haze>0. {self.haze(b,len,end,radius,color,intensity);}
        if let Some(h)=hit {self.pool(b,end,h.normal,span,gobo_quad,color,intensity);}
    }
    fn pool(&mut self,b:&Beam,end:V,normal:V,span:f32,gobo_quad:Option<[V;4]>,color:[f32;3],intensity:f32) {
        let p=self.pj;let center=end;
        let (u,w)=pool_axes(b,normal,span);
        let quad=gobo_quad.unwrap_or_else(||square(center,u*0.5,w*0.5));
        let area=u.cross(w).dot(normal);
        let inverse_u=w.cross(normal)*(1./area);
        let inverse_w=normal.cross(u)*(1./area);
        let side=(center-p.eye).dot(normal);if side>=0.{return}
        let mask=b.mask();
        let front=b.axis.cross(b.right);
        let (sin,cos)=b.angle.sin_cos();
        let curves=Curves::get();
        for (y,(lo,hi)) in spans(p,&quad,&QUAD).into_iter().enumerate() {
            let first=p.ray(lo as f32+0.5,y as f32+0.5);let dx=p.right*(1./p.focal);
            for x in lo..hi {
                let i=y*p.w+x;let ray=first+dx*(x-lo) as f32;
                let t=side/ray.dot(normal);
                if !(t>0.1 && (t-self.depth[i]).abs()<=0.02){continue}
                let delta=p.eye+ray*t-center;
                let (a,c)=if mask.is_some(){
                    let offset=delta+(center-b.origin);
                    let z=offset.dot(b.axis);
                    if !(0.0..=30.).contains(&z){continue}
                    gobo_uv(b.right,front,offset,b.near+b.slope*z,sin,cos)
                }else{(delta.dot(inverse_u),delta.dot(inverse_w))};
                if a*a+c*c>0.25{continue}
                let level=pool_light(mask,curves,a,c,b.frost);
                if level>0.0002{curves.add(&mut self.px[i],color,level*intensity*b.pool_gain);}
            }
        }
    }
    fn haze(&mut self,b:&Beam,len:f32,end:V,far_radius:f32,color:[f32;3],intensity:f32) {
        let p=self.pj;let front=b.axis.cross(b.right);
        let near=square(b.origin,b.right*b.near,front*b.near);
        let far=square(end,b.right*far_radius,front*far_radius);
        let corners=[near[0],near[1],near[2],near[3],far[0],far[1],far[2],far[3]];
        let delta=p.eye-b.origin;let z0=delta.dot(b.axis);let offset=delta-b.axis*z0;
        let r0=b.near+b.slope*z0;let c=offset.dot(offset)-r0*r0;
        let curves=Curves::get();let core=usize::from(b.core);let mask=b.mask();
        let sharp=(1.-b.frost).powi(2);
        let (sin,cos)=b.angle.sin_cos();
        let u_axis=b.right*cos-front*sin;
        let v_axis=front*cos+b.right*sin;
        let gain=intensity.powi(2)*b.haze*if b.core{1.15}else{0.5};
        let dx=p.right*(1./p.focal);
        let inv_len=1./len;
        let falloff=|z:f32|curves.along[core][((z*inv_len).clamp(0.,1.)*LUT as f32) as usize].powi(2);
        let bounds=spans(p,&corners,&BOX);
        let Some(first_row)=bounds.iter().position(|(a,b)|a<b) else{return};
        let end_row=bounds.iter().rposition(|(a,b)|a<b).unwrap()+1;
        let depth=&self.depth;
        let shade_rows=|top:usize,rows:&mut [Color32]|{
          for (n,row) in rows.chunks_exact_mut(p.w).enumerate() {
            let y=n+top;let (lo,hi)=bounds[y];
            if lo>=hi{continue}
            let first=p.ray(lo as f32+0.5,y as f32+0.5);
            for (j,pixel) in row[lo..hi].iter_mut().enumerate() {
                let i=y*p.w+lo+j;let ray=first+dx*j as f32;
                let dz=ray.dot(b.axis);let ray2=ray.dot(ray);let side2=(ray2-dz*dz).max(0.);
                let a=side2-(b.slope*dz).powi(2);
                let h=ray.dot(offset)-r0*b.slope*dz;
                let mut start=0.1_f32;let mut stop=depth[i];
                if dz.abs()>1e-6 {
                    let (near,far)=(-z0/dz,(len-z0)/dz);
                    start=start.max(near.min(far));stop=stop.min(near.max(far));
                } else if !(0.0..=len).contains(&z0){continue}
                if stop<=start{continue}
                let disc=h*h-a*c;
                if a.abs()<1e-8 {
                    if h>0. {stop=stop.min(-c/(2.*h));}
                    else if h<0. {start=start.max(-c/(2.*h));}
                    else if c>=0. {continue}
                } else if disc>0. {
                    // Stable roots preserve narrow beams at long throws.
                    let q=-h-disc.sqrt().copysign(h);
                    let (first,second)=(q/a,c/q);
                    let (lo,hi)=(first.min(second),first.max(second));
                    if a>0. {start=start.max(lo);stop=stop.min(hi);}
                    else if start<lo {stop=stop.min(lo);}
                    else {start=start.max(hi);}
                } else if a>=0. {continue}
                if stop<=start{continue}
                let step=stop-start;
                let mid=(start+stop)*0.5;
                let z=z0+dz*mid;
                let radius=b.near+b.slope*z;
                let path=(step*ray2.sqrt()/(2.*radius)).min(2.);
                let transverse=ray-b.axis*dz;
                let light=if let Some(mask)=mask {
                    // Sample through the haze so the gobo keeps its cutouts along each prism ray.
                    const SAMPLES:usize=8;
                    let mut sum=0.;
                    for j in 0..SAMPLES {
                        let t=start+step*(j as f32+0.5)/SAMPLES as f32;
                        let z=z0+dz*t;
                        let world=offset+transverse*t;
                        let radius=b.near+b.slope*z;
                        let scale=0.5/radius;
                        let pass=curves.mask_light(mask,0.5+world.dot(u_axis)*scale,0.5+world.dot(v_axis)*scale);
                        let scatter=if b.frost>0. {
                            let radial=(1.-world.dot(world)/(radius*radius)).max(0.);
                            (1.-sharp)*radial*radial*0.65
                        }else{0.};
                        sum+=(sharp*pass+scatter)*falloff(z);
                    }
                    sum/SAMPLES as f32
                } else {
                    // shortcut: use the midpoint radius for the radial average, until cone scattering is integrated with varying radius.
                    let world=offset+transverse*mid;
                    let radius2=radius*radius;
                    let radial=(1.-(world.dot(world)+side2*step*step/12.)/radius2).clamp(0.,1.);
                    (sharp*radial+(1.-sharp)*radial*radial*0.65)*falloff(z)
                };
                let energy=gain*path*light;
                if energy>0.0001{curves.add(pixel,color,energy);}
            }
          }
        };
        let work:usize=bounds[first_row..end_row].iter().map(|&(a,b)|b.saturating_sub(a)).sum();
        static CORES:OnceLock<usize>=OnceLock::new();
        let threads=work.div_ceil(48_000).clamp(1,*CORES.get_or_init(||
            std::thread::available_parallelism().map_or(1,|n|n.get().min(4))));
        let pixels=&mut self.px[first_row*p.w..end_row*p.w];
        if threads==1 {shade_rows(first_row,pixels);} else {
            let band=(end_row-first_row).div_ceil(threads);
            std::thread::scope(|scope|{
                let mut chunks=pixels.chunks_mut(band*p.w).enumerate();
                let (_,first)=chunks.next().unwrap();
                for (i,part) in chunks {let paint=&shade_rows;scope.spawn(move||paint(first_row+i*band,part));}
                shade_rows(first_row,first);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Looks,Profile,Program,Show};

    fn fixture(gobo:u8,frost:u8,prism:u8)->Show {
        let mut show=Show::default();show.stage.haze=0.6;
        let mut profile=Profile::new("Moving beam 7R 230 W","Beam","dimmer gobo frost prism prismRotation goboRotation");
        profile.gobos=vec![optics::GoboSlot{from:8,to:255,gobo:"flower".into(),shake:false,image:None}];
        let index=show.profiles.len();show.profiles.push(profile);
        show.patch(index,"Optical test",1,1,1,false).unwrap();
        let f=&mut show.fixtures[0];f.pos=v(0.,6.,0.);f.rot=V::default();
        f.home=Program{gobo,frost,prism,prism_rot:102,..Default::default()};show
    }

    #[test]
    fn haze_shows_an_axial_beam_and_respects_obstructions() {
        let mut show=fixture(0,0,0);
        show.stage.haze=0.;
        let drawing=super::super::client_geometry(&show,&Looks::new(),0.,&Default::default());
        let mut beam=drawing.rays[0].0.clone();
        assert_eq!(beam.haze,0.);
        assert!(drawing.rays[0].3.is_some(), "the surface still receives light without haze");
        let camera=super::super::Camera::default();
        let p=Projection::new(&camera,101,101,&show.stage);
        beam.origin=p.eye+p.fwd*2.;beam.axis=p.fwd;beam.right=p.right;
        beam.color=[255,0,0];beam.haze=0.4;
        let render=|depth|{
            let mut surface=Surface::new(p,false);
            surface.px.fill(Color32::BLACK);
            surface.depth.fill(depth);
            surface.haze(&beam,4.,beam.origin+beam.axis*4.,beam.near+beam.slope*4.,[1.,0.,0.],1.);
            surface.px[50*p.w+50]
        };
        assert!(render(p.far).r()>40);
        assert_eq!(render(1.),Color32::BLACK);
        let near=p.eye+p.fwd*0.09;let far=p.eye+p.fwd*2.;
        let rings=[near,far].map(|center|square(center,p.right*0.01,p.up*0.01));
        let corners=[rings[0],rings[1]].concat();
        let bounds=spans(p,&corners,&BOX);
        assert!(bounds[50].0<=50 && bounds[50].1>50);
        assert!(bounds[0].0>=bounds[0].1);
    }

    #[test]
    fn frost_fills_gobo_shadows_and_softens_the_pool_edge() {
        let ring=Some(optics::mask(optics::gobo_index("ring").unwrap()));
        let curves=Curves::get();
        let sample=|u,frost|pool_light(ring,curves,u,0.,frost);
        assert!(sample(0.38,0.)>0.4 && sample(0.,0.)<0.01);
        assert!(sample(0.,0.5)>0.3 && sample(0.,0.5)<sample(0.,1.));
        assert!(sample(0.38,1.)<sample(0.38,0.) && sample(0.49,1.)<0.001);
        assert_eq!(sample(0.,1.),pool_light(None,curves,0.,0.,1.));
    }

    #[test]
    fn measured_optics_and_nearest_visible_receiver() {
        for (g,f,p,count,span,power) in [(0,0,0,1,0.25814,1.),(66,0,0,1,0.31129,0.85),
            (66,255,0,1,1.32088,0.4675),(66,0,200,3,0.31265,0.85),(66,160,200,3,0.94762,0.61)] {
            let show=fixture(g,f,p);let drawing=super::super::client_geometry(&show,&Looks::new(),0.,&Default::default());
            let d=serde_json::to_value(&drawing).unwrap();let rays=d["rays"].as_array().unwrap();
            assert_eq!(rays.len(),count);
            for r in rays {
                assert!((r[4].as_f64().unwrap()-span).abs()<0.001);
                assert!((r[0]["transmission"].as_f64().unwrap()-power).abs()<0.001);
                assert_eq!(r[3]["y"],1.);
                assert!((r[0]["near"].as_f64().unwrap()-0.054).abs()<1e-5);
            }
        }
        let mut show=fixture(66,0,0);
        let wall=show.add_object(crate::model::OBJECTS.iter().position(|o|o.0=="Wall").unwrap()).unwrap();
        let o=show.stage.objects.iter_mut().find(|o|o.id==wall).unwrap();
        o.pos=v(0.,4.,-2.);o.size=v(5.,5.,0.12);
        show.fixtures[0].home.tilt=-45.;
        let test=|cutaway|{
            let pj=super::super::Projection::new(&super::super::Camera::default(),8,8,&show.stage);
            let mut surface=Surface::new(pj,false);surface.drawing=Some(Default::default());
            super::super::scenery(&mut surface,&show,cutaway);
            super::super::lighting(&mut surface,&show,&Looks::new(),true,0.,&Default::default());
            serde_json::to_value(surface.drawing.unwrap()).unwrap()["rays"][0].clone()
        };
        assert_eq!(test(false)[3]["z"],1.);
        assert_eq!(test(true)[3]["y"],1.);
    }

    #[test]
    fn custom_prism_layout_keeps_gobo_on_every_ray_without_changing_dmx() {
        let mut show=fixture(66,80,200);
        let dmx=crate::output::frames(&show,&Looks::new(),0.);
        let f=&mut show.fixtures[0];
        f.home.prism_rays=Some(12);
        f.home.prism_spread=Some(18.);
        f.home.prism_angle=Some(27.);
        let old=serde_json::from_str::<Program>(r#"{"prism":200}"#).unwrap();
        assert_eq!((old.prism_rays,old.prism_spread,old.prism_angle),(None,None,None));
        let show:Show=serde_json::from_str(&serde_json::to_string(&show).unwrap()).unwrap();
        assert_eq!(dmx,crate::output::frames(&show,&Looks::new(),0.));

        let f=&show.fixtures[0];
        let phases=optics::Phases::from([(f.id,optics::Phase{prism:2.,gobo:0.7})]);
        let drawing=super::super::client_geometry(&show,&Looks::new(),0.,&phases);
        assert_eq!(drawing.rays.len(),12);
        let open=super::super::client_geometry(&show,&Looks::from([(f.id,Program{prism:0,..f.home})]),0.,&phases);
        assert_eq!(open.rays.len(),1);
        for (i,(beam,end,radius,normal,_,quad)) in drawing.rays.iter().enumerate() {
            let facet=27f32.to_radians()+i as f32*std::f32::consts::TAU/12.;
            let (s,c)=facet.sin_cos();
            assert!((beam.axis-v(-s*18f32.to_radians().sin(),-18f32.to_radians().cos(),-c*18f32.to_radians().sin())).len()<1e-5);
            assert_eq!(normal.unwrap().y,1.);
            assert!((end.y-1.).abs()<1e-5);
            assert_eq!(beam.gobo,optics::gobo_index("flower"));
            assert!((beam.frost-80./255.).abs()<1e-5 && (beam.angle-0.7).abs()<1e-5);
            let front=beam.axis.cross(beam.right);
            let (sin,cos)=beam.angle.sin_cos();
            let uv=gobo_uv(beam.right,front,*end-beam.origin,*radius,sin,cos);
            assert!(uv.0.abs()<1e-5 && uv.1.abs()<1e-5);
            for (&corner,(u,v)) in quad.unwrap().iter().zip([(-0.5,-0.5),(0.5,-0.5),(0.5,0.5),(-0.5,0.5)]) {
                assert!((corner.y-1.).abs()<1e-5);
                let offset=corner-beam.origin;
                let r=beam.near+beam.slope*offset.dot(beam.axis);
                let actual=gobo_uv(beam.right,front,offset,r,sin,cos);
                assert!((actual.0-(u*cos-v*sin)).abs()<1e-5 && (actual.1-(v*cos+u*sin)).abs()<1e-5);
            }
        }
    }

    #[test]
    fn dmx_tilt_and_click_aim_match_the_reference_direction() {
        let mut show=fixture(66,0,0);
        let profile=show.fixtures[0].profile;
        show.profiles[profile].channels.extend(["pan","panFine","tilt","tiltFine"].map(String::from));
        let input=|attr:&str|match attr{"pan"=>Some(146),"tilt"=>Some(176),_=>None};
        let f=&mut show.fixtures[0];
        f.home=show.profiles[profile].look(input,255);
        let axis=v(0.47564973,-0.63435507,0.60938573);
        assert!((crate::model::direction(f,f.home)-axis).len()<1e-5);
        let (pan,tilt)=crate::model::aim(f.pos,f.pos+axis*5.,f.rot,540.,270.,f.home.pan,f.home.tilt);
        assert!((pan-f.home.pan).abs()<1e-4 && (tilt-f.home.tilt).abs()<1e-4);
        let frames=crate::output::frames(&show,&Looks::new(),0.);
        assert_eq!(&frames[&1][6..10],&[146,0,176,0]);
    }

    #[test]
    fn wheel_phase_matches_stop_reverse_blackout_and_resume() {
        let show=fixture(66,0,200);let f=&show.fixtures[0];let pf=&show.profiles[f.profile];
        let mut phase=optics::Phase::default();
        for (dt,gr,pr,speed,lit,g,p) in [(0.,255,200,255,true,0.,0.),
            (0.05,255,200,255,true,0.157080,0.235619),(0.05,0,0,0,true,0.157080,0.235619),
            (0.05,0,200,255,false,0.157080,0.235619),(0.75,10,200,100,true,-0.134816,0.420419)] {
            let o=optics::optics(pf,&Program{gobo_rot:gr,prism:pr,prism_rot:speed,..f.home});
            phase.advance(o,dt,lit);
            assert!((phase.gobo.sin()-f32::sin(g)).abs()<1e-5 && (phase.prism-p).abs()<1e-5);
        }
    }

    #[test]
    #[ignore="writes isolated optical passes for paired reference review"]
    fn capture_optical_passes() {
        let dir=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/optics-review");
        std::fs::create_dir_all(&dir).unwrap();
        for (label,g,f,p) in [("open",0,0,0),("flower",66,0,0),("frost",66,255,0),
            ("prism",66,0,200),("combined",66,160,200),("prism-12",66,24,200)] {
            let mut show=fixture(g,f,p);
            if label=="prism-12"{
                let home=&mut show.fixtures[0].home;
                home.prism_rays=Some(12);home.prism_spread=Some(19.);home.prism_angle=Some(15.);
            }
            let lamp=&show.fixtures[0];
            let o=optics::optics(&show.profiles[lamp.profile],&lamp.home);let mut phase=optics::Phase::default();
            for _ in 0..10 {phase.advance(o,0.025,true);}
            let phases=optics::Phases::from([(lamp.id,phase)]);
            let d=super::super::client_geometry(&show,&Looks::new(),0.25,&phases);
            let mut evidence=Vec::new();
            for (view,eye,target) in [("side",v(-3.4,4.,7.),v(0.,3.2,0.)),("top",v(0.,8.,0.02),v(0.,1.,0.))] {
                let mut camera=super::super::Camera::default(); camera.target=target;camera.eye_at(eye);
                let pj=Projection::new(&camera,480,360,&show.stage);
                let mut surface=Surface::new(pj,false);
                surface.px.fill(Color32::BLACK);
                for y in 0..pj.h {let ray=pj.ray(0.5,y as f32+0.5);let depth=(1.-pj.eye.y)/ray.y;
                    surface.depth[y*pj.w..(y+1)*pj.w].fill(if depth>0.1{depth}else{pj.far});}
                for (beam,end,radius,normal,span,_) in &d.rays {
                    if view=="side" {evidence.push(serde_json::json!({"origin":beam.origin,"axis":beam.axis,
                        "end":end,"radius":radius,"normal":normal,"span":span,"transmission":beam.transmission}));}
                    surface.light(beam,&show.stage);
                }
                crate::desk::save_image(&dir.join(format!("cue-{label}-{view}.png")),
                    &super::super::ColorImage{size:[480,360],pixels:surface.px}).unwrap();
            }
            std::fs::write(dir.join(format!("cue-{label}.json")),serde_json::to_vec(&evidence).unwrap()).unwrap();
        }
    }
}
