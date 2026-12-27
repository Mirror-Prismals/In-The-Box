//! Independent host-automatable Ultra parameters. Original banks remain intact.
use crate::{Controls, circuit, circuit_params};
use nih_plug::prelude::*;
use std::sync::Arc;

pub const SOURCE_LABELS: [&str; 44] = [
    "Off",
    "Envelope 1",
    "Envelope 2",
    "Envelope 3",
    "Envelope 4",
    "LFO 1",
    "LFO 2",
    "LFO 3",
    "LFO 4",
    "Input amplitude",
    "Input pitch",
    "Osc A Head A color", "Osc A Head B color",
    "Osc B Head A color", "Osc B Head B color",
    "Osc C Head A color", "Osc C Head B color",
    "Osc A Head A red", "Osc A Head A green", "Osc A Head A blue",
    "Osc A Head B red", "Osc A Head B green", "Osc A Head B blue",
    "Osc B Head A red", "Osc B Head A green", "Osc B Head A blue",
    "Osc B Head B red", "Osc B Head B green", "Osc B Head B blue",
    "Osc C Head A red", "Osc C Head A green", "Osc C Head A blue",
    "Osc C Head B red", "Osc C Head B green", "Osc C Head B blue",
    "Macro 1", "Macro 2", "Macro 3", "Macro 4", "Seq 1", "Seq 2",
    "A MIDI Pitch", "B MIDI Pitch", "C MIDI Pitch",
];
// Separate IDs leave the four legacy channel choices and their automation intact.
pub const AUDIO_FEEDS: &[&str] = &["Audio input", "ENV 1", "ENV 2", "ENV 3", "ENV 4",
    "LFO 1", "LFO 2", "LFO 3", "LFO 4", "SEQ 1", "SEQ 2"];
pub const FILTER_FEEDS: &[&str] = &["Oscillator routing", "Audio input", "ENV 1", "ENV 2", "ENV 3", "ENV 4",
    "LFO 1", "LFO 2", "LFO 3", "LFO 4", "SEQ 1", "SEQ 2"];
fn feed_param(names: &'static [&'static str]) -> IntParam {
    IntParam::new("Audio feed", 0, IntRange::Linear { min: 0, max: names.len() as i32 - 1 })
        .with_value_to_string(crate::firmware_params::labels(names))
}
pub const HEAD_SOURCE_START: usize = 11;
pub const HEAD_RGB_SOURCE_START: usize = 17;
pub const MIDI_PITCH_START: usize = 41;
pub const LOCAL_SOURCE_COUNT: usize = SOURCE_LABELS.len() - 1;
pub const RACK_MIDI_PITCH: usize = mirror_rack_modulation::SEQ + 2;

/// Stable rack source IDs differ from historical local IDs after LFO 4.
pub(crate) fn rack_source_id(local: usize) -> Option<u32> {
    use mirror_rack_modulation as rack;
    match local {
        1..=4 => Some((rack::ENV + local - 1) as u32),
        5..=8 => Some((rack::LFO + local - 5) as u32),
        9 => Some(rack::INPUT_AMPLITUDE as u32),
        10 => Some(rack::INPUT_PITCH as u32),
        11..=16 => Some((rack::HEAD_COLOR + local - HEAD_SOURCE_START) as u32),
        17..=34 => Some((rack::HEAD_RGB + local - HEAD_RGB_SOURCE_START) as u32),
        35..=38=>Some((rack::MACRO+local-35)as u32),
        39..=40=>Some((rack::SEQ+local-39)as u32),
        MIDI_PITCH_START..=LOCAL_SOURCE_COUNT => Some((RACK_MIDI_PITCH + local - MIDI_PITCH_START) as u32),
        _ => None,
    }
}
pub const BASE_TARGET_END:usize=72;
pub const SPECTRAL_PER_BANK: usize = 36;
pub const SPECTRAL_START: usize = BASE_TARGET_END;
pub const SPECTRAL_END: usize = SPECTRAL_START + 2 * SPECTRAL_PER_BANK;
pub const SPECTRAL_NAMES: [&str; 4] = ["Surprise", "Thermal", "Gravity", "Temporal"];

pub fn spectral_start(bank: usize, kind: surprise_dsp::Kind) -> usize {
    SPECTRAL_START + bank * SPECTRAL_PER_BANK + kind as usize * 9
}

pub fn spectral_target_value(index: usize) -> i32 {
    if (SPECTRAL_START..SPECTRAL_END).contains(&index) {
        (index - SPECTRAL_START + 1) as i32
    } else {
        0
    }
}
// Append new targets after the fixed Circuit 2050 block to keep saved IDs stable.
pub const RING_RATE_START: usize = circuit_params::END;
pub const PITCH_BEND_START: usize = RING_RATE_START + 3;
pub const FILTER_WET_START: usize = PITCH_BEND_START + 3;
pub const FM_SINE_START: usize = FILTER_WET_START + 2;
pub const TARGET_END: usize = FM_SINE_START + 6;

pub fn fm_sine_target_value(index: usize) -> i32 {
    if (FM_SINE_START..TARGET_END).contains(&index) {
        (index - FM_SINE_START + 1) as i32
    } else {
        0
    }
}

