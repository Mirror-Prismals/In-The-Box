//! Stereo transformer color with one magnetic state per channel.
//!
//! A leaky integrator models the larger flux excursions at lower frequencies.
//! The domain state has a coercive deadband and remains between direction changes.
//! The core's falling incremental permeability loads the driven signal as flux rises.

type Stereo = [f32; 2];

const HALF_PHASE: usize = 16;
// Odd taps of a normalized 33-tap Blackman-windowed half-band FIR. Its even
// phase is zero except at the center, where the coefficient is exactly 0.5.
const HALF_BAND: [f32; HALF_PHASE] = [
    -0.000_074_639,
    0.000_853_940,
    -0.003_229_000,
    0.008_789_360,
    -0.020_170_805,
    0.042_468_063,
    -0.091_911_008,
    0.313_274_088,
    0.313_274_088,
    -0.091_911_008,
    0.042_468_063,
    -0.020_170_805,
    0.008_789_360,
    -0.003_229_000,
    0.000_853_940,
    -0.000_074_639,
];

#[derive(Default)]
struct History {
    samples: [Stereo; HALF_PHASE * 2],
    newest: usize,
}

impl History {
    #[inline]
    fn push(&mut self, sample: Stereo) {
        self.newest = (self.newest + HALF_PHASE - 1) & (HALF_PHASE - 1);
        self.samples[self.newest] = sample;
        self.samples[self.newest + HALF_PHASE] = sample;
    }

    #[inline]
    fn at(&self, delay: usize) -> Stereo {
        self.samples[self.newest + delay]
    }

    #[inline]
    fn odd_phase(&self) -> Stereo {
        let mut result = [0.0; 2];
        let history = &self.samples[self.newest..self.newest + HALF_PHASE];
        for (&coefficient, sample) in HALF_BAND.iter().zip(history) {
            result[0] += coefficient * sample[0];
            result[1] += coefficient * sample[1];
        }
        result
    }
}

#[derive(Default)]
struct Interpolator {
    raw: History,
}

impl Interpolator {
    #[inline]
    fn pair(&mut self, sample: Stereo) -> [Stereo; 2] {
        self.raw.push(sample);
        [
            self.raw.at(HALF_PHASE / 2),
            self.raw.odd_phase().map(|x| x * 2.0),
        ]
    }
}

#[derive(Default)]
struct Decimator {
    even: History,
    odd: History,
}

impl Decimator {
    #[inline]
    fn sample(&mut self, [even, odd]: [Stereo; 2]) -> Stereo {
        self.even.push(even);
        // The even output time has just elapsed. The current odd sample is
        // needed for the next output, when it precedes the new even sample.
        let center = self.even.at(HALF_PHASE / 2);
        let filtered = self.odd.odd_phase();
        self.odd.push(odd);
        [0.5 * center[0] + filtered[0], 0.5 * center[1] + filtered[1]]
    }
}

#[derive(Default)]
struct Core {
    dc: f32,
    flux: f32,
    domains: f32,
    tone_low: f32,
}

struct Coefficients {
    dc: f32,
    flux: f32,
    domain_bleed: f32,
    load: f32,
}

impl Coefficients {
    fn new(sample_rate: f32) -> Self {
        let pole = |hz: f32| (-std::f32::consts::TAU * hz / sample_rate).exp();
        Self {
            dc: 1.0 - pole(6.0),
            flux: 1.0 - pole(115.0),
            domain_bleed: pole(8.0),
            load: 1.0 - pole(3700.0),
        }
    }
}

fn lowpass(state: &mut f32, coefficient: f32, input: f32) -> f32 {
    *state += coefficient * (input - *state);
    if state.abs() < 1e-20 {
        *state = 0.0;
    }
    *state
}

