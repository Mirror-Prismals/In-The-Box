mod chain_order;
mod editor_size;
mod faceplate_layout;
mod rack;
mod rack_modulation;
#[cfg(test)]
mod rack_modulation_integration_tests;
mod rack_presets;
mod real_summer;
mod starried;
mod transformer;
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
    for prefix in ["u1_", "u2_"] {
        color_distortion_ultra::restore_ultra_transform_defaults(state, prefix);
    }
}

struct BoxEditor {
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
            |ctx, _, state| ui::draw(ctx, state),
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
                let tempo = c.transport().tempo.unwrap_or(120.0) as f32;
                let bypass = self.rack.bypass.value();
                audio.begin_block(&self.rack, tempo);
                let latency = audio.block_latency();
                if self.latency != latency {
                    c.set_latency_samples(latency);
                    self.latency = latency;
                }
                let mut next_event = c.next_event();
                for (index, mut frame) in b.iter_samples().enumerate() {
                    while let Some(event) = next_event {
                        if event.timing() as usize > index {
                            break;
                        }
                        audio.event(event);
                        next_event = c.next_event();
                    }
                    let input = if has_input {
                        [*frame.get_mut(0).unwrap(), *frame.get_mut(1).unwrap()]
                    } else {
                        [0.0; 2]
                    };
                    let output = audio.frame(input, bypass);
                    for (channel, sample) in output.into_iter().enumerate() {
                        *frame.get_mut(channel).unwrap() = sample;
                    }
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
