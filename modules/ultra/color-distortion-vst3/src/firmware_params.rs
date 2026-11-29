//! Stable host parameters for the editable internal colour circuit.
use crate::Controls;
use ifs_dsp::firmware::{FirmwareConfig, Node};
use nih_plug::prelude::*;
use std::sync::Arc;
pub fn labels(values: &'static [&'static str]) -> Arc<dyn Fn(i32) -> String + Send + Sync> {
    Arc::new(move |value| values[value.clamp(0, values.len() as i32 - 1) as usize].to_string())
}

pub const DEFAULTS: [(&str, i32); 22] = [
    ("fw_n1_op", 0),
    ("fw_n1_a", 0),
    ("fw_n1_b", 1),
    ("fw_n2_op", 0),
    ("fw_n2_a", 1),
    ("fw_n2_b", 0),
    ("fw_n3_op", 0),
    ("fw_n3_a", 0),
    ("fw_n3_b", 1),
    ("fw_n4_op", 0),
    ("fw_n4_a", 1),
    ("fw_n4_b", 0),
    ("fw_out_l", 0),
    ("fw_out_r", 1),
    ("fw_feedback", 0),
    ("fw_knob_0", 0),
    ("fw_knob_1", 1),
    ("fw_knob_2", 2),
    ("fw_knob_3", 3),
    ("fw_knob_4", 4),
    ("fw_knob_5", 5),
    ("fw_knob_6", 6),
];

