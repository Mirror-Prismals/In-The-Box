//! Individual formats. Compile exactly one product into a plug-in binary.
//! Import the rack implementation directly, without allocating a Rack or hosting guests.
#[cfg(any(all(feature = "clap", feature = "vst3"), not(any(feature = "clap", feature = "vst3"))))]
compile_error!("Select one format per build. Use tools/build_individual.py for both formats.");
use nih_plug::prelude::*;
#[cfg(feature = "summer")]
use std::sync::atomic::{AtomicU32, Ordering};
use std::{any::Any, sync::Arc};

#[cfg(feature = "summer")]
#[path = "../src/class_d.rs"]
mod class_d;
#[cfg(feature = "summer")]
#[path = "../src/loudness_weight.rs"]
mod loudness_weight;
#[cfg(feature = "summer")]
#[path = "../src/module_presets.rs"]
mod module_presets;
#[cfg(feature = "summer")]
#[path = "../src/real_summer.rs"]
mod real_summer;
#[cfg(feature = "summer")]
#[path = "../src/real_summer_ui.rs"]
pub(crate) mod real_summer_ui;
#[cfg(feature = "summer")]
#[path = "../src/soft_clipper.rs"]
mod soft_clipper;
#[cfg(feature = "space")]
#[path = "../src/starried.rs"]
mod starried;
#[cfg(feature = "space")]
#[path = "../src/starried_ui.rs"]
mod starried_ui;
#[cfg(feature = "summer")]
#[path = "../src/transformer.rs"]
mod transformer;
#[cfg(feature = "summer")]
#[path = "../src/true_peak.rs"]
mod true_peak;
#[cfg(feature = "summer")]
mod ui {
    pub(crate) use crate::real_summer_ui;
}
#[cfg(feature = "summer")]
#[path = "../src/summer_multitrack.rs"]
mod summer_multitrack;

#[cfg(feature = "synth")]
mod product {
    pub use hyacinth::{
        EmbeddedHyacinthUltra as Audio, EmbeddedHyacinthUltraPanel as Panel,
        UltraControls as Controls,
    };
    pub type Display = [std::sync::Arc<hyacinth::DisplayState>; 3];
    pub const NAME: &str = "Original Hyacinth";
    pub const ID: [u8; 16] = *b"MiraOriginalHya1";
    pub const CLAP: &str = "net.prismals.original-hyacinth";
    pub const SIZE: (u32, u32) = (1440, 980);
}
#[cfg(feature = "space")]
mod product {
    pub(super) use super::{
        starried::{StarriedAudio as Audio, StarriedControls as Controls},
        starried_ui::StarriedPanel as Panel,
    };
    pub type Display = std::sync::Arc<super::starried::StarriedDisplay>;
    pub const NAME: &str = "Starried";
    pub const ID: [u8; 16] = *b"MiraStarried0001";
    pub const CLAP: &str = "net.prismals.starried";
    pub const SIZE: (u32, u32) = (1040, 660);
}
#[cfg(feature = "summer")]
mod product {
    pub(super) use super::{
        real_summer::{RealSummerAudio as Audio, RealSummerControls as Controls},
        real_summer_ui::RealSummerPanel as Panel,
    };
    pub type Display = std::sync::Arc<super::real_summer::RealSummerMeters>;
    pub const NAME: &str = "Real Summer";
    pub const ID: [u8; 16] = *b"MiraRealSummer01";
    pub const CLAP: &str = "net.prismals.real-summer";
    pub const SIZE: (u32, u32) = (1200, 820);
}
use product::{Audio, Controls, Display, Panel};

