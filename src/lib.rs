mod chain_order;
mod vst3_host;
pub mod audiopint;
mod editor_size;
mod faceplate_layout;
mod rack;
mod rack_modulation;
#[cfg(test)]
mod rack_modulation_integration_tests;
mod rack_presets;
mod real_summer;
mod class_d;
mod starried;
mod transformer;
mod soft_clipper;
mod loudness_weight;
mod true_peak;
mod ui;
use color_distortion_ultra::EmbeddedMode;
use editor_size::EditorSize;
use nih_plug::prelude::*;
use nih_plug::wrapper::state::ParamValue;
use rack::{Rack, RackAudio};
use std::{
    any::Any,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc,
    },
};

fn restore_ultra_transform_defaults(state: &mut PluginState) {
    for prefix in ["h1_","h2_","b_h1_","b_h2_"] {hyacinth::restore_legacy_defaults(state,prefix);}
    for prefix in ["u1_", "u2_", "b_u1_", "b_u2_"] {
        color_distortion_ultra::restore_ultra_transform_defaults(state, prefix);
    }
}

#[cfg(test)]
#[test]
fn restore_thermal_defaults_for_every_hyacinth_copy(){
    use std::collections::BTreeMap;
    let mut state=PluginState{version:"0.8.0".into(),params:BTreeMap::new(),fields:BTreeMap::new()};
    for prefix in ["h1_","h2_","b_h1_","b_h2_"] {state.fields.insert(format!("{prefix}hu_state_version"),"3".into());state.params.insert(format!("{prefix}hu_filter_surprise_1"),ParamValue::Bool(true));}
    restore_ultra_transform_defaults(&mut state);
    for prefix in ["h1_","h2_","b_h1_","b_h2_"] {assert!(matches!(state.params[&format!("{prefix}hu_filter_surprise_1")],ParamValue::Bool(true)));for filter in 1..=2{assert!(matches!(state.params[&format!("{prefix}hu_filter_temporal_{filter}")],ParamValue::Bool(false)));assert!(matches!(state.params[&format!("{prefix}hu_filter_thermal_{filter}")],ParamValue::Bool(false)));assert!(matches!(state.params[&format!("{prefix}hu_filter_gravity_{filter}")],ParamValue::Bool(false)));}assert!(!state.params.contains_key(&format!("{prefix}engine")));}
}

