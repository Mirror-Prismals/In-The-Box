use std::collections::VecDeque;

const FIR_RADIUS: usize = 32;
const FIR_TAPS: usize = FIR_RADIUS * 2;
const LOOKAHEAD_MS: f32 = 3.0;
const ATTACK_STAGE_MS: f32 = 0.6;
const BYPASS_FADE_MS: f32 = 2.0;
// Leave margin for peaks between detector phases and differences in output reconstruction.
const RECONSTRUCTION_MARGIN_DB: f32 = 0.45;

/// Stereo-linked true-peak limiter for the final output of Real Summer.
///
/// The PhantomDSP prototype used linear interpolation between input samples.
/// Here a polyphase windowed-sinc detector estimates the inter-sample waveform
/// before a lookahead gain envelope is applied to the delayed original PCM.
/// The audio path itself needs no resampling, and bypass retains the same delay.
pub struct TruePeakLimiter {
    detector: TruePeakDetector,
    peak_queue: VecDeque<(u64, f32)>,
    peak_window: u64,
    delay: Box<[[f32; 2]]>,
    delay_cursor: usize,
    samples_seen: u64,
    sample_rate: f32,
    release_ms: f32,
    release_coefficient: f32,
    ceiling_db: f32,
    ceiling: f32,
    envelope: f32,
    attack: [MovingAverage; 2],
    wet: Option<f32>,
    wet_step: f32,
    applied_gain: f32,
}

impl TruePeakLimiter {
    pub fn new(sample_rate: f32) -> Self {
        let sample_rate = if sample_rate.is_finite() {
            sample_rate.clamp(8_000.0, 768_000.0)
        } else {
            48_000.0
        };
        let at_least_one = |ms: f32| (sample_rate * ms / 1_000.0).ceil() as usize;
        // Leave time for both attack stages and for the interpolator's leading taps.
        let lookahead = at_least_one(LOOKAHEAD_MS).max(FIR_RADIUS * 2);
        let attack_frames = at_least_one(ATTACK_STAGE_MS);
        let peak_window = lookahead + FIR_RADIUS;
        Self {
            detector: TruePeakDetector::new(sample_rate),
            peak_queue: VecDeque::with_capacity(peak_window + 1),
            peak_window: peak_window as u64,
            delay: vec![[0.0; 2]; lookahead + FIR_RADIUS].into_boxed_slice(),
            delay_cursor: 0,
            samples_seen: 0,
            sample_rate,
            release_ms: f32::NAN,
            release_coefficient: 0.0,
            ceiling_db: f32::NAN,
            ceiling: 1.0,
            envelope: 1.0,
            attack: [
                MovingAverage::new(attack_frames),
                MovingAverage::new(attack_frames),
            ],
            wet: None,
            wet_step: 1.0 / at_least_one(BYPASS_FADE_MS) as f32,
            applied_gain: 1.0,
        }
    }

    pub fn latency(&self) -> usize {
        self.delay.len()
    }

    pub fn reset(&mut self) {
        self.detector.reset();
        self.peak_queue.clear();
        self.delay.fill([0.0; 2]);
        self.delay_cursor = 0;
        self.samples_seen = 0;
        self.envelope = 1.0;
        for stage in &mut self.attack {
            stage.reset();
        }
        self.wet = None;
        self.applied_gain = 1.0;
    }

