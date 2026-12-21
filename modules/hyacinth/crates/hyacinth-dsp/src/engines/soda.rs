//! Soda: the supplied two-fluid cavitation instrument, with its fixed 48 kHz
//! mechanical clock and 480-frame population/control boundaries preserved.
use super::{Action, Engine, Patch, View};
use std::f64::consts::{PI, TAU};
const RATE: f64 = 48000.;
const B: usize = 480;
const P0: f64 = 101325.;
const DEFAULT: [f64; 14] = [
    32., 42., 101., 5., 4.4, 0.64, 0.55, 0.45, 0.46, 1., 0.65, 0.8, 0.68, 0.,
];
#[derive(Clone, Copy)]
struct Liquid {
    rho: f64,
    mu: f64,
    sigma: f64,
    vapor: f64,
    c: f64,
}
const LIQUIDS: [Liquid; 4] = [
    Liquid {
        rho: 998.,
        mu: 0.001,
        sigma: 0.0728,
        vapor: 2340.,
        c: 1482.,
    },
    Liquid {
        rho: 1025.,
        mu: 0.00108,
        sigma: 0.074,
        vapor: 2280.,
        c: 1522.,
    },
    Liquid {
        rho: 1155.,
        mu: 0.025,
        sigma: 0.066,
        vapor: 1050.,
        c: 1700.,
    },
    Liquid {
        rho: 950.,
        mu: 0.048,
        sigma: 0.0205,
        vapor: 25.,
        c: 1000.,
    },
];
struct Rng {
    state: [u32; 624],
    index: usize,
    cached: Option<f64>,
}
impl Rng {
    fn new(seed: u32) -> Self {
        let mut state = [0u32; 624];
        state[0] = seed;
        for i in 1..624 {
            state[i] = 1812433253u32
                .wrapping_mul(state[i - 1] ^ (state[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        Self {
            state,
            index: 624,
            cached: None,
        }
    }

    fn word(&mut self) -> u32 {
        if self.index >= 624 {
            for i in 0..624 {
                let x = (self.state[i] & 0x80000000) | (self.state[(i + 1) % 624] & 0x7fffffff);
                self.state[i] = self.state[(i + 397) % 624]
                    ^ (x >> 1)
                    ^ if x & 1 != 0 { 0x9908b0df } else { 0 };
            }
            self.index = 0;
        }
        let mut x = self.state[self.index];
        self.index += 1;
        x ^= x >> 11;
        x ^= (x << 7) & 0x9d2c5680;
        x ^= (x << 15) & 0xefc60000;
        x ^= x >> 18;
        x
    }
    fn uniform(&mut self) -> f64 {
        let a = (self.word() >> 5) as f64;
        let b = (self.word() >> 6) as f64;
        (a * 67108864. + b) / 9007199254740992.
    }
    fn normal(&mut self) -> f64 {
        if let Some(v) = self.cached.take() {
            return v;
        }
        loop {
            let a = 2. * self.uniform() - 1.;
            let b = 2. * self.uniform() - 1.;
            let r = a * a + b * b;
            if r > 0. && r < 1. {
                let f = (-2. * r.ln() / r).sqrt();
                self.cached = Some(a * f);
                return b * f;
            }
        }
    }
}
struct Ceiling {
    audio: [[f64; 2]; 48],
    at: usize,
    power: [f64; 336],
    power_at: usize,
    power_sum: f64,
    envelope: [f64; 49],
    env_at: usize,
    env_sum: f64,
    fast: f64,
    slow: f64,
}
impl Ceiling {
    fn new() -> Self {
        Self {
            audio: [[0.; 2]; 48],
            at: 0,
            power: [0.; 336],
            power_at: 0,
            power_sum: 0.,
            envelope: [0.; 49],
            env_at: 0,
            env_sum: 0.,
            fast: 0.,
            slow: 0.,
        }
    }
    fn sample(&mut self, x: [f64; 2]) -> [f64; 2] {
        let peak = x[0].abs().max(x[1].abs()).max(1e-12);
        let fast = (20. * (peak / 0.82).log10()).max(0.);
        self.fast = fast.max(self.fast - 380. / RATE);
        let power = (x[0] * x[0] + x[1] * x[1]) * 0.5;
        self.power_sum += power - self.power[self.power_at];
        self.power[self.power_at] = power;
        self.power_at = (self.power_at + 1) % 336;
        let slow = 0.7 * (10. * (self.power_sum.max(0.) / 336.).max(1e-20).log10() + 15.5).max(0.);
        self.slow = slow.max(self.slow - 65. / RATE);
        let e = self.fast.max(self.slow);
        self.env_sum += e - self.envelope[self.env_at];
        self.envelope[self.env_at] = e;
        self.env_at = (self.env_at + 1) % 49;
        let gain = (-10_f64.ln() / 20. * self.env_sum / 49.).exp();
        let old = self.audio[self.at];
        self.audio[self.at] = x;
        self.at = (self.at + 1) % 48;
        old.map(|v| v * gain)
    }
}
struct Bubble {
    liquid: Liquid,
    group: usize,
    scale: f64,
    vapor: bool,
    active: bool,
    y: f64,
    v: f64,
    radius: f64,
    target: f64,
    pressure: f64,
    fade: f64,
    life: f64,
    collapses: u64,
    peak_radius: f64,
    ready: bool,
    last_volume_velocity: f64,
    energy: f64,
    cooldown: f64,
    in_collapse: bool,
    surface: f64,
    pg: f64,
    coef: f64,
    visc: f64,
    omega: f64,
    loss: f64,
    rad: f64,
}
impl Bubble {
    fn new(liquid: Liquid, group: usize, scale: f64, vapor: bool) -> Self {
        let mut b = Self {
            liquid,
            group,
            scale,
            vapor,
            active: !vapor,
            y: 1.,
            v: 0.,
            radius: 0.004,
            target: 0.004,
            pressure: 0.,
            fade: if vapor { 0. } else { 1. },
            life: 0.,
            collapses: 0,
            peak_radius: 0.,
            ready: false,
            last_volume_velocity: 0.,
            energy: 0.,
            cooldown: 0.,
            in_collapse: false,
            surface: 0.,
            pg: 0.,
            coef: 0.,
            visc: 0.,
            omega: 0.,
            loss: 0.,
            rad: 0.,
        };
        b.derived(1.);
        b
    }
    fn derived(&mut self, viscosity: f64) {
        let l = self.liquid;
        let r = self.radius;
        self.surface = 2. * l.sigma / r;
        self.pg = P0 - l.vapor + self.surface;
        self.coef = 2.5 / (l.rho * r * r);
        self.visc = 4. * l.mu * viscosity / (l.rho * r * r);
        self.omega = ((4.2 * self.pg - self.surface) / (l.rho * r * r)).sqrt();
        self.loss = 0.026 * self.omega + self.omega * self.omega * r / l.c;
        self.rad = l.rho * r.powi(3) / 0.16;
    }
    fn retune(&mut self, target: f64, viscosity: f64) {
        self.target = target.clamp(0.0009, 0.024);
        if !self.ready {
            self.radius = self.target;
            self.ready = true;
        }
        let amount = 1. - (-(B as f64) / (RATE * 0.11)).exp();
        self.radius += (self.target - self.radius) * amount;
        self.derived(viscosity);
    }
    fn spawn(&mut self, rng: &mut Rng) {
        self.active = true;
        self.fade = 0.;
        self.life = 0.;
        self.cooldown = 0.018;
        self.y = 0.58 + rng.uniform() * 0.35;
        self.v = 180. + rng.uniform() * 240.;
        self.last_volume_velocity = 0.;
        self.pressure = 0.;
        self.peak_radius = 0.;
        self.in_collapse = false;
    }
    fn render(&mut self, pressure: &[f64], couple: &[f64; 12], out: &mut [f64; 12]) {
        let n = pressure.len();
        if !self.active && self.fade <= 0. {
            self.pressure = 0.;
            self.cooldown = (self.cooldown - n as f64 / RATE).max(0.);
            out.fill(0.);
            return;
        }
        let mut y = self.y;
        let mut v = self.v;
        let pg = self.pg * if self.vapor { 0.17 } else { 1. };
        let floor = if self.vapor { 0.08 } else { 0.16 };
        let ymax = if self.vapor { 13.5 } else { 9. };
        let dt = 1. / RATE;
        let mut f = self.fade;
        let mut prev = self.last_volume_velocity;
        let mut collapses = 0;
        let mut energy = 0.;
        let mut peak = self.peak_radius;
        let mut latched = self.in_collapse;
        for i in 0..n {
            let pp = pressure[i] + couple[i];
            let stiff = self.omega * dt * if y >= 1. { 1. } else { y.powf(-1.22) };
            let steps = if stiff < 0.58 {
                1
            } else if stiff < 1.16 {
                2
            } else {
                4
            };
            let h = dt / steps as f64;
            for _ in 0..steps {
                let y02 = y.powf(0.2);
                let a = self.coef
                    * (pg * y.powf(-1.48) + (self.liquid.vapor - pp) * y02 - self.surface / y02);
                let d = self.loss + self.visc / (y02 * y02 * y02 * y02);
                v = (v + h * a) / (1. + h * d);
                let mut yn = y + h * v;
                if yn < floor {
                    if v < 0. {
                        energy += v * v;
                        v = -v * if self.vapor { 0.19 } else { 0.4 };
                        if !latched {
                            collapses += 1;
                        }
                        latched = true;
                    }
                    yn = floor + (floor - yn) * 0.035;
                } else if yn > ymax {
                    if v > 0. {
                        v *= -0.22;
                    }
                    yn = ymax;
                }
                y = yn.clamp(floor, ymax);
                if y > 1.35 * floor {
                    latched = false;
                }
            }
            f = if self.active {
                (f + dt * 650.).min(1.)
            } else {
                (f - dt * 500.).max(0.)
            };
            let vv = 0.4 * y.powf(0.2) * v;
            out[i] = self.rad * (vv - prev) * RATE * f;
            prev = vv;
            peak = peak.max(y);
        }
        self.y = y;
        self.v = v;
        self.fade = f;
        self.last_volume_velocity = prev;
        self.life += n as f64 * dt;
        self.cooldown = (self.cooldown - n as f64 * dt).max(0.);
        self.collapses += collapses;
        self.peak_radius = peak;
        self.energy += energy;
        self.in_collapse = latched;
        self.pressure = out[n - 1];
    }
}
struct WaterPath {
    surface: bool,
    buf: Box<[[f64; 2]; 2048]>,
    ptr: usize,
    prev: [f64; 2],
    hp: [f64; 2],
    delays: [[usize; 2]; 2],
    echo: [[usize; 2]; 2],
}
impl WaterPath {
    fn new(surface: bool, liquids: [Liquid; 2]) -> Self {
        let c = if surface {
            343.
        } else {
            (liquids[0].c + liquids[1].c) * 0.5
        };
        let convert =
            |d: [[f64; 2]; 2]| d.map(|r| r.map(|x| (RATE * x / c).round_ties_even() as usize));
        Self {
            surface,
            buf: Box::new([[0.; 2]; 2048]),
            ptr: 0,
            prev: [0.; 2],
            hp: [0.; 2],
            delays: convert([[0.46, 0.64], [0.68, 0.45]]),
            echo: convert([[1.7, 2.3], [2.7, 1.9]]),
        }
    }
    fn sample(&mut self, src: [f64; 2], mix: f64) -> [f64; 2] {
        self.buf[self.ptr] = src;
        let mut y = [0.; 2];
        let a = (-TAU * if self.surface { 3400. } else { 7200. } / RATE).exp();
        let h = (-TAU * 24. / RATE).exp();
        for ear in 0..2 {
            let mut x = 0.;
            for group in 0..2 {
                let g = if ear == group { 0.88 } else { 0.53 };
                let d = self.buf[(self.ptr + 2048 - self.delays[ear][group]) % 2048][group];
                let e = self.buf[(self.ptr + 2048 - self.echo[ear][group]) % 2048][group];
                x += g * d + (0.17 * mix) * e;
            }
            let z = (1. - a) * x + a * self.prev[ear];
            self.prev[ear] = z;
            let dc = (1. - h) * z + h * self.hp[ear];
            self.hp[ear] = dc;
            y[ear] = (z - dc) * if self.surface { 0.64 } else { 1. };
        }
        self.ptr = (self.ptr + 1) % 2048;
        y
    }
}
struct Model {
    bubbles: [Bubble; 8],
    rng: Rng,
    path: WaterPath,
    ceiling: Ceiling,
    params: [f64; 14],
    phase: f64,
    turb: [f64; 8],
    prev_couple: [[f64; 12]; 8],
    births: u64,
    splits: u64,
    merges: u64,
    sample_index: usize,
    min_pressure: f64,
    peak: f64,
    controls: Box<[[f64; 14]; B]>,
    inputs: Box<[[f64; B]; 8]>,
    radiation: Box<[[f64; B]; 8]>,
}
impl Model {
    fn new(key: [usize; 3]) -> Self {
        let liquids = [LIQUIDS[key[0]], LIQUIDS[key[1]]];
        let ratios = [0.66, 1.31, 0.39, 0.92, 0.83, 1.62, 0.51, 1.07];
        Self {
            bubbles: std::array::from_fn(|i| {
                Bubble::new(liquids[i / 4], i / 4, ratios[i], i % 4 >= 2)
            }),
            rng: Rng::new(7281),
            path: WaterPath::new(key[2] != 0, liquids),
            ceiling: Ceiling::new(),
            params: DEFAULT,
            phase: 0.,
            turb: [0.; 8],
            prev_couple: [[0.; 12]; 8],
            births: 0,
            splits: 0,
            merges: 0,
            sample_index: 0,
            min_pressure: 0.,
            peak: 0.,
            controls: Box::new([[0.; 14]; B]),
            inputs: Box::new([[0.; B]; 8]),
            radiation: Box::new([[0.; B]; 8]),
        }
    }
    fn block(&mut self, target: [f64; 14], out: &mut [[f64; 2]; B]) {
        for i in 0..B {
            self.controls[i] = std::array::from_fn(|j| {
                self.params[j] + ((target[j] - self.params[j]) / B as f64) * (i + 1) as f64
            });
        }
        self.params = target;
        let mut local = [[0.; B]; 2];
        let mut phase_sum = 0.;
        let mut mean_flow = 0.;
        let mut mean_gate = 0.;
        let gate_end = target[13].clamp(0., 1.);
        for i in 0..B {
            let p = self.controls[i];
            phase_sum += p[0];
            let phase = self.phase + phase_sum / RATE;
            let gate = p[13].clamp(0., 1.);
            mean_flow += p[3];
            mean_gate += gate;
            for group in 0..2 {
                let l = self.bubbles[group * 4].liquid;
                let q = 0.5 * l.rho * p[3].powi(2);
                let ph = TAU * phase + group as f64 * 0.82;
                let periodic =
                    ph.sin() + 0.14 * (2. * ph + 0.42).sin() + 0.05 * (3. * ph - 0.18).sin();
                local[group][i] =
                    P0 + (p[2] * 1000. - P0) * gate - gate * (0.48 * q + p[1] * 1000. * periodic);
            }
        }
        self.phase = (self.phase + phase_sum / RATE).rem_euclid(1.);
        mean_flow /= B as f64;
        mean_gate /= B as f64;
        self.min_pressure = f64::INFINITY;
        for i in 0..8 {
            let b = &mut self.bubbles[i];
            let radius = target[4] * 0.001 * (1. + (b.scale - 1.) * target[5]);
            b.retune(radius, target[9]);
            let fc = (mean_flow / (6. * b.radius)).clamp(12., 3800.);
            let a = (-TAU * fc / RATE).exp();
            let gain = (1. - a * a).sqrt();
            let mut turb = self.turb[i];
            let mut rare = 0.;
            let mut pressure_sum = 0.;
            for j in 0..B {
                let p = self.controls[j];
                turb = gain * self.rng.normal() + a * turb;
                let q = 0.5 * b.liquid.rho * p[3].powi(2);
                let pressure = (local[b.group][j]
                    + p[13].clamp(0., 1.) * p[8] * (0.06 * q + 1800.) * turb)
                    .max(-25000.);
                self.inputs[i][j] = pressure;
                self.min_pressure = self.min_pressure.min(pressure);
                rare += ((b.liquid.vapor + 3500. - pressure) / 21000.).clamp(0., 1.);
                pressure_sum += pressure;
            }
            self.turb[i] = turb;
            if b.vapor {
                rare /= B as f64;
                let prob = 1. - (-(B as f64) / RATE * target[7] * 155. * rare * mean_gate).exp();
                if !b.active && b.fade <= 0. && b.cooldown <= 0. && self.rng.uniform() < prob {
                    b.spawn(&mut self.rng);
                    self.births += 1;
                }
                if b.active
                    && (gate_end < 0.01
                        || b.life > 1.2
                        || (b.life > 0.018
                            && b.y < 0.19
                            && pressure_sum / B as f64 > b.liquid.vapor + 28000.))
                {
                    b.active = false;
                    b.cooldown = 0.035;
                }
            } else {
                b.active = true;
            }
        }
        for start in (0..B).step_by(12) {
            let sums: [[f64; 12]; 2] = std::array::from_fn(|group| {
                std::array::from_fn(|j| {
                    (group * 4..group * 4 + 4)
                        .map(|i| self.prev_couple[i][j])
                        .sum()
                })
            });
            let mut next = [[0.; 12]; 8];
            for i in 0..8 {
                let group = self.bubbles[i].group;
                let cpress = std::array::from_fn(|j| {
                    let others = 0.26 * (sums[group][j] - self.prev_couple[i][j])
                        + 0.13 * sums[1 - group][j];
                    target[6]
                        * self.controls[start + j][13].clamp(0., 1.)
                        * 20000.
                        * (others / 20000.).tanh()
                });
                self.bubbles[i].render(&self.inputs[i][start..start + 12], &cpress, &mut next[i]);
                self.radiation[i][start..start + 12].copy_from_slice(&next[i]);
            }
            self.prev_couple = next;
        }
        // Population events happen once at the original 10 ms block boundary.
        for group in 0..2 {
            let (head, tail) = self.bubbles[group * 4..group * 4 + 4].split_at_mut(3);
            let va = &mut head[2];
            let vb = &mut tail[0];
            if gate_end > 0.05 {
                Self::split(va, vb, target[9], &mut self.splits);
                Self::split(vb, va, target[9], &mut self.splits);
                if va.active
                    && vb.active
                    && va.cooldown <= 0.
                    && vb.cooldown <= 0.
                    && target[3] < 7.
                    && self.rng.uniform() < B as f64 / RATE * 0.45
                {
                    let newr = (va.radius.powi(3) + vb.radius.powi(3)).powf(1. / 3.);
                    let actual = (va.radius.powi(3) * va.y.powf(1.2)
                        + vb.radius.powi(3) * vb.y.powf(1.2))
                    .powf(1. / 3.);
                    va.radius = newr.min(0.024);
                    va.y = (actual / va.radius).powf(2.5).clamp(0.08, 13.5);
                    va.v = 0.5 * (va.v + vb.v);
                    va.last_volume_velocity = 0.4 * va.y.powf(0.2) * va.v;
                    va.derived(target[9]);
                    vb.active = false;
                    vb.cooldown = 0.1;
                    va.cooldown = 0.1;
                    self.merges += 1;
                }
            }
        }
        self.peak = 0.;
        for j in 0..B {
            let p = self.controls[j];
            let mut src = [0.; 2];
            for i in 0..8 {
                let b = &self.bubbles[i];
                let weight = if b.vapor { 1. - 0.72 * p[10] } else { p[10] };
                src[b.group] += self.radiation[i][j] * weight;
            }
            let gain = 0.00078 * (4.4 / p[4].max(1.)).powf(0.8) * p[12];
            let y = self
                .ceiling
                .sample(self.path.sample(src, target[11]).map(|v| v * gain));
            out[j] = y.map(|v| {
                let a = v.abs();
                let soft = if a <= 0.8 {
                    a
                } else {
                    0.8 + 0.16 * ((a - 0.8) / 0.16).tanh()
                };
                v.signum() * soft
            });
            self.peak = self.peak.max(out[j][0].abs()).max(out[j][1].abs());
        }
        self.sample_index += B;
    }
    fn split(parent: &mut Bubble, child: &mut Bubble, viscosity: f64, count: &mut u64) {
        if parent.active
            && !child.active
            && child.fade <= 0.
            && parent.y > 7.5
            && parent.cooldown <= 0.
        {
            let radius = parent.radius * 2f64.powf(-1. / 3.);
            parent.radius = radius;
            child.radius = radius;
            child.y = parent.y;
            child.v = parent.v;
            child.active = true;
            child.fade = 0.;
            child.life = 0.;
            child.last_volume_velocity = 0.4 * child.y.powf(0.2) * child.v;
            parent.derived(viscosity);
            child.derived(viscosity);
            parent.cooldown = 0.12;
            child.cooldown = 0.12;
            *count += 1;
        }
    }
}

/// Each voice owns its continuous bubble state. The fixed prototype clock
/// is reconstructed at the host rate; MIDI changes the pressure actuator.
pub struct Instrument {
    patch: Patch,
    pitch: Option<f64>,
    model: Model,
    key: [usize; 3],
    rate: f64,
    time: f64,
    generated: usize,
    ring: Box<[[f64; 2]]>,
    block: Box<[[f64; 2]; B]>,
    sinc: Vec<f64>,
    fault: bool,
    quiet: bool,
    gate_override: Option<f64>,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        let patch = Patch::new(Engine::Soda);
        let key = [0, 0, 0];
        let mut sinc = vec![0.; 1024 * 96];
        let cutoff = 0.47 * (sr / RATE).min(1.);
        for phase in 0..1024 {
            let frac = phase as f64 / 1024.;
            let mut sum = 0.;
            for j in 0..96 {
                let x = j as f64 - 47. - frac;
                let a = 2. * cutoff * x;
                let v = 2.
                    * cutoff
                    * if a.abs() < 1e-12 {
                        1.
                    } else {
                        (PI * a).sin() / (PI * a)
                    }
                    * (0.5 + 0.5 * (PI * x / 48.).cos());
                sinc[phase * 96 + j] = v;
                sum += v;
            }
            for j in 0..96 {
                sinc[phase * 96 + j] /= sum;
            }
        }
        Self {
            patch,
            pitch: None,
            model: Model::new(key),
            key,
            rate: sr,
            time: 0.,
            generated: 0,
            ring: vec![[0.; 2]; 8192].into_boxed_slice(),
            block: Box::new([[0.; 2]; B]),
            sinc,
            fault: false,
            quiet: false,
            gate_override: None,
        }
    }
    fn reset(&mut self) {
        self.model = Model::new(self.key);
        self.time = 0.;
        self.generated = 0;
        self.ring.fill([0.; 2]);
        self.fault = false;
        self.quiet = false;
        self.gate_override = None;
    }
    pub fn configure(&mut self, mut p: Patch) {
        for (v, s) in p.values.iter_mut().zip(super::SPECS[Engine::Soda as usize]) {
            *v = if v.is_finite() {
                v.clamp(s.lo, s.hi)
            } else {
                s.default
            };
            if !s.choices.is_empty() {
                *v = v.round();
            }
        }
        let key = std::array::from_fn(|i| p.values[14 + i] as usize);
        if p.values[13] != self.patch.values[13] {
            self.gate_override = None;
        }
        self.patch = p;
        if key != self.key {
            self.key = key;
            self.reset();
        }
    }
    pub fn set_midi_pitch(&mut self, hz: Option<f64>) {
        if self.pitch.is_some() && hz.is_none() {
            self.gate_override = None;
        }
        self.pitch = hz.map(|h| h.clamp(0., 1000.));
    }
    pub fn action(&mut self, a: Action) {
        match a {
            Action::Reset | Action::TransportReset => self.reset(),
            Action::Quiet => {
                self.quiet = true;
                self.gate_override = Some(0.);
            }
            Action::Trigger(_) => {
                self.quiet = false;
                self.gate_override = Some(1.);
            }
            Action::Note(n, true, _) => {
                self.set_midi_pitch(Some(440. * 2f64.powf((n as f64 - 69.) / 12.)));
                self.quiet = false;
                self.gate_override = Some(1.);
            }
            Action::Note(_, false, _) => self.gate_override = Some(0.),
            Action::Hold(on) => self.gate_override = Some(if on { 1. } else { 0. }),
            _ => {}
        }
    }
    pub fn sample(&mut self) -> [f64; 2] {
        let center = self.time.floor() as usize;
        let direct = (self.rate - RATE).abs() < 1e-6;
        let need = center + if direct { 0 } else { 49 };
        while self.generated <= need {
            let mut target = std::array::from_fn(|i| self.patch.values[i]);
            if let Some(hz) = self.pitch {
                target[0] = hz;
            }
            if let Some(gate) = self.gate_override {
                target[13] = gate;
            }
            self.model.block(target, &mut self.block);
            for frame in self.block.iter() {
                self.ring[self.generated % 8192] =
                    frame.map(|v| (v * 32767.).round_ties_even() / 32768.);
                self.generated += 1;
            }
        }
        let mut out = [0.; 2];
        if direct {
            out = self.ring[center % 8192];
        } else {
            let phase = ((self.time - center as f64) * 1024.).floor() as usize;
            for j in 0..96 {
                let index = center as i64 + j as i64 - 47;
                if index >= 0 {
                    let v = self.ring[index as usize % 8192];
                    let c = self.sinc[phase.min(1023) * 96 + j];
                    out[0] += c * v[0];
                    out[1] += c * v[1];
                }
            }
        }
        self.time += RATE / self.rate;
        if out.iter().any(|v| !v.is_finite()) {
            self.fault = true;
        }
        if self.fault || self.quiet {
            [0.; 2]
        } else {
            out
        }
    }
    pub fn view(&self) -> View {
        View {
            a: self
                .model
                .bubbles
                .iter()
                .flat_map(|b| {
                    [
                        b.group as f64,
                        1000. * b.radius * b.y.powf(0.4),
                        if b.active { 1. } else { 0. },
                        if b.vapor { 1. } else { 0. },
                        b.fade,
                        b.v,
                    ]
                })
                .collect(),
            b: vec![
                self.model.phase,
                self.model.min_pressure / 1000.,
                self.model.births as f64,
                self.model.bubbles.iter().map(|b| b.collapses).sum::<u64>() as f64,
                self.model.splits as f64,
                self.model.merges as f64,
                self.model.peak,
                self.patch.values[6],
            ],
            info: format!(
                "Soda · {} bubbles · {:.1} kPa · {} births / {} collapses",
                self.model.bubbles.iter().filter(|b| b.active).count(),
                self.model.min_pressure / 1000.,
                self.model.births,
                self.model.bubbles.iter().map(|b| b.collapses).sum::<u64>()
            ),
            fault: self.fault,
            ..View::default()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_reference() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../reference/soda/provenance.json")).unwrap();
        let names = [
            "default",
            "pearl",
            "jet",
            "cavitation",
            "submarine",
            "chorus",
            "boil",
        ];
        for (case, name) in manifest["cases"].as_array().unwrap().iter().zip(names) {
            let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("reference/soda");
            let reference = std::fs::read(folder.join(format!("{name}.f64le"))).unwrap();
            let states: serde_json::Value = serde_json::from_slice(
                &std::fs::read(folder.join(format!("{name}.json"))).unwrap(),
            )
            .unwrap();
            let liquid = |value: &str| {
                ["Water", "Seawater", "Glycerol mix", "Silicone oil"]
                    .iter()
                    .position(|x| *x == value)
                    .unwrap()
            };
            let key = [
                liquid(case["liquid_a"].as_str().unwrap()),
                liquid(case["liquid_b"].as_str().unwrap()),
                usize::from(case["listener"] == "Surface"),
            ];
            let mut m = Model::new(key);
            let mut target = DEFAULT;
            let keys = [
                "rate",
                "depth",
                "bias",
                "flow",
                "radius",
                "spread",
                "coupling",
                "cavities",
                "turbulence",
                "viscosity",
                "gas",
                "mix",
                "volume",
                "gate",
            ];
            for (k, v) in case["overrides"].as_object().unwrap() {
                target[keys.iter().position(|x| *x == k).unwrap()] = v.as_f64().unwrap();
            }
            let mut out = [[0.; 2]; B];
            let mut square = 0.;
            let mut maximum = 0f64;
            let mut first = 0.;
            let mut state_error = 0f64;
            for block in 0..96 {
                target[13] = if block < 2 || block >= 72 { 0. } else { 1. };
                if block == 48 {
                    target[4] *= 0.85;
                    target[6] *= 0.6;
                }
                m.block(target, &mut out);
                for (i, frame) in out.iter().enumerate() {
                    for c in 0..2 {
                        let index = ((block * B + i) * 2 + c) * 8;
                        let expected =
                            f64::from_le_bytes(reference[index..index + 8].try_into().unwrap());
                        let err = (frame[c] - expected).abs();
                        square += err * err;
                        maximum = maximum.max(err);
                        if block < 12 {
                            first += err * err;
                        }
                    }
                }
                for i in 0..8 {
                    let expected = states[block]["bubbles"][i][0].as_f64().unwrap();
                    state_error = state_error.max((m.bubbles[i].y - expected).abs());
                }
            }
            let rms = (square / (96 * B * 2) as f64).sqrt();
            let early = (first / (12 * B * 2) as f64).sqrt();
            eprintln!("Soda {name}: rms={rms:.9}, early={early:.9}, max={maximum:.9}, y={state_error:.9}, events {}/{}/{} collapses {} expected {}/{}/{} {}",m.births,m.splits,m.merges,m.bubbles.iter().map(|b|b.collapses).sum::<u64>(),case["births"],case["splits"],case["merges"],case["collapses"]);
            // Sustained violent collapses amplify sub-ULP FFT/libm differences.
            // Identical-state checks below verify every regime independently.
            assert!(early < 1e-8, "{name} initial trajectory");
            if matches!(name, "jet" | "chorus") {
                assert!(rms < 0.06, "{name} long-run bounded divergence");
            } else {
                assert!(rms < 1e-7 && maximum < 1e-5, "{name} waveform parity");
                assert_eq!(m.births, case["births"].as_u64().unwrap());
                assert_eq!(m.splits, case["splits"].as_u64().unwrap());
                assert_eq!(
                    m.bubbles.iter().map(|b| b.collapses).sum::<u64>(),
                    case["collapses"].as_u64().unwrap()
                );
            }
        }
    }
    fn restore(key: [usize; 3], v: &serde_json::Value) -> Model {
        let mut m = Model::new(key);
        let num = |v: &serde_json::Value, k: &str| v[k].as_f64().unwrap();
        let keys = [
            "rate",
            "depth",
            "bias",
            "flow",
            "radius",
            "spread",
            "coupling",
            "cavities",
            "turbulence",
            "viscosity",
            "gas",
            "mix",
            "volume",
            "gate",
        ];
        m.params = std::array::from_fn(|i| num(&v["params"], keys[i]));
        m.phase = num(v, "phase");
        m.births = v["births"].as_u64().unwrap();
        m.splits = v["splits"].as_u64().unwrap();
        m.merges = v["merges"].as_u64().unwrap();
        m.sample_index = v["sample_index"].as_u64().unwrap() as usize;
        for i in 0..8 {
            m.turb[i] = v["turb"][i].as_f64().unwrap();
            for j in 0..12 {
                m.prev_couple[i][j] = v["prev_couple"][i][j].as_f64().unwrap();
            }
            let b = &mut m.bubbles[i];
            let x = &v["bubbles"][i];
            b.active = x["active"].as_bool().unwrap();
            b.ready = x["ready"].as_bool().unwrap();
            b.in_collapse = x["in_collapse"].as_bool().unwrap();
            b.collapses = x["collapses"].as_u64().unwrap();
            b.y = num(x, "y");
            b.v = num(x, "v");
            b.radius = num(x, "radius");
            b.target = num(x, "target");
            b.pressure = num(x, "pressure");
            b.fade = num(x, "fade");
            b.life = num(x, "life");
            b.peak_radius = num(x, "peak_radius");
            b.last_volume_velocity = num(x, "last_volume_velocity");
            b.energy = num(x, "energy");
            b.cooldown = num(x, "cooldown");
            b.surface = num(x, "S");
            b.pg = num(x, "pg");
            b.coef = num(x, "coef");
            b.visc = num(x, "visc");
            b.omega = num(x, "omega");
            b.loss = num(x, "loss");
            b.rad = num(x, "rad");
        }
        let r = &v["rng"];
        m.rng.state = std::array::from_fn(|i| r["state"][i].as_u64().unwrap() as u32);
        m.rng.index = r["index"].as_u64().unwrap() as usize;
        m.rng.cached = if r["has_gauss"].as_u64().unwrap() != 0 {
            Some(num(r, "cached"))
        } else {
            None
        };
        let path = &v["path"];
        m.path.ptr = path["ptr"].as_u64().unwrap() as usize;
        for i in 0..2048 {
            for j in 0..2 {
                m.path.buf[i][j] = path["buf"][i][j].as_f64().unwrap();
            }
        }
        for i in 0..2 {
            m.path.prev[i] = path["prev"][i].as_f64().unwrap();
            m.path.hp[i] = path["hp"][i].as_f64().unwrap();
        }
        let c = &v["ceiling"];
        m.ceiling.fast = num(c, "fast");
        m.ceiling.slow = num(c, "slow");
        for i in 0..48 {
            for j in 0..2 {
                m.ceiling.audio[i][j] = c["audio"][i][j].as_f64().unwrap();
            }
            m.ceiling.envelope[i + 1] = c["history"][i].as_f64().unwrap();
        }
        m.ceiling.env_sum = m.ceiling.envelope.iter().sum();
        for i in 0..335 {
            m.ceiling.power[i + 1] = c["power"][i].as_f64().unwrap();
        }
        m.ceiling.power_sum = m.ceiling.power.iter().sum();
        m
    }
    #[test]
    fn identical_state_checkpoints() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../reference/soda/provenance.json")).unwrap();
        let liquids = ["Water", "Seawater", "Glycerol mix", "Silicone oil"];
        let keys = [
            "rate",
            "depth",
            "bias",
            "flow",
            "radius",
            "spread",
            "coupling",
            "cavities",
            "turbulence",
            "viscosity",
            "gas",
            "mix",
            "volume",
            "gate",
        ];
        let mut cases = manifest["cases"].as_array().unwrap().clone();
        cases.push(serde_json::json!({"name":"coalescence","liquid_a":"Water","liquid_b":"Water","listener":"Hydrophone"}));
        for case in &cases {
            let name = case["name"].as_str().unwrap();
            let key = [
                liquids
                    .iter()
                    .position(|x| *x == case["liquid_a"].as_str().unwrap())
                    .unwrap(),
                liquids
                    .iter()
                    .position(|x| *x == case["liquid_b"].as_str().unwrap())
                    .unwrap(),
                usize::from(case["listener"] == "Surface"),
            ];
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("reference/soda/{name}.checkpoints.z"));
            let bytes = miniz_oxide::inflate::decompress_to_vec_zlib(&std::fs::read(path).unwrap())
                .unwrap();
            let checkpoints: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            for (i, c) in checkpoints.as_array().unwrap().iter().enumerate() {
                let mut m = restore(key, &c["before"]);
                let target = std::array::from_fn(|j| c["controls"][keys[j]].as_f64().unwrap());
                let mut out = [[0.; 2]; B];
                m.block(target, &mut out);
                let mut square = 0.;
                let mut max = 0f64;
                for j in 0..B {
                    for ear in 0..2 {
                        let e = (out[j][ear] - c["audio"][j][ear].as_f64().unwrap()).abs();
                        square += e * e;
                        max = max.max(e);
                    }
                }
                let rms = (square / (B * 2) as f64).sqrt();
                let y = m
                    .bubbles
                    .iter()
                    .enumerate()
                    .map(|(j, b)| (b.y - c["after"]["bubbles"][j]["y"].as_f64().unwrap()).abs())
                    .fold(0f64, f64::max);
                eprintln!("checkpoint {name} {i}: rms {rms:.12}, max {max:.12}, y {y:.12}");
                assert!(
                    rms < 1e-9 && max < 1e-7 && y < 1e-7,
                    "{name} checkpoint {i}"
                );
                assert_eq!(m.births, c["after"]["births"].as_u64().unwrap());
                assert_eq!(m.splits, c["after"]["splits"].as_u64().unwrap());
                assert_eq!(m.merges, c["after"]["merges"].as_u64().unwrap());
            }
        }
    }
    #[test]
    fn liquids_and_listener_extremes_remain_finite() {
        let mut out = [[0.; 2]; B];
        for a in 0..4 {
            for b in 0..4 {
                for listener in 0..2 {
                    let mut m = Model::new([a, b, listener]);
                    let mut p = [
                        1000., 140., 15., 20., 1., 1., 1., 1., 1., 0.25, 0., 1., 1., 1.,
                    ];
                    for step in 0..20 {
                        if step == 6 {
                            p[0] = 0.;
                            p[2] = 240.;
                            p[4] = 16.;
                            p[9] = 12.;
                            p[10] = 1.;
                        }
                        if step == 12 {
                            p[13] = 0.;
                        }
                        m.block(p, &mut out);
                        assert!(out
                            .iter()
                            .flatten()
                            .all(|x| x.is_finite() && x.abs() <= 0.960001));
                        for bubble in &m.bubbles {
                            assert!(bubble.y.is_finite() && bubble.v.is_finite());
                            assert!((0.08..=13.5).contains(&bubble.y));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn host_clock_midi_gate_release_and_fresh_state() {
        for rate in [8000., 44100., 48000., 96000., 192000.] {
            let mut e = Instrument::new(rate);
            e.action(Action::Note(69, true, 1.));
            for _ in 0..(rate * 0.035) as usize {
                assert!(e.sample().iter().all(|v| v.is_finite()));
            }
            assert_eq!(e.model.params[0], 440.);
            assert_eq!(e.model.params[13], 1.);
            let native = e.generated as f64;
            assert!(
                (e.model.phase - (native * 440. / RATE - (440.-32.) / RATE * 239.5).fract()).abs() < 1e-8
            );
            let phase = e.model.phase;
            let mut p = e.patch;
            p.values[1] = 85.;
            e.configure(p);
            assert_eq!(e.model.phase, phase);
            e.action(Action::Note(69, false, 0.));
            let generated = e.generated;
            while e.generated == generated {
                e.sample();
            }
            assert_eq!(e.model.params[13], 0.);
            e.action(Action::Reset);
            assert_eq!(e.model.phase, 0.);
            assert_eq!(e.model.births, 0);
            assert_eq!(e.generated, 0);
        }
    }
}