fn restore_rack_layout(state:&mut PluginState) {
    let version=match state.params.get("rack_layout"){Some(ParamValue::I32(n))=>*n,_=>0};
    if version<3 {
        for prefix in ["","b_"] {
            let id=format!("{prefix}module_order");let rank=match state.params.get(&id){Some(ParamValue::I32(n))=>*n,_=>0};
            state.params.insert(id,ParamValue::I32(if version==0{chain_order::migrate_legacy(rank)}else{chain_order::migrate_seven(rank)}));
            for load in ["loadh2","loadrs2","loadstar2"] {state.params.insert(format!("{prefix}{load}"),ParamValue::Bool(false));}
        }
        if version==0 {for id in ["b_load1","b_load2","b_loadh","b_loadrs","b_loadstar"] {state.params.insert(id.into(),ParamValue::Bool(false));}}
        // Chain B's stable identities move past the newly added A copies.
        for field in ["link_source_module","link_target_module"] {for row in 1..=crate::rack_modulation::ROUTES{let id=format!("{field}_{row}");if let Some(ParamValue::I32(n))=state.params.get_mut(&id){if (7..14).contains(n){*n+=7;}}}}
        let generations:Vec<_>=(7..14).map(|i|state.params.get(&format!("link_generation_{}",i+1)).cloned()).collect();
        for (i,value) in generations.into_iter().enumerate(){if let Some(v)=value{state.params.insert(format!("link_generation_{}",i+15),v);}}
        for i in 8..=14 {state.params.insert(format!("link_generation_{i}"),ParamValue::I32(0));}
    }
    if version==3 {
        for prefix in ["","b_"] {let id=format!("{prefix}module_order");let rank=match state.params.get(&id){Some(ParamValue::I32(n))=>*n,_=>0};state.params.insert(id,ParamValue::I32(chain_order::migrate_twelve(rank)));}
        for field in ["link_source_module","link_target_module"] {for row in 1..=crate::rack_modulation::ROUTES{if let Some(ParamValue::I32(n))=state.params.get_mut(&format!("{field}_{row}")){if (12..24).contains(n){*n+=2;}}}}
        let generations:Vec<_>=(13..=24).map(|i|state.params.get(&format!("link_generation_{i}")).cloned()).collect();
        for (i,value) in generations.into_iter().enumerate(){if let Some(v)=value{state.params.insert(format!("link_generation_{}",i+15),v);}}
        for i in 13..=14 {state.params.insert(format!("link_generation_{i}"),ParamValue::I32(0));}
    }
    if version==4{for prefix in ["","b_"]{let id=format!("{prefix}module_order");let rank=match state.params.get(&id){Some(ParamValue::I32(n))=>*n,_=>0};state.params.insert(id,ParamValue::I32(chain_order::migrate_fourteen(rank)));}}
    if version<5{
        for prefix in ["","b_"]{state.params.insert(format!("{prefix}loadaudiopint"),ParamValue::Bool(false));}
        for field in ["link_source_module","link_target_module"]{for row in 1..=crate::rack_modulation::ROUTES{if let Some(ParamValue::I32(n))=state.params.get_mut(&format!("{field}_{row}")){if (14..28).contains(n){*n+=1;}}}}
        let generations:Vec<_>=(15..=28).map(|i|state.params.get(&format!("link_generation_{i}")).cloned()).collect();for(i,v)in generations.into_iter().enumerate(){if let Some(v)=v{state.params.insert(format!("link_generation_{}",i+16),v);}}state.params.insert("link_generation_15".into(),ParamValue::I32(0));
    }
    if version < 6 {
        // The earlier migration helpers already encode into today's order.
        // Version 5 alone still has five base-15 digits at this point.
        if version == 5 {
            for key in ["module_order","b_module_order"] {
                if let Some(ParamValue::I32(n)) = state.params.get_mut(key) {
                    *n = chain_order::migrate_fifteen(*n);
                }
            }
        }
        for key in ["link_source_module", "link_target_module"] {
            for row in 1..=rack_modulation::ROUTES {
                if let Some(ParamValue::I32(n)) = state.params.get_mut(&format!("{key}_{row}")) {
                    if (15..30).contains(n) { *n += 5; }
                }
            }
        }
        for n in (16..=30).rev() {
            let old = state.params.remove(&format!("link_generation_{n}")).unwrap_or(ParamValue::I32(0));
            state.params.insert(format!("link_generation_{}",n+5),old);
        }
        for n in 16..=20 {state.params.insert(format!("link_generation_{n}"),ParamValue::I32(0));}
        vst3_host::migrate_fields(&mut state.fields);
    }
    // The retired identities on each chain are permanent holes. Other
    // modules keep their order, MIDI destinations and modulation identities.
    for row in 1..=crate::rack_modulation::ROUTES {
        let field = |name: &str| match state.params.get(&format!("{name}_{row}")) {
            Some(ParamValue::I32(value)) => (*value).max(0) as usize,
            _ => 0,
        };
        let from = field("link_source_module");
        let to = field("link_target_module");
        let removed = [from, to].iter().any(|id| rack::retired(*id % rack::SLOT_COUNT))
            || !rack_modulation::supported_ports(
                from, field("link_source") as u32, to, field("link_target") as u32,
            );
        if removed {
            state.params.insert(format!("link_enabled_{row}"), ParamValue::Bool(false));
        }
    }
    // Drop old deck paths as well as controls. No file should open on recall.
    state.fields.retain(|id, _| !removed_module_key(id));
    state.params.retain(|id, _| {
        if removed_module_key(id) { return false; }
        let id = id.strip_prefix("b_").unwrap_or(id);
        !matches!(id, "loadamps" | "loadamps2") && !id.starts_with("amps_") && !id.starts_with("amps2_")
    });
    state.params.insert("rack_layout".into(),ParamValue::I32(6));
}

