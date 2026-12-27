// Format boundary: GPL VST3 bindings are opt-in and must not enter CLAP,
// AU/AUv3, WAM or standalone artifacts. Keep the shared DSP/UI unchanged.
#[cfg(all(feature = "vst3", feature = "clap"))]
compile_error!("Build one format at a time: use --no-default-features --features clap for CLAP");
mod circuit;
mod circuit_params;
mod editor;
mod mod_drag;
mod ultra;
mod ultra_editor_size;
mod ultra_factory;
mod ultra_filters;
pub use ultra_filters::{StereoFilter, FilterConfig};
pub use ultra_modulation::{EnvelopeConfig, LfoConfig, Modulator};
mod ultra_modulation;
mod ultra_params;
mod ultra_preset_ui;
mod ultra_presets;
mod ultra_ui;
pub use ultra_params::UltraControls;
#[cfg(feature = "embedded")]
mod embedded;
#[cfg(feature = "embedded")]
mod embedded_ui;
#[cfg(feature = "embedded")]
pub use embedded::{EmbeddedMode, EmbeddedModulation, EmbeddedUltra};
#[cfg(feature = "embedded")]
pub use embedded_ui::EmbeddedUltraPanel;
#[cfg(feature = "embedded")]
pub use ultra::UltraDisplay as EmbeddedUltraDisplay;
mod firmware_params;
mod firmware_ui;
#[cfg(test)]
mod host_tests;
mod midi;
mod presets;
mod su3;
mod ui;

use ifs_dsp::{ColorEncoding, ColorOrder, Processor, Snapshot, Source};
use nih_plug::prelude::*;
use nih_plug::wrapper::state::ParamValue;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc,
};

const MOTH_MODES: [&str; 3] = ["OFF", "JI", "ET"];
pub(crate) const LAB_CLIP_DEFAULT_OFFSETS: [f32; 3] = [20.0, 45.0, 0.0];
const TRANSFORM_AMOUNTS: [&str; 5] = [
    "icosik_amount",
    "engine_blend",
    "anna_amount",
    "palette21_amount",
    "subhex_amount",
];

#[derive(Enum, Debug, Clone, Copy, PartialEq)]
pub enum InputSource {
    Mid,
    Left,
    Right,
    Side,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Default)]
pub enum SynthesisMode {
    #[default]
    Original,
    #[name = "SU(3)"]
    Su3,
}

