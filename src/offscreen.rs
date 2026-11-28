use crate::{desk::{save_image,Desk},style};
use eframe::egui::{*,epaint::{ImageData,Primitive,Vertex}};
use std::{collections::HashMap,path::Path};

pub fn no_display()->bool{
    #[cfg(target_os="macos")]{
        #[link(name="CoreGraphics",kind="framework")]
        extern "C"{fn CGMainDisplayID()->u32;fn CGDisplayPixelsWide(display:u32)->usize;}
        // Neither call enumerates other windows. A display-less service gets display ID zero.
        unsafe {let display=CGMainDisplayID();display==0||CGDisplayPixelsWide(display)==0}
    }
    #[cfg(all(unix,not(target_os="macos")))]{std::env::var_os("DISPLAY").is_none()&&std::env::var_os("WAYLAND_DISPLAY").is_none()}
    #[cfg(not(unix))]{false}
}
fn sample(tex:&ColorImage,u:f32,v:f32)->[f32;4]{
    let [w,h]=tex.size;let x=(u*w as f32-0.5).clamp(0.,(w-1) as f32);let y=(v*h as f32-0.5).clamp(0.,(h-1) as f32);
    let (ix,iy)=(x as usize,y as usize);let (fx,fy)=(x-ix as f32,y-iy as f32);
    let c=|a:usize,b:usize|tex.pixels[b*w+a].to_array();let a=c(ix,iy);let b=c((ix+1).min(w-1),iy);let d=c(ix,(iy+1).min(h-1));let e=c((ix+1).min(w-1),(iy+1).min(h-1));
    std::array::from_fn(|j|((1.-fx)*a[j] as f32+fx*b[j] as f32)*(1.-fy)+((1.-fx)*d[j] as f32+fx*e[j] as f32)*fy)
}
fn triangle(pixels:&mut ColorImage,clip:Rect,tex:&ColorImage,verts:[Vertex;3]){
    let [a,b,c]=verts;let (d,e)=(b.pos-a.pos,c.pos-a.pos);let det=d.x*e.y-d.y*e.x;if det.abs()<0.0001{return}
    let bounds=Rect::from_points(&[a.pos,b.pos,c.pos]).intersect(clip);
    let min=bounds.min.max(Pos2::ZERO);let max=bounds.max.min(pos2(pixels.size[0] as f32,pixels.size[1] as f32));if min.x>=max.x||min.y>=max.y{return}
    let colors=verts.map(|v|v.color.to_array());let flat=colors[0]==colors[1]&&colors[0]==colors[2];let uniform=a.uv==b.uv&&a.uv==c.uv;let solid=sample(tex,a.uv.x,a.uv.y);
    for y in min.y.floor() as usize..max.y.ceil() as usize{for x in min.x.floor() as usize..max.x.ceil() as usize{
        let f=pos2(x as f32+0.5,y as f32+0.5)-a.pos;let v=(f.x*e.y-f.y*e.x)/det;let w=(d.x*f.y-d.y*f.x)/det;let u=1.-v-w;
        if u<0.||v<0.||w<0.{continue}let t=if uniform{solid}else{sample(tex,a.uv.x*u+b.uv.x*v+c.uv.x*w,a.uv.y*u+b.uv.y*v+c.uv.y*w)};
        let blended:[f32;4]=std::array::from_fn(|k|{let col=if flat{colors[0][k] as f32}else{u*colors[0][k] as f32+v*colors[1][k] as f32+w*colors[2][k] as f32};col*t[k]/255.});
        let i=y*pixels.size[0]+x;let dst=pixels.pixels[i].to_array();let inv=1.-blended[3]/255.;let rgb:[u8;3]=std::array::from_fn(|j|(blended[j]+dst[j] as f32*inv).round().min(255.) as u8);pixels.pixels[i]=Color32::from_rgb(rgb[0],rgb[1],rgb[2]);
    }}
}
pub fn capture(path:&Path,mut desk:Desk,[w,h]:[usize;2])->Result<(),String>{
    let ctx=Context::default();style::setup(&ctx);let mut textures=HashMap::new();
    let mut last=ColorImage::new([w,h],style::BG);
    for frame in 0..120{
        let input=RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(w as f32,h as f32))),time:Some(frame as f64/60.),focused:false,..Default::default()};
        let output=ctx.run(input,|ctx|desk.ui(ctx));
        for (id,delta) in output.textures_delta.set{
            let image=match delta.image{ImageData::Color(c)=>(*c).clone(),ImageData::Font(f)=>ColorImage{size:f.size,pixels:f.srgba_pixels(None).collect()}};
            if let Some([x,y])=delta.pos{let target:&mut ColorImage=textures.get_mut(&id).ok_or("Missing atlas for a partial texture update.")?;for j in 0..image.size[1]{let i=(y+j)*target.size[0]+x;target.pixels[i..i+image.size[0]].copy_from_slice(&image.pixels[j*image.size[0]..(j+1)*image.size[0]])}}
            else{textures.insert(id,image);}
        }
        let primitives=ctx.tessellate(output.shapes,output.pixels_per_point);
        if frame==119{for prim in primitives{if let Primitive::Mesh(mesh)=prim.primitive{let tex=textures.get(&mesh.texture_id).ok_or("Missing paint texture.")?;for face in mesh.indices.chunks_exact(3){triangle(&mut last,prim.clip_rect,tex,[mesh.vertices[face[0] as usize],mesh.vertices[face[1] as usize],mesh.vertices[face[2] as usize]])}}}}
        for id in output.textures_delta.free{textures.remove(&id);}
    }
    save_image(path,&last)
}

