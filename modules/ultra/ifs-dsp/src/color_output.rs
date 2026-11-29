//! Ordered Anna -> DYN -> LAB output stages. Nested braids consume upstream frames
//! only at their own sequence boundaries; device-rate filtering stays outside.
use crate::{color_encoding::readout_byte, dyn_output::DynOutput, lab_output::LabOutput, PCM_SCALE};

fn anna_rgb([r, g, b]: [u8; 3]) -> [u8; 3] {
    if r == g || g == b || r == b {
        return [r, g, b];
    }
    if r < b {
        let shift = r.min(255 - b);
        [r - shift, g, b + shift]
    } else {
        let shift = b.min(255 - r);
        [r + shift, g, b - shift]
    }
}

#[derive(Clone, Debug, Default)]
pub struct ColorOutput {
    anna_target: f64,
    anna_mix: f64,
    dyn_output: DynOutput,
    lab_output: LabOutput,
    upstream_colors: [f64; 6],
    upstream_audio: [f64; 2],
}

impl ColorOutput {
    pub fn set_anna(&mut self, enabled: bool) {
        self.set_anna_amount(f32::from(enabled));
    }

    pub fn reset_anna(&mut self, enabled: bool) {
        self.reset_anna_amount(f32::from(enabled));
    }

    pub fn set_anna_amount(&mut self, amount: f32) {
        if amount.is_finite() {
            self.anna_target = f64::from(amount.clamp(0.0, 1.0));
        }
    }

    pub fn reset_anna_amount(&mut self, amount: f32) {
        self.set_anna_amount(amount);
        self.anna_mix = self.anna_target;
    }

    pub fn set_dyn_mode(&mut self, mode: u8) {
        self.dyn_output.set_mode(mode);
        self.lab_output.set_dyn_enabled(mode != 0);
    }
    pub fn set_lab_mode(&mut self, mode: u8) { self.lab_output.set_mode(mode); }
    #[inline]
    pub fn needs_ordinary_audio(&self) -> bool { self.dyn_output.needs_ordinary_audio() }
    pub fn needs_source_frame(&self) -> bool {
        self.lab_output.needs_source_frame() && self.dyn_output.needs_source_frame()
    }
    pub fn reset(&mut self) {
        self.dyn_output.reset(); self.lab_output.reset();
        self.upstream_colors = [0.0; 6]; self.upstream_audio = [0.0; 2];
    }
    pub fn colors(&self, ordinary: [f64; 6]) -> [f64; 6] {
        let (colors, _) = self.anna_readout(ordinary, [0.0; 2]);
        self.lab_output.colors(self.dyn_output.colors(colors))
    }

    /// The color frame produced by the most recent call to `process`.
    pub fn processed_colors(&self) -> [f64; 6] {
        self.lab_output.colors(self.upstream_colors)
    }

    fn anna_readout(&self, mut colors: [f64; 6], mut audio: [f64; 2]) -> ([f64; 6], [f64; 2]) {
        if self.anna_mix == 0.0 {
            return (colors, audio);
        }
        let dry = 1.0 - self.anna_mix;
        for (head, sample) in colors.chunks_exact_mut(3).zip(&mut audio) {
            let bytes = [readout_byte(head[0]), readout_byte(head[1]), readout_byte(head[2])];
            let [r, g, b] = anna_rgb(bytes);
            if r == bytes[0] {
                continue;
            }
            let packed = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
            let transformed = (f64::from(packed) - PCM_SCALE) / PCM_SCALE;
            *sample = dry * *sample + self.anna_mix * transformed;
            head[0] = dry * head[0] + self.anna_mix * (f64::from(r) / 255.0);
            head[2] = dry * head[2] + self.anna_mix * (f64::from(b) / 255.0);
        }
        (colors, audio)
    }

    pub fn process(&mut self, colors: [f64; 6], ordinary: [f64; 2], sr: f64) -> [f64; 2] {
        self.process_with_source(sr, || (colors, ordinary))
    }