#[derive(Params)]
pub struct Controls {
    #[id = "fw_n1_op"]
    pub fw_n1_op: IntParam,
    #[id = "fw_n1_a"]
    pub fw_n1_a: IntParam,
    #[id = "fw_n1_b"]
    pub fw_n1_b: IntParam,
    #[id = "fw_n2_op"]
    pub fw_n2_op: IntParam,
    #[id = "fw_n2_a"]
    pub fw_n2_a: IntParam,
    #[id = "fw_n2_b"]
    pub fw_n2_b: IntParam,
    #[id = "fw_n3_op"]
    pub fw_n3_op: IntParam,
    #[id = "fw_n3_a"]
    pub fw_n3_a: IntParam,
    #[id = "fw_n3_b"]
    pub fw_n3_b: IntParam,
    #[id = "fw_n4_op"]
    pub fw_n4_op: IntParam,
    #[id = "fw_n4_a"]
    pub fw_n4_a: IntParam,
    #[id = "fw_n4_b"]
    pub fw_n4_b: IntParam,
    #[id = "fw_out_l"]
    pub fw_out_l: IntParam,
    #[id = "fw_out_r"]
    pub fw_out_r: IntParam,
    #[id = "fw_feedback"]
    pub fw_feedback: IntParam,
    #[id = "fw_knob_0"]
    pub fw_knob_0: IntParam,
    #[id = "fw_knob_1"]
    pub fw_knob_1: IntParam,
    #[id = "fw_knob_2"]
    pub fw_knob_2: IntParam,
    #[id = "fw_knob_3"]
    pub fw_knob_3: IntParam,
    #[id = "fw_knob_4"]
    pub fw_knob_4: IntParam,
    #[id = "fw_knob_5"]
    pub fw_knob_5: IntParam,
    #[id = "fw_knob_6"]
    pub fw_knob_6: IntParam,
    #[id = "midi_trigger"]
    pub midi_trigger: BoolParam,
    #[id = "voice_limit"]
    pub voice_limit: IntParam,
    #[id = "glissando_ms"]
    pub glissando_ms: FloatParam,
    #[id = "mpe"]
    pub mpe: BoolParam,
    #[id = "bend_range"]
    pub bend_range: FloatParam,
    #[id = "mpe_bend_range"]
    pub mpe_bend_range: FloatParam,
    #[id = "subhex"]
    pub subhex: BoolParam,
    #[id = "dyn_mode"]
    pub dyn_mode: IntParam,
    #[id = "lab_mode"]
    pub lab_mode: IntParam,
    #[id = "lab_clip_enabled"]
    pub lab_clip_enabled: BoolParam,
    #[id = "lab_clip_l"]
    pub lab_clip_l: FloatParam,
    #[id = "lab_clip_a"]
    pub lab_clip_a: FloatParam,
    #[id = "lab_clip_b"]
    pub lab_clip_b: FloatParam,
    #[id = "color_order"]
    pub color_order: IntParam,
    #[id = "palette21"]
    pub palette21: BoolParam,
    #[id = "octave_down"]
    pub octave_down: BoolParam,
    #[id = "transpose"]
    pub transpose: FloatParam,
    #[id = "anna"]
    pub anna: BoolParam,
    #[id = "moth_mode"]
    pub moth_mode: IntParam,
    #[id = "icosik"]
    pub icosik: BoolParam,
    #[id = "icosik_amount"]
    pub icosik_amount: FloatParam,
    #[id = "engine_mode"]
    pub mode: EnumParam<SynthesisMode>,
    #[id = "su3_rate"]
    pub su3_rate: FloatParam,
    #[id = "su3_feedback"]
    pub su3_feedback: FloatParam,
    #[id = "su3_mix"]
    pub su3_mix: FloatParam,
    #[id = "su3_twist"]
    pub su3_twist: FloatParam,
    #[id = "su3_drive"]
    pub su3_drive: FloatParam,
    #[id = "su3_wet"]
    pub su3_wet: FloatParam,
    #[id = "su3_level"]
    pub su3_level: FloatParam,
    #[id = "rate"]
    pub rate: FloatParam,
    #[id = "feedback"]
    pub feedback: FloatParam,
    #[id = "wet"]
    pub wet: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
    #[id = "source"]
    pub source: EnumParam<InputSource>,
    #[id = "cnot"]
    pub cnot: FloatParam,
    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "engine_blend"]
    pub engine_blend: FloatParam,
    #[id = "anna_amount"]
    pub anna_amount: FloatParam,
    #[id = "palette21_amount"]
    pub palette21_amount: FloatParam,
    #[id = "subhex_amount"]
    pub subhex_amount: FloatParam,
    #[id = "transform_knobs"]
    pub transform_knobs: BoolParam,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            fw_n1_op: IntParam::new(
                "FW Node 1 Operation",
                0,
                IntRange::Linear { min: 0, max: 8 },
            )
            .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::OP_LABELS)),
            fw_n1_a: IntParam::new("FW Node 1 A", 0, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_n1_b: IntParam::new("FW Node 1 B", 1, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_n2_op: IntParam::new(
                "FW Node 2 Operation",
                0,
                IntRange::Linear { min: 0, max: 8 },
            )
            .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::OP_LABELS)),
            fw_n2_a: IntParam::new("FW Node 2 A", 1, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_n2_b: IntParam::new("FW Node 2 B", 0, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_n3_op: IntParam::new(
                "FW Node 3 Operation",
                0,
                IntRange::Linear { min: 0, max: 8 },
            )
            .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::OP_LABELS)),
            fw_n3_a: IntParam::new("FW Node 3 A", 0, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_n3_b: IntParam::new("FW Node 3 B", 1, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_n4_op: IntParam::new(
                "FW Node 4 Operation",
                0,
                IntRange::Linear { min: 0, max: 8 },
            )
            .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::OP_LABELS)),
            fw_n4_a: IntParam::new("FW Node 4 A", 1, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_n4_b: IntParam::new("FW Node 4 B", 0, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_out_l: IntParam::new("FW Output L", 0, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_out_r: IntParam::new("FW Output R", 1, IntRange::Linear { min: 0, max: 9 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::SOURCE_LABELS)),
            fw_feedback: IntParam::new("FW Feedback", 0, IntRange::Linear { min: 0, max: 8 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::FEEDBACK_LABELS)),
            fw_knob_0: IntParam::new("FW Knob Rate", 0, IntRange::Linear { min: 0, max: 6 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::KNOB_LABELS)),
            fw_knob_1: IntParam::new("FW Knob Feedback", 1, IntRange::Linear { min: 0, max: 6 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::KNOB_LABELS)),
            fw_knob_2: IntParam::new("FW Knob Color", 2, IntRange::Linear { min: 0, max: 6 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::KNOB_LABELS)),
            fw_knob_3: IntParam::new("FW Knob Twist", 3, IntRange::Linear { min: 0, max: 6 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::KNOB_LABELS)),
            fw_knob_4: IntParam::new("FW Knob Drive", 4, IntRange::Linear { min: 0, max: 6 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::KNOB_LABELS)),
            fw_knob_5: IntParam::new("FW Knob Wet", 5, IntRange::Linear { min: 0, max: 6 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::KNOB_LABELS)),
            fw_knob_6: IntParam::new("FW Knob Output", 6, IntRange::Linear { min: 0, max: 6 })
                .with_value_to_string(firmware_params::labels(&ifs_dsp::firmware::KNOB_LABELS)),
            midi_trigger: BoolParam::new("MIDI triggered circuit", false),
            voice_limit: IntParam::new("Voices", 16, IntRange::Linear { min: 1, max: 16 }),
            glissando_ms: FloatParam::new(
                "Glissando",
                0.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 2000.0,
                },
            )
            .with_step_size(1.0)
            .with_value_to_string(Arc::new(|value| {
                if value == 0.0 {
                    "Off".to_owned()
                } else {
                    format!("{value:.0} ms")
                }
            }))
            .with_string_to_value(Arc::new(|value| {
                let value = value.trim().to_ascii_lowercase();
                if value == "off" {
                    Some(0.0)
                } else {
                    value
                        .trim_end_matches("ms")
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .filter(|value| value.is_finite())
                }
            })),
            mpe: BoolParam::new("MPE", true),
            bend_range: FloatParam::new(
                "Pitch bend range",
                2.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 96.0,
                },
            )
            .with_unit(" st"),
            mpe_bend_range: FloatParam::new(
                "MPE bend range",
                48.0,
                FloatRange::Linear {
                    min: 0.0,
                    max: 96.0,
                },
            )
            .with_unit(" st"),
            subhex: BoolParam::new("Subhex", false),
            dyn_mode: IntParam::new("DYN", 0, IntRange::Linear { min: 0, max: 7 }),
            lab_mode: IntParam::new("LAB", 0, IntRange::Linear { min: 0, max: 11 }),
            lab_clip_enabled: BoolParam::new("Lab Clip", false),
            lab_clip_l: FloatParam::new(
                "Lab Clip L* Offset",
                LAB_CLIP_DEFAULT_OFFSETS[0],
                FloatRange::Linear {
                    min: -100.0,
                    max: 100.0,
                },
            )
            .with_step_size(0.1),
            lab_clip_a: FloatParam::new(
                "Lab Clip a* Offset",
                LAB_CLIP_DEFAULT_OFFSETS[1],
                FloatRange::Linear {
                    min: -128.0,
                    max: 127.0,
                },
            )
            .with_step_size(0.1),
            lab_clip_b: FloatParam::new(
                "Lab Clip b* Offset",
                LAB_CLIP_DEFAULT_OFFSETS[2],
                FloatRange::Linear {
                    min: -128.0,
                    max: 127.0,
                },
            )
            .with_step_size(0.1),
            color_order: IntParam::new("RGB byte order", 0, IntRange::Linear { min: 0, max: 5 })
                .with_value_to_string(firmware_params::labels(&ColorOrder::LABELS)),
            palette21: BoolParam::new("21 Colors", false),
            // Retain the original ID for existing host automation.
            octave_down: BoolParam::new("Octave Down", false).hide_in_generic_ui(),
            transpose: FloatParam::new(
                "Pitch Bend",
                0.0,
                FloatRange::Linear { min: -48.0, max: 48.0 },
            )
            .with_step_size(0.01)
            .with_unit(" st")
            .with_value_to_string(Arc::new(|n| format!("{n:+.2}"))),
            anna: BoolParam::new("8D", false),
            moth_mode: IntParam::new("Moth Dance", 0, IntRange::Linear { min: 0, max: 2 })
                .with_value_to_string(firmware_params::labels(&MOTH_MODES)),
            icosik: BoolParam::new("Icosik color encoding", false),
            icosik_amount: transform_amount("Icosik Amount"),
            mode: EnumParam::new("Synthesis engine", SynthesisMode::Original),
            su3_rate: FloatParam::new(
                "SU(3) Circuit rate",
                160.0,
                FloatRange::Skewed {
                    min: 2.0,
                    max: 2000.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(" Hz"),
            su3_feedback: FloatParam::new(
                "SU(3) State feedback",
                0.42,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            su3_mix: FloatParam::new(
                "SU(3) Mixing",
                0.62,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            su3_twist: FloatParam::new(
                "SU(3) Phase twist",
                0.22,
                FloatRange::Linear {
                    min: -1.0,
                    max: 1.0,
                },
            ),
            su3_drive: FloatParam::new(
                "SU(3) Input influence",
                0.28,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            su3_wet: FloatParam::new(
                "SU(3) Dry / wet",
                1.0,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            su3_level: FloatParam::new(
                "SU(3) Output level",
                0.08,
                FloatRange::Linear {
                    min: 0.0,
                    max: 0.30,
                },
            ),
            rate: FloatParam::new(
                "Circuit rate",
                2.0,
                FloatRange::Skewed {
                    min: 2.0,
                    max: 4000.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_unit(" Hz"),
            feedback: FloatParam::new(
                "B feedback",
                0.65,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            wet: FloatParam::new("Dry / wet", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 }),
            gain: Self::output_level(0.0),
            source: EnumParam::new("Input source", InputSource::Mid),
            cnot: FloatParam::new("CNOT", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 }),
            bypass: BoolParam::new("Bypass", false).make_bypass(),
            engine_blend: transform_amount("SU(3) Engine Blend"),
            anna_amount: transform_amount("8D Amount"),
            palette21_amount: transform_amount("21 Colors Amount"),
            subhex_amount: transform_amount("Subhex Amount"),
            transform_knobs: BoolParam::new("Transform knob controls", false).non_automatable(),
        }
    }
}

fn transform_amount(name: &str) -> FloatParam {
    FloatParam::new(name, 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_unit("%")
        .with_value_to_string(nih_plug::formatters::v2s_f32_percentage(1))
        .with_string_to_value(nih_plug::formatters::s2v_f32_percentage())
}

fn enabled_amount(enabled: bool, amount: f32) -> f32 {
    if enabled && amount.is_finite() {
        amount.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn restore_transform_defaults(state: &mut PluginState, key: impl Fn(&str) -> String) {
    state.params.remove(&key("cnot_toggle_ui"));
    let old = key("octave_down");
    let down = matches!(state.params.get(&old), Some(ParamValue::Bool(true)));
    let pitch = state.params.entry(key("transpose")).or_insert(ParamValue::F32(0.0));
    // Older sessions stored whole semitones under the same automation ID.
    let semitones = match pitch {
        ParamValue::I32(value) => *value as f32,
        ParamValue::F32(value) => *value,
        _ => 0.0,
    };
    *pitch = ParamValue::F32(if down { (semitones - 12.0).max(-48.0) } else { semitones });
    state.params.insert(old, ParamValue::Bool(false));
    for id in TRANSFORM_AMOUNTS {
        state.params.entry(key(id)).or_insert(ParamValue::F32(1.0));
    }
    state
        .params
        .entry(key("transform_knobs"))
        .or_insert(ParamValue::Bool(false));
}

fn restore_fm_source(state: &mut PluginState, prefix: &str, bank: usize) {
    use ultra_params::{FM_INPUTS, FM_SINE, FM_TARGET_START, MODULATION_ROUTE_COUNT};
    let key = format!("{prefix}osc_fm_source_{bank}");
    if state.params.contains_key(&key) {
        return;
    }
    let active = FM_INPUTS[bank - 1].map(|input| {
        matches!(state.params.get(&format!("{prefix}fm_depth_{}", input + 1)),
            Some(ParamValue::F32(depth)) if *depth != 0.)
            || (1..=MODULATION_ROUTE_COUNT).any(|route| {
                matches!(state.params.get(&format!("{prefix}mod_target_{route}")),
                    Some(ParamValue::I32(target)) if *target == (FM_TARGET_START + input) as i32)
            })
    });
    let source = match active {
        [false, false] => FM_SINE,
        [true, false] => 2,
        [false, true] => 3,
        [true, true] => 0,
    };
    state.params.insert(key, ParamValue::I32(source));
}

/// Fill in controls missing from older Ultra host or rack state.
pub fn restore_ultra_transform_defaults(state: &mut PluginState, rack_prefix: &str) {
    for index in 1..=4 {
        if state
            .params
            .contains_key(&format!("{rack_prefix}lfo_retrigger_{index}"))
        {
            state
                .params
                .entry(format!("{rack_prefix}lfo_phase_{index}"))
                .or_insert(ParamValue::F32(0.));
        }
    }

    ultra_presets::restore_spectral_defaults(state, rack_prefix);
    // Missing parameters can retain a previous patch's live values in the host.
    // Seed every design, including inactive ones the player may select later.
    for bank in 1..=2 {
        state.params
            .entry(format!("{rack_prefix}filter_wet_{bank}"))
            .or_insert(ParamValue::F32(1.0));
        state.params
            .entry(format!("{rack_prefix}filter_all_pass_{bank}"))
            .or_insert(ParamValue::Bool(false));
        for key in ["filter_circuit", "filter_audio_feed"] {
            state
                .params
                .entry(format!("{rack_prefix}{key}_{bank}"))
                .or_insert(ParamValue::I32(0));
        }
        state
            .params
            .entry(format!("{rack_prefix}filter_oversample_{bank}"))
            .or_insert(ParamValue::Bool(true));
        for (design, spec) in circuit::DESIGNS.iter().enumerate() {
            for (field, &value) in spec.patches[0].values.iter().enumerate() {
                let key = format!(
                    "{rack_prefix}circuit_value_{}_{}_{bank}",
                    field + 1,
                    design + 1
                );
                state.params.entry(key).or_insert(ParamValue::F32(value));
            }
        }
    }
    for route in 1..=ultra_params::MODULATION_ROUTE_COUNT {
        state.params
            .entry(format!("{rack_prefix}mod_midi_pitch_source_{route}"))
            .or_insert(ParamValue::I32(0));
        state.params
            .entry(format!("{rack_prefix}mod_fm_sine_target_{route}"))
            .or_insert(ParamValue::I32(0));
        state.params
            .entry(format!("{rack_prefix}mod_filter_wet_target_{route}"))
            .or_insert(ParamValue::I32(0));
        state.params
            .entry(format!("{rack_prefix}mod_pitch_bend_target_{route}"))
            .or_insert(ParamValue::I32(0));
        state.params
            .entry(format!("{rack_prefix}mod_ring_rate_target_{route}"))
            .or_insert(ParamValue::I32(0));
        state
            .params
            .entry(format!("{rack_prefix}mod_circuit_target_{route}"))
            .or_insert(ParamValue::I32(0));
    }
    for bank in 1..=3 {
        restore_fm_source(state, rack_prefix, bank);
        state.params.entry(format!("{rack_prefix}osc_fm_amount_{bank}"))
            .or_insert(ParamValue::F32(0.));
        state.params.entry(format!("{rack_prefix}osc_fm_rate_{bank}"))
            .or_insert(ParamValue::F32(ultra_params::FM_RATE_DEFAULT));
        state.params.entry(format!("{rack_prefix}osc_ring_lfo_{bank}"))
            .or_insert(ParamValue::I32(0));
        // An old session used a second oscillator for every ring insert.
        state.params.entry(format!("{rack_prefix}osc_ring_sine_{bank}"))
            .or_insert(ParamValue::Bool(false));
        state.params.entry(format!("{rack_prefix}osc_ring_rate_{bank}"))
            .or_insert(ParamValue::F32(ultra_params::RING_RATE_DEFAULT));
        state
            .params
            .entry(format!("{rack_prefix}osc_audio_feed_{bank}"))
            .or_insert(ParamValue::I32(0));
        restore_transform_defaults(state, |id| format!("{rack_prefix}engine_{id}_{bank}"));
    }
}

impl Controls {
    fn effective_engine_blend(&self) -> f32 {
        enabled_amount(
            self.mode.value() == SynthesisMode::Su3,
            self.engine_blend.value(),
        )
    }

    fn lab_clip_config(&self) -> ifs_dsp::lab_clip::Config {
        ifs_dsp::lab_clip::Config {
            enabled: self.lab_clip_enabled.value(),
            offsets: [self.lab_clip_l.value(), self.lab_clip_a.value(), self.lab_clip_b.value()]
                .map(f64::from),
        }
    }

    fn for_variant() -> Self {
        Self::for_runtime_variant(cfg!(feature = "midi-instrument"))
    }
    fn for_runtime_variant(instrument: bool) -> Self {
        if instrument {
            Self {
                midi_trigger: BoolParam::new("MIDI triggered circuit", true),
                wet: FloatParam::new("Dry / wet", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 }),
                gain: Self::output_level(0.08),
                ..Self::default()
            }
        } else {
            Self::default()
        }
    }
    fn output_level(initial: f32) -> FloatParam {
        FloatParam::new(
            "Output level",
            initial,
            FloatRange::Linear { min: 0.0, max: 0.35 },
        )
    }
    fn icosik_mix(&self) -> f32 {
        enabled_amount(self.icosik.value(), self.icosik_amount.value())
    }

    fn color_encoding(&self) -> ColorEncoding {
        color_blend(self.icosik_mix()).0
    }
    fn input_source(&self) -> Source {
        match self.source.value() {
            InputSource::Mid => Source::Mid,
            InputSource::Left => Source::Left,
            InputSource::Right => Source::Right,
            InputSource::Side => Source::Side,
        }
    }
    fn su3_dsp(&self) -> su3::Params {
        let mut params = su3::Params {
            rate: self.su3_rate.value() as f64,
            feedback: self.su3_feedback.value() as f64,
            mix: self.su3_mix.value() as f64,
            twist: self.su3_twist.value() as f64,
            drive: self.su3_drive.value() as f64,
            wet: self.su3_wet.value() as f64,
            level: self.su3_level.value() as f64,
            source: self.input_source(),
        };
        self.map_su3(&mut params);
        params
    }
    fn visual_rate(&self) -> f32 {
        blend_engines(
            self.rate.value(),
            self.su3_rate.value(),
            self.effective_engine_blend(),
        )
    }
    pub(crate) fn pitch_semitones(&self) -> f32 {
        let legacy = if self.octave_down.value() { 12.0 } else { 0.0 };
        (self.transpose.value() - legacy).max(-48.0)
    }

    pub(crate) fn modulated_pitch(&self, offset: f32) -> f32 {
        (self.pitch_semitones() + offset * 48.0).clamp(-48.0, 48.0)
    }

    pub(crate) fn pitch_scale(&self) -> f64 {
        pitch_ratio(self.pitch_semitones())
    }

    pub(crate) fn pitched_rate(&self, rate: f32, sample_rate: f32) -> f32 {
        self.pitched_rate_with_scale(rate, sample_rate, self.pitch_scale())
    }

    fn pitched_rate_with_scale(&self, rate: f32, sample_rate: f32, scale: f64) -> f32 {
        let maximum = blend_engines(
            4000.0_f32.min(sample_rate / 8.0),
            2000.0,
            self.effective_engine_blend(),
        );
        (rate * scale as f32).min(maximum)
    }
    fn dsp(&self) -> ifs_dsp::Params {
        let mut params = ifs_dsp::Params {
            rate: self.rate.value() as f64,
            feedback: self.feedback.value() as f64,
            wet: self.wet.value() as f64,
            gain: self.gain.value() as f64,
            cnot: true, // The two permanent branch settings are assigned by TrackEngine.
            source: self.input_source(),
        };
        self.map_original(&mut params);
        params
    }
}

// Atomic fields keep the audio callback independent of the editor. The sequence
// counter lets the GUI reject a partial snapshot without making audio wait.
pub(crate) struct DisplayState {
    sequence: AtomicU64,
    values: [AtomicU64; 15],
    mode: AtomicU32,
    color_modes: AtomicU32,
    frames: AtomicU64,
    input: AtomicU32,
    pub sample_rate: AtomicU32,
    pub midi_notes: AtomicU32,
    pub midi_rate: AtomicU32,
    pub midi_min_note: AtomicU32,
    pub midi_max_note: AtomicU32,
    pub effective_output: AtomicU32,
    pub effective_feedback: AtomicU32,
    pub effective_pitch: AtomicU32,
    pub reset_requested: AtomicBool,
    pub open: AtomicBool,
    peak: AtomicU32,
}

impl Default for DisplayState {
    fn default() -> Self {
        Self {
            sequence: AtomicU64::new(0),
            values: std::array::from_fn(|_| AtomicU64::new(0)),
            mode: AtomicU32::new(0),
            color_modes: AtomicU32::new(0),
            frames: AtomicU64::new(0),
            input: AtomicU32::new(0x800000),
            sample_rate: AtomicU32::new(48000),
            midi_notes: AtomicU32::new(0),
            midi_rate: AtomicU32::new(0),
            midi_min_note: AtomicU32::new(0),
            midi_max_note: AtomicU32::new(107),
            effective_output: AtomicU32::new(f32::NAN.to_bits()),
            effective_feedback: AtomicU32::new(f32::NAN.to_bits()),
            effective_pitch: AtomicU32::new(f32::NAN.to_bits()),
            reset_requested: AtomicBool::new(false),
            open: AtomicBool::new(false),
            peak: AtomicU32::new(0),
        }
    }
}

impl DisplayState {
    pub(crate) fn live_pitch(&self) -> Option<f32> {
        let pitch = f32::from_bits(self.effective_pitch.load(Ordering::Relaxed));
        pitch.is_finite().then_some(pitch)
    }

    pub(crate) fn live_feedback(&self) -> Option<f32> {
        let feedback = f32::from_bits(self.effective_feedback.load(Ordering::Relaxed));
        feedback.is_finite().then_some(feedback)
    }

    pub(crate) fn live_output_level(&self) -> Option<f32> {
        let level = f32::from_bits(self.effective_output.load(Ordering::Relaxed));
        level.is_finite().then_some(level)
    }

    fn publish(&self, s: Snapshot) {
        self.publish_mode(s, SynthesisMode::Original);
    }
    fn publish_mode(&self, s: Snapshot, mode: SynthesisMode) {
        self.publish_encoded(s, mode, ColorEncoding::Rgb);
    }
    fn publish_encoded(&self, s: Snapshot, mode: SynthesisMode, encoding: ColorEncoding) {
        self.sequence.fetch_add(1, Ordering::SeqCst);
        for (dst, value) in self.values.iter().zip(
            s.colors
                .into_iter()
                .chain(s.amplitudes)
                .chain([s.concurrence]),
        ) {
            dst.store(value.to_bits(), Ordering::SeqCst);
        }
        self.mode.store(mode as u32, Ordering::SeqCst);
        let color_modes = u32::from(encoding == ColorEncoding::Icosik)
            | (u32::from(s.palette21) << 1);
        self.color_modes.store(color_modes, Ordering::SeqCst);
        self.frames.store(s.frames, Ordering::SeqCst);
        self.input.store(s.input_code, Ordering::SeqCst);
        self.sequence.fetch_add(1, Ordering::SeqCst);
    }

    pub fn read(
        &self,
        previous: &mut Snapshot,
        mode: &mut SynthesisMode,
        encoding: &mut ColorEncoding,
    ) {
        let seq = self.sequence.load(Ordering::SeqCst);
        if seq % 2 == 0 {
            let values: [f64; 15] =
                std::array::from_fn(|i| f64::from_bits(self.values[i].load(Ordering::SeqCst)));
            let new_mode = self.mode.load(Ordering::SeqCst);
            let color_modes = self.color_modes.load(Ordering::SeqCst);
            let frames = self.frames.load(Ordering::SeqCst);
            let input = self.input.load(Ordering::SeqCst);
            if self.sequence.load(Ordering::SeqCst) == seq {
                *mode = if new_mode == 1 {
                    SynthesisMode::Su3
                } else {
                    SynthesisMode::Original
                };
                *encoding = if color_modes & 1 == 1 {
                    ColorEncoding::Icosik
                } else {
                    ColorEncoding::Rgb
                };
                previous.colors.copy_from_slice(&values[..6]);
                previous.palette21 = color_modes & 2 != 0;
                previous.amplitudes.copy_from_slice(&values[6..14]);
                previous.concurrence = values[14];
                previous.frames = frames;
                previous.input_code = input;
            }
        }
        previous.peak = f32::from_bits(self.peak.swap(0, Ordering::Relaxed)) as f64;
    }
}

// Two complete, independent original processors, equivalent to parallel
// duplicate plugin instances. Neither circuit is switched/reset by the blend.
#[derive(Clone)]
struct TrackEngine {
    off: Processor,
    on: Processor,
    cnot_mix: f32,
    cnot_step: f32,
    bypass_mix: f32,
    bypass_step: f32,
}
impl TrackEngine {
    #[cfg(test)]
    fn new(sample_rate: f32) -> Self {
        Self {
            off: Processor::new(sample_rate as f64),
            on: Processor::new(sample_rate as f64),
            cnot_mix: 1.0,
            cnot_step: 1.0 / (sample_rate * 0.010),
            bypass_mix: 0.0,
            bypass_step: 1.0 / (sample_rate * 0.020),
        }
    }
    fn new_with_params(sample_rate: f32, params: &ifs_dsp::Params) -> Self {
        Self {
            off: Processor::new_with_params(
                sample_rate as f64,
                &ifs_dsp::Params { cnot: false, ..*params },
            ),
            on: Processor::new_with_params(
                sample_rate as f64,
                &ifs_dsp::Params { cnot: true, ..*params },
            ),
            cnot_mix: 1.0,
            cnot_step: 1.0 / (sample_rate * 0.010),
            bypass_mix: 0.0,
            bypass_step: 1.0 / (sample_rate * 0.020),
        }
    }

    fn reset(&mut self, mix: f32) {
        self.off.reset();
        self.on.reset();
        self.cnot_mix = mix.clamp(0.0, 1.0);
    }
    fn snapshot(&mut self) -> Snapshot {
        let off = self.off.snapshot();
        let on = self.on.snapshot();
        self.blend_snapshot(off, on)
    }
    fn peek_snapshot(&self) -> Snapshot {
        self.blend_snapshot(self.off.peek_snapshot(), self.on.peek_snapshot())
    }
    fn blend_snapshot(&self, off: Snapshot, on: Snapshot) -> Snapshot {
        // Keep the state plot physically meaningful: display the louder branch.
        let mut result = if self.cnot_mix < 0.5 { off } else { on };
        if !result.palette21 {
            // The continuous display can blend both branches. When quantized,
            // show the louder branch's actual palette colors.
            let t = self.cnot_mix as f64;
            result.colors = std::array::from_fn(|i| off.colors[i] * (1.0 - t) + on.colors[i] * t);
        }
        result
    }
    fn frame(
        &mut self,
        left: f32,
        right: f32,
        params: &ifs_dsp::Params,
        mix: f32,
        bypass: bool,
    ) -> [f32; 2] {
        self.frame_with_amp(left, right, params, mix, bypass, false)
    }

    fn frame_with_amp(
        &mut self,
        left: f32,
        right: f32,
        params: &ifs_dsp::Params,
        mix: f32,
        bypass: bool,
        external_amp: bool,
    ) -> [f32; 2] {
        let dry = [left, right].map(|v| if v.is_finite() { v } else { 0.0 });
        let render = |processor: &mut Processor, cnot| {
            let params = ifs_dsp::Params { cnot, ..*params };
            if external_amp {
                processor.process_sample_unshaped(dry[0], dry[1], &params)
            } else {
                processor.process_sample(dry[0], dry[1], &params)
            }
        };
        let off = render(&mut self.off, false);
        let on = render(&mut self.on, true);
        let target = if mix.is_finite() {
            mix.clamp(0.0, 1.0)
        } else {
            self.cnot_mix
        };
        self.cnot_mix += (target - self.cnot_mix).clamp(-self.cnot_step, self.cnot_step);
        // Linear complementary gains retain the common dry signal and give
        // exact original outputs at both endpoints. No equal-power boost.
        let wet: [f32; 2] =
            std::array::from_fn(|i| off[i] * (1.0 - self.cnot_mix) + on[i] * self.cnot_mix);
        let target = if bypass { 1.0 } else { 0.0 };
        self.bypass_mix += (target - self.bypass_mix).clamp(-self.bypass_step, self.bypass_step);
        std::array::from_fn(|i| wet[i] * (1.0 - self.bypass_mix) + dry[i] * self.bypass_mix)
    }
}

// Host parameters are constant within a sample-accurate process span. The
// audio-rate modulation, MPE expression and circuit histories stay per voice.
struct EngineSettings {
    span: Option<u64>,
    original: ifs_dsp::Params,
    su3: su3::Params,
    cnot: f32,
    engine_blend: f32,
    bypass: bool,
    icosik_mix: f32,
    order: ColorOrder,
    firmware: ifs_dsp::firmware::FirmwareConfig,
    pitch_scale: f64,
    transforms: TransformAmounts,
    dyn_mode: u8,
    lab_mode: u8,
    lab_clip: ifs_dsp::lab_clip::Config,
    moth_mode: u8,
}

#[derive(Clone, Copy)]
struct TransformAmounts {
    subhex: f32,
    anna: f32,
    palette21: f32,
}

impl TransformAmounts {
    fn read(c: &Controls) -> Self {
        Self {
            subhex: enabled_amount(c.subhex.value(), c.subhex_amount.value()),
            anna: enabled_amount(c.anna.value(), c.anna_amount.value()),
            palette21: enabled_amount(c.palette21.value(), c.palette21_amount.value()),
        }
    }
}

impl EngineSettings {
    fn read(c: &Controls, span: Option<u64>) -> Self {
        Self {
            span,
            original: c.dsp(),
            su3: c.su3_dsp(),
            cnot: c.mapped_cnot(),
            engine_blend: c.effective_engine_blend(),
            bypass: c.bypass.value(),
            icosik_mix: c.icosik_mix(),
            order: ColorOrder::from_index(c.color_order.value()),
            firmware: c.firmware(),
            pitch_scale: c.pitch_scale(),
            transforms: TransformAmounts::read(c),
            dyn_mode: c.dyn_mode.value() as u8,
            lab_mode: c.lab_mode.value() as u8,
            lab_clip: c.lab_clip_config(),
            moth_mode: c.moth_mode.value() as u8,
        }
    }

    fn mix_controls(&self) -> (f32, f32) {
        (
            blend_engines(
                self.original.wet as f32,
                self.su3.wet as f32,
                self.engine_blend,
            ),
            blend_engines(
                self.original.gain as f32,
                self.su3.level as f32,
                self.engine_blend,
            ),
        )
    }
}

fn pitch_ratio(semitones: f32) -> f64 {
    (f64::from(semitones) / 12.0).exp2()
}

fn blend_engines(original: f32, su3: f32, blend: f32) -> f32 {
    if blend == 0.0 {
        original
    } else if blend == 1.0 {
        su3
    } else {
        original * (1.0 - blend) + su3 * blend
    }
}

// The blend weight belongs to the active encoding. At zero, RGB becomes
// the active engine so a completed fade can release the other branch.
fn color_blend(icosik_mix: f32) -> (ColorEncoding, f32) {
    if icosik_mix > 0.0 {
        (ColorEncoding::Icosik, icosik_mix)
    } else {
        (ColorEncoding::Rgb, 1.0)
    }
}

fn dominant_engine(engine_blend: f32) -> SynthesisMode {
    if engine_blend >= 0.5 {
        SynthesisMode::Su3
    } else {
        SynthesisMode::Original
    }
}

// Both engines retain their histories during the 20 ms output slew.
#[derive(Clone)]
struct DualEngine {
    // The selected editor can show SU(3) even at a low blend. Keep both
    // applied values rather than choosing the dominant engine for the dial.
    modulated_feedback: Option<[f32; 2]>,
    original: TrackEngine,
    su3: su3::Processor,
    blend: f32,
    step: f32,
    mode: SynthesisMode,
}
impl DualEngine {
    fn set_color_encoding(&mut self, encoding: ColorEncoding) {
        self.original.off.set_color_encoding(encoding);
        self.original.on.set_color_encoding(encoding);
        self.su3.set_color_encoding(encoding);
    }
    fn new(sr: f32, c: &Controls) -> Self {
        let mut engine = Self {
            modulated_feedback: None,
            original: TrackEngine::new_with_params(sr, &c.dsp()),
            su3: su3::Processor::new(sr as f64, c.su3_dsp()),
            blend: 0.0,
            step: 1.0 / (0.020 * sr),
            mode: c.mode.value(),
        };
        engine.reset(c);
        engine.original.bypass_mix = if c.bypass.value() { 1.0 } else { 0.0 };
        engine
    }
    fn reset_color_order(&mut self, order: ColorOrder) {
        self.original.off.reset_color_order(order);
        self.original.on.reset_color_order(order);
        self.su3.reset_color_order(order);
    }
    fn set_palette21_amount(&mut self, amount: f32) {
        self.original.off.set_palette21_amount(amount);
        self.original.on.set_palette21_amount(amount);
        self.su3.set_palette21_amount(amount);
    }
    fn reset_anna_amount(&mut self, amount: f32) {
        self.original.off.reset_anna_amount(amount);
        self.original.on.reset_anna_amount(amount);
        self.su3.reset_anna_amount(amount);
    }
    fn reset_transform_amounts(&mut self, c: &Controls) {
        let amounts = TransformAmounts::read(c);
        self.set_palette21_amount(amounts.palette21);
        self.reset_anna_amount(amounts.anna);
    }
    fn reset_moth_mode(&mut self, mode: u8) {
        self.original.off.reset_moth_mode(mode);
        self.original.on.reset_moth_mode(mode);
        self.su3.reset_moth_mode(mode);
    }
    fn reset_lab_clip(&mut self, config: ifs_dsp::lab_clip::Config) {
        self.original.off.reset_lab_clip(config);
        self.original.on.reset_lab_clip(config);
        self.su3.reset_lab_clip(config);
    }
    fn reset(&mut self, c: &Controls) {
        self.modulated_feedback = None;
        self.original.reset(c.mapped_cnot());
        self.su3.reset(c.su3_dsp());
        self.reset_color_order(ColorOrder::from_index(c.color_order.value()));
        self.reset_transform_amounts(c);
        self.reset_lab_clip(c.lab_clip_config());
        self.reset_moth_mode(c.moth_mode.value() as u8);
        self.blend = c.effective_engine_blend();
        self.mode = dominant_engine(self.blend);
    }
    #[cfg(test)]
    fn frame(&mut self, left: f32, right: f32, c: &Controls) -> [f32; 2] {
        let settings = EngineSettings::read(c, None);
        self.configure(&settings);
        self.frame_with_modulation(left, right, &settings, None, ultra::EngineMod::default())
    }

    fn configure(&mut self, settings: &EngineSettings) {
        let firmware = settings.firmware;
        let order = settings.order;
        self.original.off.set_color_order(order);
        self.original.on.set_color_order(order);
        self.su3.set_color_order(order);
        self.set_palette21_amount(settings.transforms.palette21);
        self.original.off.set_firmware(firmware);
        self.original.on.set_firmware(firmware);
        self.su3.set_firmware(firmware);
        self.original
            .off
            .set_subhex_amount(settings.transforms.subhex);
        self.original
            .on
            .set_subhex_amount(settings.transforms.subhex);
        self.su3.set_subhex_amount(settings.transforms.subhex);
        self.original.off.set_anna_amount(settings.transforms.anna);
        self.original.on.set_anna_amount(settings.transforms.anna);
        self.su3.set_anna_amount(settings.transforms.anna);
        self.original.off.set_dyn_mode(settings.dyn_mode);
        self.original.on.set_dyn_mode(settings.dyn_mode);
        self.su3.set_dyn_mode(settings.dyn_mode);
        self.original.off.set_lab_mode(settings.lab_mode);
        self.original.on.set_lab_mode(settings.lab_mode);
        self.su3.set_lab_mode(settings.lab_mode);
        let lab_clip = settings.lab_clip;
        self.original.off.set_lab_clip(lab_clip);
        self.original.on.set_lab_clip(lab_clip);
        self.su3.set_lab_clip(lab_clip);
        let moth_mode = settings.moth_mode;
        self.original.off.set_moth_mode(moth_mode);
        self.original.on.set_moth_mode(moth_mode);
        self.su3.set_moth_mode(moth_mode);
    }

    fn frame_with_modulation(
        &mut self,
        left: f32,
        right: f32,
        settings: &EngineSettings,
        voice: Option<(f64, f32, f32)>,
        modulation: ultra::EngineMod,
    ) -> [f32; 2] {
        let mut original = settings.original;
        let mut su3 = settings.su3;
        let mut cnot = settings.cnot;
        let mut bypass = settings.bypass;
        if let Some((rate, pressure, timbre)) = voice {
            original.rate = rate;
            su3.rate = rate;
            original.wet = 1.0;
            su3.wet = 1.0;
            original.feedback = (original.feedback + 0.35 * pressure as f64).clamp(0.0, 1.0);
            su3.feedback = (su3.feedback + 0.35 * pressure as f64).clamp(0.0, 1.0);
            cnot = (cnot + timbre - 0.5).clamp(0.0, 1.0);
            su3.mix = (su3.mix + timbre as f64 - 0.5).clamp(0.0, 1.0);
            bypass = false;
        }
        let pitch_scale = modulation.pitch_scale.unwrap_or(settings.pitch_scale);
        self.original.off.set_pitch_scale(pitch_scale);
        self.original.on.set_pitch_scale(pitch_scale);
        self.su3.set_pitch_scale(pitch_scale);
        modulation.apply(&mut original, &mut su3, &mut cnot);
        self.modulated_feedback = (modulation.offsets[1] != 0.0)
            .then_some([original.feedback as f32, su3.feedback as f32]);
        let a = self.original.frame_with_amp(
            left,
            right,
            &original,
            cnot,
            bypass,
            modulation.external_voice_amp,
        );
        if modulation.stepped_pitch {
            self.su3.set_stepped_rate(su3.rate);
        }
        let b = if modulation.external_voice_amp {
            self.su3
                .frame_unshaped_with_fm(left, right, su3, modulation.fm_hz as f64)
        } else {
            self.su3
                .frame_with_fm(left, right, su3, modulation.fm_hz as f64)
        };
        let dry = [left, right].map(|v| if v.is_finite() { v } else { 0.0 });
        let bypass = self.original.bypass_mix;
        let b: [f32; 2] = std::array::from_fn(|i| b[i] * (1.0 - bypass) + dry[i] * bypass);
        self.mode = dominant_engine(settings.engine_blend);
        self.blend += (settings.engine_blend - self.blend).clamp(-self.step, self.step);
        std::array::from_fn(|i| blend_engines(a[i], b[i], self.blend))
    }
    fn snapshot(&mut self) -> Snapshot {
        if self.mode == SynthesisMode::Su3 {
            self.su3.snapshot()
        } else {
            self.original.snapshot()
        }
    }
    fn peek_snapshot(&self) -> Snapshot {
        if self.mode == SynthesisMode::Su3 {
            self.su3.snapshot()
        } else {
            self.original.peek_snapshot()
        }
    }
}

// A partial mix runs both color recurrences. At either endpoint only the
// selected encoding runs. The second engine is a fixed-size copy of its history.
struct ColorEngine {
    configured_span: Option<u64>,
    modulation: ultra::EngineMod,
    active: DualEngine,
    previous: Option<DualEngine>,
    encoding: ColorEncoding,
    blend: f32,
    step: f32,
    sample_rate: f32,
}
impl ColorEngine {
    fn modulated_feedback(&self, mode: SynthesisMode) -> Option<f32> {
        self.active.modulated_feedback.map(|values| match mode {
            SynthesisMode::Original => values[0],
            SynthesisMode::Su3 => values[1],
        })
    }

    fn modulated_free_output(&self) -> Option<f32> {
        (self.modulation.offsets[6] != 0.0).then(|| self.output_level())
    }

    fn output_level(&self) -> f32 {
        match self.active.mode {
            SynthesisMode::Original => self.active.original.off.output_level(),
            SynthesisMode::Su3 => self.active.su3.output_level(),
        }
    }

    fn new(sr: f32, c: &Controls) -> Self {
        let mut engine = Self {
            active: DualEngine::new(sr, c),
            configured_span: None,
            modulation: Default::default(),
            previous: None,
            encoding: ColorEncoding::Rgb,
            blend: 1.0,
            step: 1.0 / (0.020 * sr),
            sample_rate: sr,
        };
        engine.reset_encoding(c);
        engine
    }

    fn reset_encoding(&mut self, c: &Controls) {
        (self.encoding, self.blend) = color_blend(c.icosik_mix());
        self.active.set_color_encoding(self.encoding);
        self.previous = None;
    }

    fn reset(&mut self, c: &Controls) {
        self.configured_span = None;
        self.reset_encoding(c);
        self.active.reset(c);
        self.active.original.bypass_mix = if c.bypass.value() { 1.0 } else { 0.0 };
    }
    fn frame(&mut self, left: f32, right: f32, c: &Controls) -> [f32; 2] {
        self.frame_prepared(left, right, &EngineSettings::read(c, None), None)
    }
    fn reset_voice(&mut self, c: &Controls, rate: f64) {
        self.configured_span = None;
        self.active.modulated_feedback = None;
        self.active.blend = c.effective_engine_blend();
        self.active.mode = dominant_engine(self.active.blend);
        let original = ifs_dsp::Params {
            rate,
            wet: 1.0,
            ..c.dsp()
        };
        self.active.original = TrackEngine::new_with_params(self.sample_rate, &original);
        self.active.original.cnot_mix = c.mapped_cnot();
        self.active.original.bypass_mix = 0.0;
        self.active.su3 = su3::Processor::new(
            self.sample_rate as f64,
            su3::Params {
                rate,
                wet: 1.0,
                ..c.su3_dsp()
            },
        );
        self.reset_encoding(c);
        self.active
            .reset_color_order(ColorOrder::from_index(c.color_order.value()));
        self.active.reset_transform_amounts(c);
        self.active.reset_lab_clip(c.lab_clip_config());
        self.active.reset_moth_mode(c.moth_mode.value() as u8);
    }
    fn frame_prepared(
        &mut self,
        left: f32,
        right: f32,
        settings: &EngineSettings,
        voice: Option<(f64, f32, f32)>,
    ) -> [f32; 2] {
        let (encoding, target) = color_blend(settings.icosik_mix);
        if encoding != self.encoding {
            // A fast reversal during the fade reuses the still-running other
            // encoding, preserving both states and complementary gain weights.
            if let Some(previous) = self.previous.as_mut() {
                std::mem::swap(&mut self.active, previous);
                self.blend = 1.0 - self.blend;
            } else {
                self.previous = Some(self.active.clone());
                self.active.set_color_encoding(encoding);
                self.blend = 0.0;
            }
            self.encoding = encoding;
        } else if target < 1.0 && self.previous.is_none() {
            // Moving down from full ICOSIK or starting from a saved partial mix.
            let mut rgb = self.active.clone();
            rgb.set_color_encoding(ColorEncoding::Rgb);
            self.previous = Some(rgb);
        }
        if settings.span.is_none() || settings.span != self.configured_span {
            self.active.configure(settings);
            if let Some(previous) = &mut self.previous {
                previous.configure(settings);
            }
            self.configured_span = settings.span;
        }
        let active = self
            .active
            .frame_with_modulation(left, right, settings, voice, self.modulation);
        if let Some(previous) = self.previous.as_mut() {
            let old = previous.frame_with_modulation(left, right, settings, voice, self.modulation);
            self.blend += (target - self.blend).clamp(-self.step, self.step);
            let result =
                std::array::from_fn(|i| old[i] * (1.0 - self.blend) + active[i] * self.blend);
            if self.blend == 1.0 {
                self.previous = None;
            }
            result
        } else {
            active
        }
    }
    fn snapshot(&mut self) -> Snapshot {
        self.active.snapshot()
    }
    fn peek_snapshot(&self) -> Snapshot {
        self.active.peek_snapshot()
    }
}

pub struct InterferenceFeedback {
    controls: Arc<Controls>,
    display: Arc<DisplayState>,
    engine: ColorEngine,
    midi: midi::MidiEngine,
    midi_mix: f32,
    sample_rate: f32,
}

impl Default for InterferenceFeedback {
    fn default() -> Self {
        let controls = Arc::new(Controls::for_variant());
        let mut engine = ColorEngine::new(48000.0, &controls);
        let display = Arc::new(DisplayState::default());
        display.publish(engine.snapshot());
        Self {
            controls: controls.clone(),
            display,
            engine,
            midi: midi::MidiEngine::new(48000.0, &controls),
            midi_mix: if controls.midi_trigger.value() {
                1.0
            } else {
                0.0
            },
            sample_rate: 48000.0,
        }
    }
}

impl Plugin for InterferenceFeedback {
    const NAME: &'static str = if cfg!(feature = "midi-instrument") {
        "Color Distortion Original (midi)"
    } else {
        "Color Distortion Original (audio)"
    };
    const VENDOR: &'static str = "Mirror Prismals";
    const URL: &'static str = "https://github.com/Mirror-Prismals/Color-Distortion-Original";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = if cfg!(feature = "midi-instrument") {
        &[
            AudioIOLayout {
                main_input_channels: None,
                main_output_channels: NonZeroU32::new(2),
                aux_input_ports: &[new_nonzero_u32(2)],
                names: PortNames {
                    aux_inputs: &["External audio"],
                    ..PortNames::const_default()
                },
                ..AudioIOLayout::const_default()
            },
            AudioIOLayout {
                main_input_channels: None,
                main_output_channels: NonZeroU32::new(2),
                ..AudioIOLayout::const_default()
            },
            AudioIOLayout {
                main_input_channels: NonZeroU32::new(2),
                main_output_channels: NonZeroU32::new(2),
                ..AudioIOLayout::const_default()
            },
            AudioIOLayout {
                main_input_channels: NonZeroU32::new(1),
                main_output_channels: NonZeroU32::new(1),
                ..AudioIOLayout::const_default()
            },
        ]
    } else {
        &[
            AudioIOLayout {
                main_input_channels: NonZeroU32::new(2),
                main_output_channels: NonZeroU32::new(2),
                ..AudioIOLayout::const_default()
            },
            AudioIOLayout {
                main_input_channels: NonZeroU32::new(1),
                main_output_channels: NonZeroU32::new(1),
                ..AudioIOLayout::const_default()
            },
        ]
    };
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn filter_state(state: &mut PluginState) {
        restore_transform_defaults(state, str::to_owned);
        state
            .params
            .entry("voice_limit".into())
            .or_insert(ParamValue::I32(16));
        // Old sessions always select the original engine, even if loaded into
        // an instance that was previously in SU(3) mode.
        state
            .params
            .entry("engine_mode".into())
            .or_insert(ParamValue::I32(0));
        state
            .params
            .entry("icosik".into())
            .or_insert(ParamValue::Bool(false));
        state
            .params
            .entry("midi_trigger".into())
            .or_insert(ParamValue::Bool(false));
        state
            .params
            .entry("subhex".into())
            .or_insert(ParamValue::Bool(false));
        state
            .params
            .entry("dyn_mode".into())
            .or_insert(ParamValue::I32(0));
        state
            .params
            .entry("lab_mode".into())
            .or_insert(ParamValue::I32(0));
        for (id, value) in firmware_params::DEFAULTS {
            state
                .params
                .entry(id.into())
                .or_insert(ParamValue::I32(value));
        }
        // Keep the stable parameter ID, including old 0/1 automation lanes.
        // NIH-plug serializes booleans and floats differently in saved presets.
        if let Some(ParamValue::Bool(value)) = state.params.get("cnot") {
            let mix = if *value { 1.0 } else { 0.0 };
            state.params.insert("cnot".into(), ParamValue::F32(mix));
        }
    }
    fn params(&self) -> Arc<dyn Params> {
        self.controls.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(editor::TrackEditor::new(
            self.controls.clone(),
            self.display.clone(),
            cfg!(feature = "midi-instrument"),
        )))
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        config: &BufferConfig,
        _: &mut impl InitContext<Self>,
    ) -> bool {
        if !config.sample_rate.is_finite() || config.sample_rate < 8000.0 {
            return false;
        }
        self.engine = ColorEngine::new(config.sample_rate, &self.controls);
        self.midi = midi::MidiEngine::new(config.sample_rate, &self.controls);
        self.sample_rate = config.sample_rate;
        self.midi_mix = if self.controls.midi_trigger.value() {
            1.0
        } else {
            0.0
        };
        self.engine.active.original.bypass_mix = if self.controls.bypass.value() {
            1.0
        } else {
            0.0
        };
        self.display
            .sample_rate
            .store(config.sample_rate as u32, Ordering::Relaxed);
        self.display.publish_encoded(
            self.engine.snapshot(),
            self.engine.active.mode,
            self.engine.encoding,
        );
        true
    }
    fn reset(&mut self) {
        self.midi.reset(&self.controls);
        self.midi_mix = if self.controls.midi_trigger.value() {
            1.0
        } else {
            0.0
        };
        self.engine.reset(&self.controls);
        self.engine.active.original.bypass_mix = if self.controls.bypass.value() {
            1.0
        } else {
            0.0
        };
        self.display.reset_requested.store(false, Ordering::Relaxed);
        self.display.peak.store(0, Ordering::Relaxed);
        self.display.publish_encoded(
            self.engine.snapshot(),
            self.engine.active.mode,
            self.engine.encoding,
        );
    }
    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if self.display.reset_requested.swap(false, Ordering::Relaxed) {
            self.engine.reset(&self.controls);
            self.midi.reset(&self.controls);
        }
        let mut peak = 0.0_f32;
        let mut next_event = context.next_event();
        let sidechain = aux.inputs.first_mut().map(|input| input.as_slice());
        for (frame, mut samples) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() as usize > frame {
                    break;
                }
                self.midi.handle(event, &self.controls);
                next_event = context.next_event();
            }
            let left = sidechain
                .as_ref()
                .and_then(|s| s.first())
                .and_then(|s| s.get(frame))
                .copied()
                .unwrap_or_else(|| *samples.get_mut(0).unwrap());
            let right = sidechain
                .as_ref()
                .and_then(|s| s.get(1))
                .and_then(|s| s.get(frame))
                .copied()
                .unwrap_or_else(|| samples.get_mut(1).map(|s| *s).unwrap_or(left));
            let free = self.engine.frame(left, right, &self.controls);
            let target = if self.controls.midi_trigger.value() {
                1.0
            } else {
                0.0
            };
            self.midi_mix += (target - self.midi_mix).clamp(
                -1.0 / (0.020 * self.sample_rate),
                1.0 / (0.020 * self.sample_rate),
            );
            let output = if self.midi_mix == 0.0 {
                free
            } else {
                let gated = self.midi.frame(left, right, &self.controls);
                std::array::from_fn(|i| free[i] * (1.0 - self.midi_mix) + gated[i] * self.midi_mix)
            };
            if samples.len() == 1 {
                let mono = (output[0] + output[1]) * 0.5;
                *samples.get_mut(0).unwrap() = mono;
                peak = peak.max(mono.abs());
            } else {
                *samples.get_mut(0).unwrap() = output[0];
                *samples.get_mut(1).unwrap() = output[1];
                peak = peak.max(output[0].abs()).max(output[1].abs());
            }
        }
        if self.display.open.load(Ordering::Relaxed) {
            let snapshot = if self.controls.midi_trigger.value() {
                self.midi
                    .snapshot()
                    .unwrap_or_else(|| self.engine.snapshot())
            } else {
                self.engine.snapshot()
            };
            self.display
                .publish_encoded(snapshot, self.engine.active.mode, self.engine.encoding);
            let (low, high) = self.midi.keyboard_range(&self.controls);
            self.display
                .midi_min_note
                .store(low as u32, Ordering::Relaxed);
            self.display
                .midi_max_note
                .store(high as u32, Ordering::Relaxed);
            self.display
                .midi_notes
                .store(self.midi.active_notes() as u32, Ordering::Relaxed);
            self.display.midi_rate.store(
                (self.midi.latest_rate(&self.controls).unwrap_or(0.0)).to_bits(),
                Ordering::Relaxed,
            );
            self.display
                .peak
                .fetch_max(peak.to_bits(), Ordering::Relaxed);
        }
        // This circuit can generate indefinitely even with a silent input.
        ProcessStatus::KeepAlive
    }
}

#[cfg(feature = "vst3")]
impl Vst3Plugin for InterferenceFeedback {
    const VST3_CLASS_ID: [u8; 16] = if cfg!(feature = "midi-instrument") {
        *b"MiraColorMidi001"
    } else {
        *b"MiraColorDist001"
    };
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = if cfg!(feature = "midi-instrument") {
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth]
    } else {
        &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion]
    };
}

