//! Arc charges a capacitor from the band-pass voltage. A discharge injects
//! AC-coupled current at the filter input and temporarily increases damping.
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Default)]
pub(super) struct Coeff {
    normal: [f64; 3],
    conducting: [f64; 3],
    feedback: f64,
    gain: f64,
    shape: f64,
    threshold: f64,
    charge_scale: f64,
    recharge: f64,
    decay: f64,
    arc_amp: f64,
    high_pass: f64,
    envelope: f64,
}

impl Coeff {
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, r, drive, breakdown, conductivity, recharge, intensity, ..] = *p;
        let g = (PI * cutoff.min(0.43 * fs) / rate).tan();
        let k = 1. / (0.70710678 + 8.3 * r * r);
        let strength = intensity * conductivity;
        let tpt = |damping: f64| {
            let a = 1. / (1. + g * (g + damping));
            [a, g * a, g * g * a]
        };
        Self {
            normal: tpt(k),
            conducting: tpt(k + 0.95 * strength),
            feedback: 0.52 * k * r,
            gain: 1. + 5. * drive,
            shape: 2.5 * drive,
            threshold: breakdown,
            charge_scale: 1. / (breakdown + 0.06),
            recharge: -(-1. / (rate * recharge)).exp_m1(),
            decay: (-1. / (rate * (0.00040 + 0.006 * (1. - conductivity)))).exp(),
            arc_amp: 2.9 * strength,
            high_pass: -(-TAU * 24. / rate).exp_m1(),
            envelope: -(-1. / (rate * 0.028)).exp_m1(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct State {
    s1: f64,
    s2: f64,
    bp: f64,
    charge: f64,
    polarity: f64,
    dc: f64,
    envelope: f64,
}

impl State {
    pub(super) fn tick(&mut self, x: f64, c: &Coeff) -> f64 {
        self.envelope += c.envelope * (x.abs() - self.envelope);
        let current = self.polarity * self.charge * c.arc_amp;
        self.dc += c.high_pass * (current - self.dc);
        let driven = x * c.gain / (1. + c.shape * x.abs());
        let u = driven + c.feedback * self.bp / (1. + 0.7 * self.bp.abs()) + current - self.dc;
        let v3 = u - self.s2;
        let conducting = self.polarity != 0.;
        let [a1, a2, a3] = if conducting { c.conducting } else { c.normal };
        self.bp = a1 * self.s1 + a2 * v3;
        let lp = self.s2 + a2 * self.s1 + a3 * v3;
        if conducting {
            self.charge *= c.decay;
            if self.charge <= 0.075 || c.arc_amp < 1e-5 {
                self.polarity = 0.;
            }
        } else {
            let voltage = self.bp.abs();
            let desired = (voltage * c.charge_scale).min(1.);
            self.charge += c.recharge * (desired - self.charge);
            // Ignition latches the sign for the entire discharge.
            if c.arc_amp > 1e-5
                && self.charge >= 0.32
                && voltage >= c.threshold
                && self.envelope > 0.002
            {
                self.polarity = if self.bp >= 0. { 1. } else { -1. };
            }
        }
        self.s1 = 2. * self.bp - self.s1;
        self.s2 = 2. * lp - self.s2;
        lp
    }
}
