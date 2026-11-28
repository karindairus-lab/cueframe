use eframe::egui::{self, *};
pub const BG:Color32=Color32::from_rgb(10,12,16);
pub const PANEL:Color32=Color32::from_rgb(18,21,28);
pub const LIFT:Color32=Color32::from_rgb(25,29,39);
pub const EDGE:Color32=Color32::from_rgb(41,47,61);
pub const INK:Color32=Color32::from_rgb(231,234,241);
pub const MUTED:Color32=Color32::from_rgb(153,163,183);
pub const VIOLET:Color32=Color32::from_rgb(179,139,255);
pub const PURPLE:Color32=Color32::from_rgb(116,63,191);
pub const TEAL:Color32=Color32::from_rgb(93,220,199);
pub const ALERT:Color32=Color32::from_rgb(245,123,120);
pub fn color(c:[u8;3])->Color32{Color32::from_rgb(c[0],c[1],c[2])}
pub fn setup(ctx:&Context){
    let mut fonts=FontDefinitions::default();
    #[cfg(target_os="macos")]
    if let Ok(data)=std::fs::read("/System/Library/Fonts/SFNS.ttf"){
        fonts.font_data.insert("System UI".into(),std::sync::Arc::new(FontData::from_owned(data)));fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0,"System UI".into());
    }
    ctx.set_fonts(fonts);let mut s=(*ctx.style()).clone();s.visuals=Visuals::dark();s.visuals.panel_fill=BG;s.visuals.window_fill=PANEL;s.visuals.extreme_bg_color=BG;s.visuals.faint_bg_color=LIFT;s.visuals.override_text_color=Some(INK);s.visuals.selection.bg_fill=PURPLE;s.visuals.selection.stroke=Stroke::new(1_f32,INK);
    s.visuals.widgets.inactive.bg_fill=LIFT;s.visuals.widgets.inactive.weak_bg_fill=LIFT;s.visuals.widgets.inactive.bg_stroke=Stroke::new(1_f32,EDGE);
    s.visuals.widgets.hovered.bg_fill=Color32::from_rgb(43,44,61);s.visuals.widgets.hovered.weak_bg_fill=Color32::from_rgb(43,44,61);s.visuals.widgets.active.bg_fill=PURPLE;
    s.visuals.widgets.noninteractive.bg_stroke=Stroke::new(1_f32,EDGE);s.visuals.window_stroke=Stroke::new(1_f32,EDGE);s.spacing.item_spacing=vec2(7.,7.);s.spacing.button_padding=vec2(10.,6.);s.spacing.slider_width=115.;
    for (ty,size) in [(TextStyle::Body,14.),(TextStyle::Button,13.),(TextStyle::Small,11.),(TextStyle::Heading,22.)]{s.text_styles.insert(ty,FontId::proportional(size));}
    ctx.set_style(s);
}
pub fn panel(c:Color32,m:i8)->Frame{Frame::new().fill(c).inner_margin(Margin::same(m))}
pub fn heading(ui:&mut Ui,s:&str){ui.label(RichText::new(s).size(20.).strong().color(INK));}
pub fn small(ui:&mut Ui,s:impl Into<String>){ui.label(RichText::new(s).size(12.).color(MUTED));}
pub fn cap(ui:&mut Ui,s:&str){ui.label(RichText::new(s).size(11.).strong().color(MUTED));}
pub fn primary(ui:&mut Ui,s:&str)->Response{ui.add(Button::new(RichText::new(s).strong().color(Color32::WHITE)).fill(PURPLE).stroke(Stroke::NONE).min_size(vec2(0.,27.)))}
pub fn pill(ui:&mut Ui,s:&str,on:bool)->Response{ui.add(Button::new(RichText::new(s).size(12.).color(if on{VIOLET}else{MUTED})).fill(if on{Color32::from_rgb(43,34,62)}else{Color32::TRANSPARENT}).stroke(Stroke::new(1_f32,if on{Color32::from_rgb(89,64,120)}else{EDGE})).min_size(vec2(0.,25.)))}
pub fn badge(ui:&mut Ui,dot:Color32,s:&str){ui.horizontal(|ui|{ui.spacing_mut().item_spacing.x=6.;let (r,_)=ui.allocate_exact_size(vec2(7.,10.),Sense::hover());ui.painter().circle_filled(r.center(),3.,dot);small(ui,s);});}
pub fn icon(p:&Painter,center:Pos2,size:f32,name:&str,col:Color32){
    let cv=|x:f32,y:f32|center+vec2(x-8.,y-8.)*(size/16.);let st=Stroke::new(if size>=17.{1.55_f32}else{1.25_f32},col);
    let line=|a:(f32,f32),b:(f32,f32)|{p.line_segment([cv(a.0,a.1),cv(b.0,b.1)],st);};
    let path=|coords:&[(f32,f32)]|{p.add(Shape::line(coords.iter().map(|a|cv(a.0,a.1)).collect(),st));};
    match name{
        "3D Stage"|"Cube"=>{path(&[(8.,1.),(14.,4.5),(14.,11.3),(8.,15.),(2.,11.3),(2.,4.5),(8.,1.)]);path(&[(2.,4.5),(8.,8.),(14.,4.5)]);line((8.,8.),(8.,15.));}
        "Patch"=>{for (x,y) in [(2.,2.),(9.,2.),(2.,9.),(9.,9.)]{p.rect_stroke(Rect::from_two_pos(cv(x,y),cv(x+4.5,y+4.5)),1.,st,StrokeKind::Middle);}}
        "Live"=>for (x,h) in [(3.,5.),(8.,10.),(13.,7.)]{line((x,2.),(x,14.));line((x-1.8,h),(x+1.8,h));p.circle_filled(cv(x,h),1.8*size/16.,col);},
        "Scenes"=>{for (x,y) in [(2.,3.),(8.,6.)]{p.rect_stroke(Rect::from_min_size(cv(x,y),vec2(6.5,7.)*(size/16.)),1.,st,StrokeKind::Middle);}}
        "MIDI"=>{p.rect_stroke(Rect::from_two_pos(cv(1.,4.),cv(15.,13.)),1.,st,StrokeKind::Middle);for x in [4.5,8.,11.5]{line((x,4.),(x,11.));}}
        "Cues"=>{path(&[(2.,3.),(13.,3.),(13.,6.),(6.,6.),(6.,10.),(14.,10.)]);line((2.,13.),(9.,13.));}
        "Pixels"=>{for i in 0..3{for j in 0..3{p.rect_filled(Rect::from_center_size(cv(3.+i as f32*5.,3.+j as f32*5.),vec2(2.8,2.8)*(size/16.)),0.5,col);}}}
        "Outputs"=>{line((2.,8.),(7.,8.));path(&[(8.,2.),(8.,5.),(12.,5.)]);path(&[(8.,14.),(8.,11.),(12.,11.)]);line((8.,5.),(8.,11.));for (x,y) in [(3.,8.),(13.,5.),(13.,11.)]{p.circle_stroke(cv(x,y),1.8*size/16.,st);}}
        "Fixture"=>{path(&[(4.,2.),(11.,2.),(13.,4.),(12.,8.),(7.,11.),(4.,9.),(2.,6.),(4.,2.)]);path(&[(3.,8.),(4.,12.),(9.,13.),(11.,11.)]);line((7.,13.),(7.,15.));line((4.,15.),(10.,15.));}
        "Play"=>{p.add(Shape::convex_polygon(vec![cv(4.,2.),cv(14.,8.),cv(4.,14.)],col,Stroke::NONE));}
        "Grid"=>{for x in [4.,10.]{line((x,1.),(x,15.));line((1.,x),(15.,x));}}
        "Save"=>{path(&[(2.,2.),(12.,2.),(14.,4.),(14.,14.),(2.,14.),(2.,2.)]);path(&[(5.,2.),(5.,6.),(11.,6.),(11.,2.)]);path(&[(5.,13.),(5.,9.),(11.,9.),(11.,13.)]);}
        "Folder"=>{path(&[(1.,4.),(6.,4.),(8.,6.),(15.,6.),(14.,13.),(1.,13.),(1.,4.)]);}
        _=>{p.circle_stroke(center,5.*size/16.,st);}
    }
}
pub fn brand(ui:&mut Ui){let (r,_)=ui.allocate_exact_size(vec2(29.,30.),Sense::hover());let p=ui.painter();let t=r.min;
    for (i,col) in [VIOLET,Color32::from_rgb(143,84,233),Color32::from_rgb(106,64,172)].into_iter().enumerate(){
        let y=i as f32*6.;p.add(Shape::convex_polygon(vec![t+vec2(3.,10.+y),t+vec2(16.,3.+y),t+vec2(25.,7.+y),t+vec2(12.,14.+y)],col,Stroke::NONE));}
    ui.label(RichText::new("Cueframe").size(21.).strong());}
