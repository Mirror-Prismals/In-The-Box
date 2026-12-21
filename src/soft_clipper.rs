//! Eightfold oversampled stereo soft clipping. Fixed FIR latency is retained
//! with the effect off so enabling it never changes host compensation.
type Stereo = [f32; 2];
const HALF_PHASE: usize = 32;
// The outer 97-tap pair preserves the top octave at 44.1 kHz.
// Inner stages use 65-tap Blackman half-band FIRs.
const HALF_BAND: [f32; HALF_PHASE] = [
    -8.937776179658e-06,
    8.832841794606e-05,
    -2.768658243708e-04,
    6.251755226763e-04,
    -1.206735768268e-03,
    2.119847645400e-03,
    -3.490294333441e-03,
    5.477245699162e-03,
    -8.287498355218e-03,
    1.220880893235e-02,
    -1.768768280528e-02,
    2.552057445946e-02,
    -3.738315807512e-02,
    5.763897974569e-02,
    -1.023866516072e-01,
    3.170488641224e-01,
    3.170488641224e-01,
    -1.023866516072e-01,
    5.763897974569e-02,
    -3.738315807512e-02,
    2.552057445946e-02,
    -1.768768280528e-02,
    1.220880893235e-02,
    -8.287498355218e-03,
    5.477245699162e-03,
    -3.490294333441e-03,
    2.119847645400e-03,
    -1.206735768268e-03,
    6.251755226763e-04,
    -2.768658243708e-04,
    8.832841794606e-05,
    -8.937776179657e-06,
];
const FIRST_HALF_BAND: [f32; 48] = [
    -2.615053440577e-06,
    2.488266995509e-05,
    -7.404888655966e-05,
    1.573261438404e-04,
    -2.846807883618e-04,
    4.690503988138e-04,
    -7.265158741942e-04,
    1.076462725982e-03,
    -1.541790206995e-03,
    2.149261377099e-03,
    -2.930139388132e-03,
    3.921339540606e-03,
    -5.167471554082e-03,
    6.724410823887e-03,
    -8.665548503907e-03,
    1.109292037314e-02,
    -1.415772482229e-02,
    1.810025265133e-02,
    -2.333379061507e-02,
    3.064068983868e-02,
    -4.170462670403e-02,
    6.091995959076e-02,
    -1.044372635523e-01,
    3.177496598152e-01,
    3.177496598152e-01,
    -1.044372635523e-01,
    6.091995959076e-02,
    -4.170462670403e-02,
    3.064068983868e-02,
    -2.333379061507e-02,
    1.810025265133e-02,
    -1.415772482229e-02,
    1.109292037314e-02,
    -8.665548503907e-03,
    6.724410823887e-03,
    -5.167471554082e-03,
    3.921339540606e-03,
    -2.930139388132e-03,
    2.149261377099e-03,
    -1.541790206995e-03,
    1.076462725982e-03,
    -7.265158741942e-04,
    4.690503988138e-04,
    -2.846807883618e-04,
    1.573261438404e-04,
    -7.404888655966e-05,
    2.488266995509e-05,
    -2.615053440577e-06,
];
const HISTORY_PHASE: usize = 64;
struct History {
    samples: [Stereo; HISTORY_PHASE * 2],
    newest: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            samples: [[0.; 2]; HISTORY_PHASE * 2],
            newest: 0,
        }
    }
}

impl History {
    #[inline]
    fn push(&mut self, sample: Stereo) {
        self.newest = (self.newest + HISTORY_PHASE - 1) & (HISTORY_PHASE - 1);
        self.samples[self.newest] = sample;
        self.samples[self.newest + HISTORY_PHASE] = sample;
    }

    #[inline]
    fn at(&self, delay: usize) -> Stereo {
        self.samples[self.newest + delay]
    }

    #[inline]
    fn odd_phase(&self, coefficients: &[f32]) -> Stereo {
        let mut result = [0.0; 2];
        let history = &self.samples[self.newest..self.newest + coefficients.len()];
        for (&coefficient, sample) in coefficients.iter().zip(history) {
            result[0] += coefficient * sample[0];
            result[1] += coefficient * sample[1];
        }
        result
    }
}

