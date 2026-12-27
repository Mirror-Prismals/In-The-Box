//! Quench 2050. A hysteretic detector on stored energy controls resonator damping.
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Default)]
pub(super) struct State {
    s1: f64,
    s2: f64,
    detector: f64,
    latched: bool,
    damping: f64,
    output_dc: f64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Coeff {
    g: f64,
    base_loss: f64,
    gain: f64,
    shape: f64,
    trigger: f64,
    release: f64,
    amount: f64,
    detect_attack: f64,
    detect_release: f64,
    grab: f64,
    relax: f64,
    output_hp: f64,
}

impl Coeff {
    #[allow(clippy::approx_constant)] // Preserve the reference's rounded damping constant.
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, resonance, drive, ignition, amount, recovery, hold, ..] = *p;
        let trigger = 10.0_f64.powf(ignition / 10.0);
        let coeff = |seconds: f64| -(-1.0 / (rate * seconds)).exp_m1();
        Self {
            g: (PI * cutoff.min(0.40 * fs) / rate).tan(),
            base_loss: 1.0 / (0.70710678 + 25.3 * resonance.powi(2)),
            gain: 1.0 + 5.0 * drive,
            shape: 2.5 * drive,
            trigger,
            release: trigger * 10.0_f64.powf(-(1.0 + 20.0 * hold) / 10.0),
            amount,
            detect_attack: coeff(0.0005),
            detect_release: coeff(0.004),
            grab: coeff(0.001),
            relax: coeff(recovery),
            output_hp: -(-TAU * 5.0 / rate).exp_m1(),
        }
    }
}

impl State {
    #[inline]
    pub(super) fn tick(&mut self, x: f64, c: &Coeff) -> f64 {
        // Read both states before either integrator advances. Thresholds are in power units.
        let energy = 0.5 * (self.s1 * self.s1 + self.s2 * self.s2);
        let speed = if energy > self.detector {
            c.detect_attack
        } else {
            c.detect_release
        };
        self.detector += speed * (energy - self.detector);
        if self.latched {
            if self.detector <= c.release {
                self.latched = false;
            }
        } else if self.detector >= c.trigger {
            self.latched = true;
        }
        let (speed, target) = if self.latched {
            (c.grab, 1.0)
        } else {
            (c.relax, 0.0)
        };
        self.damping += speed * (target - self.damping);

        let loss = c.base_loss + 8.0 * c.amount * self.damping;
        let driven = x * c.gain / (1.0 + c.shape * x.abs());
        let bp = (self.s1 + c.g * (driven - self.s2)) / (1.0 + c.g * (c.g + loss));
        let lp = self.s2 + c.g * bp;
        self.s1 = 2.0 * bp - self.s1;
        self.s2 = 2.0 * lp - self.s2;
        self.output_dc += c.output_hp * (lp - self.output_dc);
        lp - self.output_dc
    }
}
