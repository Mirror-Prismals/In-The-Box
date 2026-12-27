//! CROSSFIRE / 2050. Both resonators live inside one channel. Each
//! cross-current depends on the previous sample of the opposite resonator.
use std::f64::consts::PI;

#[derive(Default, Clone)]
struct Stage {
    a1: f64,
    a2: f64,
    a3: f64,
    self_return: f64,
}

impl Stage {
    fn new(frequency: f64, resonance: f64, rate: f64) -> Self {
        let g = (PI * frequency / rate).tan();
        let k = 1. / (0.70710678 + 17.3 * resonance * resonance);
        let a = 1. / (1. + g * (g + k));
        Self {
            a1: a,
            a2: g * a,
            a3: g * g * a,
            self_return: 0.55 * k * resonance,
        }
    }
}

#[derive(Default, Clone)]
pub(super) struct Coeff {
    a: Stage,
    b: Stage,
    gain: f64,
    shape: f64,
    cross_drive: f64,
    gain_ab: f64,
    gain_ba: f64,
    attack: f64,
    release: f64,
    hp: f64,
    dc: f64,
}

impl Coeff {
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, interval, ra, rb, drive, crossfeed, direction, polarity, cross_drive, ..] = *p;
        let upper = 0.40 * fs;
        let fa = cutoff.clamp(25., upper);
        let fb = (fa * 2f64.powf(interval / 12.)).clamp(25., upper);
        let strength = 0.68 * crossfeed;
        Self {
            a: Stage::new(fa, ra, rate),
            b: Stage::new(fb, rb, rate),
            gain: 1. + 5. * drive,
            shape: 2.5 * drive,
            cross_drive: 1. + 9. * cross_drive,
            gain_ab: strength * (1. + direction.min(0.)),
            gain_ba: strength * (1. - direction.max(0.)) * polarity,
            attack: -(-1. / (rate * 0.002)).exp_m1(),
            release: -(-1. / (rate * 0.035)).exp_m1(),
            hp: -(-2. * PI * 22. / rate).exp_m1(),
            dc: -(-2. * PI * 5. / rate).exp_m1(),
        }
    }
}

#[derive(Default, Clone)]
struct Resonator {
    s1: f64,
    s2: f64,
    bp: f64,
    dc_out: f64,
}

impl Resonator {
    fn tick(&mut self, x: f64, stage: &Stage, dc: f64) -> f64 {
        let v3 = x - self.s2;
        self.bp = stage.a1 * self.s1 + stage.a2 * v3;
        let lp = self.s2 + stage.a2 * self.s1 + stage.a3 * v3;
        self.s1 = 2. * self.bp - self.s1;
        self.s2 = 2. * lp - self.s2;
        self.dc_out += dc * (lp - self.dc_out);
        lp - self.dc_out
    }
}

#[derive(Default, Clone)]
pub(super) struct State {
    a: Resonator,
    b: Resonator,
    env: f64,
    dc_ab: f64,
    dc_ba: f64,
}

impl State {
    // Return the pair separately. Balance is applied at the base sample
    // rate after downsampling, outside the cross-coupled feedback paths.
    pub(super) fn tick_pair(&mut self, x: f64, c: &Coeff) -> [f64; 2] {
        let level = x.abs();
        self.env += (if level > self.env {
            c.attack
        } else {
            c.release
        }) * (level - self.env);
        let presence = (6. * self.env).min(1.);
        let driven = x * c.gain / (1. + c.shape * level);
        let old_a = self.a.bp;
        let old_b = self.b.bp;
        let za = c.cross_drive * old_a;
        let zb = c.cross_drive * old_b;
        let current_ab = presence * c.gain_ab * za / (1. + za.abs());
        let current_ba = presence * c.gain_ba * zb / (1. + zb.abs());
        self.dc_ab += c.hp * (current_ab - self.dc_ab);
        self.dc_ba += c.hp * (current_ba - self.dc_ba);
        let ua =
            driven + presence * c.a.self_return * old_a / (1. + 0.65 * old_a.abs()) + current_ba
                - self.dc_ba;
        let ub =
            driven + presence * c.b.self_return * old_b / (1. + 0.65 * old_b.abs()) + current_ab
                - self.dc_ab;
        [self.a.tick(ua, &c.a, c.dc), self.b.tick(ub, &c.b, c.dc)]
    }
}
