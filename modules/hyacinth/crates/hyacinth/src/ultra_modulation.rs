//! Fixed-size MIDI envelopes, tempo-aware LFOs, and their route accumulators.
use crate::ultra_controls::{
    decode_engine_target, engine_has_internal_voices, engine_target_is_output,
    engine_target_needs_free_mode, UltraControls, LFO_RATE_TARGET_START, MASTER_TARGET,
    MODULATION_ROUTE_COUNT, SOURCE_LABELS, TARGET_LABELS,
};
use crate::worker::EngineOutputEnvelope;
use hyacinth_dsp::engines::{
    amp_envelope::{Envelope, EnvelopeConfig, VoiceAmpConfig},
    Engine, PARAMS,
};
use nih_plug::prelude::NoteEvent;

const SOURCE_COUNT: usize = SOURCE_LABELS.len() - 1;

fn bounded(value: f32, fallback: f32, minimum: f32, maximum: f32) -> f32 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        fallback
    }
}

#[derive(Clone, Copy)]
struct LfoConfig {
    hz: f32,
    shape: i32,
    retrigger: bool,
    start_phase: f32,
    sync: bool,
    beats: f32,
}

#[derive(Clone, Copy)]
struct RouteConfig {
    source: usize,
    target: usize,
    amount: f32,
}

#[derive(Clone, Copy)]
struct EngineRoute {
    source: usize,
    lane: usize,
    parameter: usize,
    amount: f32,
    shape_output: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct ModulationConfig {
    motion: surprise_controls::motion::Config,
    envelopes: [EnvelopeConfig; 4],
    lfos: [LfoConfig; 4],
    routes: [RouteConfig; MODULATION_ROUTE_COUNT],
    engine_routes: [Option<EngineRoute>; MODULATION_ROUTE_COUNT],
    engine_masks: [u32; 3],
    pub voice_amps: [Option<VoiceAmpConfig>; 3],
}

impl ModulationConfig {
    pub fn from_controls(controls: &UltraControls) -> Self {
        let engines: [Engine; 3] = std::array::from_fn(|lane| {
            Engine::from_index(controls.engine(lane).engine.value() as usize)
        });
        let mut engine_routes = [None; MODULATION_ROUTE_COUNT];
        let mut engine_masks = [0; 3];
        let envelopes = controls
            .envelopes
            .each_ref()
            .map(|envelope| EnvelopeConfig {
                attack: bounded(envelope.attack.value(), 0.01, 0.0, 20.0),
                decay: bounded(envelope.decay.value(), 0.2, 0.0, 20.0),
                sustain: bounded(envelope.sustain.value(), 0.7, 0.0, 1.0),
                release: bounded(envelope.release.value(), 0.3, 0.0, 30.0),
            });
        let mut voice_amps = [None; 3];
        let routes = std::array::from_fn(|index| {
            let route = &controls.routes[index];
            let source = route.source_index().min(SOURCE_COUNT);
            let target = route.target_index().min(TARGET_LABELS.len()-1);
            let amount = bounded(route.amount.value(), 0.0, -1.0, 1.0);
            if target == 0 && source != 0 && amount != 0.0 {
                if let Some((lane, engine, parameter)) =
                    decode_engine_target(route.engine_target.value() as usize)
                {
                    if controls.oscillators[lane].enabled.value()
                        && engines[lane] == engine
                        && (controls.engine(lane).running.value()
                            || controls.engine(lane).rate_lock.value()
                            || !engine_target_needs_free_mode(engine, parameter))
                    {
                        let shape_output =
                            source <= envelopes.len() && engine_target_is_output(engine, parameter);
                        if shape_output
                            && !controls.engine(lane).running.value()
                            && !engine_has_internal_voices(engine)
                        {
                            let amp = voice_amps[lane].get_or_insert(VoiceAmpConfig {
                                engine,
                                parameter: Some(parameter),
                                envelopes,
                                depths: [0.0; 4],
                            });
                            amp.depths[source - 1] += amount;
                        } else {
                            engine_routes[index] = Some(EngineRoute {
                                source,
                                lane,
                                parameter,
                                amount,
                                shape_output,
                            });
                        }
                        engine_masks[lane] |= 1 << parameter;
                    }
                }
            }
            RouteConfig {
                source,
                target,
                amount,
            }
        });
        // An ADSR on a mixer level is downstream of the native engine. Keep
        // the source voices available through that ADSR's release; otherwise
        // the legacy 25 ms MIDI gate cuts the sound off before the mixer can
        // shape it. None is a timing-only gate, not a second amplitude stage.
        for lane in 0..3 {
            if voice_amps[lane].is_some() || controls.engine(lane).running.value() {
                continue;
            }
            let mut depths = [0.0; 4];
            for route in &routes {
                if (1..=4).contains(&route.source)
                    && (route.target == MASTER_TARGET || route.target == 1 + lane * 2)
                    && route.amount > 0.0
                {
                    depths[route.source - 1] += route.amount;
                }
            }
            if depths.iter().any(|depth| *depth > 0.0) {
                voice_amps[lane] = Some(VoiceAmpConfig {
                    engine: engines[lane],
                    parameter: None,
                    envelopes,
                    depths,
                });
            }
        }
        Self {
            motion: surprise_controls::motion::Config::new(&controls.motion),
            envelopes,
            lfos: controls.lfos.each_ref().map(|lfo| LfoConfig {
                hz: bounded(lfo.hz.value(), 1.0, 0.01, 40.0),
                shape: lfo.shape.value(),
                retrigger: lfo.retrigger.value(),
                start_phase: lfo.start_phase.value(),
                sync: lfo.sync.value(),
                beats: bounded(lfo.beats.value(), 1.0, 0.0625, 32.0),
            }),
            routes,
            engine_routes,
            engine_masks,
            voice_amps: voice_amps.map(|amp| amp.filter(|amp| amp.depths != [0.0; 4])),
        }
    }