pub fn tab(ui:&mut Ui,name:&str,active:bool,compact:bool)->Response{
    let text=ui.painter().layout_no_wrap(name.into(),FontId::proportional(14.),if active{INK}else{MUTED});
    let w=if compact{35.}else{text.size().x+47.};let (r,res)=ui.allocate_exact_size(vec2(w,39.),Sense::click());let p=ui.painter();
    if res.hovered()||active{p.rect_filled(r,3.,if active{Color32::from_rgb(28,26,39)}else{LIFT});}
    icon(p,pos2(r.left()+if compact{17.}else{16.},r.center().y),17.,name,if active{VIOLET}else{MUTED});
    if !compact{p.galley(pos2(r.left()+32.,r.center().y-text.size().y/2.),text,INK);}
    if active{p.rect_filled(Rect::from_min_max(pos2(r.left()+5.,r.bottom()-2.),pos2(r.right()-5.,r.bottom())),1.,VIOLET);}
    res.on_hover_text(name)
}
pub fn pct(ui:&mut Ui,label:&str,val:&mut f32)->bool{
    ui.horizontal(|ui|{ui.label(label);ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.monospace(format!("{}%",(*val*100.).round() as i32));});});
    let w=ui.available_width();ui.spacing_mut().slider_width=w;ui.add(egui::Slider::new(val,0.0..=1.0).show_value(false)).changed()
}
/// A named full-width slider with its value written on the right, like `pct`.
pub fn level<N:egui::emath::Numeric>(ui:&mut Ui,label:&str,val:&mut N,range:std::ops::RangeInclusive<N>,shown:String)->bool{
    ui.horizontal(|ui|{ui.label(label);ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.monospace(shown);});});
    let w=ui.available_width();ui.spacing_mut().slider_width=w;ui.add(egui::Slider::new(val,range).show_value(false)).changed()
}
pub fn field(ui:&mut Ui,label:&str,val:&mut f32,range:std::ops::RangeInclusive<f32>,suffix:&str)->bool{
    ui.horizontal(|ui|{ui.label(RichText::new(label).size(13.).color(MUTED));ui.with_layout(Layout::right_to_left(Align::Center),|ui|ui.add(DragValue::new(val).speed(0.05).range(range).max_decimals(2).suffix(suffix)).changed()).inner}).inner
}