impl Core {
    #[inline]
    fn frame(&mut self, input: f32, gain: f32, color: f32, c: &Coefficients) -> f32 {
        // Keep DC charging independent of drive changes.
        let ac = input - lowpass(&mut self.dc, c.dc, input);
        let driven = (ac * gain).clamp(-64.0, 64.0);
        let flux = lowpass(&mut self.flux, c.flux, driven);
        let coercivity = 0.12;
        self.domains = self.domains.clamp(flux - coercivity, flux + coercivity) * c.domain_bleed;
        if self.domains.abs() < 1e-20 {
            self.domains = 0.0;
        }

        let field = (1.20 - 0.18 * color) * flux + 0.65 * self.domains;
        let magnetization = field / (1.0 + field * field).sqrt();
        let diverted = field - magnetization;
        let headroom = (1.0 + 0.72 * diverted * diverted).sqrt();
        let winding = (1.0 + 0.22 * driven * driven).sqrt();
        let wet = (0.12 * driven + 0.88 * driven / (winding * headroom)) / gain;
        let low = lowpass(&mut self.tone_low, c.load, wet);
        wet + 0.35 * color * (wet - low)
    }
}

pub struct Transformer {
    input_2x: Interpolator,
    input_4x: Interpolator,
    output_4x: Decimator,
    output_2x: Decimator,
    cores: [Core; 2],
    coefficients: Coefficients,
}

impl Transformer {
    pub fn new(sample_rate: f32) -> Self {
        let sample_rate = if sample_rate.is_finite() {
            sample_rate.clamp(1000.0, 1_536_000.0)
        } else {
            48_000.0
        };
        Self {
            input_2x: Interpolator::default(),
            input_4x: Interpolator::default(),
            output_4x: Decimator::default(),
            output_2x: Decimator::default(),
            cores: [Core::default(), Core::default()],
            coefficients: Coefficients::new(sample_rate * 4.0),
        }
    }

    pub const fn latency(&self) -> usize {
        // Two 16-tap group delays at 2× and two at 4×.
        HALF_PHASE + HALF_PHASE / 2
    }

    pub fn reset(&mut self) {
        self.input_2x = Interpolator::default();
        self.input_4x = Interpolator::default();
        self.output_4x = Decimator::default();
        self.output_2x = Decimator::default();
        self.cores = [Core::default(), Core::default()];
    }

    pub fn frame(&mut self, input: Stereo, drive_db: f32, tone: f32) -> Stereo {
        let input = input.map(|x| finite_or(x, 0.0).clamp(-32.0, 32.0));
        let drive_db = finite_or(drive_db, 0.0).clamp(-36.0, 36.0);
        let gain = (drive_db * (std::f32::consts::LOG2_10 / 20.0)).exp2();
        let color = 2.0 * finite_or(tone, 0.5).clamp(0.0, 1.0) - 1.0;
        let mid = self.input_2x.pair(input).map(|sample| {
            let high = self.input_4x.pair(sample).map(|[left, right]| {
                [
                    self.cores[0].frame(left, gain, color, &self.coefficients),
                    self.cores[1].frame(right, gain, color, &self.coefficients),
                ]
            });
            self.output_4x.sample(high)
        });
        self.output_2x.sample(mid)
    }
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: f32 = 48_000.0;
    const WARMUP: usize = 4_800;
    const MEASURE: usize = 4_800;

    fn sine(frequency: f32, index: usize) -> f32 {
        (std::f32::consts::TAU * frequency * index as f32 / SAMPLE_RATE).sin()
    }

    fn render(frequency: f32, amplitude: f32, drive: f32, tone: f32) -> Vec<f32> {
        let mut model = Transformer::new(SAMPLE_RATE);
        (0..WARMUP + MEASURE)
            .map(|i| model.frame([amplitude * sine(frequency, i), 0.0], drive, tone)[0])
            .skip(WARMUP)
            .collect()
    }

