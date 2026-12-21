//! MIDI/CC arranger. GUI/state publishing compiles a bounded, allocation-free score.
use nih_plug::{prelude::*,params::persist::PersistentField};
use serde::{Serialize,Deserialize};
use std::sync::{Arc,Mutex,atomic::{AtomicBool,AtomicU32,Ordering}};
const MAX_EVENTS:usize=2048;
const MAX_POINTS:usize=1024;
const MAX_REGIONS:usize=256;
pub const MAX_TRACKS:usize=16;
#[derive(Clone,Serialize,Deserialize,PartialEq)]#[serde(default)]pub struct Note{pub beat:f64,pub length:f64,pub pitch:u8,pub velocity:f32}
impl Default for Note{fn default()->Self{Self{beat:0.,length:1.,pitch:60,velocity:0.8}}}
#[derive(Clone,Serialize,Deserialize,Default,PartialEq)]pub struct Point{pub beat:f64,pub value:f32}
#[derive(Clone,Serialize,Deserialize,Default,PartialEq)]pub struct Take{pub points:Vec<Point>}
#[derive(Clone,Serialize,Deserialize,PartialEq)]pub struct Region{pub start:f64,pub end:f64,pub take:usize}
#[derive(Clone,Serialize,Deserialize,PartialEq)]#[serde(default)]pub struct Track{pub name:String,pub cc:bool,pub target:usize,pub channel:u8,pub controller:u8,pub parameter:Option<u32>,pub depth:f32,pub muted:bool,pub notes:Vec<Note>,pub takes:Vec<Take>,pub active:usize,pub regions:Vec<Region>}
impl Default for Track{fn default()->Self{Self{name:"MIDI 1".into(),cc:false,target:2,channel:0,controller:1,parameter:None,depth:1.,muted:false,notes:vec![],takes:vec![Take::default()],active:0,regions:vec![]}}}
#[derive(Clone,Serialize,Deserialize,PartialEq)]#[serde(default)]pub struct Score{pub tracks:Vec<Track>,pub motion:bool,pub speed:f32}
impl Default for Score{fn default()->Self{Self{tracks:vec![Track::default()],motion:true,speed:0.3}}}
#[derive(Clone,Copy,Default)]struct Event{beat:f64,target:u8,channel:u8,pitch:u8,velocity:f32,on:bool}
#[derive(Clone,Copy,Default)]struct CcPoint{beat:f64,value:f32,track:u8,take:u8}
#[derive(Clone,Copy,Default)]struct Comp{start:f64,end:f64,track:u8,take:u8}
#[derive(Clone,Copy,Default)]struct Lane{target:u8,channel:u8,controller:u8,active:u8,cc:bool,param:Option<u32>,depth:f32}
#[derive(Clone,Copy)]struct Snapshot{events:[Event;MAX_EVENTS],count:usize,points:[CcPoint;MAX_POINTS],np:usize,regions:[Comp;MAX_REGIONS],nr:usize,lanes:[Lane;MAX_TRACKS],nt:usize}
impl Default for Snapshot{fn default()->Self{Self{events:[Event::default();MAX_EVENTS],count:0,points:[CcPoint::default();MAX_POINTS],np:0,regions:[Comp::default();MAX_REGIONS],nr:0,lanes:[Lane::default();MAX_TRACKS],nt:0}}}
fn compile(score:&Score)->Result<Snapshot,String>{
 if score.tracks.len()>MAX_TRACKS{return Err("16 tracks per Audiopint".into());}
 let mut s=Snapshot::default();s.nt=score.tracks.len();
 for(i,t)in score.tracks.iter().enumerate(){if !t.depth.is_finite()||!(-1. ..=1.).contains(&t.depth)||t.target>=2*crate::rack::SLOT_COUNT||t.channel>15||t.controller>127||t.takes.len()>8||t.active>=t.takes.len(){return Err("Invalid lane routing or comp lane".into());}if t.muted{continue;}
  s.lanes[i]=Lane{target:t.target as u8,channel:t.channel,controller:t.controller,active:t.active as u8,cc:t.cc,param:t.parameter,depth:t.depth};
  for n in &t.notes{if !n.beat.is_finite()||!n.length.is_finite()||n.beat<0.||n.length<=0.||n.pitch>127||!n.velocity.is_finite()||!(0. ..=1.).contains(&n.velocity){return Err("Invalid note".into());}if s.count+2>MAX_EVENTS{return Err("1024 notes per Audiopint".into());}
   for(on,beat)in [(true,n.beat),(false,n.beat+n.length)]{s.events[s.count]=Event{beat,target:t.target as u8,channel:t.channel,pitch:n.pitch,velocity:n.velocity,on};s.count+=1;}
  }
  for(j,take)in t.takes.iter().enumerate(){for p in &take.points{if !p.beat.is_finite()||p.beat<0.||!p.value.is_finite()||!(0. ..=1.).contains(&p.value){return Err("Invalid CC point".into());}if s.np==MAX_POINTS{return Err("1024 CC points per Audiopint".into());}s.points[s.np]=CcPoint{beat:p.beat,value:p.value,track:i as u8,take:j as u8};s.np+=1;}}
  for r in &t.regions{if !r.start.is_finite()||!r.end.is_finite()||r.start<0.||r.end<=r.start||r.take>=t.takes.len(){return Err("Invalid comp region".into());}if s.nr==MAX_REGIONS{return Err("256 comp regions per Audiopint".into());}s.regions[s.nr]=Comp{start:r.start,end:r.end,track:i as u8,take:r.take as u8};s.nr+=1;}
 }
 s.events[..s.count].sort_by(|a,b|a.beat.total_cmp(&b.beat).then(a.on.cmp(&b.on)));Ok(s)
}
pub struct ScoreStore{document:Mutex<Score>,queue:crossbeam_queue::ArrayQueue<Snapshot>}
impl Default for ScoreStore{fn default()->Self{let score=Score::default();let q=crossbeam_queue::ArrayQueue::new(2);q.push(compile(&score).unwrap()).ok();Self{document:Mutex::new(score),queue:q}}}
impl ScoreStore{pub fn read(&self)->Score{self.document.lock().unwrap().clone()}pub fn write(&self,s:Score)->Result<(),String>{let compiled=compile(&s)?;let mut document=self.document.lock().unwrap();let changed=document.tracks!=s.tracks;*document=s;drop(document);if changed{while self.queue.push(compiled).is_err(){self.queue.pop();}}Ok(())}}
impl<'a> PersistentField<'a,Score> for ScoreStore{fn set(&self,s:Score){let _=self.write(s);}fn map<F,R>(&self,f:F)->R where F:Fn(&Score)->R{f(&self.document.lock().unwrap())}}
#[derive(Params)]pub struct Controls{
 #[id="play"]pub play:BoolParam,#[id="trigger"]pub trigger:BoolParam,#[id="sync"]pub sync:BoolParam,#[id="transpose"]pub transpose:BoolParam,
 #[id="bpm"]pub bpm:FloatParam,#[id="beats"]pub beats:FloatParam,#[id="root"]pub root:IntParam,
 #[id="edit_revision"]pub revision:IntParam,
 #[persist="score"]pub score:ScoreStore,
 pub head:AtomicU32,pub running:AtomicBool,pub stop:AtomicBool,
}
impl Default for Controls{fn default()->Self{Self{play:BoolParam::new("Play sequence",false),trigger:BoolParam::new("Note retrigger",true),sync:BoolParam::new("Host sync",false),transpose:BoolParam::new("Transpose with key",true),bpm:FloatParam::new("BPM",120.,FloatRange::Linear{min:20.,max:300.}),beats:FloatParam::new("Loop beats",16.,FloatRange::Linear{min:1.,max:256.}),root:IntParam::new("Root note",60,IntRange::Linear{min:0,max:127}),revision:IntParam::new("Score revision",0,IntRange::Linear{min:0,max:1000000}).hide().non_automatable(),score:ScoreStore::default(),running:AtomicBool::new(false),stop:AtomicBool::new(false),head:AtomicU32::new(0)}}}
#[derive(Clone,Copy)]struct Held{target:u8,channel:u8,pitch:u8,release:bool}
pub struct Runtime{pub controls:Arc<Controls>,score:Box<Snapshot>,sr:f64,tempo:f64,beat:f64,cursor:usize,playing:bool,manual:bool,enabled:bool,prune:bool,stopped:bool,transpose:i16,release:bool,restart:bool,triggered:bool,host:Option<f64>,origin:f64,clock:u64,held:[Option<Held>;1024],last_cc:[i16;MAX_TRACKS]}
impl Runtime{
 pub fn new(controls:Arc<Controls>,sr:f32)->Self{Self{controls,score:Box::new(Snapshot::default()),sr:sr as f64,tempo:120.,beat:0.,cursor:0,playing:false,manual:false,enabled:false,prune:false,stopped:false,transpose:0,release:false,restart:false,triggered:false,host:None,origin:0.,clock:0,held:[None;1024],last_cc:[-1;MAX_TRACKS]}}
 pub fn apply_cc(&self,offsets:&mut [mirror_rack_modulation::Offsets;2*crate::rack::SLOT_COUNT]){
    self.visit_cc(|target,key,value|offsets[target].add(key,value));
 }
 pub fn visit_cc(&self,mut emit:impl FnMut(usize,u32,f32)){
    if !self.playing||!self.enabled{return;}
    for i in 0..self.score.nt{
        let lane=self.score.lanes[i];
        if lane.cc && self.last_cc[i]>=0{
            if let Some(p)=lane.param{emit(lane.target as usize,p,self.last_cc[i] as f32/127.*lane.depth);}
        }
    }
 }
 pub fn reset(&mut self){self.origin=0.;self.release=true;self.restart=true;self.triggered=false;self.playing=false;}
 pub fn begin(&mut self,enabled:bool,tempo:f32){while let Some(s)=self.controls.score.queue.pop(){*self.score=s;self.prune=true;self.last_cc.fill(-1);for h in self.held.iter_mut().flatten(){h.release=!self.score.events[..self.score.count].iter().any(|e|!e.on&&e.target==h.target&&e.channel==h.channel&&(e.pitch as i16+self.transpose).clamp(0,127)as u8==h.pitch&&e.beat>self.beat);}self.cursor=self.score.events[..self.score.count].partition_point(|e|e.beat<self.beat);}if self.controls.stop.swap(false,Ordering::Relaxed){self.triggered=false;self.release=true;self.stopped=true;}self.tempo=if self.controls.sync.value(){tempo as f64}else{self.controls.bpm.value() as f64};let manual=self.controls.play.value();if !manual&&self.manual{self.triggered=false;self.release=true;}if !self.controls.trigger.value(){self.triggered=false;}if manual&&!self.manual{if self.controls.sync.value(){self.origin=self.host.unwrap_or(0.);}self.restart=true;self.stopped=false;}self.manual=manual;if !enabled&&self.enabled{self.triggered=false;self.release=true;}self.enabled=enabled;
 let run=enabled&&if self.controls.sync.value(){self.host.is_some()&&!self.stopped}else{manual||self.triggered};if self.playing&&!run{self.release=true;}self.playing=run;self.controls.running.store(run,Ordering::Relaxed);
 }
 pub fn transport(&mut self,beat:Option<f64>){if beat.is_none()&&self.host.is_some(){self.stopped=false;self.origin=0.;}if self.controls.sync.value(){if let Some(b)=beat{let b=(b-self.origin).rem_euclid(self.controls.beats.value() as f64);if (self.beat-b).abs()>0.02{self.beat=b;self.release=true;self.cursor=self.score.events[..self.score.count].partition_point(|e|e.beat<b);}}}self.host=beat;}
 pub fn event(&mut self,e:NoteEvent<()>)->bool{if self.enabled&&self.controls.trigger.value(){if let NoteEvent::NoteOn{note,..}=e{if self.controls.sync.value()&&self.host.is_none(){return true;}self.stopped=false;if self.controls.sync.value(){self.origin=self.host.unwrap_or(0.);}self.transpose=if self.controls.transpose.value(){note as i16-self.controls.root.value()as i16}else{0};self.triggered=true;self.playing=true;self.controls.running.store(true,Ordering::Relaxed);self.restart=true;self.release=true;return true;}if matches!(e,NoteEvent::NoteOff{..}){return true;}}false}
 pub fn tick(&mut self,mut send:impl FnMut(usize,NoteEvent<()>)){
 if self.release||self.prune{for slot in &mut self.held{if slot.is_some_and(|h|self.release||h.release){if let Some(h)=slot.take(){send(h.target as usize,NoteEvent::NoteOff{timing:0,voice_id:None,channel:h.channel,note:h.pitch,velocity:0.});}}}self.last_cc.fill(-1);self.release=false;self.prune=false;}
 if self.restart{self.beat=if self.controls.sync.value(){(self.host.unwrap_or(0.)-self.origin).rem_euclid(self.controls.beats.value()as f64)}else{0.};self.cursor=self.score.events[..self.score.count].partition_point(|e|e.beat<self.beat);self.restart=false;}
 if !self.playing||!self.enabled{return;}
 while self.cursor<self.score.count&&self.score.events[self.cursor].beat<=self.beat+1e-10{let e=self.score.events[self.cursor];self.cursor+=1;let pitch=(e.pitch as i16+self.transpose).clamp(0,127)as u8;
  if e.on{if let Some(h)=self.held.iter_mut().find(|h|h.is_none()){*h=Some(Held{target:e.target,channel:e.channel,pitch,release:false});send(e.target as usize,NoteEvent::NoteOn{timing:0,voice_id:None,channel:e.channel,note:pitch,velocity:e.velocity});}}
  else if let Some(h)=self.held.iter_mut().find(|h|h.is_some_and(|h|h.target==e.target&&h.channel==e.channel&&h.pitch==pitch)){*h=None;send(e.target as usize,NoteEvent::NoteOff{timing:0,voice_id:None,channel:e.channel,note:pitch,velocity:0.});}
 }
 if self.clock%64==0{for i in 0..self.score.nt{let lane=self.score.lanes[i];if !lane.cc{continue;}let mut take=lane.active;for r in &self.score.regions[..self.score.nr]{if r.track as usize==i&&self.beat>=r.start&&self.beat<r.end{take=r.take;}}
  let(mut before,mut after):(Option<CcPoint>,Option<CcPoint>)=(None,None);for p in &self.score.points[..self.score.np]{if p.track as usize!=i||p.take!=take{continue;}if p.beat<=self.beat&&before.is_none_or(|q|p.beat>q.beat){before=Some(*p);}if p.beat>=self.beat&&after.is_none_or(|q|p.beat<q.beat){after=Some(*p);}}
  if let Some(a)=before.or(after){let b=after.unwrap_or(a);let t=if b.beat>a.beat{((self.beat-a.beat)/(b.beat-a.beat)).clamp(0.,1.)as f32}else{0.};let value=a.value+(b.value-a.value)*t;let quant=(value*127.).round()as i16;if self.last_cc[i]!=quant{self.last_cc[i]=quant;if lane.param.is_none(){send(lane.target as usize,NoteEvent::MidiCC{timing:0,channel:lane.channel,cc:lane.controller,value:quant as f32/127.});}}}
 }}self.clock+=1;self.controls.head.store((self.beat as f32).to_bits(),Ordering::Relaxed);self.beat+=self.tempo/(60.*self.sr);if self.beat>=self.controls.beats.value()as f64{self.beat=self.beat.rem_euclid(self.controls.beats.value()as f64);self.cursor=0;self.release=true;}
 }
}
#[path="audiopint_ui.rs"]pub mod ui;