#[cfg(feature = "vst3")]
nih_export_vst3!(ultra::ColorDistortionUltra);

/// A silent native preview of the actual plugin editor, for visual inspection.
/// The plugin itself receives audio exclusively from its host track.
pub fn preview_editor() {
    use baseview::{Size, WindowOpenOptions, WindowScalePolicy};
    let plugin = ultra::ColorDistortionUltra::default();
    let controls = plugin.controls.clone();
    let display = plugin.display.clone();
    egui_baseview::EguiWindow::open_blocking(
        WindowOpenOptions {
            title: "Color Distortion Original — Editor Preview".into(),
            size: Size::new(1440.0, 980.0),
            scale: WindowScalePolicy::SystemScaleFactor,
        },
        Default::default(),
        editor::UltraUiState::default(),
        |_, _, _| {},
        move |ctx, _, state| editor::draw_ultra(ctx, state, &controls, &display, None),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icosik_mix_blends_both_encodings_from_the_first_sample() {
        for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
            let mut c = Controls {
                mode: EnumParam::new("Engine", mode),
                icosik: BoolParam::new("Icosik", true),
                icosik_amount: FloatParam::new(
                    "Amount",
                    0.25,
                    FloatRange::Linear { min: 0., max: 1. },
                ),
                gain: Controls::output_level(0.2),
                ..Controls::default()
            };
            let mut engine = ColorEngine::new(48000., &c);
            let mut rgb = DualEngine::new(48000., &c);
            let mut ico = rgb.clone();
            ico.set_color_encoding(ColorEncoding::Icosik);
            for i in 0..2000 {
                let input = (i as f32 * 0.03).sin() * 0.7;
                let a = rgb.frame(input, -input, &c);
                let b = ico.frame(input, -input, &c);
                assert_eq!(engine.frame(input, -input, &c), std::array::from_fn(|k| {
                    a[k] * 0.75 + b[k] * 0.25
                }));
            }
            c.icosik_amount = transform_amount("Amount");
            for _ in 0..1000 {
                let a = rgb.frame(0.2, -0.1, &c);
                let b = ico.frame(0.2, -0.1, &c);
                let output = engine.frame(0.2, -0.1, &c);
                assert_eq!(output, std::array::from_fn(|k| blend_engines(a[k], b[k], engine.blend)));
            }
            assert!(engine.previous.is_none());
        }
    }

    #[test]
    fn encoding_switches_crossfade_real_engines_and_keep_their_histories() {
        for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
            let mut c = Controls {
                mode: EnumParam::new("Synthesis engine", mode),
                gain: FloatParam::new(
                    "Output",
                    0.2,
                    FloatRange::Linear {
                        min: 0.0,
                        max: 0.35,
                    },
                ),
                rate: FloatParam::new(
                    "Rate",
                    220.0,
                    FloatRange::Linear {
                        min: 2.0,
                        max: 4000.0,
                    },
                ),
                ..Controls::default()
            };
            let mut engine = ColorEngine::new(48000.0, &c);
            let mut rgb = DualEngine::new(48000.0, &c);
            for i in 0..2000 {
                let input = (i as f32 * 0.03).sin() * 0.7;
                assert_eq!(
                    engine.frame(input, -input * 0.3, &c),
                    rgb.frame(input, -input * 0.3, &c)
                );
            }
            let mut ico = rgb.clone();
            ico.set_color_encoding(ColorEncoding::Icosik);
            c.icosik = BoolParam::new("Icosik color encoding", true);
            for i in 0..1200 {
                let input = (i as f32 * 0.047).cos() * 0.5;
                let a = rgb.frame(input, 0.1, &c);
                let b = ico.frame(input, 0.1, &c);
                let out = engine.frame(input, 0.1, &c);
                let t = engine.blend;
                let expected = if engine.previous.is_some() {
                    std::array::from_fn(|k| a[k] * (1.0 - t) + b[k] * t)
                } else {
                    b
                };
                assert_eq!(out, expected);
                assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 0.98));
            }
            assert_eq!(engine.active.original.on.snapshot().frames, 3200);
            assert_eq!(engine.active.su3.snapshot().frames, 3200);
            assert!(engine.previous.is_none());
            // Reverse partway through the next transition: swap states, not reset.
            c.icosik = BoolParam::new("Icosik color encoding", false);
            for _ in 0..137 {
                engine.frame(0.2, -0.1, &c);
            }
            let old_weight = engine.blend;
            let mut back_to_ico = engine.previous.as_ref().unwrap().clone();
            let mut back_to_rgb = engine.active.clone();
            c.icosik = BoolParam::new("Icosik color encoding", true);
            let ico_audio = back_to_ico.frame(0.2, -0.1, &c);
            let rgb_audio = back_to_rgb.frame(0.2, -0.1, &c);
            let out = engine.frame(0.2, -0.1, &c);
            let t = (1.0 - old_weight + engine.step).min(1.0);
            assert_eq!(engine.blend, t);
            assert_eq!(
                out,
                std::array::from_fn(|k| rgb_audio[k] * (1.0 - t) + ico_audio[k] * t)
            );
            engine.reset(&c);
            assert_eq!(engine.encoding, ColorEncoding::Icosik);
            assert!(engine.previous.is_none());
            assert_eq!(engine.active.original.on.snapshot().frames, 0);
            assert_eq!(engine.active.su3.snapshot().frames, 0);
            let mut fresh = ColorEngine::new(48000.0, &c);
            for _ in 0..2000 {
                assert_eq!(engine.frame(0.1, -0.2, &c), fresh.frame(0.1, -0.2, &c));
            }
            c.bypass = BoolParam::new("Bypass", true);
            for _ in 0..1100 {
                engine.frame(0.7, -0.2, &c);
            }
            assert_eq!(engine.frame(0.7, -0.2, &c), [0.7, -0.2]);
        }
    }

    #[test]
    fn dual_engine_original_is_bit_exact_and_switching_preserves_histories() {
        let mut c = Controls {
            gain: FloatParam::new(
                "Output level",
                0.2,
                FloatRange::Linear {
                    min: 0.0,
                    max: 0.35,
                },
            ),
            su3_level: FloatParam::new(
                "SU(3) Output",
                0.08,
                FloatRange::Linear { min: 0.0, max: 0.3 },
            ),
            ..Controls::default()
        };
        let mut dual = DualEngine::new(48000.0, &c);
        let mut reference = TrackEngine::new_with_params(48000.0, &c.dsp());
        reference.reset(c.cnot.value());
        let mut previous_blend = 0.0_f32;
        for i in 0..12000 {
            let mode = if (3000..7000).contains(&i) {
                SynthesisMode::Su3
            } else {
                SynthesisMode::Original
            };
            c.mode = EnumParam::new("Synthesis engine", mode);
            let l = (i as f32 * 0.031).sin() * 0.7;
            let r = (i as f32 * 0.017).cos() * 0.3;
            let original = reference.frame(l, r, &c.dsp(), c.cnot.value(), false);
            let output = dual.frame(l, r, &c);
            assert!((dual.blend - previous_blend).abs() <= dual.step + 1e-7);
            if dual.blend == 0.0 {
                assert_eq!(output, original);
            }
            assert!(output.iter().all(|v| v.is_finite() && v.abs() <= 0.98));
            previous_blend = dual.blend;
        }
        assert_eq!(dual.original.on.snapshot().frames, 12000);
        assert_eq!(dual.su3.snapshot().frames, 12000);
        assert_eq!(dual.snapshot().amplitudes, reference.snapshot().amplitudes);
        c.mode = EnumParam::new("Synthesis engine", SynthesisMode::Su3);
        c.bypass = BoolParam::new("Bypass", true);
        for _ in 0..1200 {
            dual.frame(0.7, -0.2, &c);
        }
        assert_eq!(dual.frame(0.7, -0.2, &c), [0.7, -0.2]);
        dual.reset(&c);
        assert_eq!(dual.su3.snapshot().frames, 0);
        assert_eq!(dual.original.on.snapshot().frames, 0);
    }

    #[test]
    fn su3_blend_mixes_both_warm_engines_at_the_requested_amount() {
        let mut controls = Controls {
            mode: EnumParam::new("Synthesis engine", SynthesisMode::Su3),
            gain: Controls::output_level(0.2),
            ..Controls::default()
        };
        let mut engines = [0.0, 0.4, 1.0].map(|amount| {
            controls.engine_blend = FloatParam::new(
                "Engine blend",
                amount,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            );
            let settings = EngineSettings::read(&controls, None);
            let mut engine = DualEngine::new(48000.0, &controls);
            engine.configure(&settings);
            (engine, settings)
        });
        let mut differ = false;
        for i in 0..300 {
            let input = (i as f32 * 0.08).sin() * 0.6;
            let [original, mixed, su3] = engines.each_mut().map(|(engine, settings)| {
                engine.frame_with_modulation(
                    input,
                    -input * 0.3,
                    settings,
                    None,
                    ultra::EngineMod::default(),
                )
            });
            differ |= original != su3;
            let amount = 0.4;
            assert_eq!(
                mixed,
                std::array::from_fn(|i| original[i] * (1.0 - amount) + su3[i] * amount)
            );
        }
        assert!(differ);
        for (mut engine, _) in engines {
            assert_eq!(engine.original.on.snapshot().frames, 300);
            assert_eq!(engine.su3.snapshot().frames, 300);
        }
    }

    #[test]
    fn old_sessions_select_original_and_both_parameter_banks_have_unique_ids() {
        let mut state = PluginState {
            version: "0.3.1".into(),
            params: Default::default(),
            fields: Default::default(),
        };
        InterferenceFeedback::filter_state(&mut state);
        assert!(matches!(state.params["engine_mode"], ParamValue::I32(0)));
        assert!(matches!(state.params["icosik"], ParamValue::Bool(false)));
        assert!(matches!(state.params["icosik_amount"], ParamValue::F32(1.0)));
        for (id, default) in firmware_params::DEFAULTS {
            assert!(matches!(state.params[id], ParamValue::I32(value) if value == default));
        }
        state.params.insert("fw_out_l".into(), ParamValue::I32(8));
        InterferenceFeedback::filter_state(&mut state);
        assert!(matches!(state.params["fw_out_l"], ParamValue::I32(8)));
        state
            .params
            .insert("engine_mode".into(), ParamValue::I32(1));
        InterferenceFeedback::filter_state(&mut state);
        assert!(matches!(state.params["engine_mode"], ParamValue::I32(1)));
        state.params.insert("icosik".into(), ParamValue::Bool(true));
        InterferenceFeedback::filter_state(&mut state);
        assert!(matches!(state.params["icosik"], ParamValue::Bool(true)));
        let c = Controls::default();
        let map = c.param_map();
        let ids: std::collections::HashSet<_> = map.iter().map(|(id, _, _)| id).collect();
        assert_eq!(ids.len(), map.len());
        assert_eq!(c.mode.value(), SynthesisMode::Original);
        assert!(!c.icosik.value());
        assert_eq!(c.su3_level.value(), 0.08);
    }

    #[test]
    fn cnot_endpoints_and_blends_match_two_original_instances() {
        for rate in [44100.0, 48000.0, 96000.0] {
            for mix in [0.0, 0.2, 0.5, 0.8, 1.0] {
                let mut track = TrackEngine::new(rate);
                track.reset(mix);
                let mut off = Processor::new(rate as f64);
                let mut on = Processor::new(rate as f64);
                for i in 0..12000 {
                    let params = ifs_dsp::Params {
                        rate: 2.0 + (i % 3998) as f64,
                        feedback: (i % 1000) as f64 / 999.0,
                        wet: if i < 6000 { 1.0 } else { 0.35 },
                        gain: 0.35,
                        source: Source::Side,
                        ..Default::default()
                    };
                    let l = (i as f32 * 0.071).sin() * 0.8;
                    let r = (i as f32 * 0.013).cos() * 0.7;
                    let a = off.process_sample(
                        l,
                        r,
                        &ifs_dsp::Params {
                            cnot: false,
                            ..params
                        },
                    );
                    let b = on.process_sample(
                        l,
                        r,
                        &ifs_dsp::Params {
                            cnot: true,
                            ..params
                        },
                    );
                    let expected = std::array::from_fn(|k| a[k] * (1.0 - mix) + b[k] * mix);
                    assert_eq!(track.frame(l, r, &params, mix, false), expected);
                }
            }
        }
    }

    #[test]
    fn cnot_automation_keeps_both_histories_running_and_reaches_endpoints() {
        let mut track = TrackEngine::new(48000.0);
        let mut off = Processor::new(48000.0);
        let mut on = Processor::new(48000.0);
        let params = ifs_dsp::Params::default();
        let mut prior = 1.0_f32;
        for i in 0..24000 {
            let target = if i % 6000 < 3000 { 0.0 } else { 1.0 };
            let a = off.process_sample(
                0.2,
                -0.1,
                &ifs_dsp::Params {
                    cnot: false,
                    ..params
                },
            );
            let b = on.process_sample(0.2, -0.1, &params);
            let output = track.frame(0.2, -0.1, &params, target, false);
            let t = track.cnot_mix;
            assert!((t - prior).abs() <= 1.0 / 480.0 + 1e-6);
            assert_eq!(output, std::array::from_fn(|k| a[k] * (1.0 - t) + b[k] * t));
            if i % 3000 > 500 {
                assert_eq!(t, target);
            }
            prior = t;
        }
        assert_eq!(track.off.snapshot().frames, 24000);
        assert_eq!(track.on.snapshot().frames, 24000);
        track.reset(0.25);
        assert_eq!(track.off.snapshot().frames, 0);
        assert_eq!(track.on.snapshot().frames, 0);
        assert_eq!(track.cnot_mix, 0.25);
    }

    #[test]
    fn fresh_instance_is_muted_with_minimum_rate_and_cnot_toggle_on() {
        let controls = Controls::default();
        assert_eq!(controls.rate.value(), 2.0);
        assert_eq!(controls.gain.value(), 0.0);
        assert_eq!(controls.cnot.value(), 1.0);
        assert!(!controls.transform_knobs.value());
        for sample_rate in [44100.0, 48000.0, 96000.0] {
            let mut engine = TrackEngine::new_with_params(sample_rate, &controls.dsp());
            for i in 0..8192 {
                let input = (i as f32 * 0.07).sin();
                assert_eq!(
                    engine.frame(input, -input, &controls.dsp(), controls.cnot.value(), false),
                    [0.0; 2]
                );
            }
        }
    }

    #[test]
    fn cnot_boolean_presets_migrate_to_exact_crossfade_endpoints() {
        for (old, expected) in [(false, 0.0), (true, 1.0)] {
            let mut state = PluginState {
                version: "0.1.0".into(),
                params: [("cnot".into(), ParamValue::Bool(old))]
                    .into_iter()
                    .collect(),
                fields: Default::default(),
            };
            InterferenceFeedback::filter_state(&mut state);
            assert!(matches!(state.params["cnot"],ParamValue::F32(v) if v==expected));
            state.params.insert("cnot".into(), ParamValue::F32(0.37));
            InterferenceFeedback::filter_state(&mut state);
            assert!(matches!(state.params["cnot"],ParamValue::F32(v) if v==0.37));
        }
    }

    #[test]
    fn track_processing_matches_original_engine_at_host_rates() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let mut track = TrackEngine::new(rate);
            let mut reference = Processor::new(rate as f64);
            let params = ifs_dsp::Params::default();
            for i in 0..8192 {
                let left = (i as f32 * 0.031).sin() * 0.5;
                let right = (i as f32 * 0.017).cos() * 0.3;
                assert_eq!(
                    track.frame(left, right, &params, 1.0, false),
                    reference.process_sample(left, right, &params)
                );
            }
        }
    }

    #[test]
    fn bypass_reaches_unity_and_preserves_stereo() {
        let mut track = TrackEngine::new(48000.0);
        for _ in 0..1100 {
            track.frame(0.7, -0.2, &ifs_dsp::Params::default(), 1.0, true);
        }
        assert_eq!(
            track.frame(0.7, -0.2, &ifs_dsp::Params::default(), 1.0, true),
            [0.7, -0.2]
        );
        assert!(track.snapshot().frames > 1000);
    }

    #[test]
    fn silence_keeps_generator_alive_and_reset_is_deterministic() {
        let mut track = TrackEngine::new(48000.0);
        let p = ifs_dsp::Params {
            wet: 1.0,
            feedback: 1.0,
            ..Default::default()
        };
        let first: Vec<_> = (0..4096)
            .map(|_| track.frame(0.0, 0.0, &p, 1.0, false))
            .collect();
        assert!(first.iter().flatten().any(|x| x.abs() > 0.001));
        // A fresh instance models host activation/session reload.
        let mut fresh = TrackEngine::new(48000.0);
        let replay: Vec<_> = (0..4096)
            .map(|_| fresh.frame(0.0, 0.0, &p, 1.0, false))
            .collect();
        assert_eq!(first, replay);
    }

    #[test]
    fn visualization_round_trip_and_peak_consumption() {
        let display = DisplayState::default();
        let mut processor = Processor::new(48000.0);
        processor.process_sample(0.1, -0.5, &ifs_dsp::Params::default());
        let expected = processor.snapshot();
        display.publish(expected);
        display.peak.store((0.42_f32).to_bits(), Ordering::Relaxed);
        let mut read = Processor::new(48000.0).snapshot();
        display.read(
            &mut read,
            &mut SynthesisMode::Original,
            &mut ColorEncoding::Rgb,
        );
        assert_eq!(read.amplitudes, expected.amplitudes);
        assert_eq!(read.colors, expected.colors);
        assert_eq!(read.frames, expected.frames);
        assert_eq!(read.peak, 0.42_f32 as f64);
        display.read(
            &mut read,
            &mut SynthesisMode::Original,
            &mut ColorEncoding::Rgb,
        );
        assert_eq!(read.peak, 0.0);
    }
}

#[cfg(feature = "clap")]
impl ClapPlugin for ultra::ColorDistortionUltra {
    const CLAP_ID: &'static str = if cfg!(feature = "midi-instrument") {
        "net.prismals.color-distortion-ultra.midi"
    } else {
        "net.prismals.color-distortion-ultra.audio"
    };
    const CLAP_DESCRIPTION: Option<&'static str> = None;
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = Some("https://prismals.net");
    const CLAP_FEATURES: &'static [ClapFeature] = if cfg!(feature = "midi-instrument") {
        &[ClapFeature::Instrument, ClapFeature::Synthesizer]
    } else {
        &[ClapFeature::AudioEffect, ClapFeature::Distortion]
    };
}
#[cfg(feature = "clap")]
nih_export_clap!(ultra::ColorDistortionUltra);

#[cfg(feature="rack-preview")]
pub use ultra_ui::rack_preview::Rack;
