use crate::vst3_host;
use crate::{
    chain_order::{self, Order},
    real_summer::{RealSummerAudio, RealSummerControls, RealSummerMeters, StereoDelay},
    starried::{StarriedAudio, StarriedControls, StarriedDisplay},
};
use color_distortion_ultra::{EmbeddedMode, EmbeddedUltra, EmbeddedUltraDisplay, UltraControls};
use hyacinth::{
    DisplayState as HyacinthDisplay, EmbeddedHyacinthUltra, UltraControls as HyacinthControls,
};
use nih_plug::prelude::*;
use std::{collections::VecDeque, sync::Arc};

pub const SLOT_COUNT: usize = vst3_host::FIRST + vst3_host::COUNT;
pub const VST3_SLOT: usize = 9;
/// Canonical module kind; duplicate identities retain their own params and DSP.
pub fn kind(index:usize)->usize {if index>=vst3_host::FIRST{VST3_SLOT}else if index==14{8}else if index>=12{7}else if index>=7 {index-5}else{index}}
pub fn is_midi(index:usize)->bool{kind(index)<3||kind(index)==VST3_SLOT}

pub const VISIBLE_SLOTS: usize = 5;
// Keep removed module identities reserved so saved order, automation and routing stay stable.
pub const RETIRED_SLOT: usize = 5;
pub fn retired(index: usize) -> bool { matches!(index, 5 | 6 | 10..=13) }
pub const AUDIOPINT_SLOT:usize=8;
pub const ULTRA_COUNT: usize = 2;
pub const HYACINTH_SLOT: usize = 2;
pub const SUMMER_SLOT: usize = 3;
pub const STARRIED_SLOT: usize = 4;
const MIDI_SLOTS: usize = 3;

#[derive(Params)]
pub struct Rack {
 pub mode:EmbeddedMode,
 #[nested(group="Cross-module modulation")] pub links:Arc<crate::rack_modulation::Connections>,
 #[id="bypass"] pub bypass:BoolParam,
 #[id="rack_layout"] layout:IntParam,
 #[nested] pub a:Arc<Chain>,
 #[nested(id_prefix="b",group="Chain B")] pub b:Arc<Chain>,
}
impl std::ops::Deref for Rack {type Target=Chain;fn deref(&self)->&Chain{&self.a}}
impl Rack {
 pub fn new(mode:EmbeddedMode)->Self {let links=Arc::new(crate::rack_modulation::Connections::default());Self{mode,a:Arc::new(Chain::new(mode,0,links.clone())),b:Arc::new(Chain::new(mode,1,links.clone())),links,bypass:BoolParam::new("Bypass",false).make_bypass(),layout:IntParam::new("Rack layout",6,IntRange::Linear{min:1,max:6}).hide().non_automatable()}}
 pub fn chain(&self,index:usize)->Arc<Chain>{if index==0{self.a.clone()}else{self.b.clone()}}
 pub fn enabled_global(&self,index:usize)->bool{index<2*SLOT_COUNT&&self.chain(index/SLOT_COUNT).enabled(index%SLOT_COUNT)}
}
#[path="rack_render.rs"]
mod render;
pub struct RackAudio {
 scratch:render::Scratch,
 pints:[crate::audiopint::Runtime;2],chains:[Box<ChainAudio>;2],links:crate::rack_modulation::Runtime,align:[StereoDelay;2],dry:StereoDelay,latency:usize,chain_latency:[usize;2],muted:[bool;2],active:[bool;2],mix:[f32;2],sr:f32,prediction_clock:surprise_dsp::Transport,
}
impl std::ops::Deref for RackAudio {type Target=ChainAudio;fn deref(&self)->&ChainAudio{&self.chains[0]}}
impl std::ops::DerefMut for RackAudio {fn deref_mut(&mut self)->&mut ChainAudio{&mut self.chains[0]}}
impl RackAudio {
 pub fn new(rack:&Rack,config:&BufferConfig)->Option<Self>{let a=ChainAudio::new(&rack.a,config)?;let b=ChainAudio::new(&rack.b,config)?;let capacity=[&a,&b].into_iter().map(|c|c.maximum_delay).max().unwrap_or(0);Some(Self{scratch:Default::default(),pints:std::array::from_fn(|i|crate::audiopint::Runtime::new(rack.chain(i).audiopint.clone(),config.sample_rate)),chains:[a,b],links:Default::default(),align:std::array::from_fn(|_|StereoDelay::new(capacity)),dry:StereoDelay::new(capacity),latency:0,chain_latency:[0;2],muted:[false;2],active:[true,false],mix:[1.,0.],sr:config.sample_rate,prediction_clock:Default::default()})}
 pub fn prediction_transport(&mut self,playing:bool,position:Option<i64>,frames:usize){for chain in &mut self.chains{for g in &mut chain.guests{g.transport(playing,position);}}if self.prediction_clock.check(playing,position,frames){for chain in &mut self.chains{chain.reset_filter_learning();}}}
 pub fn latency_samples(&self,rack:&Rack)->u32{self.chains[0].latency_samples(&rack.a).max(self.chains[1].latency_samples(&rack.b))}
 pub fn block_latency(&self)->u32{self.latency as u32}
 pub fn reset(&mut self){self.prediction_clock=Default::default();for p in &mut self.pints{p.reset();}self.links.reset();for c in &mut self.chains{c.reset();}for d in &mut self.align{d.reset();}self.dry.reset();}
 pub fn begin_block(&mut self,rack:&Rack,tempo:f32){
  for i in 0..2{let chain=rack.chain(i);self.pints[i].begin(chain.enabled(14)&&!chain.bypass.value()&&!rack.bypass.value(),tempo);}
  let previous=self.chain_latency;
  for i in 0..2{let c=rack.chain(i);self.chains[i].begin_block(&c,tempo);self.chain_latency[i]=self.chains[i].block_latency() as usize;self.muted[i]=c.bypass.value();self.active[i]=i==0||(0..SLOT_COUNT).any(|s|c.enabled(s));}
  let latency=*self.chain_latency.iter().max().unwrap();if self.latency!=latency || previous!=self.chain_latency{self.dry.reset();for d in &mut self.align{d.reset();}self.latency=latency;}
  self.links.prepare(&rack.links,std::array::from_fn(|i|rack.enabled_global(i)));
  self.prepare_render();
 }
 pub fn transport(&mut self,beat:Option<f64>){for p in &mut self.pints{p.transport(beat);}}
 pub fn event(&mut self,event:NoteEvent<()>){let mut consumed=false;for p in &mut self.pints{consumed|=p.event(event);}if !consumed{for c in &mut self.chains{c.event(event);}}}
 pub fn frame(&mut self,input:[f32;2],bypass:bool)->[f32;2]{
  let chains=&mut self.chains;for p in &mut self.pints{p.tick(|target,event|{if target<2*SLOT_COUNT&&target%SLOT_COUNT!=14{chains[target/SLOT_COUNT].target_event(target%SLOT_COUNT,event,0);}});}
  let mut offsets=self.links.offsets();for p in &self.pints{p.apply_cc(&mut offsets);}let mut signals=[[0.;mirror_rack_modulation::SOURCE_COUNT];2*SLOT_COUNT];let mut wet=[[0.;2];2];
  for i in 0..2 {let local=std::array::from_fn(|j|offsets[i*SLOT_COUNT+j]);let (audio,s)=self.chains[i].frame_with_offsets(input,&local);signals[i*SLOT_COUNT..(i+1)*SLOT_COUNT].copy_from_slice(&s);wet[i]=audio;}
  self.links.publish(signals);
  self.mix_frame(input,wet,bypass)
 }
 fn mix_frame(&mut self,input:[f32;2],wet:[[f32;2];2],bypass:bool)->[f32;2]{
  let mut out=[0.;2];
  for (i,audio) in wet.into_iter().enumerate(){let audio=self.align[i].frame_at(audio,self.latency-self.chain_latency[i]);let target=if self.muted[i]||!self.active[i]{0.}else{1.};let step=1./(self.sr*0.005);self.mix[i]+=(target-self.mix[i]).clamp(-step,step);for side in 0..2{out[side]+=audio[side]*self.mix[i];}}
  let dry=self.dry.frame_at(input,self.latency);if bypass{dry}else{out}
 }
 pub fn end_block(&mut self)->ProcessStatus {let a=self.chains[0].end_block();let b=self.chains[1].end_block();match (a,b){(ProcessStatus::KeepAlive,_)|(_,ProcessStatus::KeepAlive)=>ProcessStatus::KeepAlive,(ProcessStatus::Tail(a),ProcessStatus::Tail(b))=>ProcessStatus::Tail(a.max(b)),(ProcessStatus::Tail(a),_)|(_,ProcessStatus::Tail(a))=>ProcessStatus::Tail(a),_=>ProcessStatus::Normal}}
}

