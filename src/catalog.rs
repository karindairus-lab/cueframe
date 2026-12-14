use crate::model::{Profile,ShutterMode,ShutterRange};
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path,PathBuf};
/// Library categories in the order the library window shows them (id, label).
pub const TYPES:[(&str,&str);9]=[("moving","Moving heads"),("par","PARs / colour"),("bar","LED bars"),("strobe","Strobes / blinders"),
    ("fx","LED effects"),("laser","Lasers"),("smoke","Smoke / haze"),("dimmer","Dimmers"),("other","Other")];
pub fn type_label(id:&str)->&'static str{TYPES.iter().find(|t|t.0==id).map_or("Other",|t|t.1)}
pub fn source_label(src:&str)->&'static str{match src{"qlc"=>"QLC+","ofl"=>"OFL","gdtf-share"=>"GDTF Share","gdtf"=>"GDTF",_=>"File"}}
#[derive(Deserialize,Debug,Clone)]
pub struct Entry{pub id:String,pub brand:String,pub model:String,pub modes:Vec<usize>,pub shard:String,
    #[serde(rename="type",default)]pub kind:String,#[serde(default)]pub src:String,
    #[serde(skip)]origin:usize,#[serde(skip)]hay:String}
enum Origin{Bundled,Folder(PathBuf)}
static INDEX:&[u8]=include_bytes!("../library/index.json");
static SHARD_TABLE:&[u8]=include_bytes!("../library/shards.json");
static SHARDS:&[u8]=include_bytes!("../library/shards.bin");
pub struct Catalog{origins:Vec<Origin>,pub entries:Vec<Entry>,pub brands:usize,pub sources:Vec<String>}
/// Lower case, accents removed, every run of other characters turned into one space.
pub fn normalize(s:&str)->String{
    let mut out=String::with_capacity(s.len());let mut gap=false;
    for c in s.chars().flat_map(char::to_lowercase){
        let c=match c{'à'|'á'|'â'|'ã'|'ä'|'å'|'ā'|'ă'|'ạ'|'ả'|'ấ'|'ầ'|'ẩ'|'ẫ'|'ậ'|'ắ'|'ằ'|'ẳ'|'ẵ'|'ặ'=>'a','ç'|'č'|'ć'=>'c','đ'|'ď'=>'d',
            'è'|'é'|'ê'|'ë'|'ē'|'ě'|'ẹ'|'ẻ'|'ẽ'|'ế'|'ề'|'ể'|'ễ'|'ệ'=>'e','ì'|'í'|'î'|'ï'|'ĩ'|'ị'|'ỉ'=>'i','ñ'|'ň'|'ń'=>'n',
            'ò'|'ó'|'ô'|'õ'|'ö'|'ø'|'ơ'|'ọ'|'ỏ'|'ố'|'ồ'|'ổ'|'ỗ'|'ộ'|'ớ'|'ờ'|'ở'|'ỡ'|'ợ'=>'o','ř'=>'r','š'|'ś'=>'s','ť'=>'t',
            'ù'|'ú'|'û'|'ü'|'ũ'|'ư'|'ū'|'ů'|'ụ'|'ủ'|'ứ'|'ừ'|'ử'|'ữ'|'ự'=>'u','ý'|'ÿ'|'ỳ'|'ỵ'|'ỷ'|'ỹ'=>'y','ž'|'ź'|'ż'=>'z',c=>c};
        if c.is_ascii_alphanumeric(){if gap&&!out.is_empty(){out.push(' ')}gap=false;out.push(c)}else{gap=true}
    }out
}
fn compact(s:&str)->String{s.chars().filter(char::is_ascii_alphanumeric).collect()}
fn read_index(lib:&mut Catalog,index:&Value,origin:usize){
    if let Some(items)=index.get("fixtures").and_then(Value::as_array){
        for row in items{if let Ok(mut item)=serde_json::from_value::<Entry>(row.clone()){
            if !item.shard.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_".contains(&b)){continue}
            item.brand=item.brand.trim().to_owned();item.model=item.model.trim().to_owned();item.origin=origin;
            item.hay=normalize(&format!("{} {} {} {} {}",item.brand,item.model,item.kind,compact(&item.brand),compact(&item.model)));
            lib.entries.push(item);
        }}
    }
    if let Some(sources)=index.get("sources").and_then(Value::as_object){
        for s in sources.values(){if let (Some(n),Some(l))=(s["name"].as_str(),s["license"].as_str()){
            let l=if l.starts_with("Uso personal"){"personal use, gdtf-share.com terms"}else{l};
            let text=format!("{n} ({l})");if !lib.sources.contains(&text){lib.sources.push(text)}}}
    }
}
impl Catalog{
    /// Lumora's own bundled offline library.
    pub fn installed()->Result<Self,String>{
        let mut lib=Self{origins:vec![Origin::Bundled],entries:vec![],brands:0,sources:vec![]};
        let index:Value=serde_json::from_slice(INDEX).map_err(|e|e.to_string())?;read_index(&mut lib,&index,0);
        lib.finish();Ok(lib)
    }
    /// A library folder (index.json + b/<shard>.json).
    #[cfg_attr(not(test),allow(dead_code))]
    pub fn open(path:&Path)->Result<Self,String>{
        let mut lib=Self{origins:vec![Origin::Folder(path.to_owned())],entries:vec![],brands:0,sources:vec![]};
        if !path.is_dir(){return Err("Choose a fixture library folder.".into())}
        if let Ok(index)=lib.json(0,"index.json"){read_index(&mut lib,&index,0)}
        if lib.entries.is_empty(){return Err("The library does not contain a fixture index.".into())}
        lib.finish();Ok(lib)
    }
    fn finish(&mut self){
        self.entries.sort_by(|a,b|a.brand.to_lowercase().cmp(&b.brand.to_lowercase()).then_with(||a.model.to_lowercase().cmp(&b.model.to_lowercase())));
        let mut brands:Vec<String>=self.entries.iter().map(|e|normalize(&e.brand)).collect();brands.sort();brands.dedup();self.brands=brands.len();
    }
    /// Indexes of entries matching every word of the query, the category and a mode with that many channels.
    pub fn search(&self,query:&str,kind:Option<&str>,channels:Option<usize>)->Vec<usize>{
        let words:Vec<String>=normalize(query).split(' ').filter(|w|!w.is_empty()).map(String::from).collect();
        self.entries.iter().enumerate().filter(|(_,e)|kind.is_none_or(|k|e.kind==k)&&channels.is_none_or(|n|e.modes.contains(&n))&&words.iter().all(|w|e.hay.contains(w.as_str()))).map(|(i,_)|i).collect()
    }
    fn json(&self,origin:usize,name:&str)->Result<Value,String>{
        let bytes=match self.origins.get(origin).ok_or("Unknown library.")?{
            Origin::Bundled=>{
                let shard=name.strip_prefix("b/").and_then(|n|n.strip_suffix(".json")).ok_or("Library entry is missing.")?;
                let table:Value=serde_json::from_slice(SHARD_TABLE).map_err(|e|e.to_string())?;
                let at=table.get(shard).and_then(Value::as_array).ok_or("Library entry is missing.")?;
                let (o,n)=(at[0].as_u64().unwrap_or(0) as usize,at[1].as_u64().unwrap_or(0) as usize);
                SHARDS.get(o..o+n).ok_or("Invalid library entry.")?.to_vec()
            }
            Origin::Folder(path)=>{let f=path.join(name);if f.metadata().map_err(|e|e.to_string())?.len()>32_000_000{return Err("Fixture shard is too large.".into())}std::fs::read(f).map_err(|e|e.to_string())?}
        };
        serde_json::from_slice(&bytes).map_err(|e|e.to_string())
    }
    pub fn modes(&self,index:usize)->Result<Vec<Profile>,String>{
        let e=self.entries.get(index).ok_or("Choose a library fixture.")?;
        let file=self.json(e.origin,&format!("b/{}.json",e.shard))?;
        let mut profiles=vec![];for m in file.get(&e.id).and_then(|f|f["modes"].as_array()).ok_or("The fixture has no modes.")?{
            if let Some(mut profile)=read_profile(&m["profile"]){
                if profile.manufacturer.is_empty() && !e.brand.is_empty(){profile.manufacturer=e.brand.clone();}
                if profile.model_name.is_empty() && !e.model.is_empty(){profile.model_name=e.model.clone();}
                if profile.gdtf_mode.is_empty(){
                    if let Some(mn)=m["name"].as_str().map(str::trim).filter(|s|!s.is_empty()){
                        profile.gdtf_mode=mn.to_owned();
                    }
                }
                profiles.push(profile)
            }
        }if profiles.is_empty(){Err("No supported mode in this fixture.".into())}else{Ok(profiles)}
    }
}
pub fn read_profile(p:&Value)->Option<Profile>{
    let channels=p["channels"].as_array()?;if channels.is_empty()||channels.len()>512{return None}
    let attrs:Vec<String>=channels.iter().map(|c|c["attr"].as_str().or(c.as_str()).unwrap_or("unused").to_owned()).collect();
    let effect=match p["visual"].as_str(){Some("laser")=>Some("Laser"),Some("fog"|"smoke")=>Some("Fog machine"),Some("hazer")=>Some("Hazer"),Some("confetti")=>Some("Confetti"),Some("co2")=>Some("CO2 jet"),Some("spark")=>Some("Spark machine"),Some("flame")=>Some("Flame machine"),_=>None};
    let kind=if let Some(k)=effect{k}else if p["visual"]=="beam"{"Beam"}else if attrs.iter().any(|a|a=="pan")||p["visual"]=="moving"{"Moving head"}else if attrs.iter().filter(|a|*a=="red").count()>1{"Pixel bar"}else if attrs.iter().any(|a|a=="red"||a=="cyan"){"Wash"}else{"Spot"};
    let mut profile=Profile::new(p["name"].as_str().unwrap_or("Imported fixture"),kind,"");profile.pan=p["panRange"].as_f64().unwrap_or(540.).clamp(1.,1440.) as f32;profile.tilt=p["tiltRange"].as_f64().unwrap_or(270.).clamp(1.,720.) as f32;
    if let Some(ranges)=channels.iter().zip(&attrs).find(|(_,a)|a.as_str()=="strobe").and_then(|(c,_)|c["ranges"].as_array()){
        profile.shutter=ranges.iter().filter_map(|r|serde_json::from_value::<ShutterRange>(r.clone()).ok()).filter(|r|r.from<=r.to).collect();
        if profile.shutter.iter().all(|r|r.kind==ShutterMode::Strobe){profile.shutter.clear();}
    }
    profile.defaults=channels.iter().zip(&attrs).map(|(c,attr)|{
        let fallback=match attr.as_str(){"red"|"green"|"blue"=>255,"pan"|"tilt"=>128,_=>0};
        let home=c["default"].as_u64().unwrap_or(fallback).min(255) as u8;
        if attr=="strobe" && profile.shutter.iter().any(|r|r.kind==ShutterMode::Closed&&(r.from..=r.to).contains(&home)){
            profile.shutter.iter().find(|r|r.kind==ShutterMode::Open).map_or(home,|r|r.from)
        }else{home}
    }).collect();
    if let Some(colors)=channels.iter().find_map(|c|c["colors"].as_array()){
        for color in colors {
            if let (Some(low),Some(high),Some(rgb))=(color["from"].as_u64(),color["to"].as_u64(),color["color"].as_str().and_then(|v|v.strip_prefix('#')).and_then(|v|u32::from_str_radix(v,16).ok())){
                if low<=high && high<=255 {profile.wheel.push((((low+high)/2) as u8,[(rgb>>16) as u8,(rgb>>8) as u8,rgb as u8]));}
            }
        }
    }
    if let Some(gobos)=channels.iter().zip(&attrs).find(|(_,a)|a.as_str()=="gobo").and_then(|(c,_)|c["gobos"].as_array()){
        profile.gobos=gobos.iter().filter_map(|g|serde_json::from_value::<crate::optics::GoboSlot>(g.clone()).ok()).filter(|g|g.from<=g.to).collect();
    }
    if let Some(ranges)=channels.iter().zip(&attrs).find(|(_,a)|a.as_str()=="prism").and_then(|(c,_)|c["ranges"].as_array()){
        profile.prism_on=ranges.iter().filter(|r|r["kind"]=="on").filter_map(|r|Some([r["from"].as_u64()?.min(255) as u8,r["to"].as_u64()?.min(255) as u8])).collect();
    }
    profile.frost_range=p["frostRange"].as_array().and_then(|arr|{
        if arr.len()!=2{return None}
        let from=arr[0].as_u64()?.min(255) as u8;
        let to=arr[1].as_u64()?.min(255) as u8;
        (from<=to).then_some([from,to])
    });
    profile.lamp_on=p["lampOn"].as_u64().map(|v|v.min(255) as u8);
    profile.lamp_off=p["lampOff"].as_u64().map(|v|v.min(255) as u8);
    profile.reset_val=p["resetVal"].as_u64().map(|v|v.min(255) as u8);
    if let Some(arr)=p["rainbowValues"].as_array(){
        profile.rainbow_vals=arr.iter().filter_map(|item|{
            let a=item.as_array()?;if a.len()<3{return None}
            Some((a[0].as_str()?.to_owned(),a[1].as_u64()?.min(512) as u16,a[2].as_u64()?.min(255) as u8))
        }).collect();
    }
    if let Some(arr)=p["ringSlots"].as_array(){
        profile.ring_slots=arr.iter().filter_map(|item|{
            let a=item.as_array()?;if a.len()<2{return None}
            Some((a[0].as_u64()?.min(255) as u8,a[1].as_str()?.to_owned()))
        }).collect();
    }
    if let Some(arr)=p["autoPrograms"].as_array(){
        profile.auto_programs=arr.iter().filter_map(|item|{
            let a=item.as_array()?;if a.len()<2{return None}
            Some((a[0].as_u64()?.min(255) as u8,a[1].as_u64()?.min(255) as u8))
        }).collect();
    }
    if let Some(arr)=p["speedLinks"].as_array(){
        profile.speed_links=arr.iter().filter_map(|item|{
            let a=item.as_array()?;if a.len()<2{return None}
            Some((a[0].as_u64()?.min(512) as u16,a[1].as_u64()?.min(512) as u16))
        }).collect();
    }
    if let Some(arr)=p["macros"].as_array(){
        profile.macros=arr.iter().filter_map(|item|{
            let a=item.as_array()?;if a.len()<2{return None}
            Some((a[0].as_u64()?.min(255) as u8,a[1].as_str()?.to_owned()))
        }).collect();
    }
    if let Some(s)=p["manufacturer"].as_str().map(str::trim).filter(|s|!s.is_empty()){profile.manufacturer=s.to_owned();}
    if let Some(s)=p["model_name"].as_str().map(str::trim).filter(|s|!s.is_empty()){profile.model_name=s.to_owned();}
    if let Some(s)=p["gdtf_mode"].as_str().map(str::trim).filter(|s|!s.is_empty()){profile.gdtf_mode=s.to_owned();}
    if let Some(s)=p["fixture_type_id"].as_str().map(str::trim).filter(|s|!s.is_empty()){profile.fixture_type_id=s.to_owned();}
    if let Some(s)=p["gdtf_spec"].as_str().map(str::trim).filter(|s|!s.is_empty()){profile.gdtf_spec=s.to_owned();}
    profile.unverified|=p["unverified"].as_bool().unwrap_or(false);
    profile.labels=channels.iter().enumerate().map(|(i,c)|c["label"].as_str().unwrap_or(&attrs[i]).to_string()).collect();profile.channels=attrs;Some(profile)
}


/// Earlier imports identified built-in modes only by a generated label and their channel layout.
pub fn restore_beam_modes(show:&mut crate::model::Show) {
    use std::sync::OnceLock;
    static MODES:OnceLock<Vec<Profile>>=OnceLock::new();
    for p in &mut show.profiles {
        let prefix=format!("{} · {} ch (",p.kind,p.channels.len());
        let generated=p.name.strip_prefix(&prefix).and_then(|n|n.strip_suffix(')')).is_some_and(|n|n.parse::<usize>().is_ok());
        if !generated || !matches!(p.kind.as_str(),"Moving head"|"Beam") || !p.gobos.is_empty(){continue}
        let modes=MODES.get_or_init(||{
            let source:std::collections::BTreeMap<String,Value>=serde_json::from_str(include_str!("builtin_modes.json")).expect("bundled fixture modes");
            source.values().filter_map(read_profile).collect()
        });
        let mut matches=modes.iter().filter(|m|m.channels==p.channels && m.pan==p.pan && m.tilt==p.tilt);
        let Some(mode)=matches.next() else{continue};
        if mode.kind!="Beam" || matches.next().is_some(){continue}
        p.kind=mode.kind.clone();p.gobos=mode.gobos.clone();
        if p.prism_on.is_empty(){p.prism_on.clone_from(&mode.prism_on);}
    }
}

#[cfg(test)]
mod catalog_extension_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn catalog_modes_populate_identity_and_preserve_extended_profile_invariants() {
        let lib = Catalog::installed().expect("bundled catalog");
        let modes = lib.modes(0).expect("first fixture modes");
        let p = &modes[0];
        assert!(!p.manufacturer.is_empty());
        assert!(!p.model_name.is_empty());
        assert!(p.channel_functions.is_empty());
        assert!(p.geometries.is_empty());
        assert!(p.cells().is_empty());
        assert!(p.validate_startup_safety().is_ok());

        let raw = read_profile(&json!({
            "name": "Raw Mode",
            "manufacturer": "Acme",
            "model_name": "Spot 200",
            "gdtf_mode": "16ch",
            "channels": [{"attr": "dimmer", "default": 0}, {"attr": "red", "default": 255}]
        }))
        .expect("read_profile");
        assert_eq!(raw.manufacturer, "Acme");
        assert_eq!(raw.model_name, "Spot 200");
        assert_eq!(raw.gdtf_mode, "16ch");
        assert!(raw.validate_extensions().is_ok());
    }
}
