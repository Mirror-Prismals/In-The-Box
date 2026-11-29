//! Relative CIE Lab/D50 offsets with the prototype's overflow-dependent blend.

use crate::{color_encoding::readout_byte, lab_color::LINEAR, PCM_SCALE};

const D50: [f64; 3] = [0.96422, 1.0, 0.82521];
const CIE_E: f64 = 216.0 / 24389.0;
const LAB_ORIGIN: f64 = 16.0 / 116.0;
const LAB_SLOPE: f64 = 7.787;

// python-colormath's sRGB matrices and its Bradford adaptation at 2°.
const RGB_TO_XYZ: [[f64; 3]; 3] = [
    [0.412424, 0.357579, 0.180464],
    [0.212656, 0.715158, 0.0721856],
    [0.0193324, 0.119193, 0.950444],
];
const XYZ_TO_RGB: [[f64; 3]; 3] = [
    [3.24071, -1.53726, -0.498571],
    [-0.969258, 1.87599, 0.0415557],
    [0.0556352, -0.203996, 1.05707],
];
const D65_TO_D50: [[f64; 3]; 3] = [
    [
        1.0478112436606313,
        0.022886602481693052,
        -0.05012697596852885,
    ],
    [
        0.029542398290574905,
        0.9904844034904394,
        -0.017049095628961564,
    ],
    [
        -0.009234489723309477,
        0.015043616793498749,
        0.7521316354746059,
    ],
];
const D50_TO_D65: [[f64; 3]; 3] = [
    [
        0.9555766150331049,
        -0.02303934471607876,
        0.06316363224980127,
    ],
    [
        -0.02828954424355495,
        1.0099416173711144,
        0.02100765499619034,
    ],
    [
        0.012298165717207276,
        -0.02048302523244943,
        1.329909826449757,
    ],
];

fn multiply(matrix: &[[f64; 3]; 3], [x, y, z]: [f64; 3]) -> [f64; 3] {
    matrix.map(|[a, b, c]| a * x + b * y + c * z)
}