    fn magnitude(samples: &[f32], frequency: f32) -> f32 {
        let (real, imaginary) = samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(r, j), (i, x)| {
                let angle = std::f32::consts::TAU * frequency * i as f32 / SAMPLE_RATE;
                (r + x * angle.cos(), j + x * angle.sin())
            });
        2.0 * real.hypot(imaginary) / samples.len() as f32
    }

    #[test]
    fn impulse_latency_stereo_isolation_and_reset() {
        let mut model = Transformer::new(SAMPLE_RATE);
        let mut capture = || {
            (0..128)
                .map(|i| {
                    let input = if i == 0 { 0.001 } else { 0.0 };
                    let [left, right] = model.frame([input, 0.0], 0.0, 0.5);
                    assert_eq!(right, 0.0);
                    left
                })
                .collect::<Vec<_>>()
        };
        let expected = capture();
        let max_sample = expected
            .iter()
            .map(|x| x.abs())
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1));
        assert_eq!(max_sample.unwrap().0, model.latency());
        for i in 0..512 {
            model.frame([sine(70.0, i), 0.8], 18.0, 0.3);
        }
        model.reset();
        assert_eq!(
            expected,
            (0..128)
                .map(|i| model.frame([if i == 0 { 0.001 } else { 0.0 }, 0.0], 0.0, 0.5)[0])
                .collect::<Vec<_>>()
        );
        assert!(model
            .frame([f32::NAN, f32::INFINITY], f32::NAN, f32::NAN)
            .iter()
            .all(|x| x.is_finite()));
    }

    #[test]
    fn neutral_small_signal_gain_and_tone() {
        let input = 0.002;
        let output = magnitude(&render(1000.0, input, 0.0, 0.5), 1000.0);
        assert!(
            (0.985..1.015).contains(&(output / input)),
            "gain was {}",
            output / input
        );
        let dark = magnitude(&render(9000.0, input, 0.0, 0.0), 9000.0);
        let neutral = magnitude(&render(9000.0, input, 0.0, 0.5), 9000.0);
        let bright = magnitude(&render(9000.0, input, 0.0, 1.0), 9000.0);
        assert!(dark < 0.8 * neutral && bright > 1.2 * neutral);
    }

    #[test]
    fn driven_cores_color_low_frequencies_more_and_retain_magnetic_state() {
        let bass = render(60.0, 0.6, 13.0, 0.5);
        let mids = render(1000.0, 0.6, 13.0, 0.5);
        let bass_third = magnitude(&bass, 180.0) / magnitude(&bass, 60.0);
        let mid_third = magnitude(&mids, 3000.0) / magnitude(&mids, 1000.0);
        assert!(
            bass_third > 0.11 && bass_third > 1.25 * mid_third,
            "{bass_third}, {mid_third}"
        );

        let c = Coefficients::new(SAMPLE_RATE * 4.0);
        let mut increasing = Core {
            flux: 0.8,
            domains: 0.69,
            ..Core::default()
        };
        let mut decreasing = Core {
            flux: 0.8,
            domains: 0.91,
            ..Core::default()
        };
        let from_below = increasing.frame(0.5, 2.0, 0.0, &c);
        let from_above = decreasing.frame(0.5, 2.0, 0.0, &c);
        assert!((from_below - from_above).abs() > 0.01);
    }

    #[test]
    fn oversampling_suppresses_folded_third_harmonic() {
        let input = 0.6;
        let drive = 12.0;
        let frequency = 13_000.0;
        let alias = 9_000.0;
        let filtered = render(frequency, input, drive, 0.5);
        let c = Coefficients::new(SAMPLE_RATE);
        let mut core = Core::default();
        let native: Vec<_> = (0..WARMUP + MEASURE)
            .map(|i| {
                core.frame(
                    input * sine(frequency, i),
                    10f32.powf(drive / 20.0),
                    0.0,
                    &c,
                )
            })
            .skip(WARMUP)
            .collect();
        let folded = magnitude(&native, alias);
        assert!(folded > 0.02);
        assert!(magnitude(&filtered, alias) < folded * 0.02);
    }
}