struct Interpolator {
    raw: History,
    coefficients: &'static [f32],
}
impl Default for Interpolator {
    fn default() -> Self {
        Self {
            raw: Default::default(),
            coefficients: &HALF_BAND,
        }
    }
}

impl Interpolator {
    #[inline]
    fn pair(&mut self, sample: Stereo) -> [Stereo; 2] {
        self.raw.push(sample);
        [
            self.raw.at(self.coefficients.len() / 2),
            self.raw.odd_phase(self.coefficients).map(|x| x * 2.0),
        ]
    }
}

struct Decimator {
    even: History,
    odd: History,
    coefficients: &'static [f32],
}
impl Default for Decimator {
    fn default() -> Self {
        Self {
            even: Default::default(),
            odd: Default::default(),
            coefficients: &HALF_BAND,
        }
    }
}

impl Decimator {
    #[inline]
    fn sample(&mut self, [even, odd]: [Stereo; 2]) -> Stereo {
        self.even.push(even);
        // The even output time has just elapsed. The current odd sample is
        // needed for the next output, when it precedes the new even sample.
        let center = self.even.at(self.coefficients.len() / 2);
        let filtered = self.odd.odd_phase(self.coefficients);
        self.odd.push(odd);
        [0.5 * center[0] + filtered[0], 0.5 * center[1] + filtered[1]]
    }
}

/// Original transfer curve, retained for existing controls and presets.
pub(crate) fn transfer(x: f32, settings: [f32; 3]) -> f32 {
    let finite = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
    let ceiling = finite(settings[2], 1.).clamp(0.12589254, 1.);
    let threshold = finite(settings[0], 0.9).clamp(0.031622777, ceiling);
    let softness = finite(settings[1], 0.1).clamp(0.001, 1.);
    let over = (x.abs() - threshold).max(0.);
    if over > 0. {
        x.signum() * (threshold + (ceiling - threshold) * over / (softness + over))
    } else {
        x
    }
}