    pub fn frame(
        &mut self,
        input: [f32; 2],
        enabled: bool,
        ceiling_db: f32,
        release_ms: f32,
    ) -> [f32; 2] {
        let input = input.map(|sample| if sample.is_finite() { sample } else { 0.0 });
        let delayed = std::mem::replace(&mut self.delay[self.delay_cursor], input);
        self.delay_cursor = (self.delay_cursor + 1) % self.delay.len();

        let ceiling_db = if ceiling_db.is_finite() {
            ceiling_db.clamp(-30.0, 0.0)
        } else {
            -1.0
        };
        if self.ceiling_db != ceiling_db {
            self.ceiling_db = ceiling_db;
            self.ceiling = 10.0_f32.powf((ceiling_db - RECONSTRUCTION_MARGIN_DB) / 20.0);
        }
        let release_ms = if release_ms.is_finite() {
            release_ms.clamp(1.0, 2_000.0)
        } else {
            50.0
        };
        if self.release_ms != release_ms {
            self.release_ms = release_ms;
            self.release_coefficient = (-1_000.0 / (self.sample_rate * release_ms)).exp();
        }

        let peak = self.detector.process(input);
        let oldest = self.samples_seen.saturating_sub(self.peak_window);
        while self
            .peak_queue
            .front()
            .is_some_and(|&(index, _)| index < oldest)
        {
            self.peak_queue.pop_front();
        }
        while self
            .peak_queue
            .back()
            .is_some_and(|&(_, value)| value <= peak)
        {
            self.peak_queue.pop_back();
        }
        self.peak_queue.push_back((self.samples_seen, peak));
        self.samples_seen += 1;
        let max_peak = self.peak_queue[0].1;
        let target = self.ceiling / max_peak.max(self.ceiling);
        self.envelope = (1.0 + self.release_coefficient * (self.envelope - 1.0)).min(target);
        let gain = self.attack[0].process(self.envelope);
        let gain = self.attack[1].process(gain);

        let target_wet = if enabled { 1.0 } else { 0.0 };
        let wet = self.wet.unwrap_or(target_wet);
        let wet = wet + (target_wet - wet).clamp(-self.wet_step, self.wet_step);
        self.wet = Some(wet);
        self.applied_gain = 1.0 + (gain - 1.0) * wet;
        delayed.map(|sample| sample * self.applied_gain)
    }

    pub fn gain_reduction_db(&self) -> f32 {
        -20.0 * self.applied_gain.clamp(1e-12, 1.0).log10()
    }
}

struct TruePeakDetector {
    /// Mirroring the input history keeps the polyphase dot products contiguous.
    history: [[f32; 2]; FIR_TAPS * 2],
    cursor: usize,
    phases: Box<[[f32; FIR_TAPS]]>,
}

impl TruePeakDetector {
    fn new(sample_rate: f32) -> Self {
        // At ordinary sample rates use up to eight phases. At high sample rates
        // a smaller phase bank still samples the reconstruction at >=384 kHz.
        let oversampling = ((384_000.0 / sample_rate).ceil() as usize).clamp(4, 8);
        let phases = (1..oversampling)
            .map(|phase| {
                let centre = (FIR_RADIUS - 1) as f64 + phase as f64 / oversampling as f64;
                let mut weights = std::array::from_fn(|index| {
                    let delta = index as f64 - centre;
                    let angle = std::f64::consts::PI * delta;
                    let window_angle = angle / FIR_RADIUS as f64;
                    let window = 0.5 + 0.5 * window_angle.cos();
                    (window * angle.sin() / angle) as f32
                });
                let dc_gain = weights.iter().sum::<f32>();
                for weight in &mut weights {
                    *weight /= dc_gain;
                }
                weights
            })
            .collect();
        Self {
            history: [[0.0; 2]; FIR_TAPS * 2],
            cursor: 0,
            phases,
        }
    }

    fn reset(&mut self) {
        self.history.fill([0.0; 2]);
        self.cursor = 0;
    }

    fn process(&mut self, sample: [f32; 2]) -> f32 {
        self.history[self.cursor] = sample;
        self.history[self.cursor + FIR_TAPS] = sample;
        self.cursor = (self.cursor + 1) % FIR_TAPS;
        let history = &self.history[self.cursor..self.cursor + FIR_TAPS];
        let pcm = history[FIR_RADIUS - 1];
        let mut peak = pcm[0].abs().max(pcm[1].abs());
        for coefficients in &self.phases {
            let mut left = 0.0_f64;
            let mut right = 0.0_f64;
            for (&weight, &[l, r]) in coefficients.iter().zip(history) {
                left += f64::from(weight) * f64::from(l);
                right += f64::from(weight) * f64::from(r);
            }
            peak = peak.max(left.abs() as f32).max(right.abs() as f32);
        }
        peak
    }
}

struct MovingAverage {
    history: Box<[f32]>,
    cursor: usize,
    sum: f64,
    reciprocal_length: f64,
}

impl MovingAverage {
    fn new(length: usize) -> Self {
        Self {
            history: vec![1.0; length].into_boxed_slice(),
            cursor: 0,
            sum: length as f64,
            reciprocal_length: 1.0 / length as f64,
        }
    }

    fn reset(&mut self) {
        self.history.fill(1.0);
        self.cursor = 0;
        self.sum = self.history.len() as f64;
    }

