use crate::model::*;
use crate::optics;
use crate::{client::Drawing,stage_tools::{Artwork,Content}};
use eframe::egui::{Color32, ColorImage};
use std::sync::Arc;
pub(crate) mod light;
use light::{Beam, Solid};
use std::f32::consts::{PI,TAU};

#[derive(Clone,Copy,Debug)]
pub struct Camera{pub target:V,pub yaw:f32,pub pitch:f32,pub distance:f32,pub preset:usize}
impl Default for Camera{fn default()->Self{let mut c=Self{target:v(0.,2.5,0.),yaw:0.,pitch:0.,distance:1.,preset:0};c.eye_at(v(-6.,7.,16.));c}}
impl Camera {
    pub fn eye(&self)->V{let (s,c)=self.yaw.sin_cos();let (p,q)=self.pitch.sin_cos();self.target+v(s*q,p,c*q)*self.distance}
    pub fn eye_at(&mut self,eye:V){let d=eye-self.target;self.distance=d.len();self.yaw=d.x.atan2(d.z);self.pitch=(d.y/self.distance).asin();}
    pub fn view(&mut self,preset:usize,s:&Stage){
        let k=scale(s);self.target=v(0.,if preset==2{0.}else{2.5*(k*0.7).max(1.)},0.);
        self.eye_at(match preset{1=>v(0.,s.rig*0.9,s.depth/2.+12.*k),2=>v(0.,22.*k,0.01),3=>v(s.width/2.+12.*k,5.*k,2.),_=>v(-9.*k,9.*k,14.*k)});self.preset=preset;
    }
    pub fn fit_growth(&mut self,old:&Stage,new:&Stage){
        if scale(new)>scale(old)*1.3{self.view(0,new);}
    }
    pub fn orbit(&mut self,x:f32,y:f32){self.yaw-=x*0.008;self.pitch=(self.pitch+y*0.008).clamp(PI*(0.5-0.495),PI*0.4999);self.preset=0;}
    pub fn pan(&mut self,x:f32,y:f32,height:f32){
        let f=(self.target-self.eye()).unit();let right=f.cross(v(0.,1.,0.)).unit();let up=right.cross(f);
        let k=self.distance*2.*(25f32.to_radians()).tan()/height.max(1.);self.target=self.target+right*(-x*k)+up*(y*k)
    }
    pub fn zoom(&mut self,delta:f32,s:&Stage){self.distance=(self.distance*(-delta*0.002).exp()).clamp(0.5,80.*scale(s))}
}
fn scale(s:&Stage)->f32{1f32.max(s.width/14.).max(s.depth/10.).max(s.rig/7.)}
#[derive(Clone,Copy)]
pub struct Projection{eye:V,fwd:V,right:V,up:V,focal:f32,w:usize,h:usize,far:f32}
#[derive(Clone,Copy)]
struct Point{x:f32,y:f32,z:f32}
impl Projection{
    pub fn new(c:&Camera,w:usize,h:usize,s:&Stage)->Self{let eye=c.eye();let fwd=(c.target-eye).unit();let right=fwd.cross(v(0.,1.,0.)).unit();let up=right.cross(fwd);
        Self{eye,fwd,right,up,focal:h as f32/(2.*25f32.to_radians().tan()),w,h,far:200.*scale(s)}}
    fn project(&self,p:V)->Option<Point>{let d=p-self.eye;let z=d.dot(self.fwd);if z<=0.1||z>self.far{return None}Some(Point{x:self.w as f32*0.5+d.dot(self.right)*self.focal/z,y:self.h as f32*0.5-d.dot(self.up)*self.focal/z,z})}
    pub fn screen(&self,p:V)->Option<[f32;2]>{self.project(p).map(|s|[s.x/self.w as f32,s.y/self.h as f32])}
    fn ray(&self,x:f32,y:f32)->V{self.fwd+self.right*((x-self.w as f32*0.5)/self.focal)+self.up*((self.h as f32*0.5-y)/self.focal)}
    pub fn plane(&self,x:f32,y:f32,height:f32)->Option<V>{let r=self.ray(x*self.w as f32,y*self.h as f32);if r.y.abs()<0.0001{return None}let t=(height-self.eye.y)/r.y;(t>0.1 && t<self.far).then_some(self.eye+r*t)}
    pub fn aim_point(&self, x:f32, y:f32, stage:&Stage)->Option<V>{
        if stage.platform {
            if let Some(p)=self.plane(x,y,stage.height) {
                if p.x.abs()<=stage.width*0.5 && p.z.abs()<=stage.depth*0.5 {return Some(p)}
            }
        }
        self.plane(x,y,0.)
    }
}
struct Surface {
    pj:Projection, px:Vec<Color32>, depth:Vec<f32>, ids:Vec<u32>, drawing:Option<Drawing>,
    solids:Vec<Arc<Solid>>, receiver:Option<Solid>,
}
fn shade(rgb:[u8;3],k:f32)->[u8;3]{rgb.map(|a|(a as f32*k).clamp(0.,255.) as u8)}
fn led_visual(time:f32, accent:[u8;3])->Artwork{
    let (width,height)=(128,72);
    let mut rgb=vec![[0;3];width*height];
    for x in 0..width {
        let u=x as f32/width as f32;
        let band=(x/8) as f32;
        let bar=0.44+0.24*(time*1.7+band*0.76).sin()+0.13*(time-band*0.48).cos();
        for y in 0..height {
            let v=1.-y as f32/height as f32;
            let background=hsv(0.07+time*0.045+u*0.26+(1.-v)*0.08);
            rgb[y*width+x]=if x%8<6 && v<bar {
                shade(accent,0.76+v*0.24)
            }else{shade(background,0.53+v*0.23)};
        }
    }
    Artwork{width,height,rgb}
}
impl Surface{
    fn new(pj:Projection,grid:bool)->Self{
        let n=pj.w*pj.h;
        let mut s=Self{pj,px:vec![Color32::BLACK;n],depth:vec![pj.far;n],ids:vec![0;n],drawing:None,
                       solids:vec![],receiver:None};
        for y in 0..pj.h {
            let ray=pj.ray(0.5,y as f32+0.5);
            let row=y*pj.w..(y+1)*pj.w;
            // Orbit has no roll, so the ground depth and fog are constant across a scanline.
            let t=-pj.eye.y/ray.y;
            if !(t>0.1 && t<pj.far) {
                let sky=(y as f32/pj.h as f32*5.) as u8;
                s.px[row].fill(Color32::from_rgb(8+sky,10+sky,17+sky));continue;
            }
            s.depth[row.clone()].fill(t);
            let fade=(-t/44.).exp();
            if !grid {
                let b=(7.+12.*fade) as u8;
                s.px[row].fill(Color32::from_rgb(b,b+2,b+8));
                continue;
            }
            let first=pj.eye+ray*t;
            let step=pj.right*(t/pj.focal);
            let edge=(0.018+t/pj.focal*0.5).max(0.02);
            for (x,pixel) in s.px[row].iter_mut().enumerate() {
                let p=first+step*x as f32;
                let line=|v:f32|(v-v.round()).abs();
                let major=line(p.x/5.).min(line(p.z/5.))*5.;
                let minor=line(p.x).min(line(p.z));
                let l=(1.-major/(edge*1.5)).clamp(0.,1.)*23.+(1.-minor/edge).clamp(0.,1.)*10.;
                let b=(7.+(12.+l)*fade) as u8;
                *pixel=Color32::from_rgb(b,b+2,b+8);
            }
        }
        s
    }
    fn tri(&mut self,a:V,b:V,c:V,col:[u8;3],id:u32){
        if let Some(solid)=&mut self.receiver {solid.push(a,b,c);}
        if let Some(drawing)=&mut self.drawing{drawing.face(a,b,c,col);return}
        let z=[a,b,c].map(|pt|(pt-self.pj.eye).dot(self.pj.fwd));
        if z.iter().any(|d|*d<=0.1){
            if z.iter().all(|d|*d<=0.1){return}
            let mut poly=[a;4]; let mut n=0; let points=[a,b,c];
            for i in 0..3 {let j=(i+1)%3;
                if z[i]>0.1 {poly[n]=points[i];n+=1;}
                if (z[i]>0.1)!=(z[j]>0.1) {let t=(0.101-z[i])/(z[j]-z[i]);poly[n]=points[i]+(points[j]-points[i])*t.clamp(0.,1.);n+=1;}
            }
            for i in 1..n-1{self.projected_triangle(poly[0],poly[i],poly[i+1],col,id);}
        }else{self.projected_triangle(a,b,c,col,id);}
    }
    fn projected_triangle(&mut self,a:V,b:V,c:V,col:[u8;3],id:u32){
        let (Some(a),Some(b),Some(c))=(self.pj.project(a),self.pj.project(b),self.pj.project(c))else{return};
        let ab=(b.x-a.x,b.y-a.y);let ac=(c.x-a.x,c.y-a.y);let area=ab.0*ac.1-ab.1*ac.0;if area.abs()<0.001{return}
        let y0=(a.y.min(b.y).min(c.y)-0.5).ceil().clamp(0.,self.pj.h as f32) as usize;
        let y1=(a.y.max(b.y).max(c.y)-0.5).ceil().clamp(0.,self.pj.h as f32) as usize;
        let (za,zb,zc)=(1./a.z,1./b.z,1./c.z);
        let grad_x=((zb-za)*ac.1-(zc-za)*ab.1)/area;
        let grad_y=((zc-za)*ab.0-(zb-za)*ac.0)/area;
        let edges=[(a,b),(b,c),(c,a)].map(|(p,q)|{
            let (p,q)=if p.y<q.y{(p,q)}else{(q,p)};
            (p,q.y,if p.y<q.y{(q.x-p.x)/(q.y-p.y)}else{0.})
        });
        let color=Color32::from_rgb(col[0],col[1],col[2]);
        for y in y0..y1 {
            let yy=y as f32+0.5;
            let mut left=f32::INFINITY;let mut right=f32::NEG_INFINITY;
            for (p,bottom,slope) in edges {
                if yy>=p.y && yy<bottom {let x=p.x+(yy-p.y)*slope;left=left.min(x);right=right.max(x);}
            }
            let x0=(left-0.5).ceil().clamp(0.,self.pj.w as f32) as usize;
            let x1=(right-0.5).ceil().clamp(0.,self.pj.w as f32) as usize;
            let first=za+grad_x*(x0 as f32+0.5-a.x)+grad_y*(yy-a.y);
            for x in x0..x1 {
                let depth=1./(first+grad_x*(x-x0) as f32);let i=y*self.pj.w+x;
                if depth<self.depth[i]{self.depth[i]=depth;self.px[i]=color;self.ids[i]=id;}
            }
        }
    }
    fn quad(&mut self,p:[V;4],col:[u8;3],id:u32){self.tri(p[0],p[1],p[2],col,id);self.tri(p[0],p[2],p[3],col,id)}
    fn rod(&mut self,a:V,b:V,r:f32,col:[u8;3],id:u32){
        if let Some(drawing)=&mut self.drawing{drawing.rod(a,b,r,col);return}
        let (Some(a),Some(b))=(self.pj.project(a),self.pj.project(b))else{return};
        let (dx,dy)=(b.x-a.x,b.y-a.y);let n=dx.hypot(dy).ceil().max(1.).min(2200.) as usize;
        for k in 0..=n{let t=k as f32/n as f32;let z=1./((1.-t)/a.z+t/b.z);
            let radius=(r*self.pj.focal/z).clamp(0.53,18.);let (x,y)=(a.x+t*dx,a.y+t*dy);
            for yy in (y-radius).floor().max(0.) as usize..(y+radius+1.).ceil().min(self.pj.h as f32) as usize{
                for xx in (x-radius).floor().max(0.) as usize..(x+radius+1.).ceil().min(self.pj.w as f32) as usize{
                    let d=((xx as f32+0.5-x).powi(2)+(yy as f32+0.5-y).powi(2)).sqrt();if d>radius+0.28{continue}
                    let i=yy*self.pj.w+xx;if z-0.014<self.depth[i]{self.depth[i]=self.depth[i].min(z);self.ids[i]=id;let alpha=(radius+0.28-d).min(1.);
                        let old=self.px[i].to_array();
                        let mix=|j:usize|(old[j] as f32+(col[j] as f32-old[j] as f32)*alpha) as u8;
                        self.px[i]=Color32::from_rgb(mix(0),mix(1),mix(2));
                    }
                }}
        }
    }
    fn box3(&mut self,p:V,size:V,r:V,col:[u8;3],id:u32){
        let pts:[V;8]=std::array::from_fn(|i|p+v(if i&1==0{-size.x}else{size.x},if i&2==0{-size.y}else{size.y},if i&4==0{-size.z}else{size.z}).rotate(r)*0.5);
        for (idx,k) in [([0,1,5,4],0.43),([2,6,7,3],1.18),([0,2,3,1],0.65),([4,5,7,6],0.9),([0,4,6,2],0.78),([1,3,7,5],0.6)]{
            self.quad(idx.map(|i|pts[i]),shade(col,k),id)
        }
    }
    fn tube(&mut self,a:V,b:V,ra:f32,rb:f32,color:[u8;3],cap:[u8;3],id:u32,n:usize){
        let axis=(b-a).unit();let u=axis.cross(if axis.y.abs()>0.9{v(1.,0.,0.)}else{v(0.,1.,0.)}).unit();let w=axis.cross(u);
        let ring=|i:usize|{let t=i as f32*TAU/n as f32;u*t.cos()+w*t.sin()};
        for i in 0..n{let n0=ring(i);let n1=ring(i+1);self.quad([a+n0*ra,a+n1*ra,b+n1*rb,b+n0*rb],shade(color,0.7+0.3*n0.dot(v(-0.4,0.8,0.4))),id);
            self.tri(b,b+n0*rb,b+n1*rb,cap,id);self.tri(a,a+n1*ra,a+n0*ra,shade(color,0.7),id);}
    }
    fn truss(&mut self,a:V,b:V,section:f32,rails:usize,col:[u8;3],id:u32){
        let axis=(b-a).unit();let u=axis.cross(if axis.y.abs()>0.9{v(0.,0.,1.)}else{v(0.,1.,0.)}).unit()*section*0.5;let w=axis.cross(u);
        let corners=match rails{2=>vec![u,u*-1.],3=>vec![u-w,(u+w)*-1.,w],_=>vec![u+w,u-w,(u+w)*-1.,w-u]};let n=corners.len();let cells=((b-a).len()/(section*1.65)).ceil().clamp(1.,60.) as usize;
        for k in 0..n{self.rod(a+corners[k],b+corners[k],if (section-0.22).abs()<0.001{0.0175}else{0.025},col,id);if n==2&&k==1{break}for j in 0..cells{let s=j as f32/cells as f32;let t=(j+1) as f32/cells as f32;
            let (m,n)=if j%2==0{(k,(k+1)%n)}else{((k+1)%n,k)};self.rod(a+(b-a)*s+corners[m],a+(b-a)*t+corners[n],0.014,shade(col,0.85),id);}}
    }
    fn art(&mut self,origin:V,right:V,down:V,img:&Artwork,brightness:f32,id:u32){
        if let Some(d)=&mut self.drawing {d.art(origin,right,down,img,brightness);return;}
        let pj=self.pj;let normal=right.cross(down).unit();let nr=(origin-pj.eye).dot(normal);
        let du=right*(1./right.dot(right).max(0.000001));let dv=down*(1./down.dot(down).max(0.000001));
        let corners=[origin,origin+right,origin+down,origin+right+down].map(|q|pj.project(q));
        let (mut x0,mut x1,mut y0,mut y1)=(0,pj.w,0,pj.h);
        if corners.iter().all(Option::is_some){
            let pts=corners.map(Option::unwrap);
            x0=pts.iter().map(|p|p.x).fold(f32::INFINITY,f32::min).floor().max(0.) as usize;
            x1=pts.iter().map(|p|p.x).fold(f32::NEG_INFINITY,f32::max).ceil().clamp(0.,pj.w as f32) as usize;
            y0=pts.iter().map(|p|p.y).fold(f32::INFINITY,f32::min).floor().max(0.) as usize;
            y1=pts.iter().map(|p|p.y).fold(f32::NEG_INFINITY,f32::max).ceil().clamp(0.,pj.h as f32) as usize;
        }
        for y in y0..y1 {for x in x0..x1 {
            let ray=pj.ray(x as f32+0.5,y as f32+0.5);let t=nr/ray.dot(normal);let at=y*pj.w+x;
            if !(t>0.1 && t<self.depth[at]+0.001){continue}
            let v=pj.eye+ray*t-origin;let (u,w)=(v.dot(du),v.dot(dv));
            if (0.0..=1.).contains(&u)&&(0.0..=1.).contains(&w){
                self.depth[at]=t;self.ids[at]=id;let [r,g,b]=shade(img.at(u,w),brightness);self.px[at]=Color32::from_rgb(r,g,b);
            }
        }}
    }
    fn object(&mut self,o:&Object,time:f32){
        let (p,s,r,c,id)=(o.pos,o.size,o.rot,o.color,o.id);let tr=|q:V|p+q.rotate(r);
        match o.kind.as_str(){
            "Truss"|"Tower"=>{let axis=if o.kind=="Tower"{v(0.,s.y*0.5,0.)}else{v(s.x*0.5,0.,0.)};self.truss(tr(axis*-1.),tr(axis),if o.kind=="Tower"{s.x}else{s.y},o.surface.rails,c,id);}
            "Truss ring"=>for i in 0..32{let pt=|j|{let a=TAU*j as f32/32.;tr(v(s.x*a.cos()*0.5,0.,s.z*a.sin()*0.5))};self.truss(pt(i),pt(i+1),s.y,o.surface.rails,c,id)},
            "Floor plan"=>{
                let start=tr(v(-s.x/2.,s.y/2.,-s.z/2.));
                if let Some(art)=&o.surface.artwork{self.art(start,v(s.x,0.,0.).rotate(r),v(0.,0.,s.z).rotate(r),art,o.surface.brightness,id)}
                else{self.box3(p,s,r,c,id)}
            }
            "LED wall"|"LED floor"=>{
                let floor=o.kind=="LED floor";
                self.box3(p,s,r,[23,21,41],id);
                let pt=|x:f32,y:f32|if floor{tr(v(x*s.x,s.y/2.+0.005,-y*s.z))}else{tr(v(x*s.x,y*s.y,s.z/2.+0.025))};
                let top_left=pt(-0.495,0.495);
                let right=pt(0.495,0.495)-top_left;
                let down=pt(-0.495,-0.495)-top_left;
                match o.surface.content {
                    Content::Off=>return,
                    Content::Solid=>self.quad([top_left,top_left+right,top_left+right+down,top_left+down],shade(c,o.surface.brightness),id),
                    Content::Image=>if let Some(art)=&o.surface.artwork{self.art(top_left,right,down,art,o.surface.brightness,id);},
                    Content::Animated=>self.art(top_left,right,down,&led_visual(time,c),o.surface.brightness,id),
                }
                if let Some(grid)=o.surface.led {
                    let seam=shade(c,0.12*o.surface.brightness);
                    for col in 1..grid.cols{
                        let edge=top_left+right*(f32::from(col)/f32::from(grid.cols));
                        self.rod(edge,edge+down,0.004,seam,id);
                    }
                    for row in 1..grid.rows{
                        let edge=top_left+down*(f32::from(row)/f32::from(grid.rows));
                        self.rod(edge,edge+right,0.004,seam,id);
                    }
                }
            }
            "Pillar" if o.surface.round=>self.tube(tr(v(0.,-s.y/2.,0.)),tr(v(0.,s.y/2.,0.)),s.x.min(s.z)/2.,s.x.min(s.z)/2.,c,c,id,24),
            "Pool"=>{let z=s.y/2.+0.012;let water=shade(c,1.35);
                if o.surface.round{self.tube(tr(v(0.,z-0.02,0.)),tr(v(0.,z,0.)),s.x.min(s.z)/2.,s.x.min(s.z)/2.,c,water,id,32)}
                else{self.box3(tr(v(0.,z,0.)),v(s.x,0.02,s.z),r,water,id);for x in [-0.5,0.5]{self.box3(tr(v(s.x*x,z+0.01,0.)),v(0.14,0.06,s.z),r,[121,132,148],id);}for zz in [-0.5,0.5]{self.box3(tr(v(0.,z+0.01,s.z*zz)),v(s.x,0.06,0.14),r,[121,132,148],id);}}
            }
            "Drape"=>{for i in 0..32{let x=i as f32/32.-0.5;let z=if i%2==0{0.}else{s.z.max(0.13)};let nz=if i%2==0{s.z.max(0.13)}else{0.};
                self.quad([tr(v(x*s.x,-s.y/2.,z)),tr(v((x+1./32.)*s.x,-s.y/2.,nz)),tr(v((x+1./32.)*s.x,s.y/2.,nz)),tr(v(x*s.x,s.y/2.,z))],shade(c,if i%2==0{0.8}else{1.1}),id);}}
            "Stairs"=>{if o.surface.handrail{for side in [-1.,1.]{let x=side*s.x/2.;let lo=tr(v(x,-s.y/2.,s.z/2.));let hi=tr(v(x,s.y/2.,-s.z/2.));let up=v(0.,0.9,0.).rotate(r);self.rod(lo,lo+up,0.025,c,id);self.rod(hi,hi+up,0.025,c,id);self.rod(lo+up,hi+up,0.025,c,id);}}let n=crate::stage_tools::step_count(s.y);for i in 0..n {let h=s.y*(1.-i as f32/n as f32);self.box3(tr(v(0.,(h-s.y)*0.5,((i as f32+0.5)/n as f32-0.5)*s.z)),v(s.x,h,s.z/n as f32),r,c,id)}}
            "Dance floor"=>{self.box3(p,s,r,c,id);let count=8;for row in 0..count{for col in 0..count{if (row+col)%2==0{continue}
                let at=|dx:f32,dz:f32|tr(v(((col as f32+dx)/count as f32-0.5)*s.x,s.y*0.5+0.003,((row as f32+dz)/count as f32-0.5)*s.z));
                self.quad([at(0.,0.),at(1.,0.),at(1.,1.),at(0.,1.)],[39,41,52],id);
            }}}
            "Wall" if o.surface.doorway=>{
                let dw=(s.x*0.34).min(2.4);let dh=(s.y*0.85).min(2.3);let wing=(s.x-dw)*0.5;
                for side in [-1.,1.] {self.box3(tr(v(side*(dw+wing)/2.,0.,0.)),v(wing,s.y,s.z),r,c,id);}
                self.box3(tr(v(0.,dh/2.,0.)),v(dw,s.y-dh,s.z),r,c,id);
            }
            "Line array"|"Speaker" if o.kind=="Line array"||s.y>s.x*2.=>{
                let height=s.y/o.surface.modules as f32;
                let mut top=v(0.,s.y*0.5,0.);
                for i in 0..o.surface.modules{
                    let tilt=v(i as f32*o.surface.splay,0.,0.);
                    let step=v(0.,-height,0.).rotate(tilt);
                    let center=top+step*0.5;
                    self.box3(tr(center),v(s.x,height*0.925,s.z),r+tilt,c,id);
                    let grille=|x|tr(center+v(x,0.,s.z*0.505).rotate(tilt));
                    self.rod(grille(-s.x*0.4),grille(s.x*0.4),0.015,shade(c,1.6),id);
                    top=top+step;
                }
            }
            "Speaker"|"Single subwoofer"|"Double subwoofer"|"Wedge monitor"|"Speaker on stand"=>{
                let stand=o.kind=="Speaker on stand";let height=if stand{s.y*0.43}else{s.y};let y=(s.y-height)/2.;
                if stand{let base=tr(v(0.,-s.y/2.+0.22,0.));self.rod(base,tr(v(0.,y,0.)),0.035,c,id);
                    for j in 0..3{let a=TAU*j as f32/3.;self.rod(base,tr(v(a.sin()*s.x/2.,-s.y/2.,a.cos()*s.z/2.)),0.026,c,id);}}
                self.box3(tr(v(0.,y,0.)),v(s.x,height,s.z),r,c,id);
                let count=if o.kind=="Double subwoofer"{2}else{1};
                for j in 0..count{let x=((j as f32+0.5)/count as f32-0.5)*s.x;let a=tr(v(x,y,s.z*0.501));let rad=(s.x/count as f32).min(height)*0.40;
                    self.tube(a,a+v(0.,0.,0.012).rotate(r),rad,rad,[30,31,40],[49,50,60],id,14);}
            }
            "Round stage"|"Mirror ball"=>{let rad=s.x.min(s.z)*0.5;
                let rings=if o.kind=="Mirror ball"{8}else{1};for i in 0..rings{let k=i as f32/rings as f32;let k1=(i+1) as f32/rings as f32;
                    self.tube(tr(v(0.,(k-0.5)*s.y,0.)),tr(v(0.,(k1-0.5)*s.y,0.)),if rings==1{rad}else{(k*PI).sin()*rad},if rings==1{rad}else{(k1*PI).sin()*rad},c,shade(c,1.15),id,24)}}
            "Hoist"|"Scaffold"|"Barrier"=>{for x in [-0.5,0.5]{for z in [-0.5,0.5]{self.truss(tr(v(s.x*x,-s.y/2.,s.z*z)),tr(v(s.x*x,s.y/2.,s.z*z)),0.13,4,c,id)}}
                for y in [-0.30,0.0,0.48]{self.rod(tr(v(-s.x/2.,s.y*y,s.z/2.)),tr(v(s.x/2.,s.y*y,s.z/2.)),0.055,c,id);}}
            "Pagoda tent"|"Frame tent"|"Round tent"|"Stretch tent"=>{
                let mut edge=vec![];for (x,z) in [(-0.5,-0.5),(0.5,-0.5),(0.5,0.5),(-0.5,0.5)]{let q=tr(v(x*s.x,s.y*0.08,z*s.z));self.rod(tr(v(x*s.x,-s.y*0.5,z*s.z)),q,0.05,c,id);edge.push(q)}
                for i in 0..4{self.tri(edge[i],edge[(i+1)%4],tr(v(0.,s.y*0.5,0.)),shade(c,0.8+i as f32*0.12),id)}}
            "Audience"=>{
                let count=o.surface.audience as usize;
                let cols=((count as f32*s.x/s.z).sqrt().ceil() as usize).clamp(1,count);
                let rows=count.div_ceil(cols);
                for i in 0..count{
                    let x=(((i%cols) as f32+0.35+0.3*(i*47%101) as f32/101.)/cols as f32-0.5)*s.x;
                    let z=(((i/cols) as f32+0.35+0.3*(i*71%97) as f32/97.)/rows as f32-0.5)*s.z;
                    let shirt=shade(c,0.38+0.35*(i*17%11) as f32/10.);
                    let skin=[[94,62,48],[108,79,60],[77,51,42],[121,91,73]][i%4];
                    self.tube(tr(v(x,-s.y*0.48,z)),tr(v(x,s.y*0.21,z)),0.13,0.17,shirt,shirt,id,6);
                    self.tube(tr(v(x,s.y*0.22,z)),tr(v(x,s.y*0.37,z)),0.09,0.10,skin,skin,id,6);
                }
            }
            "Mesh"=>for t in &o.triangles{let w=t.map(|q|tr(v(q.x*s.x,q.y*s.y,q.z*s.z)));let n=(w[1]-w[0]).cross(w[2]-w[0]).unit();self.tri(w[0],w[1],w[2],shade(c,0.5+0.5*n.dot(v(-0.4,0.7,0.5)).abs()),id)},
            _=>self.box3(p,s,r,c,id)
        }
    }
    fn scenery_object(&mut self, o:&Object, time:f32) {
        if matches!(o.kind.as_str(),"LED wall"|"LED floor"|"Case"|"Riser"|"Speaker"|"Line array"|
            "Round stage"|"Drape"|"Pool"|"Stairs"|"Pillar"|"Wall"|"Roof"|"Runway"|"Booth"|
            "Platform"|"Floor"|"Mesh"|"Dance floor"|"Pagoda tent"|"Frame tent"|"Round tent"|"Stretch tent") {
            self.receiver=Some(Solid::default());
        }
        self.object(o,time);
        if let Some(s)=self.receiver.take() { if !s.faces.is_empty(){self.solids.push(Arc::new(s));} }
    }
    fn copy_stage(&self)->Self {
        Self{pj:self.pj,px:self.px.clone(),depth:self.depth.clone(),ids:self.ids.clone(),
             solids:self.solids.clone(),receiver:None,drawing:None}
    }
}
pub struct Frame{pub pixels:Arc<ColorImage>,pub ids:Vec<u32>,pub projection:Projection}
impl Frame{
    pub fn pick(&self,x:f32,y:f32,fixtures:&[Fixture])->Option<u32>{
        let w=self.projection.w;let h=self.projection.h;
        let at=(y*h as f32).clamp(0.,(h-1) as f32) as usize*w+(x*w as f32).clamp(0.,(w-1) as f32) as usize;
        let point=fixtures.iter().filter_map(|f|{let p=self.projection.screen(f.pos)?;let d=((p[0]-x)*w as f32).hypot((p[1]-y)*h as f32);(d<10.).then_some((d,f.id))}).min_by(|a,b|a.0.total_cmp(&b.0));
        point.map(|x|x.1).or_else(||self.ids.get(at).copied().filter(|i|*i!=0))
    }
}
pub fn client_geometry(show:&Show,looks:&Looks,time:f32,phases:&optics::Phases)->Drawing{
    let projection=Projection::new(&Camera::default(),1,1,&show.stage);
    let mut r=Surface::new(projection,false);r.drawing=Some(Drawing::default());
    scenery(&mut r,show,false);
    lighting(&mut r,show,looks,true,time,phases);
    r.drawing.unwrap()
}
#[derive(Default)]
pub struct StageCache { base:Option<(u64,Surface)> }
impl StageCache {
    pub fn draw(&mut self,key:u64,show:&Show,looks:&Looks,camera:&Camera,width:usize,height:usize,
                grid:bool,beams:bool,time:f32,cutaway:bool,phases:&optics::Phases)->Frame{
        if self.base.as_ref().map(|v|v.0)!=Some(key) {
            let mut surface=Surface::new(Projection::new(camera,width,height,&show.stage),grid);
            scenery(&mut surface,show,cutaway);
            self.base=Some((key,surface));
        }
        let mut r=self.base.as_ref().unwrap().1.copy_stage();
        lighting(&mut r,show,looks,beams,time,phases);
        Frame{pixels:Arc::new(ColorImage{size:[width,height],pixels:r.px}),ids:r.ids,projection:r.pj}
    }
}
fn animated_screen(o:&Object)->bool {
    matches!(o.kind.as_str(),"LED wall"|"LED floor") && o.surface.content==Content::Animated
}
fn scenery(r:&mut Surface,show:&Show,cutaway:bool){
    let s=&show.stage;
    if s.platform && s.height>0.{r.box3(v(0.,s.height*0.5,0.),v(s.width,s.height,s.depth),V::default(),[16,17,20],0);
        let h=s.height+0.001;let (hw,hd)=(s.width*0.5,s.depth*0.5);
        for i in 0..s.width.ceil() as i32{let x=i as f32-hw;r.rod(v(x,h,-hd),v(x,h,hd),0.009,[27,28,32],0);}
        for j in 0..s.depth.ceil() as i32{let z=j as f32-hd;r.rod(v(-hw,h,z),v(hw,h,z),0.009,[27,28,32],0);}
        r.rod(v(-hw,h,hd),v(hw,h,hd),0.026,[62,67,77],0);
        for i in 0..s.width.ceil() as i32{let x=i as f32-hw;r.rod(v(x,0.04,hd+0.01),v(x,s.height-0.03,hd+0.01),0.012,[33,35,42],0);}
    }
    if s.backdrop{r.box3(v(0.,(s.rig+s.height)*0.5,-s.depth*0.5),v(s.width,s.rig-s.height,0.12),V::default(),[16,16,20],0)}
    for o in &s.objects{
        let shell=matches!(o.kind.as_str(),"Wall"|"Roof");
        if cutaway && shell || o.kind=="Floor plan" && r.drawing.is_some(){continue}
        if let Some(d)=&mut r.drawing{d.shell=shell;}
        if !animated_screen(o) { r.scenery_object(o,0.); }
    }
    if let Some(d)=&mut r.drawing{d.shell=false;}
}
fn lighting(r:&mut Surface,show:&Show,looks:&Looks,beams:bool,time:f32,phases:&optics::Phases){
    let s=&show.stage;
    for o in s.objects.iter().filter(|o|animated_screen(o)) {r.scenery_object(o,time);}
    let mut rays=Vec::with_capacity(show.fixtures.len());
    // Fog machines and hazers thicken the room's haze while they run.
    let fog=show.fixtures.iter().filter(|f|show.profiles.get(f.profile).is_some_and(|p|matches!(p.kind.as_str(),"Fog machine"|"Hazer")))
        .map(|f|looks.get(&f.id).map_or(f.home.dim,|l|l.dim)).fold(0f32,f32::max);
    let hz=if beams{(s.haze+fog*(1.-s.haze)*0.8).clamp(0.,1.)*0.68}else{0.};
    for f in &show.fixtures{
        let Some(pf)=show.profiles.get(f.profile) else{continue};let mut l=looks.get(&f.id).copied().unwrap_or(f.home);
        let kind=optics::kind(pf);let o=optics::optics(pf,&l);
        let dir=direction(f,l);
        if pf.is_effect(){
            let on=if pf.shutter_lit(l.strobe,time){l.dim.clamp(0.,1.)}else{0.};
            r.box3(f.pos,v(0.46,0.26,0.38),f.rot,[50,52,62],f.id);
            if on>0.004{effect(r,pf.kind.as_str(),f.pos,dir,f.rot,l.rgb,on,time,f.id);}
            continue;
        }
        let moving=matches!(kind,optics::Kind::Moving|optics::Kind::Beam);let core=kind==optics::Kind::Beam;
        if !pf.shutter_lit(l.strobe,time){l.dim=0.}
        let col=if pf.kind=="Spot" && !pf.channels.iter().any(|c|c=="red"){shade([255,214,160],l.dim)}else{l.rendered_rgb()};
        let generated=pf.name.contains(" ch (") && pf.name.contains('·');
        let body=light::Housing::for_profile(kind,if generated{&f.name}else{&pf.name});
        let head=f.pos+v(0.,-body.drop,0.).rotate(f.rot);
        let pan=if f.invert_pan{-l.pan}else{l.pan};
        let (sn,cs)=pan.to_radians().sin_cos();
        let right=v(cs,0.,-sn).rotate(f.rot);
        let origin=head+dir*(body.length/2.+0.001);
        let emitted=col.iter().copied().max().unwrap_or(0) as f32/255.;
        let lens_color=shade(col,if core{2.2}else{1.5}).map(|x|x.max(24));
        let shape=fixture_shape(pf,kind,moving);
        r.fixture_body(&FixtureBody{shape,body:&body,pos:f.pos,rot:f.rot,head,dir,right,lens:lens_color,cells:pf.channels.iter().filter(|c|*c=="red").count(),id:f.id});
        if emitted<=0.01 {continue}
        let phase=phases.get(&f.id).copied().unwrap_or_default();
        let beam=Beam{origin,axis:dir,right,near:body.lens*0.9,slope:(optics::spread(kind,&o)*0.5).tan(),
            color:col,transmission:optics::transmission(&o),haze:hz,core,frost:o.frost,gobo:o.shape(time),
            angle:o.angle(phase,time),custom:optics::slot_image(pf,l.gobo).cloned(),pool_gain:if core{1.4}else{0.9}};
        if o.prism && moving {
            let count=f32::from(o.prism_rays);
            for facet in 0..o.prism_rays {
                let mut ray=beam.facet(o.prism_angle.unwrap_or(phase.prism)+f32::from(facet)*TAU/count,o.prism_spread);
                ray.transmission*=(3./count).min(1.);
                rays.push(ray);
            }
        } else {rays.push(beam);}
    }
    for ray in &rays{r.light(ray,s)}
}