#[derive(Params)]
pub struct Chain {
    #[persist="vst3_bank"] pub vst3:vst3_host::Bank,
    #[id="loadaudiopint"]load_audiopint:BoolParam,
    #[nested(id_prefix="audiopint",group="Audiopint")]pub audiopint:Arc<crate::audiopint::Controls>,
    pub chain_index: usize,
    pub links: Arc<crate::rack_modulation::Connections>,
    #[id = "chain_bypass"]
    pub bypass: BoolParam,
    #[id = "load1"]
    load_first: BoolParam,
    #[id = "load2"]
    load_second: BoolParam,
    #[id = "loadh"]
    load_hyacinth: BoolParam,
    #[id = "loadrs"]
    load_summer: BoolParam,
    #[id = "loadstar"]
    load_starried: BoolParam,
    #[id = "module_order"]
    order: IntParam,
    #[nested(id_prefix = "u1", group = "Color Distortion Original 1")]
    first: Arc<UltraControls>,
    #[nested(id_prefix = "u2", group = "Color Distortion Original 2")]
    second: Arc<UltraControls>,
    #[nested(id_prefix = "h1", group = "Original Hyacinth")]
    hyacinth: Arc<HyacinthControls>,
    #[nested(id_prefix = "rs", group = "Real Summer")]
    summer: Arc<RealSummerControls>,
    #[nested(id_prefix = "star", group = "Starried")]
    starried: Arc<StarriedControls>,
    #[id="loadh2"] load_hyacinth_second:BoolParam,
    #[id="loadrs2"] load_summer_second:BoolParam,
    #[id="loadstar2"] load_starried_second:BoolParam,
    #[nested(id_prefix="h2",group="Original Hyacinth 2")] hyacinth_second:Arc<HyacinthControls>,
    #[nested(id_prefix="rs2",group="Real Summer 2")] summer_second:Arc<RealSummerControls>,
    #[nested(id_prefix="star2",group="Starried 2")] starried_second:Arc<StarriedControls>,
    hyacinth_display_second:[Arc<HyacinthDisplay>;3],
    summer_meters_second:Arc<RealSummerMeters>,
    starried_display_second:Arc<StarriedDisplay>,
    displays: [Arc<EmbeddedUltraDisplay>; ULTRA_COUNT],
    hyacinth_display: [Arc<HyacinthDisplay>; 3],
    summer_meters: Arc<RealSummerMeters>,
    starried_display: Arc<StarriedDisplay>,
}

impl Chain {
    pub fn new(mode: EmbeddedMode,chain_index:usize,links:Arc<crate::rack_modulation::Connections>) -> Self {
        Self {
            vst3: Default::default(),
            load_audiopint:BoolParam::new("Load Audiopint",false).non_automatable(),audiopint:Arc::default(),
            chain_index,links,
            load_hyacinth_second:BoolParam::new("Load Original Hyacinth 2",false).non_automatable(),
            load_summer_second:BoolParam::new("Load Real Summer 2",false).non_automatable(),
            load_starried_second:BoolParam::new("Load Starried 2",false).non_automatable(),
            hyacinth_second:Arc::default(),summer_second:Arc::default(),starried_second:Arc::default(),
            hyacinth_display_second:std::array::from_fn(|_|Arc::default()),summer_meters_second:Arc::default(),starried_display_second:Arc::default(),
            bypass: BoolParam::new("Mute chain", false),
            load_first: BoolParam::new("Load Color Distortion Original 1", chain_index==0).non_automatable(),
            load_second: BoolParam::new("Load Color Distortion Original 2", false).non_automatable(),
            load_hyacinth: BoolParam::new("Load Original Hyacinth", false).non_automatable(),
            load_summer: BoolParam::new("Load Real Summer", false).non_automatable(),
            load_starried: BoolParam::new("Load Starried", false).non_automatable(),
            order: IntParam::new(
                "Module order",
                chain_order::encode(chain_order::DEFAULT_ORDER),
                IntRange::Linear {
                    min: 0,
                    max: chain_order::LAST_ORDER,
                },
            )
            .hide(),
            first: EmbeddedUltra::rack_controls_for(mode),
            second: EmbeddedUltra::rack_controls_for(mode),
            hyacinth: Arc::default(),
            summer: Arc::default(),
            starried: Arc::default(),
            displays: std::array::from_fn(|_| Arc::default()),
            hyacinth_display: std::array::from_fn(|_| Arc::default()),
            summer_meters: Arc::default(),
            starried_display: Arc::default(),
        }
    }

    fn load_param(&self, index: usize) -> Option<&BoolParam> {
        if retired(index) || index>=vst3_host::FIRST {return None;}
        [
            Some(&self.load_first),
            Some(&self.load_second),
            Some(&self.load_hyacinth),
            Some(&self.load_summer),
            Some(&self.load_starried),
            None,
            None,
            Some(&self.load_hyacinth_second),Some(&self.load_summer_second),Some(&self.load_starried_second),None,None,
            None,None,Some(&self.load_audiopint),
        ][index]
    }

    pub fn enabled(&self, index: usize) -> bool {
        (if index>=vst3_host::FIRST {self.vst3.slots[index-vst3_host::FIRST].occupied()} else {self.load_param(index).is_some_and(|param| param.value())}) && self.order()[..VISIBLE_SLOTS].contains(&index)
    }

