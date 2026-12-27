//! Host-independent access to the Ultra render loop for an enclosing rack.
use crate::{
    ultra::{ColorDistortionUltra, RenderSettings, Runtime},
    EmbeddedUltraDisplay, UltraControls,
};
use nih_plug::prelude::{NoteEvent, Plugin, PluginState};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmbeddedMode {
    Effect,
    Instrument,
}

/// The shared modulation outputs for the most recently rendered sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmbeddedModulation {
    /// Global envelopes, numbered 1–4. Range 0..=1.
    pub envelopes: [f32; 4],
    /// LFOs, numbered 1–4. Range -1..=1.
    pub lfos: [f32; 4],
    /// Smoothed peak input amplitude, 0..=1.
    pub input_amplitude: f32,
    /// Smoothed input pitch on the normalized MIDI-note range, 0..=1.
    pub input_pitch: f32,
    /// Detected input frequency in hertz, or 0 while no pitch is detected.
    pub pitch_hz: f32,
    /// Input-pitch detector confidence, 0..=1.
    pub pitch_confidence: f32,
}

/// Owns one instance of the same Ultra DSP used by its standalone formats.
/// Controls and display are shared with the enclosing host and its editor.
pub struct EmbeddedUltra {
    controls: Arc<UltraControls>,
    display: Arc<EmbeddedUltraDisplay>,
    runtime: Box<Runtime>,
    settings: Option<RenderSettings>,
    tempo: f32,
    add_chain_input: bool,
    last_output: [f32; 2],
    through:surprise_dsp::Delay,
    through_latency:usize,
}

impl EmbeddedUltra {
    /// Use the standalone edition's defaults while leaving host bypass to the
    /// enclosing plugin. The module's own bypass still works inside the rack.
    pub fn controls_for(mode: EmbeddedMode) -> Arc<UltraControls> {
        Arc::new(UltraControls::for_profile(
            mode == EmbeddedMode::Instrument,
            false,
            None,
        ))
    }

    /// Build a fresh rack slot. The Audio edition's original zero Output
    /// default is raised on oscillator A so a new effect can be heard.
    /// Hosts restore their project parameters over these construction defaults.
    pub fn rack_controls_for(mode: EmbeddedMode) -> Arc<UltraControls> {
        Arc::new(UltraControls::for_insert(mode == EmbeddedMode::Instrument, false))
    }

    /// Prepare the DSP on the setup thread. Returns None for rates outside
    /// Ultra's supported 8–768 kHz range.
    pub fn new(
        controls: Arc<UltraControls>,
        display: Arc<EmbeddedUltraDisplay>,
        sample_rate: f32,
    )->Option<Self>{Self::new_with_mode(controls,display,sample_rate,cfg!(test))}
    pub fn new_with_mode(controls:Arc<UltraControls>,display:Arc<EmbeddedUltraDisplay>,sample_rate:f32,offline:bool)->Option<Self>{Self::new_with_configuration(controls,display,sample_rate,offline,surprise_dsp::HOP)}
    pub fn new_with_configuration(controls:Arc<UltraControls>,display:Arc<EmbeddedUltraDisplay>,sample_rate:f32,offline:bool,maximum_block:usize)->Option<Self>{
        if !sample_rate.is_finite() || !(8_000.0..=768_000.0).contains(&sample_rate) {
            return None;
        }
        display.set_sample_rate(sample_rate);
        let runtime = Box::new(Runtime::new_config(sample_rate,&controls,offline,maximum_block));
        Some(Self {
            controls,
            display,
            runtime,
            settings: None,
            tempo: 120.,
            add_chain_input: false,
            last_output: [0.; 2],
            through:surprise_dsp::Delay::new(surprise_dsp::MAX_LATENCY),through_latency:0,
        })
    }

    pub fn latency_samples(&self)->u32{self.runtime.filter_latency(&self.controls)}
    pub fn reset_filter_learning(&mut self){self.runtime.reset_filters();self.through.clear();}
    pub fn reset(&mut self) {
        self.through.clear();self.through_latency=0;
        self.runtime.reset(&self.controls);
        self.display.clear_modulated_knobs();
        self.settings = None;
        self.last_output = [0.; 2];
    }

