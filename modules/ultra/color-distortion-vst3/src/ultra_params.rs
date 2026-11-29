//! Independent host-automatable Ultra parameters. Original banks remain intact.
use crate::Controls;
use nih_plug::prelude::*;
use std::sync::Arc;

pub const SOURCE_LABELS: [&str; 35] = [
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
];
pub const HEAD_SOURCE_START: usize = 11;
pub const HEAD_RGB_SOURCE_START: usize = 17;
pub const LOCAL_SOURCE_COUNT: usize = SOURCE_LABELS.len() - 1;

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
        _ => None,
    }
}
pub const FILTER_TARGET_START: usize = 25;
pub const FM_TARGET_START: usize = 33;
pub const MIXER_LEVEL_TARGET_START: usize = 39;
pub const BEND_RANGE_TARGET_START: usize = 42;
pub const ENVELOPE_TARGET_START: usize = 48;
pub const LFO_TARGET_START: usize = 64;
pub const MODULATION_ROUTE_COUNT: usize = 16;

pub const TARGET_LABELS: [&str; 72] = [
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
    #[id = "osc_ring_bypass"]
    pub ring_bypass: BoolParam,
    #[id = "osc_ring_amount"]
    pub ring_amount: FloatParam,
    #[id = "osc_ring_source"]
    pub ring_source: IntParam,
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
            route: IntParam::new("Filter input", 0, IntRange::Linear { min: 0, max: 2 })
                .with_value_to_string(crate::firmware_params::labels(&[
                    "Direct", "Filter A", "Filter B",
                ])),
            ring_bypass: BoolParam::new("Bypass ring modulation", false),
            ring_amount: linear("Ring modulation", 0., 0., 1.)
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
    pub(crate) fn ring_source_index(&self, lane: usize) -> usize {
        Self::RING_SOURCES[lane][self.ring_source.value().clamp(0, 1) as usize]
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
    #[id = "lfo_sync"]
    pub sync: BoolParam,
    #[id = "lfo_beats"]
    pub beats: FloatParam,
}
impl Default for LfoControls {
    fn default() -> Self {
        Self {
            hz: logarithmic("Rate", 1., 0.01, 40.).with_unit(" Hz"),
            shape: IntParam::new("Shape", 0, IntRange::Linear { min: 0, max: 4 })
                .with_value_to_string(crate::firmware_params::labels(&[
                    "Sine",
                    "Triangle",
                    "Saw",
                    "Square",
                    "Sample and hold",
                ])),
            retrigger: BoolParam::new("MIDI retrigger", false),
            sync: BoolParam::new("Tempo sync", false),
            beats: logarithmic("Beats per cycle", 1., 0.0625, 32.),
        }
    }
}
#[derive(Params)]
pub struct FilterControls {
    #[id = "filter_enabled"]
    pub enabled: BoolParam,
    #[id = "filter_kind"]
    pub kind: IntParam,
    #[id = "filter_comb"]
    pub comb: BoolParam,
    #[id = "filter_cutoff"]
    pub cutoff: FloatParam,
    #[id = "filter_resonance"]
    pub resonance: FloatParam,
}
impl Default for FilterControls {
    fn default() -> Self {
        Self {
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
            cutoff: logarithmic("Cutoff", 12000., 20., 20000.).with_unit(" Hz"),
            resonance: linear("Resonance", 0., 0., 1.),
        }
    }
}
impl FilterControls {
    pub const COMB_MODE: u8 = 4;

    pub fn mode(&self) -> u8 {
        if self.comb.value() {
            Self::COMB_MODE
        } else {
            self.kind.value().clamp(0, 3) as u8
        }
    }
}
#[derive(Params)]
pub struct ModRoute {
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
                    max: (TARGET_LABELS.len() - MIXER_LEVEL_TARGET_START) as i32,
                },
            )
            .with_value_to_string(Arc::new(|value| {
                TARGET_LABELS[Self::extend_index(value)].to_string()
            })),
            amount: linear("Depth", 0., -1., 1.),
        }
    }
}
impl ModRoute {
    pub fn is_empty(&self) -> bool {
        self.source.value() == 0
            && self.extended_source.value() == 0
            && self.target.value() == 0
            && self.extended_target.value() == 0
            && self.amount.value() == 0.
    }

    pub fn source_index(&self) -> usize {
        let legacy = self.source.value().clamp(0, 10) as usize;
        if legacy != 0 { legacy } else {
            let extended = self.extended_source.value().clamp(0, 24) as usize;
            if extended == 0 { 0 } else { 10 + extended }
        }
    }

    pub(crate) fn source_values(index: usize) -> (i32, i32) {
        if index <= 10 { (index as i32, 0) } else { (0, (index.min(34) - 10) as i32) }
    }

    fn extend_index(value: i32) -> usize {
        let value = value.clamp(0, (TARGET_LABELS.len() - MIXER_LEVEL_TARGET_START) as i32);
        if value == 0 {
            0
        } else {
            MIXER_LEVEL_TARGET_START - 1 + value as usize
        }
    }

    pub fn target_index(&self) -> usize {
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
        if index < MIXER_LEVEL_TARGET_START {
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
    pub fn rack_targets(&self) -> Vec<(u32, String)> {
        let mut targets: Vec<_> = TARGET_LABELS.iter().enumerate().skip(1)
            .map(|(id, label)| (id as u32, (*label).to_owned())).collect();
        targets.extend((0..3).map(|lane| (
            mirror_rack_modulation::FM_INPUT_BASE + lane,
            format!("Oscillator {} Audio FM", ['A', 'B', 'C'][lane as usize]),
        )));
        targets
    }
    pub(crate) fn for_profile(
        instrument: bool,
        host_bypass: bool,
        first_oscillator_output: Option<f32>,
    ) -> Self {
        let bypass = BoolParam::new("Bypass Ultra", false);
        Self {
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
    fn comb_preserves_all_legacy_filter_automation_values() {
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
        for index in MIXER_LEVEL_TARGET_START..TARGET_LABELS.len() {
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