    pub fn set_enabled(&self, index: usize, enabled: bool, context: &dyn GuiContext) {
        if !enabled && self.enabled(index) {
            self.links.invalidate(self.global(index), context);
        }
        if index>=vst3_host::FIRST {if !enabled{self.vst3.slots[index-vst3_host::FIRST].clear();} return;}
        let Some(param) = self.load_param(index) else { return };
        let setter = ParamSetter::new(context);
        setter.begin_set_parameter(param);
        setter.set_parameter(param, enabled);
        setter.end_set_parameter(param);
    }

    /// UI insertion is a new instance; enable/disable and preset restore remain separate.
    pub fn add_fresh(&self,index:usize,context:&dyn GuiContext) {
        if kind(index)==STARRIED_SLOT { self.starried_controls_at(index).clear_instance_commands(); }
        fn restore<P:Params>(p:&P,fields:std::collections::BTreeMap<String,String>,context:&dyn GuiContext){
            p.deserialize_fields(&fields);
            for(_,param,_)in p.param_map(){unsafe{context.raw_begin_set_parameter(param);context.raw_set_parameter_normalized(param,param.default_normalized_value());context.raw_end_set_parameter(param);}}
        }
        match kind(index){
            0|1=>restore(self.slot_controls(index).as_ref(),UltraControls::default().serialize_fields(),context),
            HYACINTH_SLOT=>restore(self.hyacinth_controls_at(index).as_ref(),HyacinthControls::default().serialize_fields(),context),
            SUMMER_SLOT=>restore(self.summer_controls_at(index).as_ref(),RealSummerControls::default().serialize_fields(),context),
            STARRIED_SLOT=>restore(self.starried_controls_at(index).as_ref(),StarriedControls::default().serialize_fields(),context),
            _=>return,
        }
        self.links.invalidate(self.global(index),context);
        self.set_enabled(index,true,context);
    }

    pub fn global(&self,index:usize)->usize{self.chain_index*SLOT_COUNT+index}
    pub fn prefix(&self,prefix:&str)->String{if self.chain_index==0{prefix.into()}else{format!("b_{prefix}")}}
    pub fn hyacinth_controls_at(&self,i:usize)->Arc<HyacinthControls>{if i==7{self.hyacinth_second.clone()}else{self.hyacinth_controls()}}
    pub fn hyacinth_display_at(&self,i:usize)->[Arc<HyacinthDisplay>;3]{if i==7{self.hyacinth_display_second.clone()}else{self.hyacinth_display()}}
    pub fn summer_controls_at(&self,i:usize)->Arc<RealSummerControls>{if i==8{self.summer_second.clone()}else{self.real_summer_controls()}}
    pub fn summer_meters_at(&self,i:usize)->Arc<RealSummerMeters>{if i==8{self.summer_meters_second.clone()}else{self.real_summer_meters()}}
    pub fn starried_controls_at(&self,i:usize)->Arc<StarriedControls>{if i==9{self.starried_second.clone()}else{self.starried_controls()}}
    pub fn starried_display_at(&self,i:usize)->Arc<StarriedDisplay>{if i==9{self.starried_display_second.clone()}else{self.starried_display()}}
    pub fn order(&self) -> Order {
        chain_order::decode(self.order.value())
    }

    pub fn swap_positions(&self, first: usize, second: usize, context: &dyn GuiContext) {
        let mut order = self.order();
        order.swap(first, second);
        self.set_order(order, context);
    }

    pub fn move_position(&self, from: usize, to: usize, context: &dyn GuiContext) {
        let mut order = self.order();
        if from < to {
            order[from..=to].rotate_left(1);
        } else {
            order[to..=from].rotate_right(1);
        }
        self.set_order(order, context);
    }

    fn set_order(&self, order: Order, context: &dyn GuiContext) {
        let rank = chain_order::encode(order);
        if rank != self.order.value() {
            let setter = ParamSetter::new(context);
            setter.begin_set_parameter(&self.order);
            setter.set_parameter(&self.order, rank);
            setter.end_set_parameter(&self.order);
        }
    }

    pub fn slot_controls(&self, index: usize) -> Arc<UltraControls> {
        [&self.first, &self.second][index].clone()
    }

    pub fn slot_display(&self, index: usize) -> Arc<EmbeddedUltraDisplay> {
        self.displays[index].clone()
    }

    pub fn hyacinth_controls(&self) -> Arc<HyacinthControls> {
        self.hyacinth.clone()
    }

    pub fn hyacinth_display(&self) -> [Arc<HyacinthDisplay>; 3] {
        self.hyacinth_display.clone()
    }

    pub fn real_summer_controls(&self) -> Arc<RealSummerControls> {
        self.summer.clone()
    }

    pub fn real_summer_meters(&self) -> Arc<RealSummerMeters> {
        self.summer_meters.clone()
    }

    pub fn starried_controls(&self) -> Arc<StarriedControls> {
        self.starried.clone()
    }

    pub fn starried_display(&self) -> Arc<StarriedDisplay> {
        self.starried_display.clone()
    }
}

struct MidiDelay {
    samples: usize,
    pending: VecDeque<(u64, NoteEvent<()>)>,
}

impl MidiDelay {
    fn unused()->Self{Self{samples:0,pending:VecDeque::new()}}
    fn new() -> Self {
        Self {
            samples: 0,
            pending: VecDeque::with_capacity(8192),
        }
    }

    fn set_delay(&mut self, samples: usize, clock: u64) {
        if self.samples != samples {
            let shift = samples as i64 - self.samples as i64;
            for (due, _) in &mut self.pending {
                *due = due.saturating_add_signed(shift).max(clock);
            }
            self.samples = samples;
        }
    }

    fn push(&mut self, clock: u64, event: NoteEvent<()>) -> Option<NoteEvent<()>> {
        // Under an unusually dense MIDI burst, process the oldest event early
        // to keep both note transitions and callback memory usage bounded.
        let overflow = if self.pending.len() == self.pending.capacity() {
            self.pending.pop_front().map(|(_, event)| event)
        } else {
            None
        };
        self.pending.push_back((clock + self.samples as u64, event));
        overflow
    }

    fn take_due(&mut self, clock: u64) -> Option<NoteEvent<()>> {
        if self.pending.front().is_some_and(|(due, _)| *due <= clock) {
            self.pending.pop_front().map(|(_, event)| event)
        } else {
            None
        }
    }
}

pub struct ChainAudio {
    guests: Vec<vst3_host::Stage>,
    duplicate:Option<Box<ChainAudio>>,
    ultras: [EmbeddedUltra; ULTRA_COUNT],
    hyacinth: Box<EmbeddedHyacinthUltra>,
    hyacinth_through: StereoDelay,
    summer: Box<RealSummerAudio>,
    starried: Option<Box<StarriedAudio>>,
    bypass_delay: StereoDelay,
    enabled: [bool; SLOT_COUNT],
    generations: [i32;SLOT_COUNT],
    order: Order,
    upstream_midi: [MidiDelay; SLOT_COUNT],
    clock: u64,
    delay_samples: usize,
    maximum_delay:usize,
    tail_samples: u32,
    has_instruments: bool,
}