    pub fn engine_masks(&self) -> [u32; 3] {
        self.engine_masks
    }

    pub fn engine_frame(&self, sources: &[f32]) -> EngineModulationFrame {
        let mut offsets = [[0.0; PARAMS]; 3];
        let mut output_envelopes = [None; 3];
        for route in self.engine_routes.iter().flatten() {
            let source = sources.get(route.source - 1).copied().unwrap_or(0.);
            if route.shape_output {
                let shape = output_envelopes[route.lane].get_or_insert(EngineOutputEnvelope {
                    parameter: route.parameter,
                    ..EngineOutputEnvelope::default()
                });
                shape.positive_depth += route.amount.max(0.0);
                shape.positive_signal += source * route.amount.max(0.0);
                shape.negative_signal -= source * route.amount.min(0.0);
            } else {
                offsets[route.lane][route.parameter] += source * route.amount;
            }
        }
        EngineModulationFrame {
            offsets,
            masks: self.engine_masks,
            output_envelopes,
        }
    }
}

pub(crate) struct EngineModulationFrame {
    pub offsets: [[f32; PARAMS]; 3],
    pub masks: [u32; 3],
    pub output_envelopes: [Option<EngineOutputEnvelope>; 3],
}

#[derive(Clone, Copy)]
pub(crate) struct ModulationFrame {
    pub sources: [f32; SOURCE_COUNT],
    pub offsets: [f32; TARGET_LABELS.len()],
    level_envelopes: [LevelEnvelope; 4],
}

/// Linear level modulation opens from silence, including when the manual
/// fader is at zero. Keep the manual value separate from the envelope; it
/// belongs to the user's patch, not the moving audio-rate readout.
#[derive(Clone, Copy, Default)]
struct LevelEnvelope {
    positive_depth: f32,
    positive_signal: f32,
    duck_gain: f32,
}

impl LevelEnvelope {
    fn level(self, base: f32) -> f32 {
        let depth = self.positive_depth;
        let baseline = base * (1.0 - depth.min(1.0));
        let peak = (base + depth).min(1.0).max(base);
        let positive = if depth > 0.0 {
            (peak - baseline) * self.positive_signal / depth
        } else {
            0.0
        };
        (baseline + positive) * self.duck_gain
    }
}

impl ModulationFrame {
    pub fn level(&self, index: usize, base: f32) -> f32 {
        self.level_envelopes[index].level(base)
    }
}

impl Default for ModulationFrame {
    fn default() -> Self {
        Self {
            sources: [0.0; SOURCE_COUNT],
            offsets: [0.0; TARGET_LABELS.len()],
            level_envelopes: [LevelEnvelope {
                duck_gain: 1.0,
                ..LevelEnvelope::default()
            }; 4],
        }
    }
}

struct Lfo {
    phase: f64,
    seed: u32,
    held: f32,
}

impl Lfo {
    fn new(index: usize) -> Self {
        let mut lfo = Self {
            phase: 0.0,
            seed: 0x1234_5678 ^ ((index as u32 + 1) * 7919),
            held: 0.0,
        };
        lfo.sample();
        lfo
    }