impl Controls {
    pub(crate) fn firmware_parameters(&self) -> [&IntParam; 22] {
        [
            &self.fw_n1_op,
            &self.fw_n1_a,
            &self.fw_n1_b,
            &self.fw_n2_op,
            &self.fw_n2_a,
            &self.fw_n2_b,
            &self.fw_n3_op,
            &self.fw_n3_a,
            &self.fw_n3_b,
            &self.fw_n4_op,
            &self.fw_n4_a,
            &self.fw_n4_b,
            &self.fw_out_l,
            &self.fw_out_r,
            &self.fw_feedback,
            &self.fw_knob_0,
            &self.fw_knob_1,
            &self.fw_knob_2,
            &self.fw_knob_3,
            &self.fw_knob_4,
            &self.fw_knob_5,
            &self.fw_knob_6,
        ]
    }
    pub(crate) fn firmware(&self) -> FirmwareConfig {
        let p = self.firmware_parameters().map(|p| p.value() as u8);
        FirmwareConfig {
            nodes: std::array::from_fn(|n| Node {
                op: p[3 * n],
                a: p[3 * n + 1],
                b: p[3 * n + 2],
            }),
            outputs: [p[12], p[13]],
            feedback: p[14],
            knobs: std::array::from_fn(|n| p[15 + n]),
        }
        .validated()
    }
    pub(crate) fn apply_firmware(&self, setter: &ParamSetter, config: FirmwareConfig) {
        let config = config.validated();
        let values: [u8; 22] = std::array::from_fn(|n| match n {
            0..=11 => {
                let node = config.nodes[n / 3];
                match n % 3 {
                    0 => node.op,
                    1 => node.a,
                    _ => node.b,
                }
            }
            12..=13 => config.outputs[n - 12],
            14 => config.feedback,
            _ => config.knobs[n - 15],
        });
        for (parameter, value) in self.firmware_parameters().into_iter().zip(values) {
            setter.begin_set_parameter(parameter);
            setter.set_parameter(parameter, i32::from(value));
            setter.end_set_parameter(parameter);
        }
    }
    fn knob_mapping(&self) -> [u8; 7] {
        [
            &self.fw_knob_0,
            &self.fw_knob_1,
            &self.fw_knob_2,
            &self.fw_knob_3,
            &self.fw_knob_4,
            &self.fw_knob_5,
            &self.fw_knob_6,
        ]
        .map(|p| p.value() as u8)
    }
    fn remap(&self, physical: impl FnOnce() -> [f64; 7]) -> Option<[f64; 7]> {
        let knobs = self.knob_mapping();
        if knobs == [0, 1, 2, 3, 4, 5, 6] {
            None
        } else {
            Some(
                FirmwareConfig {
                    knobs,
                    ..FirmwareConfig::default()
                }
                .map_normalized(physical()),
            )
        }
    }
    fn original_physical(&self) -> [f64; 7] {
        [
            rate_unit(self.rate.value() as f64, 4000.0),
            self.feedback.value() as f64,
            self.cnot.value() as f64,
            (self.su3_twist.value() as f64 + 1.0) * 0.5,
            self.su3_drive.value() as f64,
            self.wet.value() as f64,
            self.gain.value() as f64 / 0.35,
        ]
    }
    pub(crate) fn mapped_cnot(&self) -> f32 {
        self.remap(|| self.original_physical())
            .map_or_else(|| self.cnot.value(), |p| p[2] as f32)
    }
    pub(crate) fn map_original(&self, params: &mut ifs_dsp::Params) {
        if let Some(p) = self.remap(|| self.original_physical()) {
            params.rate = unit_rate(p[0], 4000.0);
            params.feedback = p[1];
            params.wet = p[5];
            params.gain = p[6] * 0.35;
        }
    }
    pub(crate) fn map_su3(&self, params: &mut crate::su3::Params) {
        if let Some(p) = self.remap(|| {
            [
                rate_unit(params.rate, 2000.0),
                params.feedback,
                params.mix,
                (params.twist + 1.0) * 0.5,
                params.drive,
                params.wet,
                params.level / 0.30,
            ]
        }) {
            params.rate = unit_rate(p[0], 2000.0);
            params.feedback = p[1];
            params.mix = p[2];
            params.twist = p[3] * 2.0 - 1.0;
            params.drive = p[4];
            params.wet = p[5];
            params.level = p[6] * 0.30;
        }
    }
}
fn rate_unit(rate: f64, maximum: f64) -> f64 {
    (rate.clamp(2.0, maximum) / 2.0).ln() / (maximum / 2.0).ln()
}
fn unit_rate(value: f64, maximum: f64) -> f64 {
    2.0 * (maximum / 2.0).powf(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firmware_defaults_and_identity_mapping_preserve_exact_values() {
        let c = Controls::default();
        assert_eq!(c.firmware(), FirmwareConfig::default());
        assert!(!c.firmware().is_bent());
        assert!(c.remap(|| panic!("identity mapping must not normalize knobs")).is_none());
        assert_eq!(c.dsp().rate, c.rate.value() as f64);
        assert_eq!(c.dsp().gain, c.gain.value() as f64);
        assert_eq!(c.su3_dsp().rate, c.su3_rate.value() as f64);
        assert_eq!(c.su3_dsp().level, c.su3_level.value() as f64);
    }
    #[test]
    fn host_firmware_values_are_named_and_ordinary_controls_do_not_mark_bent() {
        let c = Controls {
            gain: FloatParam::new("Output", 0.2, FloatRange::Linear { min: 0., max: 0.35 }),
            feedback: FloatParam::new("Feedback", 0.7, FloatRange::Linear { min: 0., max: 1. }),
            ..Controls::default()
        };
        assert!(!c.firmware().is_bent());
        assert_eq!(
            c.fw_n1_op
                .normalized_value_to_string(c.fw_n1_op.preview_normalized(8), false),
            "Icosik fold"
        );
        assert_eq!(
            c.fw_out_l
                .normalized_value_to_string(c.fw_out_l.preview_normalized(6), false),
            "Module 1"
        );
        assert_eq!(
            c.fw_feedback
                .normalized_value_to_string(c.fw_feedback.preview_normalized(4), false),
            "Out R"
        );
        assert_eq!(
            c.fw_knob_0
                .normalized_value_to_string(c.fw_knob_0.preview_normalized(5), false),
            "Dry/wet"
        );
        let edited = Controls {
            fw_n4_op: IntParam::new("Operation", 1, IntRange::Linear { min: 0, max: 8 }),
            ..c
        };
        assert!(
            edited.firmware().is_bent(),
            "unused edited module still marks custom firmware"
        );
    }
    #[test]
    fn remapped_output_knob_controls_rate_and_rate_controls_output() {
        let c = Controls {
            fw_knob_0: IntParam::new("Map", 6, IntRange::Linear { min: 0, max: 6 }),
            fw_knob_6: IntParam::new("Map", 0, IntRange::Linear { min: 0, max: 6 }),
            ..Controls::default()
        };
        assert!(c.firmware().is_bent());
        assert_eq!(c.dsp().rate, 2.0);
        assert_eq!(c.dsp().gain, 0.0);
        let p = c.su3_dsp();
        assert!((p.rate - unit_rate(c.su3_level.value() as f64 / 0.30, 2000.0)).abs() < 1e-10);
        assert!((p.level - rate_unit(c.su3_rate.value() as f64, 2000.0) * 0.30).abs() < 1e-10);
    }
}