impl ChainAudio {
    pub fn new(rack: &Chain, config: &BufferConfig) -> Option<Box<Self>> {
        // Finish each bank on the heap before starting the next. Recursive
        // construction held two complete sets of DSP temporaries on Live's stack.
        let mut primary = Self::new_copy(rack, config, false)?;
        primary.duplicate = Some(Self::new_copy(rack, config, true)?);
        Some(primary)
    }

    #[inline(never)]
    fn new_copy(rack: &Chain, config: &BufferConfig, second: bool) -> Option<Box<Self>> {
        let module = |index| {
            EmbeddedUltra::new_with_configuration(
                rack.slot_controls(index),
                rack.slot_display(index),
                config.sample_rate,
                config.process_mode==ProcessMode::Offline,
                config.max_buffer_size as usize,
            )
        };
        let hyacinth = Box::new(EmbeddedHyacinthUltra::new(
            rack.hyacinth_controls_at(if second{7}else{2}),
            rack.hyacinth_display_at(if second{7}else{2}),
            config.sample_rate,
            config.process_mode == ProcessMode::Offline,
            config.max_buffer_size,
        )?);
        let hyacinth_delay = hyacinth.latency_samples() as usize;
        let summer = Box::new(RealSummerAudio::new(
            rack.summer_controls_at(if second{8}else{3}),
            rack.summer_meters_at(if second{8}else{3}),
            config.sample_rate,
        ));
        let starried = StarriedAudio::new(
            rack.starried_controls_at(if second{9}else{4}),
            rack.starried_display_at(if second{9}else{4}),
            config.sample_rate,
        ).map(Box::new);
        let guests=if second {Vec::new()}else{
            rack.vst3.prepare(config.sample_rate);
            rack.vst3.slots.iter().cloned().map(vst3_host::Stage::new).collect()
        };
        let max_delay = if second {0} else {vst3_host::MAX_DELAY*vst3_host::COUNT} +
            2*(hyacinth_delay +2047+ summer.maximum_latency() + starried.as_ref().map_or(0, |s|s.latency())+3*surprise_dsp::MAX_LATENCY);
        Some(Box::new(Self {
            guests,
            duplicate: None,
            ultras: [module(0)?, module(1)?],
            hyacinth,
            hyacinth_through: StereoDelay::new(hyacinth_delay+2047+surprise_dsp::MAX_LATENCY),
            summer,
            starried,
            bypass_delay: StereoDelay::new(max_delay),
            enabled: [false; SLOT_COUNT],
            generations:[0;SLOT_COUNT],
            order: chain_order::DEFAULT_ORDER,
            upstream_midi: std::array::from_fn(|i|if !second&&is_midi(i){MidiDelay::new()}else{MidiDelay::unused()}),
            clock: 0,
            delay_samples: 0,
            maximum_delay:max_delay,
            tail_samples: 0,
            has_instruments: false,
        }))
    }