// Existing FM parameters are stored in source order. Group them by destination for the editor.
pub const FM_INPUTS: [[usize; 2]; 3] = [[2, 4], [0, 5], [1, 3]];
pub const FM_SINE: i32 = 1;
pub const FM_LFO_START: i32 = 4;
pub const MODULATOR_MAX_HZ: f32 = 20_000.;
pub const FM_RATE_DEFAULT: f32 = 200.;

pub fn filter_wet_target_value(index: usize) -> i32 {
    if (FILTER_WET_START..FM_SINE_START).contains(&index) {
        (index - FILTER_WET_START + 1) as i32
    } else {
        0
    }
}

pub fn pitch_bend_target_value(index: usize) -> i32 {
    if (PITCH_BEND_START..FILTER_WET_START).contains(&index) {
        (index - PITCH_BEND_START + 1) as i32
    } else {
        0
    }
}

pub fn ring_rate_target_value(index: usize) -> i32 {
    if (RING_RATE_START..PITCH_BEND_START).contains(&index) {
        (index - RING_RATE_START + 1) as i32
    } else {
        0
    }
}

pub const FILTER_TARGET_START: usize = 25;
pub const FM_TARGET_START: usize = 33;
pub const MIXER_LEVEL_TARGET_START: usize = 39;
pub const BEND_RANGE_TARGET_START: usize = 42;
pub const ENVELOPE_TARGET_START: usize = 48;
pub const LFO_TARGET_START: usize = 64;
pub const MODULATION_ROUTE_COUNT: usize = 16;

pub const TARGET_LABELS: [&str; BASE_TARGET_END] = [
    "Off",
    "A Rate",
    "A Feedback",
    "A CNOT / Mixing",
    "A Twist (SU3)",
    "A Input influence (SU3)",
    "A Wet",
    "A Output",
    "A Pan",
    "B Rate",
    "B Feedback",
    "B CNOT / Mixing",
    "B Twist (SU3)",
    "B Input influence (SU3)",
    "B Wet",
    "B Output",
    "B Pan",
    "C Rate",
    "C Feedback",
    "C CNOT / Mixing",
    "C Twist (SU3)",
    "C Input influence (SU3)",
    "C Wet",
    "C Output",
    "C Pan",
    "Filter A Cutoff",
    "Filter A Resonance",
    "Filter B Cutoff",
    "Filter B Resonance",
    "Master",
    "A Ring depth",
    "B Ring depth",
    "C Ring depth",
    "FM A to B",
    "FM A to C",
    "FM B to A",
    "FM B to C",
    "FM C to A",
    "FM C to B",
    "A Mixer level",
    "B Mixer level",
    "C Mixer level",
    "A Bend range",
    "A MPE bend range",
    "B Bend range",
    "B MPE bend range",
    "C Bend range",
    "C MPE bend range",
    "Envelope 1 Attack",
    "Envelope 1 Decay",
    "Envelope 1 Sustain",
    "Envelope 1 Release",
    "Envelope 2 Attack",
    "Envelope 2 Decay",
    "Envelope 2 Sustain",
    "Envelope 2 Release",
    "Envelope 3 Attack",
    "Envelope 3 Decay",
    "Envelope 3 Sustain",
    "Envelope 3 Release",
    "Envelope 4 Attack",
    "Envelope 4 Decay",
    "Envelope 4 Sustain",
    "Envelope 4 Release",
    "LFO 1 Rate (Hz)",
    "LFO 1 Beats (Sync)",
    "LFO 2 Rate (Hz)",
    "LFO 2 Beats (Sync)",
    "LFO 3 Rate (Hz)",
    "LFO 3 Beats (Sync)",
    "LFO 4 Rate (Hz)",
    "LFO 4 Beats (Sync)",
];
fn linear(name: &str, value: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, value, FloatRange::Linear { min, max })
}
fn logarithmic(name: &str, value: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        value,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(nih_plug::formatters::v2s_f32_rounded(3))
}
// Keep the midpoint near 1 Hz for LFOs and 200 Hz for dedicated audio modulators.
fn modulator_rate(name: &str, min: f32, center: f32) -> FloatParam {
    let factor = 0.5_f32.log((center - min) / (MODULATOR_MAX_HZ - min));
    FloatParam::new(name, center, FloatRange::Skewed { min, max: MODULATOR_MAX_HZ, factor })
        .with_value_to_string(nih_plug::formatters::v2s_f32_rounded(3))
        .with_unit(" Hz")
}

#[derive(Params)]
pub struct OscillatorControls {
    #[nested(id_prefix = "engine")]
    pub engine: Arc<Controls>,
    #[id = "osc_enabled"]
    pub enabled: BoolParam,
    #[id = "osc_trigger"]
    pub trigger: IntParam,
    #[id = "osc_level"]
    pub level: FloatParam,
    #[id = "osc_pan"]
    pub pan: FloatParam,
    #[id = "osc_route"]
    pub route: IntParam,
    #[id = "osc_audio_feed"]
    pub audio_feed: IntParam,
    #[id = "osc_ring_bypass"]
    pub ring_bypass: BoolParam,
    #[id = "osc_ring_amount"]
    pub ring_amount: FloatParam,
    #[id = "osc_ring_source"]
    pub ring_source: IntParam,
    #[id = "osc_ring_sine"]
    pub ring_sine: BoolParam,
    #[id = "osc_ring_rate"]
    pub ring_rate: FloatParam,
    #[id = "osc_ring_lfo"]
    pub ring_lfo: IntParam,
    #[id = "osc_fm_source"]
    pub fm_source: IntParam,
    #[id = "osc_fm_amount"]
    pub fm_amount: FloatParam,
    #[id = "osc_fm_rate"]
    pub fm_rate: FloatParam,
}
pub(crate) const RING_RATE_DEFAULT: f32 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RingSource {
    Sine,
    Oscillator(usize),
    Lfo(usize),
}

