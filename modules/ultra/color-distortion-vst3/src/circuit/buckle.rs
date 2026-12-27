//! Buckle uses signed stress to switch between two resonator topologies.
//! Position follows the latch, while the switch itself injects a recoil pulse.
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Default)]
pub(super) struct Coeff {
    cutoff: f64,
    rate: f64,
    damping: f64,
    feedback: f64,
    gain: f64,
    shape: f64,
    engage: f64,
    release: f64,
    contrast: f64,
    recoil: f64,
    stress: f64,
    movement: f64,
    decay: f64,
    high_pass: f64,
}

impl Coeff {
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, r, drive, threshold, hysteresis, stiffness, contrast, recoil, recovery, ..] =
            *p;
        let k = 1. / (0.70710678 + 7. * r * r);
        let movement_time = 0.000035 + 0.003 * (1. - stiffness).powi(2);
        Self {
            cutoff: cutoff.min(0.32 * fs),
            rate,
            damping: k,
            feedback: 0.45 * k * r,
            gain: 1. + 5. * drive,
            shape: 3. * drive,
            engage: threshold,
            release: -threshold * (0.35 + 1.3 * hysteresis),
            contrast,
            recoil: recoil * contrast * 0.65,
            stress: -(-1. / (rate * recovery)).exp_m1(),
            movement: -(-1. / (rate * movement_time)).exp_m1(),
            decay: (-1. / (rate * 0.0007)).exp(),
            high_pass: -(-TAU * 5. / rate).exp_m1(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct State {
    s1: f64,
    s2: f64,
    bp: f64,
    stress: f64,
    mode: f64,
    position: f64,
    shock: f64,
    dc: f64,
}

impl State {
    pub(super) fn tick(&mut self, x: f64, c: &Coeff) -> f64 {
        let driven = x * c.gain / (1. + c.shape * x.abs());
        self.stress += c.stress * ((1.6 * (driven + 0.85 * self.bp)).tanh() - self.stress);
        // The latch survives silence until stress crosses the opposite threshold.
        if self.mode == 0. && self.stress > c.engage {
            self.mode = 1.;
            self.shock += c.recoil;
        } else if self.mode == 1. && self.stress < c.release {
            self.mode = 0.;
            self.shock -= c.recoil;
        }
        self.position += c.movement * (self.mode - self.position);
        self.shock *= c.decay;

        let f = c.cutoff * (1. - 0.78 * c.contrast * self.position);
        let g = (PI * f / c.rate).tan();
        let damping = c.damping * (1. + c.contrast * self.position * 1.8);
        let feedback = c.feedback * (1. - 1.8 * c.contrast * self.position);
        let u = driven + feedback * self.bp.tanh() + self.shock;
        let a1 = 1. / (1. + g * (g + damping));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = u - self.s2;
        self.bp = a1 * self.s1 + a2 * v3;
        let lp = self.s2 + a2 * self.s1 + a3 * v3;
        self.s1 = 2. * self.bp - self.s1;
        self.s2 = 2. * lp - self.s2;
        self.dc += c.high_pass * (lp - self.dc);
        lp - self.dc
    }
}