#[cfg(test)]mod tests{
 use super::*;
 fn boolean(p:&BoolParam,v:bool){unsafe{p.as_ptr().set_normalized_value(p.preview_normalized(v));}}
 #[test]fn retrigger_transposes_exact_timing_and_releases_on_stop(){let c=Arc::new(Controls::default());let mut score=Score::default();score.tracks[0].notes.push(Note{beat:0.,length:0.25,pitch:60,velocity:0.8});c.score.write(score).unwrap();let mut r=Runtime::new(c.clone(),48000.);r.begin(true,120.);assert!(r.event(NoteEvent::NoteOn{timing:0,voice_id:None,channel:0,note:72,velocity:1.}));let mut events=Vec::new();for sample in 0..=6000{r.tick(|target,e|events.push((sample,target,e)));}assert!(matches!(events[0],(0,2,NoteEvent::NoteOn{note:72,..})));assert!(events.iter().any(|(s,_,e)|*s==6000&&matches!(e,NoteEvent::NoteOff{note:72,..})));
 r.event(NoteEvent::NoteOn{timing:0,voice_id:None,channel:0,note:64,velocity:1.});r.tick(|_,_|{});c.stop.store(true,Ordering::Relaxed);r.begin(true,120.);let mut released=false;r.tick(|_,e|released|=matches!(e,NoteEvent::NoteOff{note:64,..}));assert!(released);assert!(!c.running.load(Ordering::Relaxed));}
 #[test]fn cc_comp_regions_choose_their_take_and_modulate_parameters(){let c=Arc::new(Controls::default());let mut score=Score::default();let t=&mut score.tracks[0];t.cc=true;t.parameter=Some(123);t.target=5;t.takes=vec![Take{points:vec![Point{beat:0.,value:0.2}]},Take{points:vec![Point{beat:0.,value:0.8}]}];t.regions.push(Region{start:1.,end:2.,take:1});c.score.write(score).unwrap();boolean(&c.play,true);let mut r=Runtime::new(c,48000.);r.begin(true,120.);r.tick(|_,_|{});let mut o=[mirror_rack_modulation::Offsets::default();2*crate::rack::SLOT_COUNT];r.apply_cc(&mut o);assert!((o[5].get(123)-0.2).abs()<0.01);for _ in 0..24100{r.tick(|_,_|{});}let mut o=[mirror_rack_modulation::Offsets::default();2*crate::rack::SLOT_COUNT];r.apply_cc(&mut o);assert!((o[5].get(123)-0.8).abs()<0.01);}
 #[test]fn score_state_roundtrip_rejects_invalid_and_over_capacity_without_replacing(){let c=Controls::default();let mut s=Score::default();s.tracks[0].notes.push(Note::default());c.score.write(s.clone()).unwrap();let json=serde_json::to_string(&s).unwrap();assert_eq!(serde_json::from_str::<Score>(&json).unwrap().tracks[0].notes.len(),1);let mut bad=s.clone();bad.tracks[0].notes[0].length=f64::NAN;assert!(c.score.write(bad).is_err());assert_eq!(c.score.read().tracks[0].notes.len(),1);let mut bad=s.clone();bad.tracks[0].notes=vec![Note::default();1025];assert!(c.score.write(bad).is_err());}
 #[test]fn callback_snapshot_and_clock_fit_a_512k_stack(){let c=Arc::new(Controls::default());let mut score=Score::default();score.tracks[0].notes=vec![Note::default();128];c.score.write(score).unwrap();boolean(&c.play,true);let mut runtime=Box::new(Runtime::new(c,48000.));std::thread::Builder::new().stack_size(512*1024).spawn(move||{runtime.begin(true,120.);for _ in 0..1024{runtime.tick(|_,_|{});}}).unwrap().join().unwrap();}
 #[test]fn host_sync_seeks_and_muting_flushes_notes(){let c=Arc::new(Controls::default());boolean(&c.sync,true);let mut s=Score::default();s.tracks[0].notes.push(Note::default());s.tracks[0].notes.push(Note{beat:4.,..Default::default()});c.score.write(s).unwrap();let mut r=Runtime::new(c.clone(),48000.);r.transport(Some(4.));r.begin(true,120.);let mut on=false;r.tick(|_,e|on|=matches!(e,NoteEvent::NoteOn{..}));assert!(on);r.event(NoteEvent::NoteOn{timing:0,voice_id:None,channel:0,note:72,velocity:1.});r.tick(|_,_|{});assert_eq!(f32::from_bits(c.head.load(Ordering::Relaxed)),0.);r.begin(false,120.);let mut off=false;r.tick(|_,e|off|=matches!(e,NoteEvent::NoteOff{..}));assert!(off);}
}
