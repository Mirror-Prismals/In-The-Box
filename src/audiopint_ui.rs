use super::*;
use egui_baseview::egui::{self,Color32,Pos2,Rect,Vec2,Stroke,Sense,Align2,FontId};
use std::time::Duration;
pub struct Panel{editor:bool,bubbles:Vec<egui::TextureHandle>,track:usize,track_drag:Option<usize>,pattern_drag:Option<(usize,Pos2,Track)>,controls:Arc<Controls>,texture:Option<egui::TextureHandle>,undo:Vec<Score>,redo:Vec<Score>,selected:Option<(usize,usize)>,drag:Option<(usize,usize,bool,Note,Pos2)>,edit_start:Option<Score>,pointer:Option<Pos2>,motion_at:f64,chain:usize,error:String,zoom:f32,snap:f64,low:u8,phase:f32,last_time:f64}
fn color(v:f32,a:u8)->Color32{let h=v.rem_euclid(1.)*6.;let x=(1.-(h%2.-1.).abs())*255.;let(r,g,b)=match h as i32{0=>(255.,x,60.),1=>(x,255.,60.),2=>(60.,255.,x),3=>(60.,x,255.),4=>(x,60.,255.),_=>(255.,60.,x)};Color32::from_rgba_unmultiplied(r as u8,g as u8,b as u8,a)}
fn set<P:Param>(host:Option<&Arc<dyn GuiContext>>,p:&P,value:P::Plain){if let Some(h)=host{let s=ParamSetter::new(h.as_ref());s.begin_set_parameter(p);s.set_parameter(p,value);s.end_set_parameter(p);}}
impl Panel{
 pub fn new(controls:Arc<Controls>,chain:usize)->Self{Self{editor:false,bubbles:vec![],track:0,track_drag:None,pattern_drag:None,controls,texture:None,undo:vec![],redo:vec![],selected:None,drag:None,edit_start:None,pointer:None,motion_at:-100.,chain,error:String::new(),zoom:70.,snap:0.25,low:48,phase:0.,last_time:0.}}
 fn commit(&mut self,before:Score,after:Score,host:Option<&Arc<dyn GuiContext>>){if before==after{return;}match self.controls.score.write(after){Ok(())=>{self.undo.push(before);if self.undo.len()>64{self.undo.remove(0);}self.redo.clear();self.error.clear();set(host,&self.controls.revision,(self.controls.revision.value()+1)%1000001);},Err(e)=>self.error=e}}
 fn background(&mut self,ui:&mut egui::Ui,rect:Rect,score:&Score){
  if self.texture.is_none(){if let Ok(im)=image::load_from_memory(include_bytes!("../assets/audiopint/optical-oasis.png")){let im=im.to_rgba8();self.texture=Some(ui.ctx().load_texture("audiopint-optical-oasis",egui::ColorImage::from_rgba_unmultiplied([im.width()as usize,im.height()as usize],im.as_raw()),egui::TextureOptions::LINEAR));}}
  if let Some(t)=&self.texture{let now=ui.input(|i|i.time);if score.motion{self.phase+=(now-self.last_time).clamp(0.,0.1)as f32*score.speed;}self.last_time=now;let time=self.phase;let mut mesh=egui::Mesh::with_texture(t.id());for y in 0..=18{for x in 0..=32{let u=x as f32/32.;let v=y as f32/18.;let r=(u*u+(1.-v)*(1.-v)).sqrt();let wave=(r*11.-time*0.35).sin();let uv=egui::pos2((u+wave*0.008*(v*7.+time*0.2).sin()).clamp(0.,1.),(v+wave*0.009*(u*6.-time*0.15).cos()).clamp(0.,1.));mesh.vertices.push(egui::epaint::Vertex{pos:rect.min+rect.size()*egui::vec2(u,v),uv,color:Color32::WHITE});}}
   for y in 0..18{for x in 0..32{let a=y*33+x;mesh.indices.extend_from_slice(&[a,a+1,a+33,a+1,a+34,a+33]);}}ui.painter().add(egui::Shape::mesh(mesh));
  }if score.motion{ui.ctx().request_repaint_after(Duration::from_millis(33));}
 }
 fn bubble(&mut self,ui:&egui::Ui,p:&egui::Painter,r:Rect,selected:bool){
  if self.bubbles.is_empty(){for(name,bytes)in [("short",include_bytes!("../assets/audiopint/bubble-short.png").as_slice()),("medium",include_bytes!("../assets/audiopint/bubble-medium.png").as_slice()),("long",include_bytes!("../assets/audiopint/bubble-long.png").as_slice()),("sustained",include_bytes!("../assets/audiopint/bubble-sustained.png").as_slice())]{let im=image::load_from_memory(bytes).expect("embedded Mirror bubble artwork").to_rgba8();self.bubbles.push(ui.ctx().load_texture(name,egui::ColorImage::from_rgba_premultiplied([im.width()as usize,im.height()as usize],im.as_raw()),egui::TextureOptions::LINEAR));}}
  let ratios=[1.25f32,2.5,5.,10.];let ratio=r.width()/r.height();let family=(0..4).min_by(|a,b|(ratios[*a]/ratio).ln().abs().total_cmp(&(ratios[*b]/ratio).ln().abs())).unwrap();
  let frame=(ui.input(|i|i.time)*3.)as usize%8;let image=Rect::from_center_size(r.center(),egui::vec2(r.width()*1.06,r.height()*32./18.));
  p.image(self.bubbles[family].id(),image,Rect::from_min_max(egui::pos2(0.,frame as f32/8.),egui::pos2(1.,(frame+1)as f32/8.)),Color32::WHITE);
  if selected{p.rect_stroke(r.expand(2.),3.,Stroke::new(1.,Color32::from_rgba_unmultiplied(32,94,127,180)),egui::StrokeKind::Outside);}
  ui.ctx().request_repaint_after(Duration::from_millis(80));
 }
 fn timeline(&mut self,ui:&mut egui::Ui,score:&mut Score,before:&Score,length:f64,head:f32,changed:&mut bool,ink:f32,pointer:Option<Pos2>){
  ui.label(egui::RichText::new("TIMELINE").strong());
  let width=(ui.available_width()-110.).max(200.);let scale=width/length as f32;let mut reorder=None;
  let overlay=ui.available_rect_before_wrap();ui.painter().rect_filled(overlay,8.,Color32::from_rgba_unmultiplied(230,247,255,20));ui.painter().rect_stroke(overlay,8.,Stroke::new(0.7,Color32::from_white_alpha(55)),egui::StrokeKind::Inside);
  egui::ScrollArea::vertical().id_salt("audiopint-timeline").max_height(ui.available_height()).show(ui,|ui|{
   let(r,_)=ui.allocate_exact_size(egui::vec2(width+100.,20.),Sense::hover());for bar in 0..=(length/4.).ceil()as usize{ui.painter().text(egui::pos2(r.left()+100.+bar as f32*4.*scale,r.center().y),Align2::LEFT_CENTER,format!("{}",bar+1),FontId::proportional(11.),Color32::from_rgb(25,59,81));}
   for ti in 0..score.tracks.len(){let t=&mut score.tracks[ti];let(row,_)=ui.allocate_exact_size(egui::vec2(width+100.,if t.cc{88.}else{64.}),Sense::hover());let side=if t.cc{72.}else{48.};let handle=Rect::from_min_size(egui::pos2(row.left()+20.,row.center().y-side/2.),Vec2::splat(side));let h=ui.interact(handle,ui.id().with(("track-handle",ti)),Sense::click_and_drag());
    ui.painter().rect_filled(handle,0.,Color32::from_white_alpha(if self.track==ti{185}else{105}));ui.painter().rect_stroke(handle,0.,Stroke::new(1.,Color32::from_rgba_unmultiplied(25,59,81,if t.muted{60}else{180})),egui::StrokeKind::Inside);ui.painter().text(handle.center(),Align2::CENTER_CENTER,format!("{}\n{}",ti+1,if t.cc{"CC"}else{"MIDI"}),FontId::proportional(11.),Color32::from_rgb(25,59,81));
    if h.clicked(){self.track=ti;self.selected=None;self.editor=true;}if h.drag_started(){self.track_drag=Some(ti);}if ui.input(|i|i.pointer.any_released())&&row.contains(ui.input(|i|i.pointer.hover_pos()).unwrap_or(Pos2::ZERO)){if let Some(from)=self.track_drag.take(){if from!=ti{reorder=Some((from,ti));}}}
    h.on_hover_text(format!("{} · Click to edit · Drag to reorder · Right-click for mute",t.name)).context_menu(|ui|{ui.checkbox(&mut t.muted,"Mute track");});
    let lane=Rect::from_min_max(egui::pos2(row.left()+100.,row.top()),row.max);let p=ui.painter().with_clip_rect(lane);p.line_segment([lane.left_bottom(),lane.right_bottom()],Stroke::new(0.5,Color32::from_white_alpha(65)));
    p.text(lane.left_top()+egui::vec2(5.,2.),Align2::LEFT_TOP,&t.name,FontId::proportional(11.),Color32::from_rgb(25,59,81));
    grid(&p,lane,scale,lane.height(),self.snap,ink,pointer);
    let body=lane.shrink2(egui::vec2(0.,15.));
    if t.cc{if let Some(take)=t.takes.get(t.active){rainbow(&p,body,scale,&take.points,if t.muted{65}else{235});}}else{for n in &t.notes{let nr=Rect::from_min_size(egui::pos2(body.left()+n.beat as f32*scale,body.center().y-(n.pitch as f32-60.)*0.6),egui::vec2((n.length as f32*scale).max(5.),12.));self.bubble(ui,&p,nr,false);}}
    let x=lane.left()+head*scale;p.line_segment([egui::pos2(x,lane.top()),egui::pos2(x,lane.bottom())],Stroke::new(1.,Color32::WHITE));
    let r=ui.interact(lane,ui.id().with(("timeline-pattern",ti)),Sense::click_and_drag());if r.clicked(){self.track=ti;self.selected=None;self.editor=true;}if r.drag_started(){self.track=ti;self.edit_start=Some(before.clone());self.pattern_drag=Some((ti,ui.input(|i|i.pointer.press_origin()).unwrap_or(lane.min),t.clone()));}
    if r.dragged(){if let Some((index,origin,original))=&self.pattern_drag{if *index==ti{let delta=((r.interact_pointer_pos().unwrap_or(*origin).x-origin.x)as f64/scale as f64/self.snap).round()*self.snap;*t=shift_pattern(original,delta,length);*changed=true;}}}
    if r.drag_stopped(){self.pattern_drag=None;}
   }
  });
  if let Some((from,to))=reorder{let t=score.tracks.remove(from);score.tracks.insert(to,t);self.track=to;self.selected=None;}
  if !ui.input(|i|i.pointer.primary_down()){self.track_drag=None;}
  ui.separator();
 }
 pub fn draw(&mut self,ui:&mut egui::Ui,host:Option<&Arc<dyn GuiContext>>){
  let mut score=self.controls.score.read();let before=score.clone();let rect=ui.available_rect_before_wrap();self.background(ui,rect,&score);
  let now=ui.input(|i|i.time);let pointer=ui.input(|i|i.pointer.hover_pos());if pointer.is_some_and(|a|self.pointer.is_none_or(|b|a.distance(b)>0.5)){self.motion_at=now;}self.pointer=pointer;
  let ink=(-(now-self.motion_at)as f32*3.).exp().clamp(0.,1.);if ink>0.01{ui.ctx().request_repaint_after(Duration::from_millis(33));}
  let mut history_action=false;let text=Color32::from_rgb(25,59,81);ui.visuals_mut().override_text_color=Some(text);
  {let v=ui.visuals_mut();v.widgets.inactive.bg_fill=Color32::from_white_alpha(180);v.widgets.inactive.weak_bg_fill=Color32::from_white_alpha(150);v.widgets.inactive.fg_stroke.color=text;v.widgets.hovered.bg_fill=Color32::from_rgb(218,243,255);v.widgets.hovered.weak_bg_fill=Color32::from_rgb(218,243,255);v.widgets.hovered.fg_stroke.color=text;v.widgets.active.bg_fill=Color32::from_rgb(166,218,249);v.widgets.active.weak_bg_fill=Color32::from_rgb(166,218,249);v.widgets.active.fg_stroke.color=text;v.selection.bg_fill=Color32::from_rgb(161,213,241);v.selection.stroke.color=text;v.extreme_bg_color=Color32::from_white_alpha(160);}
  ui.horizontal_wrapped(|ui|{
   ui.label(egui::RichText::new("AUDIOPINT").strong().size(24.));
   let playing=self.controls.running.load(Ordering::Relaxed)||self.controls.play.value();if ui.button(if playing{"■ Stop"}else{"▶ Play"}).clicked(){if playing{self.controls.stop.store(true,Ordering::Relaxed);}set(host,&self.controls.play,!playing);}
   for(p,label)in [(&self.controls.trigger,"Note retrigger"),(&self.controls.transpose,"Key transpose"),(&self.controls.sync,"Host sync")]{let mut value=p.value();if ui.checkbox(&mut value,label).changed(){set(host,p,value);}}
   let mut bpm=self.controls.bpm.value();if ui.add(egui::DragValue::new(&mut bpm).range(20. ..=300.).prefix("BPM ")).changed(){set(host,&self.controls.bpm,bpm);}
   let mut beats=self.controls.beats.value();if ui.add(egui::DragValue::new(&mut beats).range(1. ..=256.).prefix("Beats ")).changed(){set(host,&self.controls.beats,beats);}
   let mut root=self.controls.root.value();if ui.add(egui::DragValue::new(&mut root).range(0..=127).prefix("Root ")).changed(){set(host,&self.controls.root,root);}
  });
  ui.horizontal_wrapped(|ui|{
   if ui.add_enabled(score.tracks.len()<MAX_TRACKS,egui::Button::new("+ MIDI")).clicked(){score.tracks.push(Track{name:format!("MIDI {}",score.tracks.len()+1),..Default::default()});}
   if ui.add_enabled(score.tracks.len()<MAX_TRACKS,egui::Button::new("+ CC")).clicked(){score.tracks.push(Track{name:format!("CC {}",score.tracks.len()+1),cc:true,..Default::default()});}
   if ui.add_enabled(!self.undo.is_empty(),egui::Button::new("Undo")).clicked(){history_action=true;if let Some(s)=self.undo.pop(){self.redo.push(score.clone());score=s;self.controls.score.write(score.clone()).ok();set(host,&self.controls.revision,(self.controls.revision.value()+1)%1000001);}}
   if ui.add_enabled(!self.redo.is_empty(),egui::Button::new("Redo")).clicked(){history_action=true;if let Some(s)=self.redo.pop(){self.undo.push(score.clone());score=s;self.controls.score.write(score.clone()).ok();set(host,&self.controls.revision,(self.controls.revision.value()+1)%1000001);}}
   ui.checkbox(&mut score.motion,"Vapor motion");ui.add(egui::Slider::new(&mut score.speed,0.03..=1.).text("Speed"));
   ui.add(egui::Slider::new(&mut self.zoom,25. ..=160.).text("Zoom"));
   egui::ComboBox::from_id_salt("audiopint-snap").selected_text(format!("Snap 1/{}",(4./self.snap)as u32)).show_ui(ui,|ui|{for s in [1.,0.5,0.25,0.125,0.0625]{ui.selectable_value(&mut self.snap,s,format!("1/{}",(4./s)as u32));}});
   ui.add(egui::DragValue::new(&mut self.low).range(0..=104).prefix("Lowest note "));
  });
  if self.editor{if ui.button("← Timeline").clicked() || (ui.input(|i|i.key_pressed(egui::Key::Escape))&&!ui.ctx().wants_keyboard_input()){self.editor=false;self.selected=None;}ui.label("Editor: click to draw · Drag to move / resize · Right-click to delete · Comp: Alt-click a take");}else{ui.label("Click a track handle or pattern to open its editor · Drag handles to reorder · Drag patterns to move");}
  let root=ui.ctx().data(|d|d.get_temp::<Arc<crate::rack::Rack>>(egui::Id::new("audiopint-rack")));
  let targets:Vec<_>=root.as_ref().map(|r|(0..2).flat_map(|chain|{let c=r.chain(chain);c.order().into_iter().take(5).enumerate().filter_map(move|(pos,index)|if c.enabled(index)&&index!=14{Some((chain*crate::rack::SLOT_COUNT+index,format!("{}{} · {}",['A','B'][chain],pos+1,super::super::ui::module_title(index))))}else{None})}).collect()).unwrap_or_default();
  let length=self.controls.beats.value()as f64;let width=length as f32*self.zoom;let snap=self.snap;let low=self.low;let head=f32::from_bits(self.controls.head.load(Ordering::Relaxed));let mut remove_track=None;let mut changed_gesture=false;
  self.track=self.track.min(score.tracks.len().saturating_sub(1));let show_editor=self.editor&&!score.tracks.is_empty();
  if !show_editor{self.timeline(ui,&mut score,&before,length,head,&mut changed_gesture,ink,pointer);}else{
  ui.label(egui::RichText::new(if score.tracks.get(self.track).is_some_and(|t|t.cc){"CC EDITOR / COMP LANES"}else{"PIANO ROLL"}).strong());
  egui::ScrollArea::both().id_salt(("audiopint-scroll",self.chain)).show(ui,|ui|{
   ui.set_min_width(width.max(ui.available_width()));
   let(ruler,_)=ui.allocate_exact_size(egui::vec2(width,24.),Sense::hover());for bar in 0..=(length/4.).ceil()as usize{ui.painter().text(egui::pos2(ruler.left()+bar as f32*4.*self.zoom+4.,ruler.center().y),Align2::LEFT_CENTER,format!("{}",bar+1),FontId::proportional(12.),Color32::from_rgba_unmultiplied(25,59,81,170));}
   for ti in 0..score.tracks.len(){
    if ti!=self.track{continue;}let t=&mut score.tracks[ti];ui.push_id(ti,|ui|{
     ui.horizontal_wrapped(|ui|{
      ui.add(egui::TextEdit::singleline(&mut t.name).desired_width(130.));let mut enabled=!t.muted;if ui.checkbox(&mut enabled,"On").changed(){t.muted=!enabled;}
      egui::ComboBox::from_id_salt("target").selected_text(targets.iter().find(|(id,_)|*id==t.target).map(|(_,n)|n.as_str()).unwrap_or("Choose rack destination")).show_ui(ui,|ui|{for(id,name)in &targets{if !t.cc&&!crate::rack::is_midi(*id%crate::rack::SLOT_COUNT){continue;}if ui.selectable_value(&mut t.target,*id,name).changed(){t.parameter=None;}}});
      ui.add(egui::DragValue::new(&mut t.channel).range(0..=15).prefix("Channel "));
      if t.cc{ui.add(egui::DragValue::new(&mut t.controller).range(0..=127).prefix("CC "));
       if let Some(r)=&root{let entries=super::super::ui::rack_connections_ui::targets(r,t.target);egui::ComboBox::from_id_salt("parameter").selected_text(t.parameter.and_then(|p|entries.iter().find(|e|e.0==p).map(|e|e.1.as_str())).unwrap_or("MIDI CC")).show_ui(ui,|ui|{ui.selectable_value(&mut t.parameter,None,"MIDI CC");for(id,name)in entries{ui.selectable_value(&mut t.parameter,Some(id),name);}});if t.parameter.is_some(){ui.add(egui::Slider::new(&mut t.depth,-1. ..=1.).text("Depth"));}}
       if ui.add_enabled(t.takes.len()<8,egui::Button::new("+ comp lane")).clicked(){t.takes.push(Take::default());}
       if ui.button("Clear comp").clicked(){t.regions.clear();}
      }
      if ui.button("× Track").clicked(){remove_track=Some(ti);}
     });
     if !t.cc{
      let (field,response)=ui.allocate_exact_size(egui::vec2(width,336.),Sense::click_and_drag());let painter=ui.painter().with_clip_rect(field.intersect(ui.clip_rect()));
      painter.rect_filled(field,8.,Color32::from_rgba_unmultiplied(230,247,255,20));
      grid(&painter,field,self.zoom,14.,snap,ink,pointer);
      for pitch in (low..low+24).step_by(12){let y=field.bottom()-(pitch-low)as f32*14.;painter.text(egui::pos2(field.left()+4.,y-8.),Align2::LEFT_TOP,format!("C{}",pitch/12-1),FontId::proportional(11.),text);}
      let mut remove=None;let mut hit=false;
      for ni in 0..t.notes.len(){let n=&mut t.notes[ni];let nr=Rect::from_min_size(egui::pos2(field.left()+n.beat as f32*self.zoom,field.bottom()-(n.pitch as f32-low as f32+1.)*14.),egui::vec2((n.length as f32*self.zoom).max(12.),13.));let r=ui.interact(nr.expand2(egui::vec2(1.,2.)),ui.id().with(("note",ni)),Sense::click_and_drag());hit|=r.hovered()||r.dragged();
       self.bubble(ui,&painter,nr,self.selected==Some((ti,ni)));
       if r.clicked(){self.selected=Some((ti,ni));}if r.secondary_clicked(){remove=Some(ni);}
       if r.drag_started(){let p=ui.input(|i|i.pointer.press_origin()).unwrap_or(nr.center());self.drag=Some((ti,ni,p.x>nr.right()-8.,n.clone(),p));self.edit_start=Some(before.clone());self.selected=Some((ti,ni));}
       if r.dragged(){if let Some((tr,no,resize,original,origin))=&self.drag{if *tr==ti&&*no==ni{let d=r.interact_pointer_pos().unwrap_or(*origin)-*origin;if *resize{n.length=((original.length+d.x as f64/self.zoom as f64)/snap).round().max(1.)*snap;}else{n.beat=((original.beat+d.x as f64/self.zoom as f64)/snap).round().max(0.)*snap;n.pitch=(original.pitch as f32-d.y/14.).round().clamp(0.,127.)as u8;}changed_gesture=true;}}}
       if r.drag_stopped(){self.drag=None;}
      }
      if response.clicked()&&!hit{if let Some(p)=response.interact_pointer_pos(){let beat=((p.x-field.left())as f64/self.zoom as f64/snap).floor().max(0.)*snap;let pitch=(low as f32+(field.bottom()-p.y)/14.).floor().clamp(0.,127.)as u8;t.notes.push(Note{beat,length:snap,pitch,velocity:0.8});self.selected=Some((ti,t.notes.len()-1));}}
      if let Some(i)=remove{t.notes.remove(i);self.selected=None;}
      if let Some((tr,n))=self.selected{if tr==ti{if let Some(note)=t.notes.get_mut(n){ui.horizontal(|ui|{ui.label(format!("Note {}",note.pitch));ui.add(egui::Slider::new(&mut note.velocity,0.01..=1.).text("Velocity"));ui.add(egui::DragValue::new(&mut note.length).range(snap..=256.).speed(snap).prefix("Length "));});}}}
      let x=field.left()+head*self.zoom;painter.line_segment([egui::pos2(x,field.top()),egui::pos2(x,field.bottom())],Stroke::new(1.5,Color32::from_white_alpha(200)));
     }else{
      for take in 0..t.takes.len(){ui.horizontal(|ui|{ui.selectable_value(&mut t.active,take,format!("Take {}",take+1));});let(field,response)=ui.allocate_exact_size(egui::vec2(width,80.),Sense::click_and_drag());let painter=ui.painter().with_clip_rect(field.intersect(ui.clip_rect()));painter.rect_filled(field,6.,Color32::from_rgba_unmultiplied(255,255,255,if take==t.active{24}else{8}));grid(&painter,field,self.zoom,20.,snap,ink,pointer);
       for r in t.regions.iter().filter(|r|r.take==take){painter.rect_filled(Rect::from_min_max(egui::pos2(field.left()+r.start as f32*self.zoom,field.top()),egui::pos2(field.left()+r.end as f32*self.zoom,field.bottom())),0.,color(take as f32/8.,30));}
       let points=&mut t.takes[take].points;rainbow(&painter,field,self.zoom,points,235);
       let mut hit=false;let mut remove=None;
       for pi in 0..points.len(){let p=&mut points[pi];let pos=egui::pos2(field.left()+p.beat as f32*self.zoom,field.bottom()-p.value*80.);painter.circle_filled(pos,4.,color(p.value*0.85,240));let r=ui.interact(Rect::from_center_size(pos,Vec2::splat(13.)),ui.id().with(("cc",take,pi)),Sense::click_and_drag());hit|=r.hovered()||r.dragged();if r.secondary_clicked(){remove=Some(pi);}if r.drag_started(){self.edit_start=Some(before.clone());}if r.dragged(){if let Some(pos)=r.interact_pointer_pos(){p.beat=(((pos.x-field.left())as f64/self.zoom as f64/snap).round()*snap).clamp(0.,length);p.value=((field.bottom()-pos.y)/80.).clamp(0.,1.);changed_gesture=true;}}}
       if let Some(i)=remove{points.remove(i);}
       if response.clicked()&&!hit{if let Some(p)=response.interact_pointer_pos(){let b=(((p.x-field.left())as f64/self.zoom as f64/snap).round()*snap).clamp(0.,length);if ui.input(|i|i.modifiers.alt){let start=(b/4.).floor()*4.;t.regions.retain(|r|(r.start-start).abs()>1e-6);t.regions.push(Region{start,end:(start+4.).min(length),take});}else{points.retain(|p|(p.beat-b).abs()>1e-6);points.push(Point{beat:b,value:((field.bottom()-p.y)/80.).clamp(0.,1.)});}}}
       let x=field.left()+head*self.zoom;painter.line_segment([egui::pos2(x,field.top()),egui::pos2(x,field.bottom())],Stroke::new(1.5,Color32::WHITE));
      }
     }
     ui.add_space(10.);
    });
   }
  });
  }
  if let Some(i)=remove_track{score.tracks.remove(i);self.selected=None;self.editor=false;}
  if ui.input(|i|i.key_pressed(egui::Key::Delete)||i.key_pressed(egui::Key::Backspace))&&!ui.ctx().wants_keyboard_input(){if let Some((t,n))=self.selected.take(){if let Some(t)=score.tracks.get_mut(t){if n<t.notes.len(){t.notes.remove(n);}}}}
  if score!=before&&!history_action{if changed_gesture||self.edit_start.is_some(){if let Err(e)=self.controls.score.write(score.clone()){self.error=e;}}else{self.commit(before.clone(),score.clone(),host);}}
  if self.edit_start.is_some()&&!ui.input(|i|i.pointer.primary_down()){let start=self.edit_start.take().unwrap();self.commit(start,score,host);}
  if !self.error.is_empty(){ui.colored_label(Color32::DARK_RED,&self.error);}
 }
}
fn grid(p:&egui::Painter,r:Rect,zoom:f32,_row:f32,snap:f64,ink:f32,pointer:Option<Pos2>){let Some(mouse)=pointer.filter(|p|r.contains(*p))else{return;};if ink<0.01{return;}let clipped=p.with_clip_rect(p.clip_rect().intersect(r));let p=&clipped;let alpha=|x:f32,y:f32|{let d=egui::pos2(x,y).distance(mouse);(ink*(1.-d/115.).clamp(0.,1.).powi(2)*100.)as u8};let step=(snap as f32*zoom).max(4.);let start=((mouse.x-115.-r.left())/step).floor().max(0.)as usize;let end=((mouse.x+115.-r.left())/step).ceil()as usize;for i in start..=end{let x=r.left()+i as f32*step;for y in (0..((r.height()/12.).ceil()as usize)).map(|i|r.top()+i as f32*12.){let a=alpha(x,y);if a>0{p.line_segment([egui::pos2(x,y),egui::pos2(x,(y+12.).min(r.bottom()))],Stroke::new(0.7,Color32::from_rgba_unmultiplied(30,65,90,a)));}}}}