    /// Only form the readout and packed PCM when LAB consumes a new source.
    #[inline]
    pub fn process_with_source(
        &mut self,
        sr: f64,
        read_source: impl FnOnce() -> ([f64; 6], [f64; 2]),
    ) -> [f64; 2] {
        let delta = self.anna_target - self.anna_mix;
        if delta != 0.0 {
            let step = 1.0 / (0.02 * sr);
            self.anna_mix += delta.clamp(-step, step);
        }
        if self.lab_output.needs_source_frame() {
            let (colors, ordinary) = read_source();
            let (colors, ordinary) = self.anna_readout(colors, ordinary);
            self.upstream_audio = self.dyn_output.process(colors, ordinary,
                sr / f64::from(self.lab_output.source_divisor()));
            self.upstream_colors = self.dyn_output.colors(colors);
        }
        self.lab_output.process(self.upstream_colors,self.upstream_audio,sr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anna_shifts_to_either_boundary_and_keeps_equal_channels_untouched() {
        assert_eq!(anna_rgb([0x47, 0x19, 0x75]), [0, 0x19, 0xbc]);
        assert_eq!(anna_rgb([0x75, 0x19, 0x47]), [0xbc, 0x19, 0]);
        assert_eq!(anna_rgb([0x8a, 0x10, 0x90]), [0x1b, 0x10, 255]);
        assert_eq!(anna_rgb([0x90, 0x10, 0x8a]), [255, 0x10, 0x1b]);
        for bytes in [[71, 71, 117], [71, 117, 117], [71, 25, 71], [64, 64, 64]] {
            assert_eq!(anna_rgb(bytes), bytes);
        }
    }

    #[test]
    fn anna_updates_both_heads_and_crossfades_to_the_original_pcm() {
        use crate::ColorEncoding;

        let mut chain = ColorOutput::default();
        let src = [0x47, 0x19, 0x75, 0x90, 0x10, 0x8a].map(|v| f64::from(v) / 255.0);
        let dst = [0, 0x19, 0xbc, 255, 0x10, 0x1b].map(|v| f64::from(v) / 255.0);
        let samples = |colors: &[f64; 6]| [0, 3].map(|i| ColorEncoding::Rgb.color_sample(colors, i));
        let ordinary = samples(&src);
        let transformed = samples(&dst);
        chain.reset_anna(true);
        assert_eq!(chain.process(src, ordinary, 48000.0), transformed);
        assert_eq!(chain.processed_colors(), dst);
        assert_eq!(chain.colors(src), dst);

        chain.set_anna(false);
        let first = chain.process(src, ordinary, 48000.0);
        for i in 0..2 {
            assert_ne!(first[i], ordinary[i]);
            assert_ne!(first[i], transformed[i]);
            assert!((first[i] - transformed[i]).abs() < 0.01);
        }
        for _ in 0..960 {
            chain.process(src, ordinary, 48000.0);
        }
        assert_eq!(chain.process(src, ordinary, 48000.0), ordinary);
        assert_eq!(chain.processed_colors(), src);
    }

    #[test]
    fn anna_slews_to_a_fractional_amount_and_matches_the_readout() {
        use crate::ColorEncoding;

        let src = [0x47, 0x19, 0x75, 0x90, 0x10, 0x8a].map(|v| f64::from(v) / 255.0);
        let dst = [0, 0x19, 0xbc, 255, 0x10, 0x1b].map(|v| f64::from(v) / 255.0);
        let sample = |colors: &[f64; 6]| [0, 3].map(|i| ColorEncoding::Rgb.color_sample(colors, i));
        let (ordinary, transformed) = (sample(&src), sample(&dst));
        let expected_audio = std::array::from_fn(|i| (ordinary[i] + transformed[i]) * 0.5);
        let expected_colors = std::array::from_fn(|i| (src[i] + dst[i]) * 0.5);
        let mut chain = ColorOutput::default();
        chain.set_anna_amount(0.5);
        assert_ne!(chain.process(src, ordinary, 48000.0), expected_audio);
        for _ in 0..480 {
            chain.process(src, ordinary, 48000.0);
        }
        assert_eq!(chain.process(src, ordinary, 48000.0), expected_audio);
        assert_eq!(chain.processed_colors(), expected_colors);
        chain.reset_anna_amount(0.5);
        assert_eq!(chain.process(src, ordinary, 48000.0), expected_audio);
    }

    #[test]
    fn disabled_lab_preserves_dyn_and_nested_braids_multiply() {
        let mut chain = ColorOutput::default();
        let input = [0.123456789,-0.7654321];
        assert_eq!(chain.process([0.0;6],input,48000.0),input);
        chain.set_dyn_mode(3); chain.set_lab_mode(11); chain.reset();
        for i in 0..12 {
            assert_eq!(chain.needs_source_frame(), i%6 == 0);
            let out=chain.process([0.5;6],input,48000.0);
            assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
        }
    }

    #[test]
    fn lab_braid_reads_only_at_its_source_boundaries() {
        let mut chain = ColorOutput::default();
        chain.set_lab_mode(11);
        chain.reset();
        let mut reads = 0;
        for frame in 0..12 {
            chain.process_with_source(48000.0, || {
                reads += 1;
                ([0.5; 6], [0.25, -0.25])
            });
            assert_eq!(reads, frame / 3 + 1);
        }
    }
}