fn jitter(n:u32)->f32{let mut x=n.wrapping_mul(0x9E37_79B9)^0x85EB_CA6B;x^=x>>15;x=x.wrapping_mul(0x2C1B_3C6D);x^=x>>12;(x & 0xFFFF) as f32/65535.}
/// Draws what an effect machine emits: laser fans, fog and haze clouds, CO2 columns, confetti, spark fountains, flames.
#[allow(clippy::too_many_arguments)]
fn effect(r:&mut Surface,kind:&str,pos:V,dir:V,rot:V,rgb:[u8;3],on:f32,time:f32,id:u32){
    let up=v(0.,1.,0.);let nozzle=pos+v(0.,0.14,0.);
    let mix=|c:[u8;3],k:f32|c.map(|x|(x as f32*k).min(255.) as u8);
    match kind{
        "Laser"=>{
            let colour=if rgb==[255;3]||rgb.iter().all(|c|*c<24){[40,255,90]}else{rgb};
            // Lasers sit on the deck or truss and fan towards the audience, tipped slightly upwards.
            let _=dir;let dir=(v(0.,0.,1.).rotate(rot)+up*0.3).unit();
            let side=dir.cross(up).unit();let lift=side.cross(dir).unit();
            let spin=time*0.9;
            for i in 0..9{let a=(i as f32/8.-0.5)*0.9;let wob=(spin+i as f32*0.7).sin()*0.12;
                let ray=(dir+side*(a+wob)+lift*((spin*1.3+i as f32).cos()*0.15)).unit();
                r.rod(nozzle,nozzle+ray*(10.*on.max(0.4)),0.012,mix(colour,0.6+0.4*on),id);}
        }
        "Fog machine"|"Hazer"=>{
            let reach=if kind=="Hazer"{1.2}else{2.4}*on;let ahead=v(0.,0.,1.).rotate(rot);
            for i in 0..18u32{let t=((i as f32+jitter(i)*0.8)/18.+time*0.08)%1.;let side=(jitter(i+31)-0.5)*1.2*t;
                let c=nozzle+ahead*(t*reach)+up*(t*0.5+(jitter(i+7)-0.3)*0.25*t)+v(1.,0.,0.).rotate(rot)*side;
                let rad=(0.08+t*0.32)*on.max(0.3);let g=(170.+jitter(i+3)*50.-t*30.) as u8;
                r.tube(c-up*rad*0.6,c+up*rad*0.6,rad*0.7,rad,[g,g,g.saturating_add(8)],[g,g,g.saturating_add(8)],id,8);}
        }
        "CO2 jet"=>{let h=5.5*on;r.tube(nozzle,nozzle+up*h,0.08,0.55*on+0.1,[232,238,246],[246,248,252],id,12);}
        "Confetti"=>{let h=6.*on;for i in 0..60u32{let t=(jitter(i)+time*0.25)%1.;let ang=jitter(i+999)*TAU;let spread=t*1.8;
            let p=nozzle+up*(h*(1.-(1.-t)*(1.-t)))+v(ang.cos()*spread,0.,ang.sin()*spread);
            let c=[[255,64,96],[255,214,40],[60,180,255],[120,255,120],[255,255,255]][(i%5) as usize];
            r.box3(p,v(0.05,0.05,0.012),v(time*3.+i as f32,i as f32,0.),c,id);}}
        "Spark machine"=>{let h=5.*on;for i in 0..40u32{let t=(jitter(i)+time*1.7)%1.;let ang=jitter(i+77)*TAU;let lean=jitter(i+55)*0.25;
            let a=nozzle+up*(h*t)+v(ang.cos(),0.,ang.sin())*(lean*t*h*0.3);let b=a+up*0.18;
            r.rod(a,b,0.012,[255,(200.+55.*(1.-t)) as u8,(120.*(1.-t)) as u8],id);}}
        "Flame machine"=>{let h=3.2*on*(0.85+0.15*(time*23.).sin());
            r.tube(nozzle,nozzle+up*(h*0.6),0.12,0.28,[255,120,20],[255,200,60],id,12);
            r.tube(nozzle+up*(h*0.6),nozzle+up*h,0.28,0.03,[255,176,40],[255,236,140],id,12);}
        _=>{}
    }
}