#[cfg(test)]mod tests{
 use super::*;
 struct Host;impl GuiContext for Host{fn plugin_api(&self)->PluginApi{PluginApi::Standalone}fn request_resize(&self)->bool{false}unsafe fn raw_begin_set_parameter(&self,_:ParamPtr){}unsafe fn raw_set_parameter_normalized(&self,p:ParamPtr,v:f32){p.set_normalized_value(v);}unsafe fn raw_end_set_parameter(&self,_:ParamPtr){}fn get_state(&self)->PluginState{unimplemented!()}fn set_state(&self,_:PluginState){}}
 #[test]fn note_drag_uses_full_gesture_and_records_one_undo(){
  let controls=Arc::new(Controls::default());let mut score=Score::default();score.motion=false;score.tracks[0].notes.push(Note{beat:1.,length:1.,pitch:60,velocity:0.8});controls.score.write(score).unwrap();
  let mut panel=Panel::new(controls.clone(),0);panel.editor=true;let ctx=egui::Context::default();let host:Arc<dyn GuiContext>=Arc::new(Host);let mut time=0.;
  let mut frame=|panel:&mut Panel,events:Vec<egui::Event>|{time+=0.02;ctx.run(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,egui::vec2(1280.,720.))),time:Some(time),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|panel.draw(ui,Some(&host)));})};
  let output=frame(&mut panel,vec![]);let note=output.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Mesh(m)if m.vertices.len()==4=>{let r=Rect::from_min_max(m.vertices[0].pos,m.vertices[3].pos);if r.width()<120.{Some(r)}else{None}},_=>None}).last().expect("bubble rendered");let start=note.center();
  let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
  frame(&mut panel,vec![egui::Event::PointerMoved(start),button(start,true)]);
  frame(&mut panel,vec![egui::Event::PointerMoved(start+egui::vec2(40.,0.))]);
  frame(&mut panel,vec![egui::Event::PointerMoved(start+egui::vec2(80.,0.))]);
  frame(&mut panel,vec![button(start+egui::vec2(80.,0.),false)]);
  assert_eq!(controls.score.read().tracks[0].notes[0].beat,2.25);assert_eq!(panel.undo.len(),1);
  assert_eq!(panel.undo[0].tracks[0].notes[0].beat,1.);
 }
}