    fn sample(&mut self) {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.held = (f64::from(self.seed) / f64::from(u32::MAX) * 2.0 - 1.0) as f32;
    }

    fn frame(
        &mut self,
        config: LfoConfig,
        sample_rate: f32,
        tempo: f32,
        rate_offset: f32,
        trigger: bool,
    ) -> f32 {
        if trigger && config.retrigger {
            self.phase = (f64::from(config.start_phase) / 360.).fract();
            self.sample();
        }
        let output = match config.shape {
            1 => (1.0 - 4.0 * (self.phase - 0.5).abs()) as f32,
            2 => (2.0 * self.phase - 1.0) as f32,
            3 => {
                if self.phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            4 => self.held,
            _ => (self.phase * std::f64::consts::TAU).sin() as f32,
        };
        let base_hz = if config.sync {
            tempo / (60.0 * config.beats)
        } else {
            config.hz
        };
        let hz = if rate_offset == 0.0 {
            base_hz
        } else {
            (base_hz * (4.0 * rate_offset).exp2()).min(0.45 * sample_rate)
        };
        self.phase += f64::from(hz) / f64::from(sample_rate);
        if self.phase >= 1.0 {
            self.phase = self.phase.fract();
            self.sample();
        }
        output
    }
}

pub(crate) struct Modulation {
    motion: surprise_controls::motion::Runtime,
    sample_rate: f32,
    keys: [bool; 16 * 128],
    latched: [bool; 16 * 128],
    sustain: [bool; 16],
    audition_keys: [[bool; 128]; 3],
    envelopes: [Envelope; 4],
    lfos: [Lfo; 4],
    lfo_rate_offsets: [f32; 4],
    gated: bool,
    gate_dirty: bool,
    trigger: bool,
    all_sound_off: bool,
}

impl Modulation {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            motion: Default::default(),
            sample_rate: bounded(sample_rate, 48_000.0, 8_000.0, 768_000.0),
            keys: [false; 16 * 128],
            latched: [false; 16 * 128],
            sustain: [false; 16],
            audition_keys: [[false; 128]; 3],
            envelopes: [Envelope::default(); 4],
            lfos: std::array::from_fn(Lfo::new),
            lfo_rate_offsets: [0.0; 4],
            gated: false,
            gate_dirty: false,
            trigger: false,
            all_sound_off: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.sample_rate);
    }

    fn note_off(&mut self, channel: u8, note: u8, choke: bool) {
        if channel >= 16 || note >= 128 {
            return;
        }
        let index = usize::from(channel) * 128 + usize::from(note);
        self.latched[index] = !choke
            && self.sustain[usize::from(channel)]
            && (self.keys[index] || self.latched[index]);
        self.keys[index] = false;
        self.gate_dirty = true;
    }