/// What a fixture's housing looks like on stage.
#[derive(Clone,Copy,PartialEq)]
enum Shape{Mover{wash:bool,beam:bool},Par,Can,Bar,Panel{cells:usize},Tile}
fn fixture_shape(pf:&Profile,kind:optics::Kind,moving:bool)->Shape{
    let name=pf.name.to_ascii_lowercase();
    if moving{
        let wash=pf.channels.iter().any(|c|c=="red")&&!pf.channels.iter().any(|c|c=="gobo"||c=="colorWheel");
        return Shape::Mover{wash,beam:kind==optics::Kind::Beam};
    }
    if name.contains("floor"){return Shape::Tile}
    if pf.kind=="Pixel bar"||name.contains(" bar")||name.contains("tube"){return Shape::Bar}
    if name.contains("brute")||name.contains("blinder")||name.contains("cob"){
        let cells=if name.contains("brute"){pf.channels.len().clamp(2,8)}else{2};return Shape::Panel{cells};
    }
    if name.contains("strobe")&&!pf.channels.iter().any(|c|c=="red"){return Shape::Panel{cells:0}}
    if kind==optics::Kind::ParCan{Shape::Can}else{Shape::Par}
}
struct FixtureBody<'a>{shape:Shape,body:&'a light::Housing,pos:V,rot:V,head:V,dir:V,right:V,lens:[u8;3],cells:usize,id:u32}
const SHELL:[u8;3]=[44,46,56];const METAL:[u8;3]=[78,81,94];const BEZEL:[u8;3]=[24,25,30];
impl Surface{
    /// A box with its own axes: `a` and `b` are unit axes (the third follows), `h` the half sizes along them.
    fn frame_box(&mut self,c:V,a:V,b:V,h:V,col:[u8;3],id:u32){
        let w=a.cross(b);
        let pts:[V;8]=std::array::from_fn(|i|c+a*(if i&1==0{-h.x}else{h.x})+b*(if i&2==0{-h.y}else{h.y})+w*(if i&4==0{-h.z}else{h.z}));
        for (idx,k) in [([0,1,5,4],0.43),([2,6,7,3],1.18),([0,2,3,1],0.65),([4,5,7,6],0.9),([0,4,6,2],0.78),([1,3,7,5],0.6)]{
            self.quad(idx.map(|i|pts[i]),shade(col,k),id)
        }
    }
    /// A flat round lens or LED facing `dir` at `c`.
    fn disc(&mut self,c:V,dir:V,radius:f32,col:[u8;3],id:u32,n:usize){self.tube(c-dir*0.004,c+dir*0.001,radius,radius,BEZEL,col,id,n)}
    /// U-shaped hanging bracket from the clamp point down to the tilt pivots either side of the head, plus the clamp.
    fn bracket(&mut self,pos:V,head:V,up:V,right:V,half_width:f32,id:u32){
        for s in [-1.,1.]{let off=right*(s*(half_width+0.02));let c=(pos+head)*0.5+off;let h=(pos-head).len()*0.5+0.02;
            self.frame_box(c-up*0.01,right,up,v(0.006,h,0.028),METAL,id);
            self.tube(head+off,head+off+right*(s*0.03),0.032,0.028,METAL,[110,114,128],id,10);}
        self.frame_box(pos,right,up,v(half_width+0.026,0.007,0.03),METAL,id);
        self.frame_box(pos+up*0.04,right,up,v(0.035,0.035,0.04),[96,99,112],id);
        self.tube(pos+up*0.075,pos+up*0.105,0.016,0.016,METAL,METAL,id,8);
    }
    fn fixture_body(&mut self,f:&FixtureBody){
        let FixtureBody{shape,body:b,pos,rot,head,dir,right,lens,id,..}=*f;
        let up=v(0.,1.,0.).rotate(rot);let len=b.length;let r=b.head_radius;
        let (u,w)={let u=dir.cross(if dir.y.abs()>0.9{v(1.,0.,0.)}else{v(0.,1.,0.)}).unit();(u,dir.cross(u))};
        let glow=lens.map(|x|(x as u16*5/4).min(255) as u8);
        match shape{
            Shape::Mover{wash,beam}=>{
                let base=b.base;let fwd=right.cross(up).unit();
                // Base with a lighter top plate, a status display and carry handles.
                self.box3(pos-up*(base.y*0.55),v(base.x,base.y*0.9,base.z),rot,SHELL,id);
                self.box3(pos-up*(base.y*0.06),v(base.x*0.9,base.y*0.12,base.z*0.9),rot,METAL,id);
                let front=v(0.,0.,1.).rotate(rot);let side=v(1.,0.,0.).rotate(rot);
                self.box3(pos-up*(base.y*0.55)+front*(base.z*0.5+0.003),v(base.x*0.38,base.y*0.5,0.006),rot,[16,19,24],id);
                self.box3(pos-up*(base.y*0.55)+front*(base.z*0.5+0.007)-side*(base.x*0.05),v(base.x*0.2,base.y*0.26,0.004),rot,[60,150,235],id);
                for s in [-1.,1.]{self.box3(pos-up*(base.y*0.5)+side*(s*(base.x*0.5+0.012)),v(0.016,base.y*0.35,base.z*0.45),rot,METAL,id);}
                // Pan bearing, yoke crossbar and two arms down to the tilt hubs.
                let under=pos-up*base.y;
                self.tube(under,under-up*0.022,base.x*0.2,base.x*0.22,METAL,METAL,id,14);
                let bar=under-up*0.04;
                self.frame_box(bar,right,up,v(r+0.065,0.018,r*0.55),SHELL,id);
                for s in [-1.,1.]{let off=right*(s*(r+0.045));let top=bar+off;let pivot=head+off;
                    let h=(top-pivot).len()*0.5+0.03;self.frame_box((top+pivot)*0.5-up*0.015,right,up,v(0.017,h,r*0.6),SHELL,id);
                    self.tube(head+right*(s*(r+0.004)),head+right*(s*(r+0.03)),0.045,0.045,METAL,[104,108,122],id,14);}
                let _=fwd;
                // Head: rounded back, body, cooling band, front bezel and lens.
                self.tube(head-dir*(len*0.5),head-dir*(len*0.22),r*0.55,r*0.96,SHELL,SHELL,id,16);
                self.tube(head-dir*(len*0.22),head+dir*(len*0.32),r*0.96,r,SHELL,SHELL,id,16);
                self.tube(head-dir*(len*0.05),head+dir*(len*0.05),r*1.03,r*1.03,[32,33,40],[32,33,40],id,16);
                self.tube(head+dir*(len*0.32),head+dir*(len*0.5),r*1.0,r*1.04,BEZEL,BEZEL,id,16);
                let face=head+dir*(len*0.5+0.001);
                if wash{
                    self.disc(face,dir,b.lens,[30,32,38],id,16);
                    self.disc(face+dir*0.002,dir,b.lens*0.27,glow,id,10);
                    for k in 0..6{let a=k as f32*TAU/6.;self.disc(face+dir*0.002+(u*a.cos()+w*a.sin())*(b.lens*0.62),dir,b.lens*0.27,glow,id,10);}
                }else{
                    self.disc(face,dir,b.lens,lens,id,16);
                    self.disc(face+dir*0.002,dir,b.lens*if beam{0.38}else{0.55},glow,id,12);
                }
            }
            Shape::Par|Shape::Can=>{
                let can=shape==Shape::Can;let front=len*0.5;let back=if can{front}else{0.13};
                self.bracket(pos,head,up,right,r,id);
                self.tube(head-dir*(back+0.04),head-dir*back,r*0.45,r*0.92,SHELL,SHELL,id,16);
                if !can{for k in 0..4{let z=back-0.012-k as f32*0.022;self.tube(head-dir*z,head-dir*(z-0.01),r*1.06,r*1.06,METAL,METAL,id,16);}}
                self.tube(head-dir*back,head+dir*(front-0.014),r*0.94,r,SHELL,SHELL,id,16);
                self.tube(head+dir*(front-0.014),head+dir*front,r*1.05,r*1.03,BEZEL,BEZEL,id,16);
                let face=head+dir*(front+0.001);
                if can{
                    self.frame_box(head+dir*(front-0.004),u,dir,v(r*1.12,0.004,r*1.12),[30,30,35],id);
                    self.disc(face+dir*0.004,dir,b.lens,lens,id,16);self.disc(face+dir*0.006,dir,b.lens*0.4,glow,id,12);
                }else{
                    self.disc(face,dir,b.lens,[26,28,34],id,16);
                    self.disc(face+dir*0.002,dir,b.lens*0.13,glow,id,8);
                    for (ring,count) in [(0.42,6),(0.8,12)]{for k in 0..count{let a=k as f32*TAU/count as f32+ring;
                        self.disc(face+dir*0.002+(u*a.cos()+w*a.sin())*(b.lens*ring),dir,b.lens*0.12,glow,id,8);}}
                }
            }
            Shape::Bar|Shape::Tile=>{
                let tile=shape==Shape::Tile;
                let x=v(1.,0.,0.).rotate(rot);let long=(x-dir*x.dot(dir)).unit();let third=long.cross(dir).unit();
                let (hx,hz)=if tile{(0.3,0.3)}else{(0.5,0.065)};
                self.frame_box(head,long,dir,v(hx,0.045,hz),SHELL,id);
                self.frame_box(head+dir*0.046,long,dir,v(hx-0.01,0.002,hz-0.01),BEZEL,id);
                let n=f.cells.clamp(1,64);
                if tile{let side=(n as f32).sqrt().ceil().max(1.) as usize;let pitch=0.56/side as f32;
                    for i in 0..side*side{let (cx,cz)=((i%side) as f32,(i/side) as f32);
                        let c=head+dir*0.049+long*(-0.28+(cx+0.5)*pitch)+third*(-0.28+(cz+0.5)*pitch);self.disc(c,dir,pitch*0.28,glow,id,8);}
                }else{
                    let n=n.min(24);let pitch=0.96/n as f32;
                    for i in 0..n{let c=head+dir*0.049+long*(-0.48+(i as f32+0.5)*pitch);self.frame_box(c,long,dir,v(pitch*0.4,0.003,0.042),glow,id);}
                    for s in [-1.,1.]{self.frame_box(head+long*(s*0.505),long,dir,v(0.012,0.05,0.072),METAL,id);
                        let at=long*(s*0.36);self.frame_box((pos+head)*0.5+at,long,up,v(0.02,(pos-head).len()*0.5+0.01,0.006),METAL,id);
                        self.frame_box(pos+at+up*0.03,long,up,v(0.03,0.03,0.035),[96,99,112],id);}
                }
                let _=w;
            }
            Shape::Panel{cells}=>{
                let x=v(1.,0.,0.).rotate(rot);let long=(x-dir*x.dot(dir)).unit();let third=long.cross(dir).unit();
                let cols=if cells==0{1}else{cells.min(4)};let rows=if cells==0{1}else{cells.div_ceil(cols)};
                let (hx,hz)=if cells==0{(0.22,0.11)}else{(0.065*cols as f32+0.025,0.065*rows as f32+0.025)};
                self.bracket(pos,head,up,long,hx,id);
                self.frame_box(head-dir*0.01,long,dir,v(hx,0.055,hz),SHELL,id);
                for k in 0..3{self.frame_box(head-dir*(0.07+k as f32*0.0),long,dir,v(hx*0.9,0.006,hz*(0.3+0.25*k as f32)),METAL,id);}
                self.frame_box(head+dir*0.046,long,dir,v(hx-0.012,0.002,hz-0.012),[72,74,82],id);
                if cells==0{self.frame_box(head+dir*0.05,long,dir,v(hx*0.82,0.004,0.028),glow,id);}
                else{for i in 0..cells{let (cx,cz)=((i%cols) as f32,(i/cols) as f32);
                    let c=head+dir*0.049+long*((cx-(cols as f32-1.)*0.5)*0.13)+third*((cz-(rows as f32-1.)*0.5)*0.13);
                    self.tube(c-dir*0.003,c+dir*0.012,0.058,0.055,BEZEL,BEZEL,id,12);self.disc(c+dir*0.013,dir,0.046,glow,id,12);}}
            }
        }
    }
}
