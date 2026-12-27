//! FRACTURE / 2050. Strain between the two stages gradually opens a path
//! around A and simultaneously disconnects the regenerative B → A return.
use std::f64::consts::PI;

#[derive(Default, Clone)]
pub(super) struct Coeff {
    ga: f64,
    gb: f64,
    ka: f64,
    kb: f64,
    gain: f64,
    shape: f64,
    return_gain: f64,
    threshold: f64,
    width: f64,
    depth: f64,
    crack: f64,
    heal: f64,
    sense_attack: f64,
    sense_release: f64,
    attack: f64,
    release: f64,
    hp: f64,
    dc: f64,
}

impl Coeff {
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, resonance, drive, stress, brittleness, depth, healing, ..] = *p;
        let fa = cutoff.min(0.40 * fs);
        let fb = (1.6 * fa).min(0.40 * fs);
        let attack = 0.006 * (0.00012f64 / 0.006).powf(brittleness);
        let smooth = |seconds: f64| -(-1. / (rate * seconds)).exp_m1();
        Self {
            ga: (PI * fa / rate).tan(),
            gb: (PI * fb / rate).tan(),
            ka: 1. / (0.70710678 + 8.3 * resonance * resonance),
            kb: 1. / (0.70710678 + 4.3 * resonance * resonance),
            gain: 1. + 5. * drive,
            shape: 2.5 * drive,
            return_gain: 0.22 * resonance,
            threshold: 10f64.powf((6. - 36. * stress) / 20.),
            width: 0.85 * (1. - brittleness) + 0.04,
            depth,
            crack: smooth(attack),
            heal: smooth(healing),
            sense_attack: smooth(0.0004),
            sense_release: smooth(0.0015),
            attack: smooth(0.002),
            release: smooth(0.035),
            hp: -(-2. * PI * 22. / rate).exp_m1(),
            dc: -(-2. * PI * 5. / rate).exp_m1(),
        }
    }
}

#[derive(Default, Clone)]
struct Stage {
    s1: f64,
    s2: f64,
    bp: f64,
    lp: f64,
}

impl Stage {
    fn tick(&mut self, x: f64, g: f64, k: f64) {
        let energy = self.s1 * self.s1 + self.s2 * self.s2;
        let loss = k + 0.08 * energy / (1. + energy);
        self.bp = (self.s1 + g * (x - self.s2)) / (1. + g * (g + loss));
        self.lp = self.s2 + g * self.bp;
        self.s1 = 2. * self.bp - self.s1;
        self.s2 = 2. * self.lp - self.s2;
    }
}

#[derive(Default, Clone)]
pub(super) struct State {
    a: Stage,
    b: Stage,
    env: f64,
    sense: f64,
    damage: f64,
    dc_return: f64,
    dc_out: f64,
}

impl State {
    pub(super) fn tick(&mut self, x: f64, c: &Coeff) -> f64 {
        // Use both previous midpoint signals before either stage advances.
        let strain = (self.a.lp - self.b.lp).abs() + 0.35 * (self.a.bp - self.b.bp).abs();
        self.sense += (if strain > self.sense {
            c.sense_attack
        } else {
            c.sense_release
        }) * (strain - self.sense);
        let t = ((self.sense / c.threshold - (1. - c.width)) / (2. * c.width)).clamp(0., 1.);
        let desired = t * t * (3. - 2. * t);
        self.damage += (if desired > self.damage {
            c.crack
        } else {
            c.heal
        }) * (desired - self.damage);
        let f = c.depth * self.damage;

        let level = x.abs();
        self.env += (if level > self.env {
            c.attack
        } else {
            c.release
        }) * (level - self.env);
        let driven = x * c.gain / (1. + c.shape * level);
        let feedback = (6. * self.env).min(1.) * c.return_gain * self.b.bp / (1. + self.b.bp.abs());
        self.dc_return += c.hp * (feedback - self.dc_return);
        // Apply damage after high-pass filtering so no stored DC return
        // leaks into A when the link is completely open.
        self.a
            .tick(driven + (1. - f) * (feedback - self.dc_return), c.ga, c.ka);
        self.b.tick((1. - f) * self.a.lp + f * driven, c.gb, c.kb);
        self.dc_out += c.dc * (self.b.lp - self.dc_out);
        self.b.lp - self.dc_out
    }
}