    pub fn handle(&mut self, event: NoteEvent<()>) {
        match event {
            NoteEvent::NoteOn {
                channel,
                note,
                velocity,
                ..
            } if channel < 16 && note < 128 && velocity.is_finite() => {
                if velocity <= 0.0 {
                    self.note_off(channel, note, false);
                } else {
                    let index = usize::from(channel) * 128 + usize::from(note);
                    self.keys[index] = true;
                    self.latched[index] = false;
                    self.gate_dirty = true;
                    self.trigger = true;
                }
            }
            NoteEvent::NoteOff { channel, note, .. } => self.note_off(channel, note, false),
            NoteEvent::Choke { channel, note, .. } => self.note_off(channel, note, true),
            NoteEvent::MidiCC {
                channel, cc, value, ..
            } if channel < 16 => {
                let channel = usize::from(channel);
                let range = channel * 128..(channel + 1) * 128;
                match cc {
                    64 => {
                        self.sustain[channel] = value >= 0.5;
                        if !self.sustain[channel] {
                            self.latched[range].fill(false);
                            self.gate_dirty = true;
                        }
                    }
                    120 | 123 => {
                        self.keys[range.clone()].fill(false);
                        self.latched[range].fill(false);
                        self.all_sound_off |= cc == 120;
                        self.gate_dirty = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn audition(&mut self, lane: usize, note: u8, on: bool) {
        let Some(key) = self
            .audition_keys
            .get_mut(lane)
            .and_then(|keys| keys.get_mut(note as usize))
        else {
            return;
        };
        *key = on;
        self.gate_dirty = true;
        self.trigger |= on;
    }

    pub fn clear_audition(&mut self, lane: usize) {
        if let Some(keys) = self.audition_keys.get_mut(lane) {
            self.gate_dirty |= keys.contains(&true);
            keys.fill(false);
        }
    }

    pub fn frame(&mut self, config: &ModulationConfig, tempo: f32) -> ModulationFrame {
        self.frame_with_rates(config, tempo, [0.0; 4])
    }

    pub fn frame_with_rates(
        &mut self,
        config: &ModulationConfig,
        tempo: f32,
        external_rates: [f32; 4],
    ) -> ModulationFrame {
        let was_gated = self.gated;
        if std::mem::take(&mut self.gate_dirty) {
            self.gated = self
                .keys
                .iter()
                .zip(&self.latched)
                .any(|(key, latched)| *key || *latched)
                || self.audition_keys.iter().flatten().any(|key| *key);
        }
        let release = was_gated && !self.gated;
        let trigger = std::mem::take(&mut self.trigger) && self.gated;
        if std::mem::take(&mut self.all_sound_off) && !self.gated {
            self.envelopes.fill(Envelope::default());
        }

        let tempo = bounded(tempo, 120.0, 1.0, 1000.0);
        let mut output = ModulationFrame::default();
        for index in 0..4 {
            output.sources[index] = self.envelopes[index].frame(
                config.envelopes[index],
                self.sample_rate,
                trigger,
                release,
            );
            output.sources[index + 4] = self.lfos[index].frame(
                config.lfos[index],
                self.sample_rate,
                tempo,
                self.lfo_rate_offsets[index] + external_rates[index],
                trigger,
            );
        }
        output.sources[8..14].copy_from_slice(&self.motion.frame(&config.motion,self.sample_rate,tempo));
        for route in &config.routes {
            if route.source != 0 && route.target != 0 && route.amount != 0.0 {
                let source = output.sources[route.source - 1];
                let level = match route.target {
                    1 | 3 | 5 => Some(route.target / 2),
                    MASTER_TARGET => Some(3),
                    _ => None,
                };
                if let Some(level) = level.filter(|_| route.source <= 4) {
                    // Positive ADSR opens the output up to its set level.
                    // Negative ADSR ducks it by the same amount.
                    let envelope = &mut output.level_envelopes[level];
                    if route.amount > 0.0 {
                        envelope.positive_depth += route.amount;
                        envelope.positive_signal += source * route.amount;
                    } else {
                        envelope.duck_gain *= 1.0 + source * route.amount;
                    }
                } else {
                    output.offsets[route.target] += source * route.amount;
                }
            }
        }
        // Use the previous sample's matrix outputs so an LFO can modulate
        // itself or another LFO without an order dependency.
        self.lfo_rate_offsets = std::array::from_fn(|index| {
            output.offsets[LFO_RATE_TARGET_START + index].clamp(-1.0, 1.0)
        });
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ultra_controls::engine_target;
    use nih_plug::prelude::*;

    fn levels(frame: ModulationFrame) -> [f32; 4] {
        std::array::from_fn(|index| frame.level(index, 1.0))
    }

    fn note(note: u8, on: bool) -> NoteEvent<()> {
        if on {
            NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note,
                velocity: 0.8,
            }
        } else {
            NoteEvent::NoteOff {
                timing: 0,
                voice_id: None,
                channel: 0,
                note,
                velocity: 0.0,
            }
        }
    }

    #[test]
    fn start_phase_is_applied_on_retrigger_only() {
        let mut cfg = ModulationConfig::from_controls(&UltraControls::default()).lfos[0];
        let mut lfo = Lfo::new(0);
        let sample = |lfo: &mut Lfo, cfg, trigger| lfo.frame(cfg, 48_000., 120., 0., trigger);
        cfg.retrigger = true;
        for sync in [false, true] {
            cfg.sync = sync;
            for (phase, expected) in [(90., 1.), (270., -1.), (360., 0.)] {
                cfg.start_phase = phase;
                assert!((sample(&mut lfo, cfg, true) - expected).abs() < 1e-6);
            }
        }
        cfg.start_phase = 90.;
        cfg.retrigger = false;
        assert!(sample(&mut lfo, cfg, true).abs() < 0.01);
    }

    #[test]
    fn modulation_envelopes_respect_polyphonic_note_and_pedal_gate() {
        let controls = UltraControls::default();
        let config = ModulationConfig::from_controls(&controls);
        let mut modulation = Modulation::new(8_000.0);
        let pedal = |value| NoteEvent::MidiCC {
            timing: 0,
            channel: 0,
            cc: 64,
            value,
        };
        let step = |modulation: &mut Modulation, frames| {
            let mut last = 0.0;
            for _ in 0..frames {
                last = modulation.frame(&config, 120.0).sources[0];
            }
            last
        };
        modulation.handle(note(60, true));
        assert!(step(&mut modulation, 40) > 0.49);
        modulation.handle(note(64, true));
        modulation.handle(note(60, false));
        assert!(step(&mut modulation, 2_000) >= 0.7);
        modulation.handle(pedal(1.0));
        modulation.handle(note(64, false));
        assert!(step(&mut modulation, 500) >= 0.7);
        modulation.handle(pedal(0.0));
        assert_eq!(step(&mut modulation, 2_600), 0.0);
    }

    #[test]
    fn envelope_shapes_lane_volume_and_audition_releases_only_its_own_note() {
        let mut config = ModulationConfig::from_controls(&UltraControls::default());
        config.routes[0] = RouteConfig {
            source: 1,
            target: 1,
            amount: 1.0,
        };
        config.routes[1] = RouteConfig {
            source: 1,
            target: 3,
            amount: -1.0,
        };
        let mut modulation = Modulation::new(8_000.0);
        assert_eq!(levels(modulation.frame(&config, 120.)), [0., 1., 1., 1.]);
        modulation.handle(note(60, true));
        modulation.audition(0, 60, true);
        let attack = (0..40)
            .map(|_| modulation.frame(&config, 120.))
            .last()
            .unwrap();
        assert!((attack.level(0, 1.) - 0.5).abs() < 1e-5);
        assert!((attack.level(1, 1.) - 0.5).abs() < 1e-5);
        assert_eq!(attack.offsets[1], 0.);
        modulation.handle(note(60, false));
        let sustain = (0..2_000)
            .map(|_| modulation.frame(&config, 120.))
            .last()
            .unwrap();
        assert_eq!(sustain.level(0, 1.), 0.7);
        modulation.clear_audition(0);
        let released = (0..2_601)
            .map(|_| modulation.frame(&config, 120.))
            .last()
            .unwrap();
        assert_eq!(levels(released), [0., 1., 1., 1.]);
    }

    #[test]
    fn engine_routes_add_offsets_only_while_their_lane_and_engine_match() {
        let controls = UltraControls::default();
        fn set<P: Param>(parameter: &P, value: P::Plain) {
            unsafe {
                parameter
                    .as_ptr()
                    .set_normalized_value(parameter.preview_normalized(value));
            }
        }
        let target = engine_target(0, Engine::Learning, 3).unwrap() as i32;
        for (route, source, amount) in [(0, 1, 0.8), (1, 5, -0.5)] {
            set(&controls.routes[route].source, source);
            set(&controls.routes[route].engine_target, target);
            set(&controls.routes[route].amount, amount);
        }
        let sources = [0.5, 0., 0., 0., 0.4, 0., 0., 0.];
        let frame = || ModulationConfig::from_controls(&controls).engine_frame(&sources);
        set(&controls.engine(0).engine, Engine::Memory as i32);
        assert_eq!(frame().masks, [0, 0, 0]);

        set(&controls.engine(0).engine, Engine::Learning as i32);
        assert_eq!(frame().masks, [1 << 3, 0, 0]);
        assert!((frame().offsets[0][3] - 0.2).abs() < 1e-6);

        // Legacy rack destinations override the extended selection on the same row.
        set(&controls.routes[1].target, 1);
        assert!((frame().offsets[0][3] - 0.4).abs() < 1e-6);

        let frequency = engine_target(0, Engine::Learning, 0).unwrap() as i32;
        set(&controls.routes[0].engine_target, frequency);
        assert_eq!(frame().masks, [0, 0, 0]);
        set(&controls.engine(0).running, true);
        assert_eq!(frame().masks, [1, 0, 0]);

        set(&controls.oscillators[0].enabled, false);
        assert_eq!(frame().masks, [0, 0, 0]);
    }

    #[test]
    fn internally_polyphonic_engines_receive_shared_output_envelopes() {
        let controls = UltraControls::default();
        unsafe {
            controls.engine(0).engine.as_ptr().set_normalized_value(
                controls
                    .engine(0)
                    .engine
                    .preview_normalized(Engine::Percolation as i32),
            );
        }
        let parameter = hyacinth_dsp::graph::specs(Engine::Percolation as usize)
            .iter()
            .position(|spec| spec.key == "volume")
            .unwrap();
        let route = &controls.routes[0];
        unsafe {
            route
                .source
                .as_ptr()
                .set_normalized_value(route.source.preview_normalized(1));
            route.engine_target.as_ptr().set_normalized_value(
                route.engine_target.preview_normalized(
                    engine_target(0, Engine::Percolation, parameter).unwrap() as i32,
                ),
            );
            route
                .amount
                .as_ptr()
                .set_normalized_value(route.amount.preview_normalized(1.));
        }
        let config = ModulationConfig::from_controls(&controls);
        assert!(
            config.voice_amps[0].is_none(),
            "internal voices must not enter the external voice bank"
        );
        let frame = config.engine_frame(&[0.5, 0., 0., 0., 0., 0., 0., 0.]);
        let envelope = frame.output_envelopes[0].unwrap();
        assert_eq!(envelope.parameter, parameter);
        assert_eq!(envelope.positive_signal, 0.5);
    }

    #[test]
    fn synchronized_lfo_and_sum_of_route_offsets_match_audio_rate() {
        let controls = UltraControls::default();
        let mut config = ModulationConfig::from_controls(&controls);
        config.lfos[0].sync = true;
        config.lfos[0].beats = 1.0;
        config.routes[0] = RouteConfig {
            source: 5,
            target: 1,
            amount: 0.5,
        };
        config.routes[1] = RouteConfig {
            source: 5,
            target: 1,
            amount: -0.25,
        };
        let mut modulation = Modulation::new(8_000.0);
        for frame in 0..4_000 {
            let output = modulation.frame(&config, 120.0);
            let expected = (f64::from(frame) * std::f64::consts::TAU / 4_000.0).sin() as f32;
            assert!((output.sources[4] - expected).abs() < 1e-5);
            assert!((output.offsets[1] - expected * 0.25).abs() < 1e-5);
            assert_eq!(output.offsets[0], 0.0);
        }
    }

    #[test]
    fn an_lfo_rate_route_feeds_back_one_sample_later() {
        let controls = UltraControls::default();
        let mut config = ModulationConfig::from_controls(&controls);
        config.lfos[0].shape = 3; // Square, at +1 for the duration of this test.
        config.routes[0] = RouteConfig {
            source: 5,
            target: LFO_RATE_TARGET_START + 1,
            amount: 0.25, // One octave faster.
        };
        let mut modulation = Modulation::new(8_000.0);
        for frame in 0..250 {
            let result = modulation.frame(&config, 120.0);
            let cycles = (frame + (frame - 1).max(0)) as f64 / 8_000.0;
            assert!(
                (result.sources[5] - (cycles * std::f64::consts::TAU).sin() as f32).abs() < 1e-5
            );
        }
    }
}

#[cfg(test)]mod motion_tests {
 use super::*;use nih_plug::prelude::*;
 unsafe fn put<P:Param>(p:&P,v:P::Plain){p.as_ptr().set_normalized_value(p.preview_normalized(v));}
 #[test]fn macro_fans_out_with_signed_independent_depths_and_seq_is_live(){let c=UltraControls::default();unsafe{put(&c.motion.macros[0].value,1.);for (i,t,d)in[(0,1,0.25),(1,2,-0.75)]{put(&c.routes[i].motion_source,1);put(&c.routes[i].target,t);put(&c.routes[i].amount,d);}put(&c.routes[2].motion_source,5);put(&c.routes[2].target,3);put(&c.routes[2].amount,0.5);}let config=ModulationConfig::from_controls(&c);let mut m=Modulation::new(48000.);let mut out=ModulationFrame::default();for _ in 0..6000{out=m.frame(&config,120.);}assert!((out.offsets[1]-0.25).abs()<0.0001);assert!((out.offsets[2]+0.75).abs()<0.0001);assert!(out.sources[12]>0.8);assert!(out.offsets[3]>0.4);assert_eq!(c.routes[0].source.preview_plain(1.),8);}
}

#[cfg(test)]mod locked_tuning_tests{
 use super::*;use nih_plug::prelude::*;
 #[test]fn lock_keeps_manual_tuning_routes_active_while_midi_owns_pitch_in_midi_mode(){let c=UltraControls::default();unsafe{c.engine(0).engine.as_ptr().set_normalized_value(c.engine(0).engine.preview_normalized(Engine::Learning as i32));let r=&c.routes[0];r.source.as_ptr().set_normalized_value(r.source.preview_normalized(5));r.engine_target.as_ptr().set_normalized_value(r.engine_target.preview_normalized(crate::ultra_controls::engine_target(0,Engine::Learning,0).unwrap()as i32));r.amount.as_ptr().set_normalized_value(r.amount.preview_normalized(0.5));}assert_eq!(ModulationConfig::from_controls(&c).engine_masks(),[0;3]);unsafe{c.engine(0).rate_lock.as_ptr().set_normalized_value(1.);}assert_ne!(ModulationConfig::from_controls(&c).engine_masks()[0],0);}
}