    fn reset_filter_learning(&mut self){for module in &mut self.ultras{module.reset_filter_learning();}self.hyacinth.reset_filter_learning();self.hyacinth_through.reset();if let Some(second)=&mut self.duplicate{second.reset_filter_learning();}}
    fn bank(&self,index:usize)->&Self {if (7..12).contains(&index)||index==13{self.duplicate.as_ref().unwrap()}else{self}}
    fn bank_mut(&mut self,index:usize)->&mut Self {if (7..12).contains(&index)||index==13{self.duplicate.as_mut().unwrap()}else{self}}
    fn stage_latency(&self,index:usize)->usize {let bank=self.bank(index);match kind(index){VST3_SLOT=>bank.guests[index-vst3_host::FIRST].latency(),0|1=>bank.ultras[kind(index)].latency_samples()as usize,HYACINTH_SLOT=>bank.hyacinth.latency_samples() as usize,SUMMER_SLOT=>bank.summer.latency(),STARRIED_SLOT=>bank.starried.as_ref().map_or(0,|s|s.latency()),_=>0}}
    pub fn latency_samples(&self,rack:&Chain)->u32{(0..SLOT_COUNT).filter(|&i|rack.enabled(i)).map(|i|self.stage_latency(i) as u32).sum()}
    pub fn block_latency(&self)->u32{self.delay_samples as u32}
    fn reset_stage(&mut self,index:usize){if index>=vst3_host::FIRST {self.guests[index-vst3_host::FIRST].reset();return;}if index==14 || retired(index){return;}let bank=self.bank_mut(index);match kind(index){0|1=>bank.ultras[index].reset(),HYACINTH_SLOT=>{bank.hyacinth.reset();bank.hyacinth_through.reset();},SUMMER_SLOT=>bank.summer.reset(),STARRIED_SLOT=>{if let Some(s)=&mut bank.starried{s.reset();}},_=>unreachable!()}}
    pub fn reset(&mut self){for g in &mut self.guests{g.reset();}for i in (0..7).chain(std::iter::once(12)){self.reset_stage(i);}if let Some(d)=&mut self.duplicate{d.reset();}self.bypass_delay.reset();for m in &mut self.upstream_midi{m.pending.clear();}self.clock=0;}
    pub fn begin_block(&mut self,rack:&Chain,tempo:f32){
        // Update structural timing before computing host, dry and MIDI delays.
        self.summer.configure_limiter_timing();
        if let Some(second)=&mut self.duplicate{second.summer.configure_limiter_timing();}
        let enabled=std::array::from_fn(|i|rack.enabled(i)&&(kind(i)!=STARRIED_SLOT||self.bank(i).starried.is_some()));
        let order=rack.order();let mut before=0;
        for i in order.into_iter().filter(|&i|enabled[i]){if is_midi(i){self.upstream_midi[i].set_delay(before,self.clock);}before+=self.stage_latency(i);}
        if before!=self.delay_samples{self.bypass_delay.reset();self.delay_samples=before;}
        self.order=order;self.has_instruments=false;self.tail_samples=0;
        for i in 0..SLOT_COUNT{
            let generation=rack.links.generations[rack.global(i)].value.value();
            let fresh=generation!=self.generations[i];self.generations[i]=generation;
            if fresh && kind(i)==HYACINTH_SLOT {let bank=self.bank_mut(i);bank.hyacinth.fresh();bank.hyacinth_through.reset();}
            else if fresh||enabled[i]!=self.enabled[i]{self.reset_stage(i);}
            if fresh||enabled[i]!=self.enabled[i]{self.upstream_midi[i].pending.clear();}
            if !enabled[i]{continue;}
            if kind(i)<3{self.has_instruments=true;}
            let bank=self.bank_mut(i);
            let tail=match kind(i){
                VST3_SLOT=>{
                    let guest=&mut bank.guests[i-vst3_host::FIRST];
                    let tail=guest.begin(tempo);
                    if guest.instrument() { self.has_instruments=true; }
                    tail
                },
                AUDIOPINT_SLOT=>0,
                0|1=>{bank.ultras[i].begin_span(tempo);0},
                HYACINTH_SLOT=>{bank.hyacinth.begin_block(tempo);0},
                SUMMER_SLOT=>{bank.summer.begin_block();bank.summer.tail_samples()},
                STARRIED_SLOT=>{let s=bank.starried.as_mut().unwrap();s.begin_block();s.tail_samples()},
                _=>0};
            self.tail_samples=self.tail_samples.saturating_add(tail);
        }
        self.enabled=enabled;
    }
    fn deliver(&mut self,index:usize,event:NoteEvent<()>){let bank=self.bank_mut(index);if kind(index)==VST3_SLOT{bank.guests[index-vst3_host::FIRST].event(event);}else if kind(index)==HYACINTH_SLOT{bank.hyacinth.event(event);}else{bank.ultras[index].event(event);}}
    fn target_event(&mut self,index:usize,event:NoteEvent<()>,offset:u64){if is_midi(index)&&self.enabled[index]{if let Some(e)=self.upstream_midi[index].push(self.clock+offset,event){self.deliver(index,e);}}}
    pub fn event(&mut self,event:NoteEvent<()>){for i in 0..SLOT_COUNT{if is_midi(i)&&self.enabled[i]{if let Some(e)=self.upstream_midi[i].push(self.clock,event){self.deliver(i,e);}}}}
    fn stage(&mut self,index:usize,input:[f32;2],offset:&mirror_rack_modulation::Offsets)->([f32;2],mirror_rack_modulation::Signals){
        let bank=self.bank_mut(index);match kind(index){
            VST3_SLOT=>bank.guests[index-vst3_host::FIRST].frame(input,offset),
            AUDIOPINT_SLOT=>(input,[0.;mirror_rack_modulation::SOURCE_COUNT]),
            HYACINTH_SLOT=>{let dry=bank.hyacinth_through.frame_at(input,bank.hyacinth.latency_samples()as usize);let effect=bank.hyacinth.uses_audio_input();let y=bank.hyacinth.frame_with_input(input,offset);(if effect{y}else{[dry[0]+y[0],dry[1]+y[1]]},bank.hyacinth.rack_signals())},
            SUMMER_SLOT=>{let y=bank.summer.frame_with_modulation(input,offset);(y,bank.summer.rack_signals())},
            STARRIED_SLOT=>{let s=bank.starried.as_mut().unwrap();let y=s.frame_with_modulation(input,offset);(y,s.rack_signals())},
            _=>{let y=bank.ultras[index].frame_with_modulation(input,offset);(y,bank.ultras[index].rack_signals())}}
    }
    pub fn frame_with_offsets(&mut self,input:[f32;2],offsets:&[mirror_rack_modulation::Offsets;SLOT_COUNT])->([f32;2],[mirror_rack_modulation::Signals;SLOT_COUNT]){
        let mut wet=input;let mut signals=[[0.;mirror_rack_modulation::SOURCE_COUNT];SLOT_COUNT];
        for i in self.order{if !self.enabled[i]{continue;}if is_midi(i){while let Some(e)=self.upstream_midi[i].take_due(self.clock){self.deliver(i,e);}}let(y,s)=self.stage(i,wet,&offsets[i]);wet=y;signals[i]=s;}
        self.clock+=1;(wet,signals)
    }
    pub fn end_block(&mut self)->ProcessStatus{for i in 0..SLOT_COUNT{if !self.enabled[i]{continue;}let bank=self.bank_mut(i);match kind(i){0|1=>bank.ultras[i].end_span(),SUMMER_SLOT=>bank.summer.end_block(),STARRIED_SLOT=>bank.starried.as_mut().unwrap().end_block(),_=>{}}}if self.has_instruments{ProcessStatus::KeepAlive}else if self.tail_samples>0{ProcessStatus::Tail(self.tail_samples)}else{ProcessStatus::Normal}}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn audiopint_routes_notes_across_chains_and_occupies_one_slot(){
        let r=Rack::new(EmbeddedMode::Instrument);set_bool(&r.a.load_first,false);load(&r.a,14);load(&r.b,0);
        let mut score=crate::audiopint::Score::default();score.tracks[0].target=SLOT_COUNT;score.tracks[0].notes.push(crate::audiopint::Note::default());r.a.audiopint.score.write(score).unwrap();
        let mut audio=RackAudio::new(&r,&offline_config()).unwrap();audio.begin_block(&r,120.);audio.event(NoteEvent::NoteOn{timing:0,voice_id:None,channel:0,note:60,velocity:1.});
        let mut energy=0.;for sample in 0..12000{if sample%256==0{audio.begin_block(&r,120.);}let y=audio.frame([0.;2],false);assert!(y.iter().all(|v|v.is_finite()));energy+=y[0]*y[0]+y[1]*y[1];}assert!(energy>1e-7,"Audiopint did not reach chain B: {energy}");assert_eq!((0..SLOT_COUNT).filter(|&i|r.a.enabled(i)).count(),1);
    }


