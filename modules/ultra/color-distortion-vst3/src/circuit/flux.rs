//! Flux models two magnetic domains with separate reversal thresholds.
//! Their polarization and lag reshape the resonator before integration.
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Default)]
pub(super) struct Coeff {
    g: f64,
    damping: f64,
    gain: f64,
    shape: f64,
    field_gain: f64,
    bias: f64,
    base: f64,
    width_a: f64,
    width_b: f64,
    remanence: f64,
    coupling: f64,
    loss: f64,
    leak: f64,
    magnetic_hp: f64,
    output_hp: f64,
    feedback: f64,
    magnetic_feedback: f64,
}

impl Coeff {
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, r, saturation, remanence, coercivity, loss, bias, coupling, ..] = *p;
        let k = 1. / (0.70710678 + 8.3 * r * r);
        let bias = 1.15 * bias;
        let field_gain = 1. + 5. * saturation;
        Self {
            g: (PI * cutoff.min(0.43 * fs) / rate).tan(),
            damping: k,
            gain: 1. + 4. * saturation,
            shape: 2.7 * saturation,
            field_gain,
            bias,
            base: bias.tanh(),
            width_a: 0.018 + 0.40 * coercivity,
            width_b: 0.055 + 0.68 * coercivity,
            remanence,
            coupling,
            loss,
            leak: (-loss * loss * 3. / rate).exp(),
            magnetic_hp: -(-TAU * 12. / rate).exp_m1(),
            output_hp: -(-TAU * 4. / rate).exp_m1(),
            feedback: 0.48 * k * r,
            magnetic_feedback: 0.38 * k * r * coupling / field_gain,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct State {
    s1: f64,
    s2: f64,
    bp: f64,
    domain_a: f64,
    domain_b: f64,
    magnetic_dc: f64,
    output_dc: f64,
}

impl State {
    pub(super) fn tick(&mut self, x: f64, c: &Coeff) -> f64 {
        let driven = x * c.gain / (1. + c.shape * x.abs());
        let field = (c.bias + c.field_gain * (self.bp + 0.38 * driven)).tanh() - c.base;
        // The two domains retain their last positions inside each deadband.
        // Loss controls leakage independently of the size of those bands.
        self.domain_a = (self.domain_a * c.leak)
            .max(field - c.width_a)
            .min(field + c.width_a);
        self.domain_b = (self.domain_b * c.leak)
            .max(field - c.width_b)
            .min(field + c.width_b);
        let m = field + c.remanence * (0.65 * self.domain_a + 0.35 * self.domain_b - field);
        let polarization = (m + c.base).abs();
        let lag = (field - m).abs();
        self.magnetic_dc += c.magnetic_hp * (m - self.magnetic_dc);

        let g = c.g * (1. - c.coupling * (0.58 * polarization + 0.15 * lag));
        let damping = c.damping + c.coupling * c.loss * (0.12 + 0.80 * lag + 0.25 * polarization);
        let a1 = 1. / (1. + g * (g + damping));
        let a2 = g * a1;
        let a3 = g * a2;
        let u = driven
            + c.feedback * self.bp / (1. + 0.5 * c.shape * self.bp.abs())
            + c.magnetic_feedback * (m - self.magnetic_dc);
        let v3 = u - self.s2;
        self.bp = a1 * self.s1 + a2 * v3;
        let lp = self.s2 + a2 * self.s1 + a3 * v3;
        self.s1 = 2. * self.bp - self.s1;
        self.s2 = 2. * lp - self.s2;
        self.output_dc += c.output_hp * (lp - self.output_dc);
        lp - self.output_dc
    }
}
