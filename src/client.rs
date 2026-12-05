use crate::{files, model::{Looks, Show, V}, render, stage_tools::Artwork};
use image::ImageEncoder;
use serde::Serialize;
use std::{fmt::Write, path::Path};

#[derive(Default, Serialize)]
pub struct Drawing {
    pub faces: Vec<[i32; 10]>,
    pub walls: Vec<[i32; 10]>,
    rods: Vec<[i32; 8]>,
    pub(crate) rays: Vec<(render::light::Beam, V, f32, Option<V>, f32, Option<[V;4]>)>,
    masks: std::collections::BTreeMap<usize,String>,
    #[serde(skip)] custom_masks:std::collections::HashMap<u64,usize>,
    images: Vec<([V; 3], f32, String, Vec<[f32; 2]>)>,
    #[serde(skip)]
    pub shell: bool,
}
fn mm(x: f32) -> i32 { (x * 1000.).round() as i32 }
fn color(c: [u8; 3]) -> i32 { i32::from_be_bytes([0, c[0], c[1], c[2]]) }
impl Drawing {
    pub fn face(&mut self, a: V, b: V, c: V, rgb: [u8; 3]) {
        let target = if self.shell { &mut self.walls } else { &mut self.faces };
        target.push([mm(a.x),mm(a.y),mm(a.z),mm(b.x),mm(b.y),mm(b.z),mm(c.x),mm(c.y),mm(c.z),color(rgb)]);
    }
    pub fn rod(&mut self, a: V, b: V, r: f32, rgb: [u8; 3]) {
        self.rods.push([mm(a.x),mm(a.y),mm(a.z),mm(b.x),mm(b.y),mm(b.z),mm(r),color(rgb)]);
    }
    pub fn optical_beam(&mut self, beam:&render::light::Beam, end:V, radius:f32, normal:Option<V>, span:f32, gobo_quad:Option<[V;4]>) {
        let mut export=beam.clone();
        if let Some(g)=beam.gobo {
            let id=match &beam.custom {
                Some(art) if art.mask().is_some()=>{
                    let next=crate::optics::GOBOS.len()+self.custom_masks.len();
                    *self.custom_masks.entry(art.key()).or_insert(next)
                }
                _=>g,
            };
            export.gobo=Some(id);
            self.masks.entry(id).or_insert_with(||{
                let mut png=Vec::new();
                image::codecs::png::PngEncoder::new(&mut png).write_image(&beam.mask().unwrap().pixels,256,256,image::ExtendedColorType::L8).expect("encode in-memory gobo mask");
                let mut hex=String::with_capacity(png.len()*2);
                for byte in png {let _=write!(hex,"{byte:02x}");} hex
            });
        }
        self.rays.push((export,end,radius,normal,span,gobo_quad));
    }
    pub fn art_shaped(&mut self, p: V, u: V, v: V, art: &Artwork, brightness: f32, shape: crate::stage_tools::LedShape) {
        let mut png=Vec::new();
        let bytes:Vec<_>=art.rgb.iter().flatten().copied().collect();
        if image::codecs::png::PngEncoder::new(&mut png).write_image(&bytes, art.width as u32, art.height as u32, image::ExtendedColorType::Rgb8).is_ok() {
            let mut encoded=String::with_capacity(png.len()*2);
            for byte in png { let _=write!(encoded,"{byte:02x}"); }
            self.images.push(([p,u,v],brightness,encoded,shape.uv_triangles()));
        }
    }
}
pub fn export(path: &Path, show: &Show, looks: &Looks, time: f32, phases:&crate::optics::Phases) -> Result<(), String> {
    let data = serde_json::json!({"name":show.name,"size":[show.stage.width,show.stage.depth,show.stage.rig],
        "fixtures":show.fixtures.len(),"drawing":render::client_geometry(show,looks,time,phases)});
    let json=serde_json::to_string(&data).map_err(|e|e.to_string())?.replace('<',"\\u003c");
    files::atomic(path, include_str!("client.html").replace("<!--SCENE-->", &json).as_bytes())
}