fn removed_module_key(id: &str) -> bool {
    let key = id.strip_prefix("b_").unwrap_or(id);
    ["vinyl_", "vinyl2_", "chorima_", "chorima2_", "loadvinyl", "loadchorima"]
        .iter().any(|prefix| key.starts_with(prefix))
}

struct BoxEditor {
    // Only the Mirror stock instance negotiates text entry with its host.
    // Third-party hosts own their own keyboard policies.
    stock: bool,
    rack: Arc<Rack>,
    open: Arc<AtomicBool>,
    scale: AtomicU32,
    size: Arc<EditorSize>,
}
impl Editor for BoxEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        let scale = f32::from_bits(self.scale.load(Ordering::Relaxed));
        let mut state = ui::UiState::new(self.rack.clone());
        self.size.clear_request();
        state.attach_editor(self.size.clone(), context);
        let (width, height) = self.size.current();
        #[cfg(target_os = "macos")]
        let mut text_input = self.stock.then(summer_stock::TextInput::default);
        let guest_parent=match &parent {
            ParentWindowHandle::Win32Hwnd(handle)=>*handle as usize,
            _=>0,
        };
        let window = egui_baseview::EguiWindow::open_parented(
            &parent,
            baseview::WindowOpenOptions {
                title: "In the Box".into(),
                size: baseview::Size::new(width.into(), height.into()),
                scale: if scale > 0. {
                    baseview::WindowScalePolicy::ScaleFactor(scale as f64)
                } else {
                    baseview::WindowScalePolicy::SystemScaleFactor
                },
            },
            Default::default(),
            state,
            |ctx, _, _| ui::setup(ctx),
            move |ctx, queue, state| {
                ctx.data_mut(|d| d.insert_temp(egui_baseview::egui::Id::new("itb-native-parent"), if guest_parent!=0 {guest_parent} else {queue.native_view()}));
                ui::draw(ctx, state);
                #[cfg(target_os = "macos")]
                if let Some(input) = &mut text_input {
                    input.update(ctx, queue.native_view());
                }
            },
        );
        self.open.store(true, Ordering::Release);
        Box::new(Handle {
            window,
            open: self.open.clone(),
        })
    }
    fn size(&self) -> (u32, u32) {
        self.size.current()
    }
    fn can_resize(&self) -> bool {
        true
    }
    fn constrain_size(&self, width: u32, height: u32) -> (u32, u32) {
        EditorSize::constrain((width, height))
    }
    fn resize(&self, width: u32, height: u32) -> bool {
        self.size.commit((width, height));
        true
    }
    fn requested_size(&self) -> (u32, u32) {
        self.size.requested()
    }
    fn set_scale_factor(&self, x: f32) -> bool {
        if self.open.load(Ordering::Acquire) || !x.is_finite() || x <= 0. {
            return false;
        }
        self.scale.store(x.to_bits(), Ordering::Relaxed);
        true
    }
    fn param_value_changed(&self, _: &str, _: f32) {}
    fn param_modulation_changed(&self, _: &str, _: f32) {}
    fn param_values_changed(&self) {}
}
struct Handle {
    window: baseview::WindowHandle,
    open: Arc<AtomicBool>,
}
// The host creates and drops this erased GUI handle on the native UI thread.
unsafe impl Send for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        self.open.store(false, Ordering::Release);
        self.window.close();
    }
}
macro_rules! plugin {
    ($name:ident, $title:literal, $id:literal, $input:expr, $category:expr, $mode:expr) => {
        pub struct $name {
            rack: Arc<Rack>,
            audio: Option<RackAudio>,
            latency: u32,
        }
        impl Default for $name {
            fn default() -> Self {
                Self {
                    rack: Arc::new(Rack::new($mode)),
                    audio: None,
                    latency: 0,
                }
            }
        }
        impl Plugin for $name {
            const NAME: &'static str = $title;
            const VENDOR: &'static str = "Mirror Prismals";
            const URL: &'static str = "";
            const EMAIL: &'static str = "";
            const VERSION: &'static str = env!("CARGO_PKG_VERSION");
            const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
                main_input_channels: $input,
                main_output_channels: NonZeroU32::new(2),
                ..AudioIOLayout::const_default()
            }];
            const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
            const SAMPLE_ACCURATE_AUTOMATION: bool = true;
            type SysExMessage = ();
            type BackgroundTask = ();
            fn params(&self) -> Arc<dyn Params> {
                self.rack.clone()
            }
            fn filter_state(state: &mut PluginState) {
                hyacinth::restore_legacy_defaults(state, "h1_");
                restore_ultra_transform_defaults(state);
                restore_rack_layout(state);
                hyacinth::restore_legacy_defaults(state, "b_h1_");
                crate::rack_modulation::Connections::clear_legacy_state(state);
                state
                    .params
                    .entry("module_order".into())
                    .or_insert(ParamValue::I32(0));
                state
                    .params
                    .entry("loadstar".into())
                    .or_insert(ParamValue::Bool(false));
            }
            fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
                Some(Box::new(BoxEditor {
                    stock: false,
                    rack: self.rack.clone(),
                    open: Arc::new(AtomicBool::new(false)),
                    scale: AtomicU32::new(0),
                    size: Arc::new(EditorSize::new((
                        faceplate_layout::WIDTH as u32,
                        ui::initial_height(&self.rack),
                    ))),
                }))
            }
            fn initialize(
                &mut self,
                _: &AudioIOLayout,
                config: &BufferConfig,
                context: &mut impl InitContext<Self>,
            ) -> bool {
                self.audio = RackAudio::new(&self.rack, config);
                self.latency = self
                    .audio
                    .as_ref()
                    .map_or(0, |audio| audio.latency_samples(&self.rack));
                context.set_latency_samples(self.latency);
                self.audio.is_some()
            }
            fn reset(&mut self) {
                if let Some(audio) = &mut self.audio {
                    audio.reset();
                }
            }
            fn process(
                &mut self,
                b: &mut Buffer,
                _: &mut AuxiliaryBuffers,
                c: &mut impl ProcessContext<Self>,
            ) -> ProcessStatus {
                let Some(audio) = &mut self.audio else {
                    return ProcessStatus::Normal;
                };
                let has_input = Self::AUDIO_IO_LAYOUTS[0].main_input_channels.is_some();
                audio.prediction_transport(c.transport().playing,c.transport().pos_samples(),b.samples());
                let tempo = c.transport().tempo.unwrap_or(120.0) as f32;
                let bypass = self.rack.bypass.value();
                // A stopped host often keeps reporting the same beat. Continue
                // live-input programs locally instead of restarting each block.
                audio.transport(if c.transport().playing {c.transport().pos_beats()} else {None});
                audio.begin_block(&self.rack, tempo);
                let latency = audio.block_latency();
                if self.latency != latency {
                    c.set_latency_samples(latency);
                    self.latency = latency;
                }
                let mut next_event = c.next_event();
                // Split at incoming events so triggers reach both the native
                // engines and guest queues on the exact host sample.
                let frames=b.samples();
                let channels=b.as_slice();
                let mut scratch=[[0.;2];vst3_host::BLOCK];
                let mut at=0;
                while at<frames {
                    while let Some(event)=next_event {
                        if event.timing() as usize>at {break;}
                        audio.event(event);
                        next_event=c.next_event();
                    }
                    let end=next_event.as_ref().map_or(frames,|e|frames.min(e.timing() as usize))
                        .min(at+scratch.len());
                    let span=&mut scratch[..end-at];
                    for (i,x) in span.iter_mut().enumerate(){
                        *x=if has_input {[channels[0][at+i],channels[1][at+i]]}else{[0.;2]};
                    }
                    audio.render(span,bypass);
                    for (i,y) in span.iter().enumerate(){
                        channels[0][at+i]=y[0];
                        channels[1][at+i]=y[1];
                    }
                    at=end;
                }
                audio.end_block()
            }
        }
        impl Vst3Plugin for $name {
            const VST3_CLASS_ID: [u8; 16] = *$id;
            const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[$category];
            fn supports_sample_rate(sample_rate: f64) -> bool {
                sample_rate.is_finite() && (8_000.0..=768_000.0).contains(&sample_rate)
            }
        }
    };
}
plugin!(
    InTheBoxEffect,
    "In The Box (Audio)",
    b"MiraInTheBoxFX01",
    NonZeroU32::new(2),
    Vst3SubCategory::Fx,
    EmbeddedMode::Effect
);
plugin!(
    InTheBoxInstrument,
    "In The Box (Midi)",
    b"MiraInTheBoxIN01",
    None,
    Vst3SubCategory::Instrument,
    EmbeddedMode::Instrument
);
nih_export_vst3!(InTheBoxEffect, InTheBoxInstrument);