impl OscillatorControls {
    fn new(index: usize, instrument: bool, initial_output: Option<f32>) -> Self {
        let mut engine = Controls::for_runtime_variant(instrument);
        if let Some(level) = initial_output {
            engine.gain = Controls::output_level(level);
        }
        Self {
            engine: Arc::new(Controls {
                bypass: BoolParam::new("Bypass engine", false),
                midi_trigger: BoolParam::new("Legacy rate mode", instrument).hide(),
                ..engine
            }),
            enabled: BoolParam::new("Enabled", index == 0),
            trigger: IntParam::new(
                "Trigger mode",
                i32::from(instrument),
                IntRange::Linear { min: 0, max: 2 },
            )
            .with_value_to_string(crate::firmware_params::labels(&["Free", "MIDI", "Lock"])),
            level: linear("Level", 1., 0., 1.),
            pan: linear("Pan", 0., -1., 1.),
            audio_feed: feed_param(AUDIO_FEEDS),
            route: IntParam::new("Filter input", 0, IntRange::Linear { min: 0, max: 2 })
                .with_value_to_string(crate::firmware_params::labels(&[
                    "Direct", "Filter A", "Filter B",
                ])),
            fm_source: IntParam::new("FM source", FM_SINE, IntRange::Linear { min: 0, max: 7 })
                .with_value_to_string(Arc::new(move |choice| match choice {
                    0 => "Both".into(),
                    FM_SINE => "Sine".into(),
                    2 | 3 => format!("Oscillator {}", ['A', 'B', 'C'][Self::RING_SOURCES[index][choice as usize - 2]]),
                    _ => format!("LFO {}", choice - FM_LFO_START + 1),
                })),
            fm_amount: linear("FM amount", 0., 0., 4000.).with_unit(" Hz"),
            fm_rate: modulator_rate("Sine FM rate", 0.1, FM_RATE_DEFAULT),
            ring_bypass: BoolParam::new("Bypass ring modulation", false),
            ring_sine: BoolParam::new("Ring sine source", true),
            ring_rate: modulator_rate("Ring rate", 0.1, RING_RATE_DEFAULT),
            ring_lfo: IntParam::new("Ring LFO", 0, IntRange::Linear { min: 0, max: 4 })
                .with_value_to_string(crate::firmware_params::labels(&["Off", "LFO 1", "LFO 2", "LFO 3", "LFO 4"])),
            ring_amount: linear("Ring mix", 0., 0., 1.)
                .with_value_to_string(nih_plug::formatters::v2s_f32_percentage(1))
                .with_string_to_value(nih_plug::formatters::s2v_f32_percentage())
                .with_unit("%"),
            ring_source: IntParam::new("Ring source", 0, IntRange::Linear { min: 0, max: 1 })
                .with_value_to_string(Arc::new(move |choice| {
                    let source = Self::RING_SOURCES[index][choice.clamp(0, 1) as usize];
                    format!("Oscillator {}", ['A', 'B', 'C'][source])
                })),
        }
    }
}
impl OscillatorControls {
    pub(crate) const RING_SOURCES: [[usize; 2]; 3] = [[1, 2], [0, 2], [0, 1]];
    pub(crate) fn ring_source_for(&self, lane: usize) -> RingSource {
        if self.ring_lfo.value() > 0 {
            RingSource::Lfo(self.ring_lfo.value() as usize - 1)
        } else if self.ring_sine.value() {
            RingSource::Sine
        } else {
            let choice = self.ring_source.value().clamp(0, 1) as usize;
            RingSource::Oscillator(Self::RING_SOURCES[lane][choice])
        }
    }
    pub(crate) fn uses_fm_amount(&self) -> bool {
        self.fm_source.value() == FM_SINE || self.fm_source.value() >= FM_LFO_START
    }
    pub(crate) fn effective_ring_amount(&self, offset: f32) -> f32 {
        if self.ring_bypass.value() {
            0.0
        } else {
            (self.ring_amount.value() + offset).clamp(0.0, 1.0)
        }
    }
}
#[derive(Params)]
pub struct EnvelopeControls {
    #[id = "env_attack"]
    pub attack: FloatParam,
    #[id = "env_decay"]
    pub decay: FloatParam,
    #[id = "env_sustain"]
    pub sustain: FloatParam,
    #[id = "env_release"]
    pub release: FloatParam,
}
impl Default for EnvelopeControls {
    fn default() -> Self {
        Self {
            attack: logarithmic("Attack", 0.01, 0.001, 20.).with_unit(" s"),
            decay: logarithmic("Decay", 0.2, 0.001, 20.).with_unit(" s"),
            sustain: linear("Sustain", 0.7, 0., 1.)
                .with_value_to_string(nih_plug::formatters::v2s_f32_percentage(1))
                .with_string_to_value(nih_plug::formatters::s2v_f32_percentage())
                .with_unit("%"),
            release: logarithmic("Release", 0.3, 0.001, 30.).with_unit(" s"),
        }
    }
}
#[derive(Params)]
pub struct LfoControls {
    #[id = "lfo_hz"]
    pub hz: FloatParam,
    #[id = "lfo_shape"]
    pub shape: IntParam,
    #[id = "lfo_retrigger"]
    pub retrigger: BoolParam,
    #[id = "lfo_phase"]
    pub start_phase: FloatParam,
    #[id = "lfo_sync"]
    pub sync: BoolParam,
    #[id = "lfo_beats"]
    pub beats: FloatParam,
}
impl Default for LfoControls {
    fn default() -> Self {
        Self {
            hz: modulator_rate("Rate", 0.01, 1.),
            shape: IntParam::new("Shape", 0, IntRange::Linear { min: 0, max: 4 })
                .with_value_to_string(crate::firmware_params::labels(&[
                    "Sine",
                    "Triangle",
                    "Saw",
                    "Square",
                    "Sample and hold",
                ])),
            start_phase: linear("Start phase", 0., 0., 360.).with_unit("°"),
            retrigger: BoolParam::new("MIDI retrigger", false),
            sync: BoolParam::new("Tempo sync", false),
            beats: logarithmic("Beats per cycle", 1., 0.0625, 32.).with_value_to_string(Arc::new(surprise_controls::motion::beat_label)),
        }
    }
}
#[derive(Params)]
pub struct FilterControls {
    #[id = "filter_audio_feed"]
    pub audio_feed: IntParam,
    #[id = "filter_enabled"]
    pub enabled: BoolParam,
    #[id = "filter_kind"]
    pub kind: IntParam,
    #[id = "filter_comb"]
    pub comb: BoolParam,
    #[id = "filter_all_pass"]
    pub all_pass: BoolParam,
    #[id = "filter_cutoff"]
    pub cutoff: FloatParam,
    #[id = "filter_resonance"]
    pub resonance: FloatParam,
    #[id = "filter_wet"]
    pub wet: FloatParam,
    #[id="filter_temporal"]
    pub temporal_mode: BoolParam,
    #[nested(group="Temporal")]
    pub temporal: surprise_controls::TemporalControls,
    #[id="filter_gravity"]
    pub gravity_mode: BoolParam,
    #[nested(group="Gravity")]
    pub gravity: surprise_controls::GravityControls,
    #[id="filter_thermal"]
    pub thermal_mode: BoolParam,
    #[nested(group="Thermal")]
    pub thermal: surprise_controls::ThermalControls,
    #[id="filter_surprise"]
    pub surprise_mode: BoolParam,
    #[nested(group="Surprise")]
    pub surprise: surprise_controls::SurpriseControls,
    #[id="filter_circuit"]
    pub circuit: IntParam,
    #[id="filter_oversample"]
    pub oversample: BoolParam,
    #[nested(array, group="Circuit")]
    pub banks: Vec<circuit_params::Bank>,
}
impl Default for FilterControls {
    fn default() -> Self {
        Self {
            audio_feed: feed_param(FILTER_FEEDS),
            temporal_mode: BoolParam::new("Temporal", false),
            temporal: Default::default(),
            gravity_mode: BoolParam::new("Gravity", false),
            gravity: Default::default(),
            thermal_mode: BoolParam::new("Thermal", false),
            thermal: Default::default(),
            surprise_mode: BoolParam::new("Surprise", false),
            surprise: Default::default(),
            circuit: IntParam::new("Circuit 2050",0,IntRange::Linear{min:0,max:circuit::COUNT as i32})
                .with_value_to_string(Arc::new(|v|if v==0 {"Classic".into()} else {circuit::DESIGNS[v as usize - 1].name.into()})),
            oversample: BoolParam::new("Circuit 2x oversampling",true),
            banks: (0..circuit::COUNT).map(circuit_params::Bank::new).collect(),
            enabled: BoolParam::new("Enabled", false),
            kind: IntParam::new("Mode", 0, IntRange::Linear { min: 0, max: 3 })
                .with_value_to_string(crate::firmware_params::labels(&[
                    "Low pass",
                    "High pass",
                    "Band pass",
                    "Notch",
                ])),
            // Comb uses a separate switch so old VST3 mode automation still
            // maps to the same four values at 0, 1/3, 2/3, and 1.
            comb: BoolParam::new("Comb", false),
            all_pass: BoolParam::new("All-pass", false),
            cutoff: logarithmic("Cutoff", 12000., 20., 20000.).with_unit(" Hz"),
            resonance: linear("Resonance", 0., 0., 1.),
            wet: linear("Dry / Wet", 1., 0., 1.)
                .with_value_to_string(nih_plug::formatters::v2s_f32_percentage(1))
                .with_string_to_value(nih_plug::formatters::s2v_f32_percentage())
                .with_unit("%"),
        }
    }
}
impl FilterControls {
    pub const COMB_MODE:u8=4;
    pub fn design(&self)->Option<usize>{
        (self.circuit.value() as usize).checked_sub(1)
    }
    pub const SPECTRAL_MODE: u8 = circuit::FIRST_MODE + circuit::COUNT as u8;
    pub const ALL_PASS_MODE: u8 = Self::SPECTRAL_MODE + SPECTRAL_NAMES.len() as u8;

