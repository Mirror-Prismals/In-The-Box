//! Glasswork: native live cohesive fracture, dynamic coupled plate modes and
//! generated crack-front radiation from the supplied Python prototype.
use super::{Action, Engine, Patch, View};
use rustfft::{num_complex::Complex64 as C, Fft, FftPlanner};
use std::f64::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};
const RATE: f64 = 48000.;
const B: usize = 480;
const N: usize = B * 2;
const DEFAULT: [f64; 11] = [0.68, 5., 0.28, 2., 0.65, 0.16, 0.43, 0.62, 0.84, 0.65, 0.];
struct Reader {
    bytes: Vec<u8>,
    at: usize,
}
impl Reader {
    fn compressed(bytes: &[u8]) -> Self {
        Self {
            bytes: miniz_oxide::inflate::decompress_to_vec_zlib(bytes)
                .expect("embedded Glasswork coefficients"),
            at: 0,
        }
    }
    fn u32(&mut self) -> usize {
        let v = u32::from_le_bytes(self.bytes[self.at..self.at + 4].try_into().unwrap());
        self.at += 4;
        v as usize
    }
    fn f64(&mut self) -> f64 {
        let v = f64::from_le_bytes(self.bytes[self.at..self.at + 8].try_into().unwrap());
        self.at += 8;
        v
    }
    fn vec(&mut self) -> Vec<f64> {
        let n = self.u32();
        (0..n).map(|_| self.f64()).collect()
    }
}
struct Rng {
    state: [u32; 624],
    index: usize,
    cached: Option<f64>,
}
impl Rng {
    fn exponential(&mut self) -> f64 {
        -(1. - self.uniform()).ln()
    }
    // Marsaglia–Tsang, preserving RandomState's legacy draw order.
    fn gamma14(&mut self) -> f64 {
        let b = 1.4 - 1. / 3.;
        let c = 1. / (9f64 * b).sqrt();
        loop {
            let (x, v) = loop {
                let x = self.normal();
                let v = 1. + c * x;
                if v > 0. {
                    break (x, v * v * v);
                }
            };
            let u = self.uniform();
            if u < 1. - 0.0331 * (x * x) * (x * x) || u.ln() < 0.5 * x * x + b * (1. - v + v.ln()) {
                return b * v;
            }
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
struct PlateData {
    nm: usize,
    nb: usize,
    young: f64,
    nu: f64,
    loss: f64,
    thick: f64,
    mass: f64,
    massnorm: f64,
    vol: f64,
    gc: f64,
    crack_speed: f64,
    mx: Vec<f64>,
    my: Vec<f64>,
    omega0: Vec<f64>,
    threshold: Vec<f64>,
    fatigue: Vec<f64>,
    mid: Vec<f64>,
    seg: Vec<f64>,
    direction: Vec<f64>,
    bonds: Vec<f64>,
    moment: Vec<f64>,
    rad0: Vec<f64>,
    nodes: Vec<f64>,
    edges: Vec<f64>,
    adj: Vec<(Vec<usize>, Vec<f64>)>,
    rng: [u32; 624],
    rng_at: usize,
    gauss: Option<f64>,
}
fn plate_data() -> &'static Vec<Arc<PlateData>> {
    static DATA: OnceLock<Vec<Arc<PlateData>>> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut r = Reader::compressed(include_bytes!("data/glasswork/plates.z"));
        let count = r.u32();
        (0..count)
            .map(|_| {
                let nm = r.u32();
                let nb = r.u32();
                let young = r.f64();
                let _rho = r.f64();
                let nu = r.f64();
                let _kic = r.f64();
                let loss = r.f64();
                let _length = r.f64();
                let _width = r.f64();
                let thick = r.f64();
                let mass = r.f64();
                let massnorm = r.f64();
                let vol = r.f64();
                let gc = r.f64();
                let crack_speed = r.f64();
                let mx = r.vec();
                let my = r.vec();
                let omega0 = r.vec();
                let threshold = r.vec();
                let fatigue = r.vec();
                let mid = r.vec();
                let seg = r.vec();
                let direction = r.vec();
                let bonds = r.vec();
                let moment = r.vec();
                let rad0 = r.vec();
                let nodes = r.vec();
                let edges = r.vec();
                let adj = (0..nb)
                    .map(|_| {
                        let a = r.vec().into_iter().map(|v| v as usize).collect();
                        let w = r.vec();
                        (a, w)
                    })
                    .collect();
                let rng = std::array::from_fn(|_| r.u32() as u32);
                let rng_at = r.u32();
                let cached = r.u32() != 0;
                let value = r.f64();
                Arc::new(PlateData {
                    nm,
                    nb,
                    young,
                    nu,
                    loss,
                    thick,
                    mass,
                    massnorm,
                    vol,
                    gc,
                    crack_speed,
                    mx,
                    my,
                    omega0,
                    threshold,
                    fatigue,
                    mid,
                    seg,
                    direction,
                    bonds,
                    moment,
                    rad0,
                    nodes,
                    edges,
                    adj,
                    rng,
                    rng_at,
                    gauss: cached.then_some(value),
                })
            })
            .collect()
    })
}
struct Room {
    parts: usize,
    kernel: Vec<C>,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    scratch: usize,
}
fn room(index: usize) -> Arc<Room> {
    static DATA: OnceLock<Vec<OnceLock<Arc<Room>>>> = OnceLock::new();
    DATA.get_or_init(|| (0..48).map(|_| OnceLock::new()).collect())[index]
        .get_or_init(|| {
            let bank = include_bytes!("data/glasswork/rooms.bin");
            let word = |at| u32::from_le_bytes(bank[at..at + 4].try_into().unwrap()) as usize;
            let count = word(0);
            let base = 4 + (count + 1) * 4;
            let mut r =
                Reader::compressed(&bank[base + word(4 + index * 4)..base + word(8 + index * 4)]);
            let len = r.u32();
            let parts = len.div_ceil(B);
            let mut planner = FftPlanner::new();
            let forward = planner.plan_fft_forward(N);
            let inverse = planner.plan_fft_inverse(N);
            let scratch = forward
                .get_inplace_scratch_len()
                .max(inverse.get_inplace_scratch_len());
            let mut temp = vec![C::default(); scratch];
            let mut kernel = vec![C::default(); 10 * parts * N];
            for ch in 0..10 {
                for i in 0..len {
                    kernel[(ch * parts + i / B) * N + i % B] = C::new(r.f64(), 0.);
                }
            }
            for block in kernel.chunks_mut(N) {
                forward.process_with_scratch(block, &mut temp);
            }
            Arc::new(Room {
                parts,
                kernel,
                forward,
                inverse,
                scratch,
            })
        })
        .clone()
}
struct Acoustic {
    room: Arc<Room>,
    history: Vec<C>,
    cursor: usize,
    scratch: Vec<C>,
    work: Vec<C>,
    sum: Vec<C>,
    tail: [[f64; B]; 2],
}
impl Acoustic {
    fn new(room: Arc<Room>) -> Self {
        Self {
            history: vec![C::default(); 5 * room.parts * N],
            cursor: 0,
            scratch: vec![C::default(); room.scratch],
            work: vec![C::default(); N],
            sum: vec![C::default(); N],
            tail: [[0.; B]; 2],
            room,
        }
    }
    fn block(&mut self, source: &[[f64; 5]; B], output: &mut [[f64; 2]; B]) {
        let room = &self.room;
        for src in 0..5 {
            self.work.fill(C::default());
            for i in 0..B {
                self.work[i].re = source[i][src];
            }
            room.forward
                .process_with_scratch(&mut self.work, &mut self.scratch);
            let at = (src * room.parts + self.cursor) * N;
            self.history[at..at + N].copy_from_slice(&self.work);
        }
        for ch in 0..2 {
            self.sum.fill(C::default());
            for src in 0..5 {
                for p in 0..room.parts {
                    let hist = (src * room.parts + (self.cursor + room.parts - p) % room.parts) * N;
                    let kernel = ((src * 2 + ch) * room.parts + p) * N;
                    for i in 0..N {
                        self.sum[i] += self.history[hist + i] * room.kernel[kernel + i];
                    }
                }
            }
            room.inverse
                .process_with_scratch(&mut self.sum, &mut self.scratch);
            for i in 0..B {
                output[i][ch] = self.sum[i].re / N as f64 + self.tail[ch][i];
                self.tail[ch][i] = self.sum[B + i].re / N as f64;
            }
        }
        self.cursor = (self.cursor + 1) % room.parts;
    }
}
/// Symmetric cyclic Jacobi diagonalization. Small (at most 34) dense matrices;
/// all workspace is owned by the voice. The entire damaged stiffness matrix
/// is diagonalized, including its off-diagonal bond contributions.
fn eigen(
    a: &mut [f64],
    v: &mut [f64],
    n: usize,
    values: &mut [f64],
    order: &mut [usize],
    sorted: &mut [f64],
) {
    v.fill(0.);
    for i in 0..n {
        v[i * n + i] = 1.;
    }
    for _ in 0..40 {
        let scale = (0..n)
            .map(|i| a[i * n + i].abs())
            .fold(0f64, f64::max)
            .max(1.);
        let mut off = 0f64;
        for p in 0..n {
            for q in p + 1..n {
                let apq = a[p * n + q];
                off = off.max(apq.abs());
                if apq.abs() < scale * 1e-16 {
                    continue;
                }
                let tau = (a[q * n + q] - a[p * n + p]) / (2. * apq);
                let t = if tau >= 0. { 1. } else { -1. } / (tau.abs() + (1. + tau * tau).sqrt());
                let c = 1. / (1. + t * t).sqrt();
                let s = t * c;
                let app = a[p * n + p];
                let aqq = a[q * n + q];
                a[p * n + p] = app - t * apq;
                a[q * n + q] = aqq + t * apq;
                a[p * n + q] = 0.;
                a[q * n + p] = 0.;
                for k in 0..n {
                    if k != p && k != q {
                        let x = a[k * n + p];
                        let y = a[k * n + q];
                        a[k * n + p] = c * x - s * y;
                        a[p * n + k] = a[k * n + p];
                        a[k * n + q] = s * x + c * y;
                        a[q * n + k] = a[k * n + q];
                    }
                    let x = v[k * n + p];
                    let y = v[k * n + q];
                    v[k * n + p] = c * x - s * y;
                    v[k * n + q] = s * x + c * y;
                }
            }
        }
        if off < scale * 1e-14 {
            break;
        }
    }
    for i in 0..n {
        order[i] = i;
    }
    order.sort_unstable_by(|&i, &j| a[i * n + i].total_cmp(&a[j * n + j]));
    for j in 0..n {
        values[j] = a[order[j] * n + order[j]];
        for i in 0..n {
            sorted[i * n + j] = v[i * n + order[j]];
        }
    }
    v.copy_from_slice(sorted);
}
fn complex_expm1(z: C) -> C {
    let em = z.re.exp_m1();
    let (s, c) = z.im.sin_cos();
    C::new(em * c - 2. * (z.im * 0.5).sin().powi(2), (em + 1.) * s)
}
struct Plate {
    data: Arc<PlateData>,
    rng: Rng,
    damage: Vec<f64>,
    tip: Vec<f64>,
    refractory: Vec<f64>,
    fatigue: Vec<f64>,
    last_damage: Vec<f64>,
    blocks: usize,
    total: u64,
    released: f64,
    tail: [[f64; 2]; 128],
    z: Vec<C>,
    vectors: Vec<f64>,
    gamma: Vec<f64>,
    wd: Vec<f64>,
    step: Vec<C>,
    response: Vec<C>,
    free: Vec<C>,
    instant: Vec<f64>,
    rad: Vec<f64>,
    matrix: Vec<f64>,
    sorted: Vec<f64>,
    eigenvalues: Vec<f64>,
    order: Vec<usize>,
    q: Vec<f64>,
    velocity: Vec<f64>,
    port: Vec<f64>,
    drive: Vec<f64>,
    direct: Box<[[f64; 2]; B + 128]>,
    external: Vec<f64>,
    critical: Vec<f64>,
    active: Vec<bool>,
    events: [(usize, f64); 5],
}
impl Plate {
    fn new(data: Arc<PlateData>) -> Self {
        let n = data.nm;
        let nb = data.nb;
        let rng = Rng {
            state: data.rng,
            index: data.rng_at,
            cached: data.gauss,
        };
        let fatigue = data.fatigue.clone();
        let mut plate = Self {
            data,
            rng,
            damage: vec![0.; nb],
            tip: vec![0.; nb],
            refractory: vec![0.; nb],
            fatigue,
            last_damage: vec![1.; nb],
            blocks: 0,
            total: 0,
            released: 0.,
            tail: [[0.; 2]; 128],
            z: vec![C::default(); n],
            vectors: vec![0.; n * n],
            gamma: vec![0.; n],
            wd: vec![0.; n],
            step: vec![C::default(); n],
            response: vec![C::default(); n],
            free: vec![C::default(); n],
            instant: vec![0.; n],
            rad: vec![0.; 2 * n],
            matrix: vec![0.; n * n],
            sorted: vec![0.; n * n],
            eigenvalues: vec![0.; n],
            order: vec![0; n],
            q: vec![0.; n],
            velocity: vec![0.; n],
            port: vec![0.; n],
            drive: vec![0.; B * n],
            direct: Box::new([[0.; 2]; B + 128]),
            external: vec![0.; nb],
            critical: vec![0.; nb],
            active: vec![false; nb],
            events: [(0, 0.); 5],
        };
        for i in 0..n {
            plate.vectors[i * n + i] = 1.;
            plate.wd[i] = plate.data.omega0[i];
        }
        plate.tune(true);
        plate
    }
    fn tune(&mut self, force: bool) {
        let d = &self.data;
        let n = d.nm;
        let changed = self
            .damage
            .iter()
            .zip(&self.last_damage)
            .map(|(a, b)| (a - b).abs())
            .fold(0f64, f64::max);
        if !force && ((self.blocks % 5 != 0 && changed < 0.43) || changed < 0.012) {
            return;
        }
        for k in 0..n {
            self.q[k] = 0.;
            self.velocity[k] = 0.;
            for j in 0..n {
                let q = self.z[j].im / self.wd[j];
                self.q[k] += self.vectors[k * n + j] * q;
                self.velocity[k] += self.vectors[k * n + j] * (self.z[j].re - self.gamma[j] * q);
            }
        }
        for i in 0..n {
            for j in i..n {
                let mut value = 0.;
                for bond in 0..d.nb {
                    value += d.bonds[bond * n + i] * self.damage[bond] * d.bonds[bond * n + j];
                }
                value = -0.94 * value + if i == j { d.omega0[i].powi(2) } else { 0. };
                self.matrix[i * n + j] = value;
                self.matrix[j * n + i] = value;
            }
        }
        eigen(
            &mut self.matrix,
            &mut self.vectors,
            n,
            &mut self.eigenvalues,
            &mut self.order,
            &mut self.sorted,
        );
        let damage = self.damage.iter().sum::<f64>() / d.nb as f64;
        for j in 0..n {
            let w = self.eigenvalues[j].max((TAU * 30.).powi(2)).sqrt();
            let gamma =
                (7. + w * (d.loss * 0.5 + 0.011 * damage) + 0.00000010 * w * w).min(0.35 * w);
            let wd = (w * w - gamma * gamma).sqrt();
            let mut q = 0.;
            let mut v = 0.;
            for k in 0..n {
                q += self.vectors[k * n + j] * self.q[k];
                v += self.vectors[k * n + j] * self.velocity[k];
            }
            self.z[j] = C::new(v + gamma * q, wd * q);
            self.gamma[j] = gamma;
            self.wd[j] = wd;
            let pole = C::new(-gamma, wd);
            self.step[j] = (pole / RATE).exp();
            self.response[j] = complex_expm1(pole / RATE) / pole;
            let factor = C::new(1., gamma / wd);
            self.free[j] = factor * (self.step[j] - C::new(1., 0.)) * RATE;
            self.instant[j] = (factor * self.response[j]).re * RATE;
            for ch in 0..2 {
                self.rad[ch * n + j] = (0..n)
                    .map(|k| d.rad0[ch * n + k] * self.vectors[k * n + j])
                    .sum();
            }
        }
        self.last_damage.copy_from_slice(&self.damage);
    }
    fn fractures(&mut self, stress: f64, regen: f64, branch: f64, x: f64) -> usize {
        let d = &self.data;
        let dt = 48. / RATE;
        let decay = (-regen.max(0.) * dt).exp();
        let tip_decay = (-dt / 0.006).exp();
        for i in 0..d.nb {
            self.damage[i] *= decay;
            self.tip[i] *= tip_decay;
            self.refractory[i] = (self.refractory[i] - dt).max(0.);
            let spread = (-((d.mid[i * 2] - x) / 0.29).powi(2)
                - ((d.mid[i * 2 + 1] - 0.53) / 0.37).powi(2))
            .exp();
            let orientation = 0.78 + 0.22 * d.direction[i * 2].abs();
            self.external[i] = stress * (0.39 + 0.76 * spread) * orientation;
            self.critical[i] = d.threshold[i] / (1. + 1.6 * self.damage[i]).sqrt();
            let ratio = self.external[i] * (1. + self.tip[i]) / self.critical[i];
            self.active[i] = self.damage[i] < 0.83 && self.refractory[i] <= 0.;
            if self.active[i] {
                self.fatigue[i] -= dt * 2.8 * ratio.clamp(0., 1.15).powf(13.);
            }
        }
        let mut count = 0;
        for _ in 0..5 {
            let mut selected = None;
            let mut best = -1.;
            for i in 0..d.nb {
                let ratio = self.external[i] * (1. + self.tip[i]) / self.critical[i];
                if self.active[i]
                    && (ratio >= 1. || (self.fatigue[i] <= 0. && ratio > 0.53))
                    && ratio > best
                {
                    best = ratio;
                    selected = Some(i);
                }
            }
            let Some(i) = selected else {
                break;
            };
            self.active[i] = false;
            let old = self.damage[i];
            let dd = (1. - old).min(0.42 + 0.28 * best.min(1.8) + 0.12 * self.rng.uniform());
            let local = self.external[i] * (1. + self.tip[i]);
            let energy = 0.5 * local.powi(2) / d.young * d.vol * dd;
            let cost = d.gc * d.seg[i] * d.thick * dd;
            self.fatigue[i] = self.rng.exponential();
            if energy <= cost {
                continue;
            }
            self.damage[i] = old + dd;
            self.refractory[i] = 0.006 + 0.016 * self.rng.uniform();
            let release = energy - cost;
            self.events[count] = (i, release);
            count += 1;
            self.total += 1;
            self.released += release;
            let (adj, weights) = &d.adj[i];
            for (&j, &weight) in adj.iter().zip(weights) {
                self.tip[j] = (self.tip[j] + branch * dd * 2.7 * weight).min(2.);
            }
        }
        count
    }
    fn render(
        &mut self,
        force: &[f64; B],
        stress: &[f64; B],
        params: &[[f64; 11]; B],
        position: &[f64; B],
        sign: f64,
        out: &mut [[f64; 2]; B],
        crack: &mut [[f64; 2]; B],
    ) -> usize {
        self.blocks += 1;
        self.tune(false);
        let d = self.data.clone();
        let n = d.nm;
        let position_mean = position.iter().sum::<f64>() / B as f64;
        for k in 0..n {
            self.port[k] = d.massnorm * (d.mx[k] * position_mean).sin() * (d.my[k] * 0.49).sin();
        }
        for j in 0..n {
            let port = (0..n)
                .map(|k| self.port[k] * self.vectors[k * n + j])
                .sum::<f64>()
                * sign
                * 0.00125;
            for t in 0..B {
                self.drive[t * n + j] = force[t] * port;
            }
        }
        self.direct.fill([0.; 2]);
        self.direct[..128].copy_from_slice(&self.tail);
        let mut total = 0;
        for begin in (0..B).step_by(48) {
            let mut at = begin;
            for t in begin + 1..begin + 48 {
                if stress[t] > stress[at] {
                    at = t;
                }
            }
            let count = self.fractures(stress[at], params[at][3], params[at][4], position[at]);
            total += count;
            for event in 0..count {
                let (i, energy) = self.events[event];
                let transit = d.seg[i] / d.crack_speed * RATE;
                let start = (at + event * (transit as usize).max(1)).min(B - 1);
                let amplitude = (2. * energy * 2.2e-5).sqrt() * sign * RATE;
                for j in 0..n {
                    let impulse = (0..n)
                        .map(|k| d.moment[i * n + k] * self.vectors[k * n + j])
                        .sum::<f64>();
                    self.drive[start * n + j] += amplitude * impulse;
                }
                let branches = 2 + (params[at][4] * 3.) as usize;
                let mut fractions = [0.; 5];
                let mut sum = 0.;
                for f in &mut fractions[..branches] {
                    *f = self.rng.gamma14();
                    sum += *f;
                }
                for f in &mut fractions[..branches] {
                    *f /= sum;
                }
                let patch = ((d.mid[i * 2] - 0.2) / 0.6).clamp(0., 1.);
                let pan = [1. - patch, patch];
                let mut arrival = 0;
                for fraction in &fractions[..branches] {
                    let width = (transit * (0.45 + 2.1 * self.rng.uniform())).clamp(0.8, 6.5);
                    let length = ((7. * width).ceil() as usize).max(6);
                    let mut pulse = [0.; 46];
                    let mut mean = 0.;
                    for j in 0..length {
                        let t = j as f64 - 3. * width;
                        let p = -(t / width) * (-0.5 * (t / width).powi(2)).exp();
                        pulse[j] = p;
                        mean += p;
                    }
                    mean /= length as f64;
                    let mut norm = 0.;
                    for p in &mut pulse[..length] {
                        *p -= mean;
                        norm += *p * *p;
                    }
                    let norm = norm.sqrt().max(1e-12);
                    let amp = (energy * fraction * 2.5e-4 * 1.20 * 343.2 * RATE / (4. * PI)).sqrt();
                    let offset = start + arrival;
                    if offset < B + 128 {
                        for j in 0..length.min(B + 128 - offset) {
                            for ch in 0..2 {
                                self.direct[offset + j][ch] +=
                                    sign * amp * (pulse[j] / norm) * pan[ch];
                            }
                        }
                    }
                    arrival += ((transit * (0.8 + 3. * self.rng.uniform())) as usize).max(1);
                }
            }
        }
        self.tail.copy_from_slice(&self.direct[B..]);
        crack.copy_from_slice(&self.direct[..B]);
        for t in 0..B {
            let mut audio = [0.; 2];
            for j in 0..n {
                let drive = self.drive[t * n + j];
                let acceleration = (self.free[j] * self.z[j]).re + self.instant[j] * drive;
                for ch in 0..2 {
                    audio[ch] += self.rad[ch * n + j] * acceleration;
                }
                self.z[j] = self.z[j] * self.step[j] + self.response[j] * drive;
            }
            out[t] = audio;
        }
        total
    }
}
struct Model {
    plates: [Plate; 2],
    scene: Acoustic,
    ceiling: Ceiling,
    params: [f64; 11],
    phase: f64,
    travel: f64,
    last_force: f64,
    peak_force: f64,
    peak_stress: f64,
    events: usize,
    peak: f64,
    controls: Box<[[f64; 11]; B]>,
    force: Box<[f64; B]>,
    stress: Box<[f64; B]>,
    position: Box<[f64; B]>,
    source: Box<[[f64; 5]; B]>,
    pressure: Box<[[f64; 2]; B]>,
    radiation: Box<[[f64; 2]; B]>,
    cracks: Box<[[f64; 2]; B]>,
}
impl Model {
    fn new(key: [usize; 4]) -> Self {
        let [mat, a, b, space] = key;
        let plates = [
            Plate::new(plate_data()[mat * 4 + a].clone()),
            Plate::new(plate_data()[16 + mat * 4 + b].clone()),
        ];
        let scene = Acoustic::new(room((a * 4 + b) * 3 + space));
        Self {
            plates,
            scene,
            ceiling: Ceiling::new(),
            params: DEFAULT,
            phase: 0.,
            travel: 0.,
            last_force: 0.,
            peak_force: 0.,
            peak_stress: 0.,
            events: 0,
            peak: 0.,
            controls: Box::new([[0.; 11]; B]),
            force: Box::new([0.; B]),
            stress: Box::new([0.; B]),
            position: Box::new([0.; B]),
            source: Box::new([[0.; 5]; B]),
            pressure: Box::new([[0.; 2]; B]),
            radiation: Box::new([[0.; 2]; B]),
            cracks: Box::new([[0.; 2]; B]),
        }
    }
    fn block(&mut self, target: [f64; 11], out: &mut [[f64; 2]; B]) {
        let d = &self.plates[0].data;
        let young = d.young / (2. * (1. - d.nu * d.nu));
        let mut phase = 0.;
        let mut travel = 0.;
        self.peak_force = 0.;
        self.peak_stress = 0.;
        for i in 0..B {
            let p = std::array::from_fn(|j| {
                self.params[j] + ((target[j] - self.params[j]) / B as f64) * (i + 1) as f64
            });
            self.controls[i] = p;
            phase += p[1];
            travel += 0.23 + 0.018 * p[1];
            let delta = ((p[0] + p[2] * (TAU * (self.phase + phase / RATE)).sin()) * 20e-6).max(0.)
                * p[10].clamp(0., 1.);
            let force = (4. / 3.) * young * 0.1 * delta.powf(1.5);
            let stress = 0.049 * (2. * young / PI * (delta / 0.01).sqrt());
            self.force[i] = force;
            self.stress[i] = stress;
            self.position[i] = (p[6] + 0.33 * p[5] * (TAU * (self.travel + travel / RATE)).sin())
                .clamp(0.08, 0.92);
            self.peak_force = self.peak_force.max(force);
            self.peak_stress = self.peak_stress.max(stress);
        }
        self.params = target;
        self.phase = (self.phase + phase / RATE).rem_euclid(1.);
        self.travel = (self.travel + travel / RATE).rem_euclid(1.);
        self.events = 0;
        for side in 0..2 {
            if side == 1 {
                for i in 0..B {
                    self.stress[i] *= 0.91;
                    self.position[i] = 1. - self.position[i];
                }
            }
            self.events += self.plates[side].render(
                &self.force,
                &self.stress,
                &self.controls,
                &self.position,
                if side == 0 { 1. } else { -1. },
                &mut self.radiation,
                &mut self.cracks,
            );
            for i in 0..B {
                for ch in 0..2 {
                    self.source[i][side * 2 + ch] = self.radiation[i][ch] * self.controls[i][7]
                        + self.cracks[i][ch] * self.controls[i][8];
                }
            }
        }
        let mut previous = self.last_force;
        for i in 0..B {
            let force = self.force[i];
            self.source[i][4] = 0.004 * RATE * (force - previous) / (4. * PI * 343.2);
            previous = force;
        }
        self.last_force = previous;
        self.scene.block(&self.source, &mut self.pressure);
        self.peak = 0.;
        for i in 0..B {
            let y = self
                .ceiling
                .sample(self.pressure[i].map(|v| v * self.controls[i][9] * 1.35));
            out[i] = y.map(|v| {
                let value = 0.96 * (v / 0.96).tanh();
                self.peak = self.peak.max(value.abs());
                (value * 32767.).round_ties_even() / 32768.
            });
        }
    }
}
/// Each voice owns its continuous fracture state. The fixed prototype clock
/// is reconstructed at the host rate; MIDI changes the contact actuator.
pub struct Instrument {
    patch: Patch,
    pitch: Option<f64>,
    model: Model,
    key: [usize; 4],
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
        let patch = Patch::new(Engine::Glasswork);
        let key = [0, 0, 2, 1];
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
        for (v, s) in p
            .values
            .iter_mut()
            .zip(super::SPECS[Engine::Glasswork as usize])
        {
            *v = if v.is_finite() {
                v.clamp(s.lo, s.hi)
            } else {
                s.default
            };
            if !s.choices.is_empty() {
                *v = v.round();
            }
        }
        let key = std::array::from_fn(|i| p.values[10 + i] as usize);
        if p.values[14] != self.patch.values[14] {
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
        self.pitch = hz.map(|h| h.clamp(0., 650.));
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
            let mut target =
                std::array::from_fn(|i| self.patch.values[if i == 10 { 14 } else { i }]);
            if let Some(hz) = self.pitch {
                target[1] = hz;
            }
            if let Some(gate) = self.gate_override {
                target[10] = gate;
            }
            self.model.block(target, &mut self.block);
            for frame in self.block.iter() {
                self.ring[self.generated % 8192] = *frame;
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
        let mut lines = Vec::new();
        for (side, p) in self.model.plates.iter().enumerate() {
            let d = &p.data;
            for edge in d.edges.chunks_exact(2) {
                let a = edge[0] as usize;
                let b = edge[1] as usize;
                let offset = side as f64 * 0.55;
                lines.push([
                    offset + d.nodes[a * 2] * 0.45,
                    d.nodes[a * 2 + 1],
                    offset + d.nodes[b * 2] * 0.45,
                    d.nodes[b * 2 + 1],
                ]);
            }
        }
        let damage = |p: &Plate| p.damage.iter().sum::<f64>() / p.damage.len() as f64;
        View {
            a: self.model.plates[0].damage.clone(),
            b: self.model.plates[1].damage.clone(),
            lines,
            info: format!(
                "Glasswork · {:.0} N · {:.1} MPa · {} fractures · damage {:.0}% / {:.0}% · {:.3} / {:.3} kg",
                self.model.peak_force,
                self.model.peak_stress * 1e-6,
                self.model.plates.iter().map(|p| p.total).sum::<u64>(),
                damage(&self.model.plates[0]) * 100.,
                damage(&self.model.plates[1]) * 100.,
                self.model.plates[0].data.mass, self.model.plates[1].data.mass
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
    fn original_python_trajectories() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../reference/glasswork/provenance.json"))
                .unwrap();
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("reference/glasswork");
        let param_keys = [
            "load", "rate", "depth", "regen", "branch", "sweep", "position", "ring", "crack",
            "volume", "gate",
        ];
        for case in manifest["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let index = |bank: &str, value: &str| {
                manifest[bank]
                    .as_array()
                    .unwrap()
                    .iter()
                    .position(|x| x == value)
                    .unwrap()
            };
            let key = [
                index("materials", case["material"].as_str().unwrap()),
                index("shapes", case["shape_a"].as_str().unwrap()),
                index("shapes", case["shape_b"].as_str().unwrap()),
                index("rooms", case["room"].as_str().unwrap()),
            ];
            let reference = std::fs::read(folder.join(format!("{name}.i16le"))).unwrap();
            let states: serde_json::Value = serde_json::from_slice(
                &miniz_oxide::inflate::decompress_to_vec_zlib(
                    &std::fs::read(folder.join(format!("{name}.json.z"))).unwrap(),
                )
                .unwrap(),
            )
            .unwrap();
            let mut m = Model::new(key);
            let mut target = DEFAULT;
            for (k, v) in case["overrides"].as_object().unwrap() {
                target[param_keys.iter().position(|x| *x == k).unwrap()] = v.as_f64().unwrap();
            }
            let mut out = [[0.; 2]; B];
            let mut square = 0.;
            let mut max = 0f64;
            let mut damage = 0f64;
            for block in 0..64 {
                target[10] = if block < 2 || block >= 48 { 0. } else { 1. };
                if block == 32 {
                    target[6] = 0.68;
                    target[5] = 0.7;
                }
                m.block(target, &mut out);
                for t in 0..B {
                    for ch in 0..2 {
                        let at = ((block * B + t) * 2 + ch) * 2;
                        let expected = i16::from_le_bytes(reference[at..at + 2].try_into().unwrap())
                            as f64
                            / 32768.;
                        let e = (out[t][ch] - expected).abs();
                        square += e * e;
                        max = max.max(e);
                    }
                }
                for side in 0..2 {
                    for bond in 0..m.plates[side].data.nb {
                        damage = damage.max(
                            (m.plates[side].damage[bond]
                                - states[block]["damage"][side][bond].as_f64().unwrap())
                            .abs(),
                        );
                    }
                }
            }
            let rms = (square / (64 * B * 2) as f64).sqrt();
            let total = m.plates.iter().map(|p| p.total).sum::<u64>();
            eprintln!("Glasswork {name}: rms {rms:.9}, max {max:.9}, damage {damage:.9}, fractures {total} expected {}",case["total"]);
            assert!(rms < 0.000005 && max <= 1. / 32768., "{name} PCM parity");
            assert!(damage < 1e-10, "{name} damage");
            assert_eq!(total, case["total"].as_u64().unwrap());
        }
    }
    #[test]
    fn all_compositions_shapes_and_spaces_are_stable() {
        let mut out = [[0.; 2]; B];
        for material in 0..4 {
            for a in 0..4 {
                for b in 0..4 {
                    for room in 0..3 {
                        let mut m = Model::new([material, a, b, room]);
                        let mut p = [1.45, 650., 0.9, 9., 1., 1., 0.88, 1., 1., 1., 1.];
                        for i in 0..6 {
                            if i == 3 {
                                p[3] = 0.;
                                p[1] = 0.;
                                p[6] = 0.12;
                            }
                            m.block(p, &mut out);
                            assert!(out
                                .iter()
                                .flatten()
                                .all(|v| v.is_finite() && v.abs() <= 0.961));
                            for plate in &m.plates {
                                assert!(plate.damage.iter().all(|d| (0.0..=1.0).contains(d)));
                                assert!(plate
                                    .z
                                    .iter()
                                    .all(|z| z.re.is_finite() && z.im.is_finite()));
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn regeneration_retains_state_and_fresh_restores_the_specimens() {
        let mut e = Instrument::new(48000.);
        let mut patch = e.patch;
        patch.values[0] = 1.3;
        patch.values[2] = 0.44;
        patch.values[3] = 0.;
        patch.values[4] = 1.;
        patch.values[14] = 1.;
        e.configure(patch);
        for _ in 0..B * 8 {
            e.sample();
        }
        let damaged = e.model.plates[0].damage.iter().sum::<f64>();
        assert!(damaged > 1.);
        let phase = e.model.phase;
        patch.values[3] = 9.;
        patch.values[14] = 0.;
        e.configure(patch);
        assert_eq!(phase, e.model.phase);
        assert_eq!(damaged, e.model.plates[0].damage.iter().sum::<f64>());
        // The original gate releases over a full control block, so the last
        // loaded tick can still fracture before zero-load regrowth begins.
        for _ in 0..B {e.sample();}
        let fractures = e.model.plates[0].total;
        for _ in 0..B * 8 {
            e.sample();
        }
        assert!(e.model.plates[0].damage.iter().sum::<f64>() < damaged);
        assert_eq!(e.model.plates[0].total, fractures);
        e.action(Action::Reset);
        assert_eq!(e.model.plates[0].total, 0);
        assert!(e
            .model
            .plates
            .iter()
            .all(|p| p.damage.iter().all(|d| *d == 0.)));
        assert_eq!(e.model.phase, 0.);
        assert_eq!(e.generated, 0);
    }
    #[test]
    fn host_rates_midi_and_block_clock() {
        for rate in [8000., 44100., 48000., 96000., 192000.] {
            let mut e = Instrument::new(rate);
            e.action(Action::Note(69, true, 1.));
            for _ in 0..(rate * 0.035) as usize {
                assert!(e.sample().iter().all(|v| v.is_finite()));
            }
            assert_eq!(e.model.params[1], 440.);
            assert_eq!(e.model.params[10], 1.);
            let frames = e.generated as f64;
            let expected = (frames * 440. / RATE - (440. - 5.) * 239.5 / RATE).fract();
            assert!((e.model.phase - expected).abs() < 1e-8);
            e.action(Action::Note(69, false, 0.));
            let old = e.generated;
            while e.generated == old {
                e.sample();
            }
            assert_eq!(e.model.params[10], 0.);
        }
    }
}