#[cfg(test)]mod duplicate_migration_tests{
 use super::*;
 #[test]
 fn retired_slots_leave_surviving_routing_and_order_intact() {
     let mut state = PluginState { version: "0.7.0".into(), params: Default::default(), fields: Default::default() };
     let mut order = chain_order::DEFAULT_ORDER;
     order.swap(0, 5);
     order.swap(1, 10);
     let rank = order[..5].iter().fold(0, |n,&i| n*15+i as i32);
     state.params.insert("rack_layout".into(), ParamValue::I32(5));
     state.params.insert("module_order".into(), ParamValue::I32(rank));
     state.params.insert("loadamps".into(), ParamValue::Bool(true));
     state.params.insert("b_amps2_p8".into(), ParamValue::F32(0.5));
     for (i, (source, dest)) in [(5,6), (2,25), (3,21), (3,22)].into_iter().enumerate() {
         let row = i+1;
         state.params.insert(format!("link_source_module_{row}"), ParamValue::I32(source));
         state.params.insert(format!("link_target_module_{row}"), ParamValue::I32(dest));
         state.params.insert(format!("link_enabled_{row}"), ParamValue::Bool(true));
     }
     restore_rack_layout(&mut state);
     assert!(!state.params.contains_key("loadamps"));
     assert!(!state.params.contains_key("b_amps2_p8"));
     assert!(matches!(state.params["module_order"], ParamValue::I32(value) if value == chain_order::encode(order)));
     assert!(matches!(state.params["link_target_module_3"], ParamValue::I32(26)));
     assert!(matches!(state.params["link_enabled_1"], ParamValue::Bool(false)));
     assert!(matches!(state.params["link_enabled_2"], ParamValue::Bool(false)));
     assert!(matches!(state.params["link_enabled_3"], ParamValue::Bool(false)));
     assert!(matches!(state.params["link_target_module_4"], ParamValue::I32(27)));
     assert!(matches!(state.params["link_enabled_4"], ParamValue::Bool(true)));
     let rack = Rack::new(EmbeddedMode::Effect);
     for id in [5,10,25,30] { assert!(!rack.enabled_global(id)); }
     assert!(!rack.param_map().iter().any(|(id, _, _)| id.contains("amps")));
 }
 #[test]fn twelve_module_sessions_preserve_orders_and_chain_b_connections(){
  let mut s=PluginState{version:String::new(),params:Default::default(),fields:Default::default()};
  let order=[11,7,5,2,10];let old=order.iter().fold(0,|n,i|n*12+i);
  for(id,v)in [("rack_layout",3),("module_order",old),("b_module_order",old),("link_source_module_1",12),("link_target_module_1",23),("link_source_generation_1",101),("link_target_generation_1",112)]{s.params.insert(id.into(),ParamValue::I32(v));}
  for i in 1..=24{s.params.insert(format!("link_generation_{i}"),ParamValue::I32(88+i));}
  restore_rack_layout(&mut s);
  let n=|id:&str|match s.params[id]{ParamValue::I32(n)=>n,_=>panic!()};
  assert_eq!(&chain_order::decode(n("module_order"))[..5],&order.map(|i|i as usize));
  assert_eq!(&chain_order::decode(n("b_module_order"))[..5],&order.map(|i|i as usize));
  assert_eq!(n("link_source_module_1"),20);assert_eq!(n("link_target_module_1"),31);
  for i in 1..=12{assert_eq!(n(&format!("link_generation_{i}")),88+i);assert_eq!(n(&format!("link_generation_{}",i+20)),100+i);}
  assert_eq!(n("link_generation_13"),0);assert_eq!(n("link_generation_14"),0);
  assert_eq!(n("link_source_generation_1"),101);assert_eq!(n("link_target_generation_1"),112);
  assert!(!s.params.contains_key("b_loadchorima2"));
  let saved=serde_json::to_value(&s).unwrap();restore_rack_layout(&mut s);assert_eq!(serde_json::to_value(&s).unwrap(),saved);
 }
 #[test]fn fourteen_module_presets_migrate_order_and_chain_b_identity_once(){
  let mut s=PluginState{version:String::new(),params:Default::default(),fields:Default::default()};
  for(id,v)in [("rack_layout",4),("module_order",(((13*14+12)*14+2)*14+5)*14+6),("link_source_module_1",14),("link_target_module_1",27),("link_generation_15",7),("link_generation_28",9)]{s.params.insert(id.into(),ParamValue::I32(v));}
  restore_rack_layout(&mut s);let n=|id:&str|match s.params[id]{ParamValue::I32(n)=>n,_=>panic!()};assert_eq!(&chain_order::decode(n("module_order"))[..5],&[13,12,2,5,6]);assert_eq!(n("link_source_module_1"),20);assert_eq!(n("link_target_module_1"),33);assert_eq!(n("link_generation_21"),7);assert_eq!(n("link_generation_34"),9);assert_eq!(n("link_generation_15"),0);
  let before=serde_json::to_value(&s).unwrap();restore_rack_layout(&mut s);assert_eq!(serde_json::to_value(&s).unwrap(),before);
 }
 #[test]fn old_rack_orders_chain_b_links_and_generation_ids_survive(){
  let mut s=PluginState{version:String::new(),params:Default::default(),fields:Default::default()};
  for(id,value)in [("rack_layout",2),("module_order",5039),("b_module_order",720),("link_source_module_1",9),("link_target_module_1",5),("link_generation_10",17),("link_source_generation_1",17)]{s.params.insert(id.into(),ParamValue::I32(value));}
  restore_rack_layout(&mut s);
  let rank=|id:&str|match s.params[id]{ParamValue::I32(n)=>n,_=>panic!()};
  assert_eq!(&chain_order::decode(rank("module_order"))[..5],&[6,5,4,3,2]);assert_eq!(&chain_order::decode(rank("b_module_order"))[..5],&[1,0,2,3,4]);
  assert_eq!(rank("link_source_module_1"),22);assert_eq!(rank("link_target_module_1"),5);assert_eq!(rank("link_generation_23"),17);assert_eq!(rank("link_source_generation_1"),17);
  assert!(matches!(s.params["loadh2"],ParamValue::Bool(false)));let saved=serde_json::to_value(&s).unwrap();restore_rack_layout(&mut s);assert_eq!(serde_json::to_value(&s).unwrap(),saved);
 }
}