// Mirror's seven parallel 1.5px bands and shape-preserving display curves.
fn rainbow(p:&egui::Painter,r:Rect,scale:f32,points:&[Point],alpha:u8){
 const COLORS:[[u8;3];7]=[[255,31,26],[255,117,10],[255,224,15],[46,219,64],[26,122,255],[87,51,209],[189,61,255]];
 let mut points=points.iter().collect::<Vec<_>>();points.sort_by(|a,b|a.beat.total_cmp(&b.beat));if points.is_empty(){return;}
 let plot=r;let mut xy=vec![egui::pos2(plot.left(),plot.bottom()-points[0].value*plot.height())];xy.extend(points.iter().map(|v|egui::pos2(plot.left()+v.beat as f32*scale,plot.bottom()-v.value*plot.height())));xy.push(egui::pos2(plot.right(),plot.bottom()-points.last().unwrap().value*plot.height()));
 let slopes=xy.windows(2).map(|w|if w[1].x>w[0].x{(w[1].y-w[0].y)/(w[1].x-w[0].x)}else{0.}).collect::<Vec<_>>();
 let tangent=|i:usize|{if i==0{slopes[0]}else if i==xy.len()-1{slopes[i-1]}else{let a=slopes[i-1];let b=slopes[i];if a*b<=0.{0.}else{2.*a*b/(a+b)}}};
 for(band,c)in COLORS.iter().enumerate(){let offset=egui::vec2(0.,(band as f32-3.)*1.5);let mut curve=vec![];for(i,w)in xy.windows(2).enumerate(){let third=(w[1].x-w[0].x)/3.;let a=w[0];let b=a+egui::vec2(third,tangent(i)*third);let d=w[1];let c=d-egui::vec2(third,tangent(i+1)*third);for j in 0..=16{let t=j as f32/16.;let u=1.-t;let v=a.to_vec2()*u*u*u+b.to_vec2()*3.*u*u*t+c.to_vec2()*3.*u*t*t+d.to_vec2()*t*t*t;curve.push(v.to_pos2()+offset);}}p.add(egui::Shape::line(curve,Stroke::new(1.5,Color32::from_rgba_unmultiplied(c[0],c[1],c[2],alpha))));}
}