    pub fn spectral_kind(&self) -> Option<surprise_dsp::Kind> {
        if self.design().is_some() {
            return None;
        }
        surprise_dsp::Kind::from_flags(
            self.surprise_mode.value(), self.thermal_mode.value(),
            self.gravity_mode.value(), self.temporal_mode.value(),
        )
    }

    pub fn spectral_settings(
        &self,
        kind: surprise_dsp::Kind,
        offsets: &[f32],
    ) -> surprise_dsp::Settings {
        use surprise_dsp::Kind;
        let (settings, controls) = match kind {
            Kind::Surprise => (self.surprise.settings(), self.surprise.floats()),
            Kind::Thermal => (self.thermal.settings(), self.thermal.floats()),
            Kind::Temporal => (self.temporal.settings(), self.temporal.floats()),
            Kind::Gravity => {
                return surprise_controls::modulated_settings(
                    self.gravity.settings(), &self.gravity.floats(), offsets,
                );
            }
        };
        surprise_controls::modulated_settings(settings, &controls, offsets)
    }

    pub fn spectral_window(&self, kind: surprise_dsp::Kind) -> surprise_dsp::Window {
        use surprise_dsp::Kind;
        let window = match kind {
            Kind::Surprise => &self.surprise.window,
            Kind::Thermal => &self.thermal.window,
            Kind::Gravity => &self.gravity.window,
            Kind::Temporal => &self.temporal.window,
        };
        surprise_dsp::Window::from_index(window.value())
    }