    #[test]fn quadrature_track_audio_runs_without_midi_and_has_no_hidden_dry_path(){
        let r=Rack::new(EmbeddedMode::Effect);set_bool(&r.a.load_first,false);load(&r.a,HYACINTH_SLOT);
        let c=r.a.hyacinth_controls_at(HYACINTH_SLOT);for osc in &c.oscillators{set_bool(&osc.enabled,false);}set_bool(&c.oscillators[0].enabled,true);
        value(&c.engine(0).engine,21);set_bool(&c.engine(0).running,false);value(&c.engine(0).engines.quadrature.audio_input,1.);value(&c.engine(0).engines.quadrature.theta,135.);
        let mut audio=RackAudio::new(&r,&offline_config()).unwrap();audio.begin_block(&r,120.);let delay=audio.block_latency();assert!(delay>1024);
        let mut energy=0.;for i in 0..30000{if i%256==0{audio.begin_block(&r,120.);}let x=(i as f32*std::f32::consts::TAU*220./48000.).sin()*0.2;let y=audio.frame([x,x],false);assert!(y.iter().all(|x|x.is_finite()));if i>24000{energy+=y[0]*y[0]+y[1]*y[1];}}
        assert!(energy<1e-6,"dry track leaked through the cancellation: {energy}");
        value(&c.engine(0).engines.quadrature.theta,0.);let mut energy=0.;for i in 0..20000{if i%256==0{audio.begin_block(&r,120.);}let x=(i as f32*std::f32::consts::TAU*220./48000.).sin()*0.2;let y=audio.frame([x,0.],false);if i>12000{energy+=y[0]*y[0];}}
        assert!(energy>0.001,"no track audio reached Quadrature without MIDI: {energy}");
        value(&c.engine(0).engines.quadrature.carrier,40000.);audio.begin_block(&r,120.);
        assert_eq!(c.engine(0).engines.quadrature.carrier.value(),40000.);assert_eq!(audio.block_latency(),delay,"carrier automation changed host latency");
        let mut energy=0.;for i in 0..12000{if i%256==0{audio.begin_block(&r,120.);}let x=(i as f32*std::f32::consts::TAU*20000./48000.).sin()*0.2;let y=audio.frame([x,0.],false);if i>8000{energy+=y[0]*y[0];}}
        assert!(energy>0.001,"20 kHz track audio did not reach the rack output: {energy}");

    }

    #[test]
    fn reserved_slots_cannot_be_loaded_or_automated() {
        let r = Rack::new(EmbeddedMode::Effect);
        for chain in [&r.a, &r.b] {
            for slot in [5, 6, 10, 11, 12, 13] {
                assert!(chain.load_param(slot).is_none());
                assert!(!chain.enabled(slot));
            }
        }
        assert!(!r.param_map().iter().any(|(id,_,_)| crate::removed_module_key(id)));
    }

    fn value<P:Param>(p:&P,v:P::Plain){unsafe{p.as_ptr().set_normalized_value(p.preview_normalized(v));}}
    fn load(chain:&Chain,index:usize){let mut order=chain.order();let at=order.iter().position(|&s|s==index).unwrap();order.swap(0,at);value(&chain.order,chain_order::encode(order));set_bool(chain.load_param(index).unwrap(),true);}
    #[test]
    fn limiter_timing_updates_host_parallel_alignment_and_dry_delay_in_the_same_block(){
        let r=Rack::new(EmbeddedMode::Effect);set_bool(&r.a.load_first,false);load(&r.a,SUMMER_SLOT);
        let controls=r.a.summer_controls_at(SUMMER_SLOT);value(&controls.mode,crate::real_summer::Saturation::Clean);
        set_bool(&controls.limiter,false);
        let mut audio=RackAudio::new(&r,&offline_config()).unwrap();audio.begin_block(&r,120.);
        let old=audio.block_latency();
        value(&controls.limiter_attack,5.);value(&controls.limiter_lookahead,20.);
        audio.begin_block(&r,120.);let delay=audio.block_latency();
        assert!(delay>old);assert_eq!(delay,audio.latency_samples(&r));
        for bypass in [false,true]{
            audio.reset();audio.begin_block(&r,120.);
            for i in 0..delay+8{
                let y=audio.frame(if i==0{[0.25,-0.125]}else{[0.;2]},bypass);
                let expected=if i==delay{[0.25,-0.125]}else{[0.;2]};
                assert_eq!(y,expected,"bypass {bypass}, frame {i}, latency {delay}");
            }
        }
        value(&controls.limiter_attack,0.05);value(&controls.limiter_lookahead,0.25);
        audio.begin_block(&r,120.);assert!(audio.block_latency()<old);
        assert_eq!(audio.block_latency(),audio.latency_samples(&r));
    }

    #[test]
    fn duplicate_controls_displays_and_host_ids_are_independent(){
        let r=Rack::new(EmbeddedMode::Instrument);let a=r.a.hyacinth_controls_at(2);let b=r.a.hyacinth_controls_at(7);
        assert!(!Arc::ptr_eq(&a,&b));value(&b.master,0.17);assert_ne!(a.master.value(),b.master.value());
        assert!(!Arc::ptr_eq(&r.a.hyacinth_display_at(2)[0],&r.a.hyacinth_display_at(7)[0]));
        let ids:std::collections::HashSet<_>=r.param_map().into_iter().map(|(id,_,_)|id).collect();
        for id in ["h1_hu_master","h2_hu_master","b_h2_hu_master","rs2_bypass"]{assert!(ids.contains(id),"missing duplicate parameter {id}");}
    }
    #[test]
    fn duplicate_audio_runs_in_series_and_counts_both_latencies(){
        let r=Rack::new(EmbeddedMode::Effect);set_bool(&r.a.load_first,false);let mut order=chain_order::DEFAULT_ORDER;for(pos,id)in [3,8,2,7,0].into_iter().enumerate(){let at=order.iter().position(|&i|i==id).unwrap();order.swap(pos,at);}value(&r.a.order,chain_order::encode(order));set_bool(r.a.load_param(3).unwrap(),true);set_bool(r.a.load_param(8).unwrap(),true);
        for i in [3,8]{value(&r.a.summer_controls_at(i).mode,crate::real_summer::Saturation::Clean);set_bool(&r.a.summer_controls_at(i).limiter,false);}
        let mut audio=RackAudio::new(&r,&offline_config()).unwrap();audio.begin_block(&r,120.);
        let expected=audio.chains[0].summer.latency()+audio.chains[0].duplicate.as_ref().unwrap().summer.latency();assert_eq!(audio.block_latency(),expected as u32);
        let mut hits=Vec::new();for i in 0..expected+32{let y=audio.frame(if i==0{[0.25,-0.125]}else{[0.;2]},false);if y[0].abs()>1e-6{hits.push((i,y));}}
        assert!(!hits.is_empty());assert!(hits.iter().all(|(i,_)|*i==expected));
        set_bool(r.a.load_param(2).unwrap(),true);set_bool(r.a.load_param(7).unwrap(),true);audio.begin_block(&r,120.);audio.event(NoteEvent::NoteOn{timing:0,voice_id:None,channel:0,note:60,velocity:1.});
        assert_eq!(audio.chains[0].upstream_midi[2].pending.len(),1);assert_eq!(audio.chains[0].upstream_midi[7].pending.len(),1);
        for _ in 0..audio.block_latency()+1 {audio.frame([0.;2],false);}
        assert!(audio.chains[0].upstream_midi[2].pending.is_empty()&&audio.chains[0].upstream_midi[7].pending.is_empty());
    }
    #[test]
    fn two_parallel_chains_sum_and_each_bypass_silences_only_its_contribution(){
        let rack=Rack::new(EmbeddedMode::Effect);set_bool(&rack.a.load_first,false);load(&rack.b,SUMMER_SLOT);set_bool(&rack.b.summer.bypass,true);
        let mut audio=RackAudio::new(&rack,&offline_config()).unwrap();let mut out=[0.;2];
        let mut render=|audio:&mut RackAudio|{audio.begin_block(&rack,120.);let mut out=[0.;2];for _ in 0..1024{out=audio.frame([0.25,-0.125],false);}audio.end_block();out};
        out=render(&mut audio);assert_eq!(out,[0.5,-0.25]);
        set_bool(&rack.a.bypass,true);assert_eq!(render(&mut audio),[0.25,-0.125]);
        set_bool(&rack.b.bypass,true);assert_eq!(render(&mut audio),[0.;2]);
        assert_eq!(audio.frame([0.25,-0.125],true),[0.25,-0.125]);
        set_bool(&rack.a.bypass,false);assert_eq!(render(&mut audio),[0.25,-0.125]);
    }
    #[test]
    fn each_chain_enforces_five_slots_and_has_independent_module_state(){
        let rack=Rack::new(EmbeddedMode::Effect);for c in [&rack.a,&rack.b]{for i in 0..SLOT_COUNT{if let Some(param) = c.load_param(i) { set_bool(param,true); }}assert_eq!((0..SLOT_COUNT).filter(|&i|c.enabled(i)).count(),5);}
        set_bool(&rack.a.summer.bypass,true);assert!(!rack.b.summer.bypass.value());
        let ids:std::collections::HashSet<_>=rack.param_map().into_iter().map(|(id,_,_)|id).collect();for id in ["rs_bypass","b_rs_bypass","chain_bypass","b_chain_bypass"]{assert!(ids.contains(id),"missing {id}");}
    }
    #[test]
    fn parallel_latency_is_maximum_and_the_faster_branch_is_aligned(){
        let rack=Rack::new(EmbeddedMode::Effect);set_bool(&rack.a.load_first,false);load(&rack.b,SUMMER_SLOT);value(&rack.b.summer.mode,crate::real_summer::Saturation::Clean);set_bool(&rack.b.summer.limiter,false);
        let mut audio=RackAudio::new(&rack,&offline_config()).unwrap();audio.begin_block(&rack,120.);let delay=audio.block_latency();assert_eq!(delay,audio.chains[1].summer.latency() as u32);assert!(delay>0);
        let mut hits=Vec::new();for i in 0..delay as usize+32{let y=audio.frame(if i==0{[0.25,-0.125]}else{[0.;2]},false);if y[0].abs()>1e-5{hits.push((i,y));}}
        assert!(hits.iter().all(|(i,_)|*i==delay as usize),"unaligned branches {hits:?}");assert!(!hits.is_empty());
    }
    #[test]
    fn actual_audio_modulation_crosses_from_chain_a_to_chain_b(){
        fn render(link:bool)->Vec<f32>{
            let rack=Rack::new(EmbeddedMode::Effect);set_bool(&rack.a.load_first,false);load(&rack.a,SUMMER_SLOT);load(&rack.b,SUMMER_SLOT);
            let row=&rack.links.routes[0];value(&row.source_module,SUMMER_SLOT as i32);value(&row.source,mirror_rack_modulation::INPUT_AMPLITUDE as i32);value(&row.target_module,(SLOT_COUNT+SUMMER_SLOT) as i32);value(&row.target,1);value(&row.depth,1.);set_bool(&row.enabled,link);
            let mut audio=RackAudio::new(&rack,&offline_config()).unwrap();audio.begin_block(&rack,120.);let mut result=Vec::new();for i in 0..48000{let x=(i as f32*std::f32::consts::TAU*220./48000.).sin()*0.6;let y=audio.frame([x,x],false);if i>24000{result.push(y[0]);}}result
        }
        let a=render(false);let b=render(true);let difference:f32=a.iter().zip(b).map(|(a,b)|(a-b).abs()).sum();assert!(difference>100.,"cross-chain route had no audible effect: {difference}");
    }

    fn offline_config() -> BufferConfig {
        BufferConfig {
            sample_rate: 48_000.0,
            min_buffer_size: None,
            max_buffer_size: 256,
            process_mode: ProcessMode::Offline,
        }
    }

    fn set_bool(param: &BoolParam, value: bool) {
        // The rack owns this parameter until the test completes.
        unsafe {
            param
                .as_ptr()
                .set_normalized_value(f32::from(u8::from(value)))
        };
    }

    #[test]
    fn rack_registers_unique_host_parameter_ids_and_one_host_bypass() {
        let rack = Rack::new(EmbeddedMode::Instrument);
        let mut ids = std::collections::HashSet::new();
        let mut bypasses = 0;
        for (id, param, _) in rack.param_map() {
            assert!(ids.insert(id));
            if unsafe { param.flags() }.contains(ParamFlags::BYPASS) {
                bypasses += 1;
            }
        }
        assert!(ids.iter().any(|id| id.starts_with("u1_")));
        assert!(ids.iter().any(|id| id.starts_with("u2_")));
        assert!(ids.iter().any(|id| id.starts_with("h1_")));
        assert!(ids.iter().any(|id| id.starts_with("rs_")));
        assert_eq!(bypasses, 1);
    }

    #[test]
    fn hyacinth_ultra_keeps_every_original_rack_parameter_and_persisted_field() {
        let original = hyacinth::Controls::default();
        let rack = Rack::new(EmbeddedMode::Instrument);
        let rack_ids: std::collections::HashSet<_> =
            rack.param_map().into_iter().map(|(id, _, _)| id).collect();
        for (id, _, _) in original.param_map() {
            assert!(rack_ids.contains(&format!("h1_{id}")), "missing {id}");
        }
        let fields = rack.serialize_fields();
        for (key, value) in original.serialize_fields() {
            assert_eq!(fields.get(&format!("h1_{key}")), Some(&value));
        }
    }

    #[test]
    fn large_realtime_callbacks_keep_spectral_timing_without_worker_underruns(){
        let rack=Rack::new(EmbeddedMode::Effect);set_bool(&rack.a.first.filters[0].temporal_mode,true);set_bool(&rack.a.first.filters[0].enabled,true);
        let mut config=offline_config();config.process_mode=ProcessMode::Realtime;config.max_buffer_size=4096;
        let mut audio=RackAudio::new(&rack,&config).unwrap();audio.begin_block(&rack,120.);assert_eq!(audio.block_latency(),2048);
        for i in 0..8192 {let y=audio.frame(if i==0{[0.25,-0.125]}else{[0.;2]},true);assert_eq!(y,if i==2048{[0.25,-0.125]}else{[0.;2]});}
        assert_eq!(rack.a.first.filters[0].surprise.meter.underruns.load(std::sync::atomic::Ordering::Relaxed),0);
    }

    #[test]
    fn changing_window_updates_root_host_latency_and_bypass_alignment() {
        let rack=Rack::new(EmbeddedMode::Effect);
        set_bool(&rack.a.first.filters[0].temporal_mode,true);set_bool(&rack.a.first.filters[0].enabled,true);
        let mut config=offline_config();config.process_mode=ProcessMode::Realtime;config.max_buffer_size=128;
        let mut audio=RackAudio::new(&rack,&config).unwrap();
        for index in [2,1,0,2] {
            value(&rack.a.first.filters[0].temporal.window,index);
            audio.begin_block(&rack,120.);let latency=surprise_dsp::Window::from_index(index).samples();assert_eq!(audio.block_latency(),latency as u32);
            for i in 0..latency+2048 {
                let y=audio.frame(if i==0{[0.25,-0.125]}else{[0.;2]},true);
                assert_eq!(y,if i==latency{[0.25,-0.125]}else{[0.;2]},"window {index} frame {i}");
            }
            audio.end_block();
        }
        assert_eq!(rack.a.first.filters[0].surprise.meter.underruns.load(std::sync::atomic::Ordering::Relaxed),0);
    }

    #[test]
    fn surprise_dynamic_latency_and_host_bypass_cover_both_products() {
        let rack=Rack::new(EmbeddedMode::Effect);
        let mut audio=RackAudio::new(&rack,&offline_config()).unwrap();
        audio.begin_block(&rack,120.);assert_eq!(audio.block_latency(),0);audio.end_block();
        set_bool(&rack.a.first.filters[0].surprise_mode,true);
        set_bool(&rack.a.first.bypass,true);
        audio.begin_block(&rack,120.);
        assert_eq!(audio.block_latency(),surprise_dsp::WORKER_LATENCY as u32);
        let marker=[0.25,-0.125];
        for i in 0..surprise_dsp::WORKER_LATENCY+16 {let y=audio.frame(if i==0{marker}else{[0.;2]},true);assert_eq!(y,if i==surprise_dsp::WORKER_LATENCY{marker}else{[0.;2]});}
        audio.end_block();set_bool(&rack.a.load_hyacinth,true);
        set_bool(&rack.a.hyacinth.filters[0].surprise_mode,true);
        set_bool(&rack.a.hyacinth.filters[1].surprise_mode,true);
        value(&rack.a.hyacinth.filter_order,1);
        audio.begin_block(&rack,120.);
        assert_eq!(audio.block_latency(),audio.chains[0].hyacinth.latency_samples()+surprise_dsp::WORKER_LATENCY as u32);
        assert!(audio.block_latency()>=(2*surprise_dsp::WORKER_LATENCY+surprise_dsp::FFT)as u32);
        set_bool(&rack.a.hyacinth.filters[1].thermal_mode,true);set_bool(&rack.a.hyacinth.filters[1].surprise_mode,false);audio.begin_block(&rack,120.);assert!(audio.block_latency()>=(2*surprise_dsp::WORKER_LATENCY+surprise_dsp::FFT)as u32);
        let ids:std::collections::HashSet<_>=rack.param_map().into_iter().map(|(id,_,_)|id).collect();
        for prefix in ["u1_","u2_","h1_","h2_","b_u1_","b_u2_","b_h1_","b_h2_"] {for filter in 1..=2{assert!(ids.contains(&format!("{prefix}surprise_memory_{filter}")));assert!(ids.contains(&format!("{prefix}thermal_lattice_{filter}")));assert!(ids.contains(&format!("{prefix}gravity_center_{filter}")));assert!(ids.contains(&format!("{prefix}temporal_density_{filter}")));}}
    }

    #[test]
    fn real_summer_adds_its_insert_delay_to_hyacinth_and_host_bypass() {
        let rack = Rack::new(EmbeddedMode::Effect);
        let mut audio = RackAudio::new(&rack, &offline_config()).unwrap();
        set_bool(&rack.load_hyacinth, true);
        set_bool(&rack.load_summer, true);
        let delay = audio.latency_samples(&rack);
        assert_eq!(
            delay,
            audio.hyacinth.latency_samples() + audio.summer.latency() as u32
        );
        audio.begin_block(&rack, 120.0);
        let dry = [0.75, -0.5];
        assert_eq!(audio.frame(dry, true), [0.0; 2]);
        for _ in 1..delay {
            assert_eq!(audio.frame([0.0; 2], true), [0.0; 2]);
        }
        assert_eq!(audio.frame([0.0; 2], true), dry);
    }

    #[test]
    fn layering_preserves_bypass_alignment_and_reset_clears_the_delay() {
        let rack = Rack::new(EmbeddedMode::Effect);
        let mut audio = RackAudio::new(&rack, &offline_config()).unwrap();
        audio.begin_block(&rack, 120.0);
        let marker = [0.25, -0.125];
        assert_eq!(audio.latency_samples(&rack), 0);
        assert_eq!(audio.frame(marker, true), marker);
        audio.end_block();

        set_bool(&rack.load_hyacinth, true);
        audio.begin_block(&rack, 120.0);
        let latency = audio.latency_samples(&rack);
        assert_eq!(latency, audio.hyacinth.latency_samples());
        assert!(latency >= hyacinth::LATENCY_SAMPLES);
        assert_eq!(audio.frame(marker, true), [0.0; 2]);
        for _ in 1..latency {
            assert_eq!(audio.frame([0.0; 2], true), [0.0; 2]);
        }
        assert_eq!(audio.frame([0.0; 2], true), marker);
        audio.frame(marker, true);
        audio.end_block();
        audio.reset();
        audio.begin_block(&rack, 120.0);
        for _ in 0..=latency {
            assert_eq!(audio.frame([0.0; 2], true), [0.0; 2]);
        }
        audio.end_block();
    }

    #[test]
    fn delayed_midi_stays_in_order_after_moving_an_insert() {
        let mut midi = MidiDelay::new();
        let event = |note| NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note,
            velocity: 0.9,
        };
        midi.set_delay(30, 0);
        assert!(midi.push(10, event(60)).is_none());
        assert!(midi.push(12, event(62)).is_none());
        assert!(midi.take_due(29).is_none());
        midi.set_delay(10, 29);
        assert!(matches!(
            midi.take_due(29),
            Some(NoteEvent::NoteOn { note: 60, .. })
        ));
        assert!(matches!(
            midi.take_due(29),
            Some(NoteEvent::NoteOn { note: 62, .. })
        ));
        assert!(midi.take_due(29).is_none());
    }

    #[test]
    fn starried_and_summer_follow_the_saved_signal_order() {
        fn render(reverse: bool) -> (Vec<[f32; 2]>, u32) {
            let rack = Rack::new(EmbeddedMode::Effect);
            set_bool(&rack.load_first, false);
            set_bool(&rack.load_summer, true);
            set_bool(&rack.load_starried, true);
            if reverse {
                let mut order = rack.order();
                order.swap(SUMMER_SLOT, STARRIED_SLOT);
                unsafe {
                    rack.order.as_ptr().set_normalized_value(
                        rack.order.preview_normalized(chain_order::encode(order)),
                    );
                }
            }
            let config = offline_config();
            let mut rack_audio = RackAudio::new(&rack, &config).unwrap();
            let mut summer = RealSummerAudio::new(
                rack.real_summer_controls(),
                Arc::default(),
                config.sample_rate,
            );
            let mut starried =
                StarriedAudio::new(rack.starried_controls(), Arc::default(), config.sample_rate)
                    .unwrap();
            let delay = rack_audio.latency_samples(&rack);
            assert_eq!(delay as usize, summer.latency() + starried.latency());
            let mut output = Vec::new();
            for block in 0..24 {
                rack_audio.begin_block(&rack, 120.0);
                summer.begin_block();
                starried.begin_block();
                for index in 0..256 {
                    let phase = (block * 256 + index) as f32 * 0.043;
                    let input = [0.8 * phase.sin(), 0.7 * (phase * 1.37).cos()];
                    let expected = if reverse {
                        summer.frame(starried.frame(input))
                    } else {
                        starried.frame(summer.frame(input))
                    };
                    let actual = rack_audio.frame(input, false);
                    assert_eq!(actual, expected);
                    output.push(actual);
                }
                assert!(matches!(rack_audio.end_block(), ProcessStatus::Tail(_)));
                starried.end_block();
                summer.end_block();
            }
            (output, delay)
        }

        let (forward, latency) = render(false);
        let (reverse, reverse_latency) = render(true);
        assert_eq!(latency, reverse_latency);
        assert!(forward
            .iter()
            .zip(reverse)
            .any(|(a, b)| (a[0] - b[0]).abs() > 0.001));
    }
}