    fn process(&mut self, gain: f32) -> f32 {
        let previous = std::mem::replace(&mut self.history[self.cursor], gain);
        self.cursor = (self.cursor + 1) % self.history.len();
        self.sum += f64::from(gain) - f64::from(previous);
        (self.sum * self.reciprocal_length) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypass_is_the_original_stereo_signal_at_the_reported_delay() {
        let mut limiter = TruePeakLimiter::new(48_000.0);
        let delay = limiter.latency();
        let input = [2.9, -0.42];
        assert_eq!(limiter.frame(input, false, -1.0, 50.0), [0.0; 2]);
        for _ in 1..delay {
            assert_eq!(limiter.frame([0.0; 2], false, -1.0, 50.0), [0.0; 2]);
        }
        assert_eq!(limiter.frame([0.0; 2], false, -1.0, 50.0), input);
        assert_eq!(limiter.gain_reduction_db(), 0.0);
        limiter.frame(input, true, -1.0, 50.0);
        limiter.reset();
        for _ in 0..=delay {
            assert_eq!(limiter.frame([0.0; 2], true, -1.0, 50.0), [0.0; 2]);
        }
    }

    #[test]
    fn sub_ceiling_audio_is_preserved_even_with_limiting_enabled() {
        let mut limiter = TruePeakLimiter::new(96_000.0);
        let delay = limiter.latency();
        let source = |i: usize| {
            [
                0.5 * (i as f32 * 0.24).sin(),
                0.25 * (i as f32 * 0.27).cos(),
            ]
        };
        for i in 0_usize..4096 {
            let expected = i.checked_sub(delay).map_or([0.0; 2], source);
            assert_eq!(limiter.frame(source(i), true, -1.0, 50.0), expected);
        }
    }

    #[test]
    fn reconstructs_intersample_peaks_and_applies_the_same_gain_to_both_channels() {
        let exact_peak = 10.0_f32.powf(-1.0 / 20.0);
        for sample_rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let mut limiter = TruePeakLimiter::new(sample_rate);
            // A quarter-rate cosine offset by 45 degrees reaches its maximum
            // exactly halfway between samples, at sqrt(2) times the sample peak.
            let sample_peak = std::f32::consts::FRAC_1_SQRT_2;
            let cycle = [sample_peak, -sample_peak, -sample_peak, sample_peak];
            let mut peak = 0.0_f32;
            for i in 0..4096 {
                let left = cycle[i % 4];
                let frame = limiter.frame([left, left * 0.23], true, -1.0, 50.0);
                assert!((frame[1] - frame[0] * 0.23).abs() < 1e-6);
                if i > 2_048 {
                    peak = peak.max(frame[0].abs() * std::f32::consts::SQRT_2);
                }
            }
            assert!(
                peak <= exact_peak && peak >= exact_peak * 0.9,
                "{sample_rate}: {peak}"
            );
            assert!(limiter.gain_reduction_db() > 1.0);
        }
    }

    #[test]
    fn hot_transients_and_noise_respect_an_independent_reconstruction() {
        let mut limiter = TruePeakLimiter::new(48_000.0);
        let mut source = 111_u32;
        let samples: Vec<f32> = (0..8192)
            .map(|i| {
                source = source.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (source as f32 / 2_147_483_648.0 - 1.0) * 1.3;
                let impulse = if i % 1037 == 0 { 8.0 } else { noise };
                let left = if (256..7_600).contains(&i) {
                    impulse
                } else {
                    0.0
                };
                limiter.frame([left, -left * 0.23], true, -1.0, 10.0)[0]
            })
            .collect();

        // Independent 32× reconstruction with a longer Hann-windowed sinc.
        const LENGTH: usize = 80;
        let weights: Vec<[f64; LENGTH]> = (1..32)
            .map(|phase| {
                std::array::from_fn(|tap| {
                    let x = tap as f64 - (LENGTH / 2 - 1) as f64 - phase as f64 / 32.0;
                    let a = std::f64::consts::PI * x;
                    (a.sin() / a) * (0.5 + 0.5 * (a / (LENGTH / 2) as f64).cos())
                })
            })
            .collect();
        let sample_peak = samples
            .iter()
            .map(|sample| sample.abs())
            .fold(0.0, f32::max) as f64;
        let peak = samples.windows(LENGTH).fold(sample_peak, |peak, window| {
            weights.iter().fold(peak, |peak, coefficients| {
                let reconstructed = window
                    .iter()
                    .zip(coefficients)
                    .map(|(&sample, coefficient)| f64::from(sample) * coefficient)
                    .sum::<f64>();
                peak.max(reconstructed.abs())
            })
        });
        assert!(
            peak <= 10.0_f64.powf(-1.0 / 20.0),
            "{} dBTP",
            20.0 * peak.log10()
        );
    }
}