    pub fn mode(&self) -> u8 {
        if let Some(i) = self.design() {
            circuit::FIRST_MODE + i as u8
        } else if let Some(kind) = self.spectral_kind() {
            Self::SPECTRAL_MODE + kind as u8
        } else if self.all_pass.value() {
            Self::ALL_PASS_MODE
        } else if self.comb.value() {
            Self::COMB_MODE
        } else {
            self.kind.value().clamp(0, 3) as u8
        }
    }

    pub fn latency(&self, processor: &surprise_dsp::Processor) -> usize {
        if let Some(kind) = self.spectral_kind() {
            processor.latency_for(kind, self.spectral_window(kind))
        } else if self.design().is_some() && self.oversample.value() {
            circuit::DELAY
        } else {
            0
        }
    }
}
#[derive(Params)]
pub struct ModRoute {
    #[id="mod_spectral_target"]
    pub spectral_target: IntParam,
    #[id = "mod_fm_sine_target"]
    pub fm_sine_target: IntParam,
    #[id = "mod_filter_wet_target"]
    pub filter_wet_target: IntParam,
    #[id = "mod_pitch_bend_target"]
    pub pitch_bend_target: IntParam,
    #[id = "mod_ring_rate_target"]
    pub ring_rate_target: IntParam,
    #[id="mod_circuit_target"]
    pub circuit_target:IntParam,
    #[id = "mod_midi_pitch_source"]
    pub midi_pitch_source: IntParam,
    #[id="motion_source"] pub motion_source: IntParam,
    #[id = "mod_source"]
    pub source: IntParam,
    #[id = "mod_source_extended"]
    pub extended_source: IntParam,
    #[id = "mod_target"]
    pub target: IntParam,
    #[id = "mod_target_extended"]
    pub extended_target: IntParam,
    #[id = "mod_amount"]
    pub amount: FloatParam,
}
impl Default for ModRoute {
    fn default() -> Self {
        Self {
            fm_sine_target: IntParam::new(
                "FM destination", 0, IntRange::Linear { min: 0, max: 6 },
            ).with_value_to_string(crate::firmware_params::labels(&[
                "Off", "A FM amount", "A FM rate", "B FM amount", "B FM rate", "C FM amount", "C FM rate",
            ])),
            filter_wet_target: IntParam::new(
                "Filter dry / wet destination", 0, IntRange::Linear { min: 0, max: 2 },
            ).with_value_to_string(crate::firmware_params::labels(&[
                "Off", "Filter A Dry / Wet", "Filter B Dry / Wet",
            ])),
            pitch_bend_target: IntParam::new(
                "Pitch bend destination", 0, IntRange::Linear { min: 0, max: 3 },
            ).with_value_to_string(crate::firmware_params::labels(&[
                "Off", "A Pitch Bend", "B Pitch Bend", "C Pitch Bend",
            ])),
            ring_rate_target: IntParam::new(
                "Ring rate destination", 0, IntRange::Linear { min: 0, max: 3 },
            ).with_value_to_string(crate::firmware_params::labels(&[
                "Off", "A Ring rate", "B Ring rate", "C Ring rate",
            ])),
            spectral_target: IntParam::new("Spectral destination", 0, IntRange::Linear {
                min: 0, max: (SPECTRAL_END - SPECTRAL_START) as i32,
            }).with_value_to_string(Arc::new(|id| if id == 0 { "Off".into() } else {
                circuit_params::target_label(SPECTRAL_START + id as usize - 1)
            })),
            circuit_target:IntParam::new("Circuit destination",0,IntRange::Linear{min:0,max:(2*circuit_params::PER_BANK)as i32})
                .with_value_to_string(Arc::new(|id| if id==0 {"Off".into()}else{circuit_params::target_label(circuit_params::START+id as usize-1)})),
            midi_pitch_source: IntParam::new(
                "MIDI pitch source", 0, IntRange::Linear { min: 0, max: 3 },
            ).with_value_to_string(crate::firmware_params::labels(&[
                "Off", "A MIDI Pitch", "B MIDI Pitch", "C MIDI Pitch",
            ])),
            motion_source: IntParam::new("Macro / Seq source",0,IntRange::Linear{min:0,max:6}).with_value_to_string(crate_motion_labels()),
            source: IntParam::new("Source", 0, IntRange::Linear { min: 0, max: 10 })
                .with_value_to_string(crate::firmware_params::labels(&SOURCE_LABELS[..11])),
            extended_source: IntParam::new("Extended source", 0, IntRange::Linear { min: 0, max: 24 })
                .with_value_to_string(Arc::new(|value| {
                    if value == 0 { "Off".into() } else { SOURCE_LABELS[10 + value.clamp(1, 24) as usize].into() }
                })),
            target: IntParam::new(
                "Destination",
                0,
                IntRange::Linear {
                    min: 0,
                    // Keep 0.1.0's VST3 automation value-to-index mapping.
                    max: (MIXER_LEVEL_TARGET_START - 1) as i32,
                },
            )
            .with_value_to_string(crate::firmware_params::labels(&TARGET_LABELS)),
            extended_target: IntParam::new(
                "Extended destination",
                0,
                IntRange::Linear {
                    min: 0,
                    max: (BASE_TARGET_END - MIXER_LEVEL_TARGET_START) as i32,
                },
            )
            .with_value_to_string(Arc::new(|value| {
                TARGET_LABELS[Self::extend_index(value)].to_string()
            })),
            amount: linear("Depth", 1., -1., 1.),
        }
    }
}
impl ModRoute {
    pub fn is_empty(&self) -> bool {
        self.fm_sine_target.value() == 0
            && self.filter_wet_target.value() == 0
            && self.pitch_bend_target.value() == 0
            && self.ring_rate_target.value() == 0
            && self.spectral_target.value() == 0
            && self.circuit_target.value() == 0
            && self.midi_pitch_source.value() == 0
            && self.motion_source.value() == 0
            && self.source.value() == 0
            && self.extended_source.value() == 0
            && self.target.value() == 0
            && self.extended_target.value() == 0
            && matches!(self.amount.value(), 0.0 | 1.0)
    }