fn shift_pattern(original:&Track,delta:f64,length:f64)->Track{
 let first=original.notes.iter().map(|n|n.beat).chain(original.takes.iter().flat_map(|t|t.points.iter().map(|p|p.beat))).chain(original.regions.iter().map(|r|r.start)).fold(f64::INFINITY,f64::min);
 let last=original.notes.iter().map(|n|n.beat+n.length).chain(original.takes.iter().flat_map(|t|t.points.iter().map(|p|p.beat))).chain(original.regions.iter().map(|r|r.end)).fold(0.,f64::max);
 let delta=if first.is_finite(){delta.clamp(-first,(length-last).max(0.))}else{0.};let mut t=original.clone();for n in &mut t.notes{n.beat+=delta;}for take in &mut t.takes{for p in &mut take.points{p.beat+=delta;}}for r in &mut t.regions{r.start+=delta;r.end+=delta;}t
}
#[cfg(test)]mod mirror_workflow_tests{
 use super::*;
 #[test]fn moving_a_pattern_keeps_notes_comp_lanes_and_routing_together(){let t=Track{target:22,notes:vec![Note{beat:2.,length:1.,..Default::default()}],takes:vec![Take{points:vec![Point{beat:2.,value:0.7}]}],regions:vec![Region{start:2.,end:4.,take:0}],..Default::default()};let shifted=shift_pattern(&t,1.,16.);assert_eq!(shifted.target,22);assert_eq!(shifted.notes[0].beat,3.);assert_eq!(shifted.takes[0].points[0].beat,3.);assert_eq!(shifted.regions[0].start,3.);assert_eq!(shift_pattern(&t,-20.,16.).notes[0].beat,0.);assert_eq!(shift_pattern(&t,20.,16.).regions[0].end,16.);}
 #[test]fn cc_editor_opens_from_its_square_timeline_handle(){let c=Arc::new(Controls::default());let mut score=Score::default();score.motion=false;score.tracks.push(Track{cc:true,name:"Rainbow".into(),takes:vec![Take{points:vec![Point{beat:0.,value:0.2},Point{beat:4.,value:0.8}]}],..Default::default()});c.score.write(score).unwrap();let mut panel=Panel::new(c.clone(),0);let ctx=egui::Context::default();let run=|panel:&mut Panel,events|ctx.run(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,egui::vec2(1280.,780.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|panel.draw(ui,None));});let output=run(&mut panel,vec![]);let labels=|out:&egui::FullOutput|out.shapes.iter().filter_map(|s|if let egui::Shape::Text(t)=&s.shape{Some(t.galley.text().to_owned())}else{None}).collect::<Vec<_>>();assert!(labels(&output).iter().any(|s|s=="TIMELINE"));assert!(!labels(&output).iter().any(|s|s=="PIANO ROLL"||s=="CC EDITOR / COMP LANES"));let handle=output.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Rect(r)if r.rect.size()==Vec2::splat(72.)=>Some(r.rect),_=>None}).unwrap();let pos=handle.center();let button=|pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};run(&mut panel,vec![egui::Event::PointerMoved(pos),button(true)]);run(&mut panel,vec![button(false)]);assert_eq!(panel.track,1);assert!(panel.editor);assert_eq!(c.score.read().tracks[1].name,"Rainbow");assert!(panel.undo.is_empty());let output=run(&mut panel,vec![]);assert!(labels(&output).iter().any(|s|s=="CC EDITOR / COMP LANES"));assert!(!labels(&output).iter().any(|s|s=="TIMELINE"));run(&mut panel,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);assert!(!panel.editor);let output=run(&mut panel,vec![]);assert!(labels(&output).iter().any(|s|s=="TIMELINE"));assert!(!labels(&output).iter().any(|s|s=="CC EDITOR / COMP LANES"));}
}
