//! Four captured color frames per oscillator cycle, with one shared clock
//! for both stereo heads. The upstream oscillator continues at device rate.

use crate::{color_encoding::readout_byte, PCM_SCALE};

#[derive(Clone, Copy, Debug)]
struct Frame {
    colors: [f64; 6],
    audio: [f64; 2],
}

impl Frame {
    fn from_bytes(bytes: [u8; 6]) -> Self {
        Self {
            colors: bytes.map(|byte| f64::from(byte) / 255.0),
            audio: std::array::from_fn(|head| {
                let start = head * 3;
                let packed =
                    u32::from_be_bytes([0, bytes[start], bytes[start + 1], bytes[start + 2]]);
                (f64::from(packed) - PCM_SCALE) / PCM_SCALE
            }),
        }
    }

    fn blend(self, next: Self, mix: f64) -> Self {
        if mix == 0.0 {
            return self;
        }
        if mix == 1.0 {
            return next;
        }
        let dry = 1.0 - mix;
        Self {
            colors: std::array::from_fn(|i| self.colors[i] * dry + next.colors[i] * mix),
            audio: std::array::from_fn(|i| self.audio[i] * dry + next.audio[i] * mix),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MothOutput {
    mode: u8,
    phase: f64,
    mix: f64,
    et_mix: f64,
    captured: Option<[Frame; 3]>,
    last_colors: Option<[f64; 6]>,
}

impl MothOutput {
    #[inline]
    pub fn is_idle(&self) -> bool {
        self.mode == 0 && self.mix == 0.0
    }
    /// Select Off (0), JI (1) or ET (2). Live edits retain the running phase.
    pub fn set_mode(&mut self, mode: u8) {
        let mode = valid_mode(mode);
        if self.mix == 0.0 {
            self.et_mix = f64::from(mode == 2);
        }
        self.mode = mode;
    }

    /// Recall a mode immediately, starting with a fresh source capture.
    pub fn reset_mode(&mut self, mode: u8) {
        let mode = valid_mode(mode);
        *self = Self {
            mode,
            mix: f64::from(mode != 0),
            et_mix: f64::from(mode == 2),
            ..Self::default()
        };
    }

    pub fn reset(&mut self) {
        self.reset_mode(self.mode);
    }

    /// Return the colors from the most recent rendered frame when available.
    pub fn colors(&self, ordinary: [f64; 6]) -> [f64; 6] {
        self.last_colors.unwrap_or(ordinary)
    }

    pub fn process(
        &mut self,
        colors: [f64; 6],
        audio: [f64; 2],
        circuit_rate: f64,
        sample_rate: f64,
    ) -> ([f64; 6], [f64; 2]) {
        if self.is_idle() {
            return (colors, audio);
        }
        let sample_rate = if sample_rate.is_finite() && sample_rate > 0.0 {
            sample_rate
        } else {
            48000.0
        };
        let fade_step = 1.0 / (0.020 * sample_rate);
        self.mix = approach(self.mix, f64::from(self.mode != 0), fade_step);
        if self.mode != 0 {
            self.et_mix = approach(self.et_mix, f64::from(self.mode == 2), fade_step);
        }
        if self.mix == 0.0 {
            self.phase = 0.0;
            self.captured = None;
            self.last_colors = None;
            return (colors, audio);
        }

        let frames = self.captured.get_or_insert_with(|| {
            let source = colors.map(readout_byte);
            let red = [255, source[1], source[2], 255, source[4], source[5]];
            let inverted = red.map(|byte| 255 - byte);
            [source, red, inverted].map(Frame::from_bytes)
        });
        let phase = (self.phase * 4.0) as usize;
        let wet_frame = if phase == 3 {
            frames[1].blend(frames[0], self.et_mix)
        } else {
            frames[phase]
        };
        let output = Frame { colors, audio }.blend(wet_frame, self.mix);
        self.last_colors = Some(output.colors);

        if circuit_rate.is_finite() && circuit_rate > 0.0 {
            // The oscillator's supported rates leave at least four frames
            // per cycle. Retain that bound for callers with out-of-range input.
            self.phase += (circuit_rate / sample_rate).min(0.25);
            if self.phase >= 1.0 {
                self.phase -= 1.0;
                self.captured = None;
            }
        }
        (output.colors, output.audio)
    }
}

fn valid_mode(mode: u8) -> u8 {
    match mode {
        1 | 2 => mode,
        _ => 0,
    }
}

fn approach(current: f64, target: f64, step: f64) -> f64 {
    current + (target - current).clamp(-step, step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ColorEncoding;

    const CAPTURE: [u8; 6] = [0x12, 0x35, 0x8d, 0xa0, 0x65, 0x25];
    const FULL_RED: [u8; 6] = [255, 0x35, 0x8d, 255, 0x65, 0x25];
    const INVERTED: [u8; 6] = [0, 202, 114, 0, 154, 218];

    fn readout(bytes: [u8; 6]) -> [f64; 6] {
        bytes.map(|byte| f64::from(byte) / 255.0)
    }

    fn pack(colors: [f64; 6]) -> [f64; 2] {
        [0, 3].map(|start| ColorEncoding::Rgb.color_sample(&colors, start))
    }

    #[test]
    fn off_preserves_continuous_readouts_and_unpacked_audio() {
        let mut moth = MothOutput::default();
        let colors = [0.12345678, 0.146, 0.2225, 0.99887, 0.0016, -0.0];
        let audio = [0.123456789, -0.987654321];
        let (actual_colors, actual_audio) = moth.process(colors, audio, 173.0, 48000.0);
        assert_eq!(actual_colors.map(f64::to_bits), colors.map(f64::to_bits));
        assert_eq!(actual_audio.map(f64::to_bits), audio.map(f64::to_bits));
        assert_eq!(moth.colors([1.0; 6]), [1.0; 6]);
    }

    #[test]
    fn both_modes_capture_stereo_once_and_follow_the_exact_four_step_pattern() {
        for (mode, last) in [(1, FULL_RED), (2, CAPTURE)] {
            let mut moth = MothOutput::default();
            moth.reset_mode(mode);
            assert_eq!(moth.colors([0.5; 6]), [0.5; 6]);
            let cycle = [CAPTURE, FULL_RED, INVERTED, last];
            for sample in 0..8 {
                let input = if sample == 0 {
                    readout(CAPTURE)
                } else {
                    [0.25; 6]
                };
                moth.set_mode(mode);
                let expected = readout(cycle[sample / 2]);
                assert_eq!(
                    moth.process(input, [0.0; 2], 1000.0, 8000.0),
                    (expected, pack(expected))
                );
                assert_eq!(moth.colors(input), expected);
            }
            assert_eq!(
                moth.process([1.0; 6], [0.0; 2], 1000.0, 8000.0),
                ([1.0; 6], pack([1.0; 6]))
            );
            moth.reset();
            assert_eq!(moth.colors([0.5; 6]), [0.5; 6]);
            let source = readout(CAPTURE);
            assert_eq!(
                moth.process(source, [0.0; 2], 1000.0, 8000.0),
                (source, pack(source))
            );
        }
    }

    #[test]
    fn fades_in_out_and_between_modes_without_restarting_the_clock() {
        let mut moth = MothOutput::default();
        let colors = readout(CAPTURE);
        let original = pack(colors);
        let red = pack(readout(FULL_RED));
        let step = 1.0 / 160.0;

        moth.set_mode(1);
        moth.process(colors, original, 2000.0, 8000.0);
        let (_, first_red) = moth.process(colors, original, 2000.0, 8000.0);
        for i in 0..2 {
            assert!(
                (first_red[i] - (original[i] * (1.0 - 2.0 * step) + red[i] * 2.0 * step)).abs()
                    < 1e-12
            );
        }

        moth.reset_mode(1);
        for _ in 0..3 {
            moth.process(colors, original, 2000.0, 8000.0);
        }
        moth.set_mode(2);
        let (_, mixed_final) = moth.process(colors, original, 2000.0, 8000.0);
        for i in 0..2 {
            assert!((mixed_final[i] - (red[i] * (1.0 - step) + original[i] * step)).abs() < 1e-12);
        }
        for _ in 0..160 {
            moth.process(colors, original, 2000.0, 8000.0);
        }
        assert_eq!(moth.et_mix, 1.0);
        moth.set_mode(0);
        moth.process(colors, original, 2000.0, 8000.0);
        let (_, fading_red) = moth.process(colors, original, 2000.0, 8000.0);
        for i in 0..2 {
            assert!(
                (fading_red[i] - (red[i] * (1.0 - 2.0 * step) + original[i] * 2.0 * step)).abs()
                    < 1e-12
            );
        }
        for _ in 0..160 {
            moth.process(colors, original, 2000.0, 8000.0);
        }
        let fallback = [0.125; 6];
        assert_eq!(
            moth.process(fallback, [0.12; 2], 2000.0, 8000.0),
            (fallback, [0.12; 2])
        );
        assert_eq!(moth.colors(fallback), fallback);
    }
}