fn rgb_to_lab(bytes: [u8; 3]) -> [f64; 3] {
    let linear = bytes.map(|value| LINEAR[usize::from(value)]);
    let xyz = multiply(&D65_TO_D50, multiply(&RGB_TO_XYZ, linear));
    let [x, y, z] = std::array::from_fn(|i| {
        let value = xyz[i] / D50[i];
        if value > CIE_E {
            value.powf(1.0 / 3.0)
        } else {
            LAB_SLOPE * value + LAB_ORIGIN
        }
    });
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// Encoded sRGB in byte units. Keep over-range values for the opacity rule.
fn lab_to_raw_rgb([l, a, b]: [f64; 3]) -> [f64; 3] {
    let y = (l + 16.0) / 116.0;
    let axes = [a / 500.0 + y, y, y - b / 200.0];
    let xyz = std::array::from_fn(|i| {
        let value = axes[i];
        let cube = value.powi(3);
        D50[i]
            * if cube > CIE_E {
                cube
            } else {
                (value - LAB_ORIGIN) / LAB_SLOPE
            }
    });
    multiply(&XYZ_TO_RGB, multiply(&D50_TO_D65, xyz)).map(|value| {
        let value = value.max(0.0);
        let encoded = if value <= 0.0031308 {
            12.92 * value
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        };
        encoded * 255.0
    })
}

fn clip(raw_rgb: [f64; 3]) -> ([u8; 3], f64) {
    let alpha = if raw_rgb.iter().any(|&value| value > 255.0) {
        f64::from((raw_rgb[0] as u32) & 0x0f) / 15.0
    } else {
        1.0
    };
    (raw_rgb.map(|value| value as u8), alpha)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub offsets: [f64; 3],
}

impl Config {
    fn sanitized(self) -> Self {
        Self {
            offsets: self
                .offsets
                .map(|offset| if offset.is_finite() { offset } else { 0.0 }),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct CachedHead {
    source: [u8; 3],
    colors: [f64; 3],
    pcm: f64,
    alpha: f64,
}

impl CachedHead {
    fn new(source: [u8; 3], [dl, da, db]: [f64; 3]) -> Self {
        let [l, a, b] = rgb_to_lab(source);
        let lab = [
            (l + dl).clamp(0.0, 100.0),
            (a + da).clamp(-128.0, 127.0),
            (b + db).clamp(-128.0, 127.0),
        ];
        let (bytes, alpha) = clip(lab_to_raw_rgb(lab));
        let packed = u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]]);
        Self {
            source,
            colors: bytes.map(|byte| f64::from(byte) / 255.0),
            pcm: (f64::from(packed) - PCM_SCALE) / PCM_SCALE,
            alpha,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Output {
    config: Config,
    mix: f64,
    heads: [Option<CachedHead>; 2],
    last_colors: Option<[f64; 6]>,
}

impl Output {
    #[inline]
    pub fn is_idle(&self) -> bool {
        !self.config.enabled && self.mix == 0.0
    }
    /// Update controls using a 20 ms transition for the enable switch.
    pub fn configure(&mut self, config: Config) {
        if config == self.config {
            return;
        }
        let config = config.sanitized();
        if config.offsets != self.config.offsets {
            self.heads = [None; 2];
            self.last_colors = None;
        }
        self.config = config;
    }

    /// Reset processing history, keeping the current controls.
    pub fn reset(&mut self) {
        self.reset_with_config(self.config);
    }

    /// Recall controls immediately, with an empty cache and display history.
    pub fn reset_with_config(&mut self, config: Config) {
        *self = Self {
            config: config.sanitized(),
            mix: f64::from(config.enabled),
            ..Self::default()
        };
    }

    /// Return the latest processed color frame when available.
    pub fn colors(&self, ordinary: [f64; 6]) -> [f64; 6] {
        self.last_colors.unwrap_or(ordinary)
    }

    pub fn process(
        &mut self,
        mut colors: [f64; 6],
        mut samples: [f64; 2],
        sample_rate: f64,
    ) -> ([f64; 6], [f64; 2]) {
        let delta = f64::from(self.config.enabled) - self.mix;
        if delta != 0.0 {
            let sample_rate = if sample_rate.is_finite() && sample_rate > 0.0 {
                sample_rate
            } else {
                48000.0
            };
            let step = 1.0 / (0.020 * sample_rate);
            self.mix += delta.clamp(-step, step);
        }
        if self.mix == 0.0 || self.config.offsets == [0.0; 3] {
            self.last_colors = None;
            return (colors, samples);
        }

        for ((head, sample), cache) in colors
            .chunks_exact_mut(3)
            .zip(&mut samples)
            .zip(&mut self.heads)
        {
            let source = [head[0], head[1], head[2]].map(readout_byte);
            let wet = match *cache {
                Some(cached) if cached.source == source => cached,
                _ => {
                    let updated = CachedHead::new(source, self.config.offsets);
                    *cache = Some(updated);
                    updated
                }
            };
            let alpha = self.mix * wet.alpha;
            if alpha == 0.0 {
                continue;
            }
            if alpha == 1.0 {
                head.copy_from_slice(&wet.colors);
                *sample = wet.pcm;
            } else {
                let dry = 1.0 - alpha;
                for (component, transformed) in head.iter_mut().zip(wet.colors) {
                    *component = dry * *component + alpha * transformed;
                }
                *sample = dry * *sample + alpha * wet.pcm;
            }
        }
        self.last_colors = Some(colors);
        (colors, samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(offsets: [f64; 3]) -> Config {
        Config {
            enabled: true,
            offsets,
        }
    }

    fn normalized<const N: usize>(bytes: [u8; N]) -> [f64; N] {
        bytes.map(|byte| f64::from(byte) / 255.0)
    }

    fn packed(bytes: [u8; 3]) -> f64 {
        let [r, g, b] = bytes.map(f64::from);
        (r * 65536.0 + g * 256.0 + b - PCM_SCALE) / PCM_SCALE
    }

    #[test]
    fn colormath_d50_uses_the_linear_dark_inverse_and_clips_after_conversion() {
        for (lab, bytes, nibble) in [
            ([0.0, 0.0, 0.0], [0, 0, 0], 15),
            ([3.0, 4.0, -5.0], [15, 8, 20], 15),
            ([50.0, 80.0, -60.0], [204, 16, 224], 15),
            ([100.0, 0.0, 0.0], [255, 254, 254], 15),
            ([60.0, 127.0, -128.0], [247, 0, 255], 7),
            ([50.0, 127.0, 127.0], [255, 0, 0], 7),
        ] {
            assert_eq!(clip(lab_to_raw_rgb(lab)), (bytes, f64::from(nibble) / 15.0));
        }
    }

    #[test]
    fn overflow_uses_the_unclipped_red_in_all_three_cases() {
        assert_eq!(clip([280.99, 22.2, 111.5]), ([255, 22, 111], 8.0 / 15.0));
        assert_eq!(clip([34.99, 256.0, 111.5]), ([34, 255, 111], 2.0 / 15.0));
        assert_eq!(clip([255.0, 22.2, 256.99]), ([255, 22, 255], 1.0));
        assert_eq!(clip([31.99, 255.0, 111.5]), ([31, 255, 111], 1.0));
    }

    #[test]
    fn off_and_zero_offsets_preserve_continuous_input_bits() {
        let input = [-0.0, 0.31, 0.128, 0.49215, 0.888, 0.99];
        let audio = [-0.0, 0.778119];
        let fallback = [0.25; 6];
        let mut output = Output::default();
        for config in [Config::default(), config([0.0; 3])] {
            output.reset_with_config(config);
            assert_eq!(output.colors(fallback), fallback);
            let (colors, samples) = output.process(input, audio, 48_000.0);
            assert_eq!(colors.map(f64::to_bits), input.map(f64::to_bits));
            assert_eq!(samples.map(f64::to_bits), audio.map(f64::to_bits));
            assert_eq!(output.colors(fallback), fallback);
        }
    }

    #[test]
    fn relative_offsets_apply_independently_and_recall_refreshes_the_head_cache() {
        let input = normalized([26, 81, 169, 185, 120, 53]);
        let audio = [0.123, -0.456];
        let cfg = config([12.0, 16.0, -9.0]);
        let expected = (
            normalized([97, 100, 218, 241, 138, 101]),
            [packed([97, 100, 218]), packed([241, 138, 101])],
        );
        let mut output = Output::default();
        output.reset_with_config(cfg);
        assert_eq!(output.process(input, audio, 48_000.0), expected);
        assert_eq!(output.process(input, audio, 48_000.0), expected);
        assert_eq!(output.colors(input), expected.0);
        output.configure(config([50.0, 0.0, 0.0]));
        assert_ne!(output.process(input, audio, 48_000.0), expected);
        output.reset_with_config(cfg);
        assert_eq!(output.colors(input), input);
        assert_eq!(output.process(input, audio, 48_000.0), expected);
    }

    #[test]
    fn one_head_can_clip_to_zero_alpha_while_the_other_is_fully_wet() {
        let input = normalized([64, 24, 197, 197, 24, 64]);
        let mut output = Output::default();
        output.reset_with_config(config([20.0, -10.0, -60.0]));
        let (colors, samples) = output.process(input, [-0.0, 0.123], 48_000.0);
        assert_eq!(colors, normalized([64, 24, 197, 223, 110, 215]));
        assert_eq!(samples[0].to_bits(), (-0.0f64).to_bits());
        assert_eq!(samples[1], packed([223, 110, 215]));
    }

    #[test]
    fn clipping_blends_packed_pcm_and_display_with_the_same_fraction() {
        let mut output = Output::default();
        output.reset_with_config(config([60.0, 127.0, -128.0]));
        let alpha = 7.0 / 15.0;
        let (colors, samples) = output.process([0.0; 6], [0.123, -0.321], 48_000.0);
        let expected_colors = normalized([247, 0, 255, 247, 0, 255]).map(|c| alpha * c);
        let wet = packed([247, 0, 255]);
        assert_eq!(colors, expected_colors);
        assert_eq!(
            samples,
            [0.123, -0.321].map(|dry| (1.0 - alpha) * dry + alpha * wet)
        );
    }

    #[test]
    fn enable_fades_and_reset_applies_the_selected_state_immediately() {
        let mut output = Output::default();
        let input = [0.0; 6];
        let audio = [0.0; 2];
        let cfg = config([3.0, 4.0, -5.0]);
        let wet = packed([15, 8, 20]);
        output.configure(cfg);
        let sample_rate = 200.0;
        for factor in [0.25, 0.5, 0.75, 1.0] {
            assert_eq!(
                output.process(input, audio, sample_rate).1,
                [wet * factor; 2]
            );
        }
        output.configure(Config {
            enabled: false,
            ..cfg
        });
        for factor in [0.75, 0.5, 0.25] {
            assert_eq!(
                output.process(input, audio, sample_rate).1,
                [wet * factor; 2]
            );
        }
        assert_eq!(output.process(input, audio, sample_rate), (input, audio));
        output.configure(cfg);
        output.reset();
        assert_eq!(output.process(input, audio, sample_rate).1, [wet; 2]);
    }
}