    pub fn source_index(&self) -> usize {
        if self.midi_pitch_source.value() > 0 {
            return MIDI_PITCH_START + self.midi_pitch_source.value() as usize - 1;
        }
        if self.motion_source.value()>0{return 34+self.motion_source.value()as usize;}
        let legacy = self.source.value().clamp(0, 10) as usize;
        if legacy != 0 { legacy } else {
            let extended = self.extended_source.value().clamp(0, 24) as usize;
            if extended == 0 { 0 } else { 10 + extended }
        }
    }

    pub(crate) fn source_values(index: usize) -> (i32, i32, i32, i32) {
        match index {
            0..=10 => (index as i32, 0, 0, 0),
            11..=34 => (0, (index - 10) as i32, 0, 0),
            35..=40 => (0, 0, (index - 34) as i32, 0),
            MIDI_PITCH_START..=LOCAL_SOURCE_COUNT => (0, 0, 0, (index - MIDI_PITCH_START + 1) as i32),
            _ => (0, 0, 0, 0),
        }
    }

    fn extend_index(value: i32) -> usize {
        let value = value.clamp(0, (BASE_TARGET_END - MIXER_LEVEL_TARGET_START) as i32);
        if value == 0 {
            0
        } else {
            MIXER_LEVEL_TARGET_START - 1 + value as usize
        }
    }

    pub fn target_index(&self) -> usize {
        if self.fm_sine_target.value() > 0 {
            return FM_SINE_START + self.fm_sine_target.value() as usize - 1;
        }
        if self.filter_wet_target.value() > 0 {
            return FILTER_WET_START + self.filter_wet_target.value() as usize - 1;
        }
        if self.pitch_bend_target.value() > 0 {
            return PITCH_BEND_START + self.pitch_bend_target.value() as usize - 1;
        }
        if self.ring_rate_target.value() > 0 {
            return RING_RATE_START + self.ring_rate_target.value() as usize - 1;
        }
        if self.circuit_target.value()>0{return circuit_params::START+self.circuit_target.value()as usize-1;}
        if self.spectral_target.value() > 0 {
            return SPECTRAL_START + self.spectral_target.value() as usize - 1;
        }
        let legacy = self
            .target
            .value()
            .clamp(0, (MIXER_LEVEL_TARGET_START - 1) as i32) as usize;
        if legacy == 0 {
            Self::extend_index(self.extended_target.value())
        } else {
            legacy
        }
    }

    pub fn target_values(index: usize) -> (i32, i32) {
        if index>=BASE_TARGET_END {(0,0)} else if index < MIXER_LEVEL_TARGET_START {
            (index as i32, 0)
        } else {
            (0, (index + 1 - MIXER_LEVEL_TARGET_START) as i32)
        }
    }
}
#[derive(Params)]
pub struct FmControls {
    #[id = "fm_depth"]
    pub depth: FloatParam,
}
impl Default for FmControls {
    fn default() -> Self {
        Self {
            depth: linear("FM depth", 0., -4000., 4000.).with_unit(" Hz"),
        }
    }
}
#[derive(Params)]
pub struct UltraControls {
    pub(crate) instrument_variant: bool,
    #[nested(group="Macros and Seq")] pub motion: surprise_controls::motion::Controls,
    #[persist = "ultra_preset_name"]
    pub(crate) preset_name: std::sync::RwLock<String>,
    #[nested(array, group = "Oscillator")]
    pub oscillators: [OscillatorControls; 3],
    #[nested(array, group = "Envelope")]
    pub envelopes: [EnvelopeControls; 4],
    #[nested(array, group = "LFO")]
    pub lfos: [LfoControls; 4],
    #[nested(array, group = "Filter")]
    pub filters: [FilterControls; 2],
    #[nested(array, group = "Modulation")]
    pub routes: [ModRoute; MODULATION_ROUTE_COUNT],
    #[nested(array, group = "Cross FM")]
    pub fm: [FmControls; 6],
    #[id = "filter_order"]
    pub filter_order: IntParam,
    #[id = "master"]
    pub master: FloatParam,
    #[id = "ultra_bypass"]
    pub bypass: BoolParam,
}
impl Default for UltraControls {
    fn default() -> Self {
        Self::for_profile(cfg!(feature = "midi-instrument"), true, None)
    }
}