    /// Refresh base parameters at the start of an uninterrupted render span.
    /// Split spans at host automation boundaries, as the standalone wrapper does.
    pub fn begin_span(&mut self, tempo: f32) {
        self.settings = Some(self.runtime.begin_span(&self.controls, &self.display));
        self.tempo = tempo;
        self.add_chain_input = self
            .controls
            .oscillators
            .iter()
            .all(|osc| !osc.enabled.value() || osc.trigger.value() != 0)
            // A host-fed filter already carries the chain input.
            && !self.controls.filters.iter().any(|f| f.audio_feed.value() == 1);
    }

    /// Deliver a host event at its actual sample offset before rendering that
    /// frame. The event's timing field is only interpreted by the host.
    pub fn event(&mut self, event: NoteEvent<()>) {
        self.runtime.handle(event, &self.controls);
    }

    /// Render one stereo sample after calling begin_span.
    pub fn frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.frame_with_lane_a_level(input, 0.)
    }

    /// Audio-triggered patches process the chain input. MIDI-only patches add
    /// their instrument signal to it, including through a bypass transition.
    pub fn frame_in_chain(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.frame_with_modulation(input, &mirror_rack_modulation::Offsets::default())
    }

    /// Render the chain with transient offsets. Neither saved parameters nor
    /// this module's own modulation assignments are changed.
    pub fn frame_with_modulation(
        &mut self,
        input: [f32; 2],
        offsets: &mirror_rack_modulation::Offsets,
    ) -> [f32; 2] {
        let settings = self.settings.as_ref().expect("begin_span must be called before rendering");
        let mut output = self.runtime.frame_with_modulation(
            input, &self.controls, settings, self.tempo, offsets,
        );
        let latency=self.latency_samples()as usize;if self.through_latency!=latency{self.through.clear();self.through_latency=latency;}let input=self.through.frame(input,latency);
        if self.add_chain_input {
            let through = self.runtime.unbypassed_gain();
            for (sample, input) in output.iter_mut().zip(input) {
                *sample += input * through;
            }
        }
        self.last_output = output;
        output
    }

    pub fn rack_signals(&self) -> mirror_rack_modulation::Signals {
        let mut signals = self.runtime.rack_signals;
        signals[mirror_rack_modulation::OUTPUT_AUDIO] =
            (self.last_output[0] + self.last_output[1]) * 0.5;
        signals
    }

    /// Add a finite normalized offset to Ultra's A Mixer Level destination for
    /// this sample. The saved level and local modulation routes stay intact.
    pub fn frame_with_lane_a_level(&mut self, input: [f32; 2], offset: f32) -> [f32; 2] {
        let settings = self
            .settings
            .as_ref()
            .expect("begin_span must be called before EmbeddedUltra::frame");
        let offset = if offset.is_finite() {
            offset.clamp(-1., 1.)
        } else {
            0.
        };
        let output = self.runtime
            .frame_with_lane_a_level(input, &self.controls, settings, self.tempo, offset);
        self.last_output = output;
        output
    }

    /// Read the most recent Envelope 1 output, in 0..=1.
    pub fn envelope_1(&self) -> f32 {
        self.runtime.sources[0]
    }

    /// Read the actual signal on the audio thread without GUI atomics.
    pub fn modulation(&self) -> EmbeddedModulation {
        let sources = &self.runtime.sources;
        let (pitch_hz, pitch_confidence) = self.runtime.pitch_readout();
        EmbeddedModulation {
            envelopes: std::array::from_fn(|i| sources[i]),
            lfos: std::array::from_fn(|i| sources[i + 4]),
            input_amplitude: sources[8],
            input_pitch: sources[9],
            pitch_hz,
            pitch_confidence,
        }
    }

    /// Publish UI measurements at the end of the span, as standalone Ultra does.
    pub fn end_span(&mut self) {
        if self.settings.take().is_some() {
            self.runtime.publish(&self.controls, &self.display);
        }
    }

    /// Apply Ultra's existing migration rules to an unprefixed module state.
    pub fn filter_state(state: &mut PluginState) {
        ColorDistortionUltra::filter_state(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ultra::ColorDistortionUltra;
    use nih_plug::prelude::Param;

    fn set_output(controls: &UltraControls, gain: f32) {
        let parameter = &controls.oscillators[0].engine.gain;
        // The parameter is owned by the controls passed to this test and is
        // still live. No audio thread is running when its base value changes.
        unsafe {
            parameter
                .as_ptr()
                .set_normalized_value(parameter.preview_normalized(gain));
        }
    }

    #[test]
    fn embedded_audio_matches_the_same_standalone_profile() {
        let standalone = ColorDistortionUltra::default();
        let mode = if cfg!(feature = "midi-instrument") {
            EmbeddedMode::Instrument
        } else {
            EmbeddedMode::Effect
        };
        let controls = EmbeddedUltra::controls_for(mode);
        set_output(&controls, 0.2);
        set_output(&standalone.controls, 0.2);
        let display = Arc::<EmbeddedUltraDisplay>::default();
        let mut embedded = EmbeddedUltra::new(controls, display, 48_000.0).unwrap();
        let mut reference = Runtime::new(48_000.0, &standalone.controls);
        embedded.begin_span(120.0);
        let settings = reference.begin_span(&standalone.controls, &standalone.display);
        if mode == EmbeddedMode::Instrument {
            let note = NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 60,
                velocity: 0.9,
            };
            embedded.event(note);
            reference.handle(note, &standalone.controls);
        }
        let mut peak = 0.0_f32;
        for frame in 0..1_024 {
            let input = [(frame as f32 * 0.031).sin() * 0.5, 0.25];
            let output = embedded.frame(input);
            assert_eq!(
                output,
                reference.frame_prepared(input, &standalone.controls, &settings, 120.0),
            );
            peak = peak.max(output[0].abs()).max(output[1].abs());
        }
        assert!(peak > 0.001);
        assert!(embedded.modulation().input_amplitude > 0.0);
        embedded.end_span();
    }

    #[test]
    fn instrument_defaults_voice_midi_without_a_preset() {
        let controls = EmbeddedUltra::controls_for(EmbeddedMode::Instrument);
        assert_eq!(controls.oscillators[0].trigger.value(), 1);
        assert_eq!(controls.oscillators[0].engine.gain.value(), 0.08);
        assert_eq!(controls.oscillators[0].engine.wet.value(), 1.0);
        let mut module =
            EmbeddedUltra::new(controls, Arc::<EmbeddedUltraDisplay>::default(), 48_000.0).unwrap();
        module.begin_span(120.0);
        assert_eq!(module.frame([0.0; 2]), [0.0; 2]);
        module.event(NoteEvent::NoteOn {
            timing: 1,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 0.9,
        });
        let mut peak = 0.0_f32;
        for _ in 0..2_400 {
            for sample in module.frame([0.0; 2]) {
                assert!(sample.is_finite());
                peak = peak.max(sample.abs());
            }
        }
        assert!(peak > 0.001, "Instrument MIDI output peak was {peak}");
        assert!(module.envelope_1() > 0.0);
        assert_eq!(module.envelope_1(), module.modulation().envelopes[0]);
        module.end_span();
    }

    #[test]
    fn rack_offset_modulates_lane_a_without_changing_its_saved_level() {
        let controls = EmbeddedUltra::rack_controls_for(EmbeddedMode::Effect);
        assert_eq!(controls.oscillators[0].engine.gain.value(), 0.08);
        assert_eq!(controls.oscillators[1].engine.gain.value(), 0.0);
        let mut module = EmbeddedUltra::new(
            controls.clone(),
            Arc::<EmbeddedUltraDisplay>::default(),
            48_000.0,
        )
        .unwrap();
        module.begin_span(120.);
        assert_eq!(module.frame_with_lane_a_level([0.5, -0.25], -1.0), [0.; 2]);
        let mut peak = 0.0_f32;
        for frame in 0..1_024 {
            let input = [(frame as f32 * 0.031).sin() * 0.5, 0.25];
            let output = module.frame_with_lane_a_level(input, f32::NAN);
            peak = peak.max(output[0].abs()).max(output[1].abs());
        }
        assert!(peak > 0.001);
        assert_eq!(controls.oscillators[0].level.value(), 1.0);
        module.end_span();
    }

    fn set<P: Param>(parameter: &P, value: P::Plain) {
        unsafe { parameter.as_ptr().set_normalized_value(parameter.preview_normalized(value)); }
    }

    #[test]
    fn host_filter_takes_stereo_without_a_parallel_chain_copy() {
        let c = EmbeddedUltra::rack_controls_for(EmbeddedMode::Effect);
        for o in &c.oscillators { set(&o.enabled,false); }
        set(&c.filters[1].audio_feed,1);
        set(&c.master,1.);
        let mut plugin = EmbeddedUltra::new(c.clone(),Arc::default(),48000.).unwrap();
        plugin.begin_span(120.);
        let stereo = [0.25,-0.5];
        for _ in 0..2048 { assert_eq!(plugin.frame_in_chain(stereo),stereo); }
        set(&c.filters[1].enabled,true);
        set(&c.filters[1].cutoff,200.);
        plugin.begin_span(120.);
        for _ in 0..1024 {
            plugin.frame_in_chain(stereo);
            plugin.frame_in_chain(stereo.map(|v| -v));
        }
        assert!(plugin.frame_in_chain(stereo)[1].abs()<0.1);
    }

    #[test]
    fn local_macro_and_rack_offsets_drive_both_circuit_banks() {
        use crate::circuit_params::{first, target_value};
        use mirror_rack_modulation as rack;
        // Exercise both ends of the circuit destination range, including
        // the B bank whose IDs exceed the range of an eight-bit integer.
        for (bank, design) in [(0, 0), (1, 9)] {
            let local = EmbeddedUltra::rack_controls_for(EmbeddedMode::Effect);
            let remote = EmbeddedUltra::rack_controls_for(EmbeddedMode::Effect);
            for c in [&local, &remote] {
                for osc in &c.oscillators { set(&osc.enabled, false); }
                let f = &c.filters[bank];
                set(&f.audio_feed, 1);
                set(&f.enabled, true);
                set(&f.circuit, design as i32 + 1);
                set(&c.motion.macros[0].value, 1.);
            }
            let target = first(bank, design);
            let cutoff = |c: &UltraControls| c.filters[bank].banks[design].controls[0].value.value();
            let saved = cutoff(&local);
            set(&local.routes[0].motion_source, 1);
            set(&local.routes[0].circuit_target, target_value(target));
            set(&local.routes[0].amount, 0.5);
            assert_eq!(local.routes[0].target_index(), target);
            let spawn = |c| EmbeddedUltra::new(c, Arc::default(), 48_000.).unwrap();
            let mut a = spawn(local.clone());
            let mut b = spawn(remote.clone());
            let mut plain = spawn(remote.clone());
            for p in [&mut a, &mut b, &mut plain] { p.begin_span(120.); }
            let mut difference = 0_f32;
            for frame in 0..4096 {
                let x = [(frame as f32 * 0.37).sin() * 0.5, -0.15];
                let y = a.frame_in_chain(x);
                let mut offsets = rack::Offsets::default();
                offsets.add(target as u32, a.rack_signals()[rack::MACRO] * 0.5);
                assert_eq!(y, b.frame_with_modulation(x, &offsets));
                difference = difference.max((y[0] - plain.frame_in_chain(x)[0]).abs());
            }
            assert!(difference > 1e-4, "no audible change on bank {bank}");
            assert_eq!(cutoff(&local), saved);
            assert_eq!(cutoff(&remote), saved);
        }
    }

    #[test]
    fn empty_cross_module_offsets_preserve_audio_and_signals_exactly() {
        let controls = EmbeddedUltra::rack_controls_for(EmbeddedMode::Effect);
        let mut plain = EmbeddedUltra::new(controls.clone(), Arc::default(), 48_000.).unwrap();
        let mut external = EmbeddedUltra::new(controls.clone(), Arc::default(), 48_000.).unwrap();
        plain.begin_span(120.);
        external.begin_span(120.);
        let empty = mirror_rack_modulation::Offsets::default();
        for frame in 0..2048 {
            let input = [(frame as f32 * 0.047).sin() * 0.4, -0.1];
            assert_eq!(plain.frame_in_chain(input), external.frame_with_modulation(input, &empty));
            assert_eq!(plain.runtime.rack_signals, external.runtime.rack_signals);
        }
    }

    #[test]
    fn color_head_source_drives_a_local_route_and_matches_the_rack_adapter() {
        use mirror_rack_modulation as rack;
        let local_controls = EmbeddedUltra::rack_controls_for(EmbeddedMode::Effect);
        let external_controls = EmbeddedUltra::rack_controls_for(EmbeddedMode::Effect);
        for controls in [&local_controls, &external_controls] {
            set(&controls.oscillators[0].level, 0.4);
        }
        let route = &local_controls.routes[0];
        set(&route.extended_source, 1); // Oscillator A / head A packed color.
        set(&route.extended_target, 1); // A mixer level.
        set(&route.amount, 0.5);
        assert_eq!(route.source_index(), 11);
        let mut local = EmbeddedUltra::new(local_controls.clone(), Arc::default(), 48_000.).unwrap();
        let mut external = EmbeddedUltra::new(external_controls.clone(), Arc::default(), 48_000.).unwrap();
        local.begin_span(120.);
        external.begin_span(120.);
        let mut saw_color = false;
        for frame in 0..1024 {
            let input = [(frame as f32 * 0.017).sin() * 0.4, 0.15];
            let color = external.rack_signals()[rack::HEAD_COLOR];
            saw_color |= color > 0.0;
            let mut offsets = rack::Offsets::default();
            offsets.add(crate::ultra_params::MIXER_LEVEL_TARGET_START as u32, color * 0.5);
            assert_eq!(local.frame(input), external.frame_with_modulation(input, &offsets));
            let signals = external.rack_signals();
            assert!(signals.iter().all(|value| value.is_finite()));
            assert!(signals[rack::HEAD_RGB..rack::HEAD_RGB + 18].iter().all(|value| (0.0..=1.0).contains(value)));
        }
        assert!(saw_color);
        assert_eq!(local_controls.oscillators[0].level.value(), 0.4);
        assert_eq!(external_controls.oscillators[0].level.value(), 0.4);
    }

    #[test]
    fn external_audio_fm_changes_sound_without_rewriting_the_oscillator() {
        use mirror_rack_modulation as rack;
        let controls = EmbeddedUltra::rack_controls_for(EmbeddedMode::Effect);
        let mut baseline = EmbeddedUltra::new(controls.clone(), Arc::default(), 48_000.).unwrap();
        let mut modulated = EmbeddedUltra::new(controls.clone(), Arc::default(), 48_000.).unwrap();
        baseline.begin_span(120.);
        modulated.begin_span(120.);
        let base_rate = controls.oscillators[0].engine.rate.value();
        let mut difference = 0.0_f32;
        for frame in 0..4096 {
            let mut offsets = rack::Offsets::default();
            offsets.add(rack::FM_INPUT_BASE, (frame as f32 * 0.032).sin() * 0.18);
            let input = [0.16, -0.12];
            let plain = baseline.frame_in_chain(input);
            let altered = modulated.frame_with_modulation(input, &offsets);
            assert!(altered.iter().all(|sample| sample.is_finite()));
            difference = difference.max((plain[0] - altered[0]).abs());
        }
        assert!(difference > 1e-5, "external FM must affect the actual synthesis");
        assert_eq!(controls.oscillators[0].engine.rate.value(), base_rate);
    }
}