pub(crate) struct SoftClipper {
    up: [Interpolator; 3],
    down: [Decimator; 3],
    dry: [Stereo; Self::LATENCY],
    cursor: usize,
}
impl Default for SoftClipper {
    fn default() -> Self {
        Self {
            up: [
                Interpolator {
                    coefficients: &FIRST_HALF_BAND,
                    ..Default::default()
                },
                Default::default(),
                Default::default(),
            ],
            down: [
                Decimator {
                    coefficients: &FIRST_HALF_BAND,
                    ..Default::default()
                },
                Default::default(),
                Default::default(),
            ],
            dry: [[0.; 2]; Self::LATENCY],
            cursor: 0,
        }
    }
}
impl SoftClipper {
    // Sum of the up/down group delays at 2x, 4x and 8x.
    pub(crate) const LATENCY: usize = FIRST_HALF_BAND.len() + HALF_PHASE / 2 + HALF_PHASE / 4;
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
    pub(crate) fn frame(&mut self, input: Stereo, settings: [f32; 3], wet: f32) -> Stereo {
        let input = input.map(|x| if x.is_finite() { x } else { 0. });
        let dry = std::mem::replace(&mut self.dry[self.cursor], input);
        self.cursor = (self.cursor + 1) % Self::LATENCY;
        let low = self.up[0].pair(input.map(|x| x.clamp(-1e6, 1e6))).map(|a| {
            let mid = self.up[1].pair(a).map(|b| {
                let high = self.up[2]
                    .pair(b)
                    .map(|frame| frame.map(|x| transfer(x, settings)));
                self.down[2].sample(high)
            });
            self.down[1].sample(mid)
        });
        let clipped = self.down[0].sample(low);
        let wet = if wet.is_finite() {
            wet.clamp(0., 1.)
        } else {
            0.
        };
        // The bypass is a pure delay, not a filtered approximation. Filters
        // remain warm while off, and the caller smooths the enabled blend.
        if wet == 0. {
            dry
        } else if wet == 1. {
            clipped
        } else {
            std::array::from_fn(|ch| {
                (f64::from(dry[ch]) * (1. - f64::from(wet))
                    + f64::from(clipped[ch]) * f64::from(wet)) as f32
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extreme_controls_and_invalid_inputs_remain_finite_and_drain() {
        let mut c = SoftClipper::default();
        for i in 0..4096 {
            let settings = match i % 4 {
                0 => [0.031622777, 0.001, 1.],
                1 => [1., 1., 0.12589254],
                2 => [f32::NAN; 3],
                _ => [0.9, 0.1, 1.],
            };
            let x = match i % 7 {
                0 => f32::MAX,
                1 => f32::NAN,
                2 => f32::INFINITY,
                _ => (i as f32 * 0.73).sin() * 8.,
            };
            let y = c.frame([x, -x], settings, 1.);
            assert!(y.iter().all(|v| v.is_finite() && v.abs() < 4.));
        }
        for _ in 0..512 {
            c.frame([0.; 2], [0.9, 0.1, 1.], 1.);
        }
        assert_eq!(c.frame([0.; 2], [0.9, 0.1, 1.], 1.), [0.; 2]);
    }
    #[test]
    fn oversampling_suppresses_folded_harmonics() {
        let mut c = SoftClipper::default();
        let mut old = Vec::new();
        let mut new = Vec::new();
        for i in 0..9600 {
            let x = 2. * (std::f32::consts::TAU * 13000. * i as f32 / 48000.).sin();
            let y = c.frame([x, x], [0.9, 0.1, 1.], 1.);
            if i >= 4800 {
                old.push(transfer(x, [0.9, 0.1, 1.]));
                new.push(y[0]);
            }
        }
        let magnitude = |values: &[f32]| {
            let mut re = 0_f64;
            let mut im = 0_f64;
            for (i, &v) in values.iter().enumerate() {
                let a = std::f64::consts::TAU * 9000. * i as f64 / 48000.;
                re += v as f64 * a.cos();
                im += v as f64 * a.sin();
            }
            2. * re.hypot(im) / values.len() as f64
        };
        assert!(magnitude(&old) > 0.1);
        assert!(
            magnitude(&new) < magnitude(&old) * 0.01,
            "folded harmonic was not reduced by 40 dB"
        );
    }
    #[test]
    fn small_signal_impulse_peak_matches_reported_delay() {
        let mut c = SoftClipper::default();
        let y: Vec<_> = (0..256)
            .map(|i| c.frame([if i == 0 { 0.01 } else { 0. }; 2], [0.9, 0.1, 1.], 1.)[0])
            .collect();
        let peak = y
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0;
        assert_eq!(peak, SoftClipper::LATENCY);
    }
    #[test]
    fn bypass_is_exact_and_latency_is_constant() {
        let mut c = SoftClipper::default();
        for i in 0_usize..2048 {
            let x = [i as f32 * 0.001, -(i as f32) * 0.002];
            let y = c.frame(x, [0.9, 0.1, 1.], 0.);
            let j = i.saturating_sub(SoftClipper::LATENCY);
            assert_eq!(
                y,
                if i < SoftClipper::LATENCY {
                    [0.; 2]
                } else {
                    [j as f32 * 0.001, -(j as f32) * 0.002]
                }
            );
        }
    }
    #[test]
    fn stereo_isolation_reset_and_silence() {
        let mut c = SoftClipper::default();
        let mut initial = Vec::new();
        for i in 0..1024 {
            let x = (i as f32 * 0.21).sin() * 2.;
            let y = c.frame([x, -x], [0.9, 0.1, 1.], 1.);
            assert!((y[1] + y[0]).abs() < 1e-6);
            initial.push(y);
        }
        c.reset();
        for i in 0..1024 {
            let x = (i as f32 * 0.21).sin() * 2.;
            assert_eq!(c.frame([x, -x], [0.9, 0.1, 1.], 1.), initial[i]);
        }
        c.reset();
        for _ in 0..512 {
            assert_eq!(c.frame([0.; 2], [0.9, 0.1, 1.], 1.), [0.; 2]);
        }
        for i in 0..512 {
            assert_eq!(
                c.frame([if i == 0 { 2. } else { 0. }, 0.], [0.9, 0.1, 1.], 1.)[1],
                0.
            );
        }
    }
}