impl UltraControls {
    /// Enumerated on the UI/setup thread; IDs are the saved local targets.

    pub fn modulation_target_available(&self,target:usize)->bool{
        if (1..=24).contains(&target) {
            let lane = (target - 1) / 8;
            let offset = (target - 1) % 8;
            if matches!(offset, 3 | 4) {
                return self.oscillators[lane].engine.mode.value() == crate::SynthesisMode::Su3;
            }
        }
        if (FILTER_TARGET_START..FILTER_TARGET_START+4).contains(&target){
            let filter = &self.filters[(target-FILTER_TARGET_START)/2];
            return filter.design().is_none() && filter.spectral_kind().is_none();
        }
        if (FM_TARGET_START..MIXER_LEVEL_TARGET_START).contains(&target) {
            let connection = target - FM_TARGET_START;
            return FM_INPUTS.iter().enumerate().any(|(lane, inputs)| {
                let source = self.oscillators[lane].fm_source.value();
                inputs.iter().enumerate().any(|(slot, &input)| {
                    input == connection && (source == 0 || source == 2 + slot as i32)
                })
            });
        }
        if target < BASE_TARGET_END { return true; }
        if target < SPECTRAL_END {
            let index = target - SPECTRAL_START;
            let bank = index / SPECTRAL_PER_BANK;
            let field = index % SPECTRAL_PER_BANK;
            return self.filters[bank].spectral_kind().is_some_and(|kind| {
                field / 9 == kind as usize && (kind != surprise_dsp::Kind::Gravity || field % 9 < 8)
            });
        }
        if (FM_SINE_START..TARGET_END).contains(&target) {
            let slot = target - FM_SINE_START;
            let o = &self.oscillators[slot / 2];
            return if slot % 2 == 0 { o.uses_fm_amount() } else { o.fm_source.value() == FM_SINE };
        }
        if (FILTER_WET_START..FM_SINE_START).contains(&target) {
            let filter = &self.filters[target - FILTER_WET_START];
            return filter.design().is_none() && filter.spectral_kind().is_none();
        }
        if (PITCH_BEND_START..FILTER_WET_START).contains(&target) {
            return true;
        }
        if (RING_RATE_START..PITCH_BEND_START).contains(&target) {
            let lane = target - RING_RATE_START;
            return self.oscillators[lane].ring_source_for(lane) == RingSource::Sine;
        }
        if !(circuit_params::START..circuit_params::END).contains(&target){return false;}
        let id=target-circuit_params::START;
        let design=id%circuit_params::PER_BANK/circuit::WIDTH;
        self.filters[id/circuit_params::PER_BANK].design()==Some(design)
            && id%circuit::WIDTH<circuit::DESIGNS[design].fields.len()
    }
    pub fn rack_targets(&self) -> Vec<(u32, String)> {
        let mut targets: Vec<_> = (1..TARGET_END).filter(|&id|self.modulation_target_available(id))
            .map(|id| (id as u32, circuit_params::target_label(id))).collect();
        targets.extend((0..3).map(|lane| (
            mirror_rack_modulation::FM_INPUT_BASE + lane,
            format!("Oscillator {} Audio FM", ['A', 'B', 'C'][lane as usize]),
        )));
        targets
    }
    // New audio inserts need audible output. Keep this default identical in
    // the rack and in both plug-in formats without changing saved parameters.
    pub(crate) fn for_insert(instrument: bool, host_bypass: bool) -> Self {
        Self::for_profile(instrument, host_bypass, (!instrument).then_some(0.08))
    }

