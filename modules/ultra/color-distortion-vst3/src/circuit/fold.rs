//! Fold 2050. The wavefolder injects current into the resonator's input.
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Default)]
pub(super) struct State {
    s1: f64,
    s2: f64,
    bp: f64,
    pressure: f64,
    envelope: f64,
    return_dc: f64,
    output_dc: f64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Coeff {
    a1: f64,
    a2: f64,
    a3: f64,
    feedback: f64,
    gain: f64,
    shape: f64,
    threshold: f64,
    elastic: f64,
    bias: f64,
    rounding: f64,
    baseline: f64,
    fold_gain: f64,
    pressure_attack: f64,
    pressure_release: f64,
    env_attack: f64,
    env_release: f64,
    return_hp: f64,
    output_hp: f64,
}

#[inline]
fn fold_shape(z: f64, rounding: f64) -> f64 {
    // Python's % wraps negative voltages into the same four-unit period.
    let t = 1.0 - ((z + 1.0).rem_euclid(4.0) - 2.0).abs();
    t - rounding * t * t * t
}

impl Coeff {
    #[allow(clippy::approx_constant)] // Preserve the reference's rounded damping constant.
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, resonance, drive, threshold, fold_return, symmetry, roundness, elasticity, recovery, ..] =
            *p;
        let g = (PI * cutoff.min(0.40 * fs) / rate).tan();
        let k = 1.0 / (0.70710678 + 7.3 * resonance * resonance);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let bias = 0.8 * symmetry;
        let rounding = roundness / 3.0;
        let coeff = |seconds: f64| -(-1.0 / (rate * seconds)).exp_m1();
        Self {
            a1,
            a2: g * a1,
            a3: g * g * a1,
            feedback: 0.40 * k * resonance,
            gain: 1.0 + 5.0 * drive,
            shape: 2.5 * drive,
            threshold,
            elastic: 3.5 * elasticity,
            bias,
            rounding,
            baseline: fold_shape(bias, rounding),
            fold_gain: 0.65 * fold_return,
            pressure_attack: coeff(0.003),
            pressure_release: coeff(recovery),
            env_attack: coeff(0.002),
            env_release: coeff(0.030),
            return_hp: -(-TAU * 22.0 / rate).exp_m1(),
            output_hp: -(-TAU * 5.0 / rate).exp_m1(),
        }
    }
}

impl State {
    #[inline]
    pub(super) fn tick(&mut self, x: f64, c: &Coeff) -> f64 {
        // Only the source can supply the folded return. Ringing alone cannot sustain it.
        let level = x.abs();
        let env_rate = if level > self.envelope {
            c.env_attack
        } else {
            c.env_release
        };
        self.envelope += env_rate * (level - self.envelope);
        let presence = (6.0 * self.envelope).min(1.0);

        let absolute_bp = self.bp.abs();
        let wanted = absolute_bp / (c.threshold + absolute_bp);
        let pressure_rate = if wanted > self.pressure {
            c.pressure_attack
        } else {
            c.pressure_release
        };
        self.pressure += pressure_rate * (wanted - self.pressure);
        let width = c.threshold * (1.0 + c.elastic * self.pressure);
        let folded = fold_shape(self.bp / width + c.bias, c.rounding) - c.baseline;
        let current = c.fold_gain * presence * folded;
        self.return_dc += c.return_hp * (current - self.return_dc);

        let driven = x * c.gain / (1.0 + c.shape * level);
        let u =
            driven + c.feedback * self.bp / (1.0 + 0.65 * absolute_bp) + current - self.return_dc;
        let v3 = u - self.s2;
        self.bp = c.a1 * self.s1 + c.a2 * v3;
        let lp = self.s2 + c.a2 * self.s1 + c.a3 * v3;
        self.s1 = 2.0 * self.bp - self.s1;
        self.s2 = 2.0 * lp - self.s2;
        self.output_dc += c.output_hp * (lp - self.output_dc);
        lp - self.output_dc
    }
}