#[derive(Default)]
struct Single {
    controls: Arc<Controls>,
    display: Display,
    audio: Option<Box<Audio>>,
    latency: u32,
}
struct View(Arc<Controls>, Display);
struct Handle {
    window: baseview::WindowHandle,
}
// Only the host's GUI thread creates and closes the native view.
unsafe impl Send for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        self.window.close();
    }
}
impl Editor for View {
    fn size(&self) -> (u32, u32) {
        product::SIZE
    }
    fn set_scale_factor(&self, _: f32) -> bool {
        false
    }
    fn param_values_changed(&self) {}
    fn param_value_changed(&self, _: &str, _: f32) {}
    fn param_modulation_changed(&self, _: &str, _: f32) {}
    fn spawn(&self, parent: ParentWindowHandle, host: Arc<dyn GuiContext>) -> Box<dyn Any + Send> {
        use egui_baseview::egui;
        let (w, h) = self.size();
        let panel = Box::new(Panel::new(self.0.clone(), self.1.clone()));
        let window = egui_baseview::EguiWindow::open_parented(
            &parent,
            baseview::WindowOpenOptions {
                title: product::NAME.into(),
                size: baseview::Size::new(w.into(), h.into()),
                scale: baseview::WindowScalePolicy::SystemScaleFactor,
            },
            Default::default(),
            panel,
            |_, _, _| {},
            move |ctx, _, panel| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        #[cfg(feature = "synth")]
                        {
                            panel.set_visible(true);
                            panel.draw(ui, Some(&host), "");
                        }
                        #[cfg(not(feature = "synth"))]
                        panel.draw(ui, Some(&host));
                    });
            },
        );
        Box::new(Handle { window })
    }
}
impl Plugin for Single {
    const NAME: &'static str = product::NAME;
    const VENDOR: &'static str = "Mirror Prismals";
    const URL: &'static str = "https://prismals.net";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: if cfg!(feature = "synth") {
            None
        } else {
            NonZeroU32::new(2)
        },
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    #[cfg(feature = "synth")]
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    type SysExMessage = ();
    type BackgroundTask = ();
    fn params(&self) -> Arc<dyn Params> {
        self.controls.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(View(self.controls.clone(), self.display.clone())))
    }
    #[cfg(feature = "synth")]
    fn filter_state(state: &mut PluginState) {
        hyacinth::restore_legacy_defaults(state, "");
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        c: &BufferConfig,
        ctx: &mut impl InitContext<Self>,
    ) -> bool {
        let controls = self.controls.clone();
        let display = self.display.clone();
        #[cfg(feature = "synth")]
        let Some(audio) = Audio::new(
            controls,
            display,
            c.sample_rate,
            c.process_mode == ProcessMode::Offline,
            c.max_buffer_size,
        ) else {
            return false;
        };
        #[cfg(feature = "space")]
        let Some(audio) = Audio::new(controls, display, c.sample_rate) else {
            return false;
        };
        #[cfg(feature = "summer")]
        let audio = Audio::new(controls, display, c.sample_rate);
        #[cfg(feature = "synth")]
        let latency = audio.latency_samples();
        #[cfg(not(feature = "synth"))]
        let latency = audio.latency() as u32;
        self.audio = Some(Box::new(audio));
        self.latency = latency;
        ctx.set_latency_samples(latency);
        true
    }
    fn reset(&mut self) {
        if let Some(audio) = self.audio.as_mut() {
            audio.reset();
        }
    }
    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(audio) = self.audio.as_mut() else {
            return ProcessStatus::Normal;
        };
        #[cfg(feature = "summer")]
        audio.configure_limiter_timing();
        #[cfg(feature = "synth")]
        audio.begin_block(ctx.transport().tempo.unwrap_or(120.) as f32);
        #[cfg(not(feature = "synth"))]
        audio.begin_block();
        #[cfg(feature = "synth")]
        let latency = audio.latency_samples();
        #[cfg(not(feature = "synth"))]
        let latency = audio.latency() as u32;
        if self.latency != latency {
            self.latency = latency;
            ctx.set_latency_samples(latency);
        }
        #[cfg(feature = "synth")]
        let mut event = ctx.next_event();
        let samples = buffer.samples();
        let [left, right] = buffer.as_slice() else {
            return ProcessStatus::Normal;
        };
        for i in 0..samples {
            #[cfg(feature = "synth")]
            let frame = {
                while let Some(e) = event {
                    if e.timing() > i as u32 {
                        break;
                    }
                    audio.event(e);
                    event = ctx.next_event();
                }
                audio.frame()
            };
            #[cfg(not(feature = "synth"))]
            let frame = audio.frame([left[i], right[i]]);
            left[i] = frame[0];
            right[i] = frame[1];
        }
        #[cfg(feature = "synth")]
        {
            ProcessStatus::KeepAlive
        }
        #[cfg(not(feature = "synth"))]
        {
            audio.end_block();
            ProcessStatus::Tail(audio.tail_samples())
        }
    }
}
#[cfg(feature = "vst3")]
impl Vst3Plugin for Single {
    const VST3_CLASS_ID: [u8; 16] = product::ID;
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = if cfg!(feature = "synth") {
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth]
    } else {
        &[Vst3SubCategory::Fx]
    };
}
#[cfg(feature = "clap")]
impl ClapPlugin for Single {
    const CLAP_ID: &'static str = product::CLAP;
    const CLAP_DESCRIPTION: Option<&'static str> = None;
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_FEATURES: &'static [ClapFeature] = if cfg!(feature = "synth") {
        &[ClapFeature::Instrument, ClapFeature::Synthesizer]
    } else if cfg!(feature = "space") {
        &[ClapFeature::AudioEffect, ClapFeature::Reverb]
    } else {
        &[ClapFeature::AudioEffect, ClapFeature::Distortion]
    };
}
#[cfg(feature = "summer")]
use summer_multitrack::{Master, Relay};
#[cfg(all(feature = "vst3", feature = "summer"))]
nih_export_vst3!(Single, Relay, Master);
#[cfg(all(feature = "clap", feature = "summer"))]
nih_export_clap!(Single, Relay, Master);
#[cfg(all(feature = "vst3", not(feature = "summer")))]
nih_export_vst3!(Single);
#[cfg(all(feature = "clap", not(feature = "summer")))]
nih_export_clap!(Single);