    pub(crate) fn for_profile(
        instrument: bool,
        host_bypass: bool,
        first_oscillator_output: Option<f32>,
    ) -> Self {
        let bypass = BoolParam::new("Bypass Color Distortion Original", false);
        Self {
            instrument_variant: instrument,
            motion: Default::default(),
            preset_name: std::sync::RwLock::default(),
            oscillators: std::array::from_fn(|i| {
                let output = if i == 0 {
                    first_oscillator_output
                } else {
                    None
                };
                OscillatorControls::new(i, instrument, output)
            }),
            envelopes: std::array::from_fn(|_| Default::default()),
            lfos: std::array::from_fn(|_| Default::default()),
            filters: std::array::from_fn(|_| Default::default()),
            routes: std::array::from_fn(|_| Default::default()),
            fm: std::array::from_fn(|_| Default::default()),
            filter_order: IntParam::new(
                "Filter connection",
                0,
                IntRange::Linear { min: 0, max: 2 },
            )
            .with_value_to_string(crate::firmware_params::labels(&[
                "Parallel", "A to B", "B to A",
            ])),
            master: linear("Master", 1., 0., 1.),
            bypass: if host_bypass {
                bypass.make_bypass()
            } else {
                bypass
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_sources_preserve_every_legacy_source_automation_value() {
        let mut route = ModRoute::default();
        for index in 0..=10 {
            let normalized = index as f32 / 10.;
            assert_eq!(route.source.preview_plain(normalized), index);
            assert_eq!(route.source.preview_normalized(index), normalized);
        }
        route.extended_source = IntParam::new("Extended", 24, IntRange::Linear { min: 0, max: 24 });
        assert_eq!(route.source_index(), 34);
        route.source = IntParam::new("Source", 3, IntRange::Linear { min: 0, max: 10 });
        assert_eq!(route.source_index(), 3);
        assert_eq!(rack_source_id(11), Some(mirror_rack_modulation::HEAD_COLOR as u32));
        assert_eq!(rack_source_id(34), Some((mirror_rack_modulation::HEAD_RGB + 17) as u32));
    }

    #[test]
    fn classic_overrides_preserve_all_legacy_filter_automation_values() {
        for index in 0..4 {
            let mut filter = FilterControls {
                kind: IntParam::new("Mode", index, IntRange::Linear { min: 0, max: 3 }),
                ..FilterControls::default()
            };
            assert_eq!(filter.mode(), index as u8);
            let legacy_normalized = index as f32 / 3.0;
            assert_eq!(filter.kind.step_count(), Some(3));
            assert_eq!(filter.kind.preview_plain(legacy_normalized), index);
            assert_eq!(filter.kind.preview_normalized(index), legacy_normalized);
            filter.comb = BoolParam::new("Comb", true);
            assert_eq!(filter.mode(), FilterControls::COMB_MODE);
            filter.all_pass = BoolParam::new("All-pass", true);
            assert_eq!(filter.mode(), FilterControls::ALL_PASS_MODE);
            assert_eq!(filter.kind.value(), index);
        }
    }

    #[test]
    fn expanded_targets_keep_legacy_automation_values() {
        let mut route = ModRoute::default();
        for index in 0..MIXER_LEVEL_TARGET_START {
            let normalized = index as f32 / 38.0;
            assert_eq!(route.target.preview_plain(normalized), index as i32);
            assert_eq!(ModRoute::target_values(index), (index as i32, 0));
        }
        for index in MIXER_LEVEL_TARGET_START..BASE_TARGET_END {
            let (legacy, extended) = ModRoute::target_values(index);
            assert_eq!(legacy, 0);
            assert_eq!(ModRoute::extend_index(extended), index);
        }
        route.extended_target = IntParam::new(
            "Extended destination",
            1,
            IntRange::Linear { min: 0, max: 33 },
        );
        assert_eq!(route.target_index(), MIXER_LEVEL_TARGET_START);
        route.target = IntParam::new("Destination", 25, IntRange::Linear { min: 0, max: 38 });
        assert_eq!(route.target_index(), 25);
    }
}

fn crate_motion_labels()->Arc<dyn Fn(i32)->String + Send + Sync>{Arc::new(|i|surprise_controls::motion::LABELS[i.clamp(0,6)as usize].into())}

#[cfg(test)]
mod spectral_modulation_tests {
    use super::*;
    #[test]
    fn every_spectral_control_accepts_offsets_without_changing_host_values() {
        let controls = FilterControls::default();
        for (kind, mode) in [
            (0, &controls.surprise_mode),
            (1, &controls.thermal_mode),
            (2, &controls.gravity_mode),
            (3, &controls.temporal_mode),
        ] {
            unsafe {
                mode.as_ptr().set_normalized_value(1.);
            }
            let params: Vec<_> = match kind {
                0 => controls.surprise.floats().to_vec(),
                1 => controls.thermal.floats().to_vec(),
                2 => controls.gravity.floats().to_vec(),
                _ => controls.temporal.floats().to_vec(),
            };
            for (i, p) in params.iter().enumerate() {
                unsafe {
                    p.as_ptr().set_normalized_value(0.25);
                }
                let mut offsets = [0.; 36];
                offsets[kind * 9 + i] = 0.5;
                let settings = controls.spectral_settings(
                    controls.spectral_kind().unwrap(),
                    &offsets[kind * 9..kind * 9 + 9],
                );
                let actual = match kind {
                    0 => settings.params.0[i],
                    1 => settings.thermal.unwrap().0[i],
                    2 => settings.gravity.unwrap().0[i],
                    _ => settings.temporal.unwrap().0[i],
                };
                assert!(
                    (actual - p.preview_plain(0.75) as f64).abs() < 1e-5,
                    "kind {kind}, parameter {i}"
                );
                assert!((p.unmodulated_normalized_value() - 0.25).abs() < 1e-6);
            }
            unsafe {
                mode.as_ptr().set_normalized_value(0.);
            }
        }
    }
    #[test]
    fn spectral_routes_keep_legacy_destination_ranges() {
        let route = ModRoute::default();
        assert_eq!(route.target.preview_plain(1.), 38);
        unsafe {
            route
                .spectral_target
                .as_ptr()
                .set_normalized_value(route.spectral_target.preview_normalized(72));
        }
        assert_eq!(route.target_index(), SPECTRAL_END - 1);
    }
}