#[cfg(test)]
#[test]
fn window_state_defaults_preserve_old_patches_and_new_choices_for_every_module_copy() {
    let rack=Rack::new(EmbeddedMode::Effect);let ids=rack.param_map();
    let mut state=PluginState{version:"0.8.0".into(),params:Default::default(),fields:Default::default()};
    state.params.insert("b_u2_gravity_window_2".into(),ParamValue::I32(0));
    state.params.insert("h1_thermal_window_1".into(),ParamValue::I32(1));
    // Previously-current Hyacinth sessions receive the new absent defaults too.
    for prefix in ["h1_","h2_","b_h1_","b_h2_"]{state.fields.insert(format!("{prefix}hu_state_version"),"6".into());}
    restore_ultra_transform_defaults(&mut state);
    for prefix in ["h1_","h2_","b_h1_","b_h2_","u1_","u2_","b_u1_","b_u2_"] {
        for kind in ["surprise","thermal","gravity","temporal"] {for filter in 1..=2 {
            let key=format!("{prefix}{kind}_window_{filter}");assert!(ids.iter().any(|(id,_,_)|id==&key),"unregistered {key}");let expected=if key=="b_u2_gravity_window_2"{0}else if key=="h1_thermal_window_1"{1}else{2};
            assert!(matches!(state.params[&key],ParamValue::I32(n) if n==expected),"{key}");
        }}
    }
}

mod module_presets;
mod summer_stock;
mod timeline_summer;
