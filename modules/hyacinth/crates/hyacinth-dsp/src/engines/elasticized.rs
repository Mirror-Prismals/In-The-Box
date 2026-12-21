//! Elasticized: persistent viscoelastic shear/adhesion against a driven steel
//! surface. Native contact, structural feedback and generated radiation.
use super::{Action, Engine, Patch, View};
use rustfft::{num_complex::Complex64 as C, Fft, FftPlanner};
use std::{
    f64::consts::{PI, TAU},
    sync::{Arc, OnceLock},
};
const RATE: f64 = 48000.;
const B: usize = 512;
const N: usize = B * 2;
const DEFAULT: [f64; 12] = [
    0.24, 0.22, 0.86, 0.31, 6.5, 8., 0., 2., 0.18, 0.72, 0., 0.62,
];
struct Reader {
    bytes: Vec<u8>,
    at: usize,
}
impl Reader {
    fn compressed(bytes: &[u8]) -> Self {
        Self {
            bytes: miniz_oxide::inflate::decompress_to_vec_zlib(bytes)
                .expect("embedded Elasticized coefficients"),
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
    fn complex_vec(&mut self) -> Vec<C> {
        self.vec()
            .chunks_exact(2)
            .map(|v| C::new(v[0], v[1]))
            .collect()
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
struct Room {
    parts: usize,
    kernel: Vec<C>,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    scratch: usize,
}
fn room(index: usize) -> Arc<Room> {
    static DATA: OnceLock<Vec<OnceLock<Arc<Room>>>> = OnceLock::new();
    DATA.get_or_init(|| (0..12).map(|_| OnceLock::new()).collect())[index]
        .get_or_init(|| {
            let bank = include_bytes!("data/elasticized/rooms.bin");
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
struct Plan {
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    scratch: usize,
}
fn plan() -> &'static Plan {
    static PLAN: OnceLock<Plan> = OnceLock::new();
    PLAN.get_or_init(|| {
        let mut p = FftPlanner::new();
        let forward = p.plan_fft_forward(N);
        let inverse = p.plan_fft_inverse(N);
        let scratch = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        Plan {
            forward,
            inverse,
            scratch,
        }
    })
}
struct FilterData {
    parts: usize,
    h: Vec<C>,
}
impl FilterData {
    fn new(h: &[f64]) -> Arc<Self> {
        let parts = h.len().div_ceil(B);
        let mut freq = vec![C::default(); parts * N];
        for (i, &v) in h.iter().enumerate() {
            freq[(i / B) * N + i % B].re = v;
        }
        let p = plan();
        let mut scratch = vec![C::default(); p.scratch];
        for block in freq.chunks_mut(N) {
            p.forward.process_with_scratch(block, &mut scratch);
        }
        Arc::new(Self { parts, h: freq })
    }
}
struct Filter {
    data: Arc<FilterData>,
    history: Vec<C>,
    cursor: usize,
    tail: [f64; B],
    work: Vec<C>,
    sum: Vec<C>,
    scratch: Vec<C>,
}
impl Filter {
    fn new(data: Arc<FilterData>) -> Self {
        Self {
            history: vec![C::default(); data.parts * N],
            data,
            cursor: 0,
            tail: [0.; B],
            work: vec![C::default(); N],
            sum: vec![C::default(); N],
            scratch: vec![C::default(); plan().scratch],
        }
    }
    fn run(&mut self, input: &[f64; B], output: &mut [f64; B]) {
        let p = plan();
        self.work.fill(C::default());
        for i in 0..B {
            self.work[i].re = input[i];
        }
        p.forward
            .process_with_scratch(&mut self.work, &mut self.scratch);
        self.history[self.cursor * N..(self.cursor + 1) * N].copy_from_slice(&self.work);
        self.sum.fill(C::default());
        for part in 0..self.data.parts {
            let hist = (self.cursor + self.data.parts - part) % self.data.parts * N;
            for i in 0..N {
                self.sum[i] += self.history[hist + i] * self.data.h[part * N + i];
            }
        }
        p.inverse
            .process_with_scratch(&mut self.sum, &mut self.scratch);
        for i in 0..B {
            output[i] = self.sum[i].re / N as f64 + self.tail[i];
            self.tail[i] = self.sum[B + i].re / N as f64;
        }
        self.cursor = (self.cursor + 1) % self.data.parts;
    }
}
struct BodyData {
    nm: usize,
    mass: f64,
    local_scale: f64,
    wd: Vec<f64>,
    decay: Vec<f64>,
    read: Vec<C>,
    powers: Vec<C>,
    tangent: Vec<f64>,
    local: Vec<f64>,
    kernels: Vec<C>,
    drive: Vec<C>,
}
struct Bank {
    bodies: Vec<Arc<BodyData>>,
    filters: [Arc<FilterData>; 4],
}
fn bank() -> &'static Bank {
    static BANK: OnceLock<Bank> = OnceLock::new();
    BANK.get_or_init(|| {
        let mut r = Reader::compressed(include_bytes!("data/elasticized/bodies.z"));
        let count = r.u32();
        let p = plan();
        let mut scratch = vec![C::default(); p.scratch];
        let bodies = (0..count)
            .map(|_| {
                let nm = r.u32();
                let meta = r.vec();
                let wd = r.vec();
                let decay = r.vec();
                let read = r.complex_vec();
                let powers = r.complex_vec();
                let tangent = r.vec();
                let local = r.vec();
                assert!(local.len() <= B);
                let mut kernels = vec![C::default(); 8 * N];
                let mut drive = Vec::with_capacity(4 * nm);
                for axis in 0..4 {
                    let h = r.vec();
                    for ch in 0..2 {
                        for i in 0..B {
                            kernels[(axis * 2 + ch) * N + i].re = h[ch * B + i];
                        }
                        p.forward.process_with_scratch(
                            &mut kernels[(axis * 2 + ch) * N..(axis * 2 + ch + 1) * N],
                            &mut scratch,
                        );
                    }
                    drive.extend(r.complex_vec());
                }
                Arc::new(BodyData {
                    nm,
                    mass: meta[0],
                    local_scale: meta[1],
                    wd,
                    decay,
                    read,
                    powers,
                    tangent,
                    local,
                    kernels,
                    drive,
                })
            })
            .collect();
        let filters = std::array::from_fn(|_| FilterData::new(&r.vec()));
        Bank { bodies, filters }
    })
}
struct Body {
    data: Arc<BodyData>,
    z: Vec<C>,
    local_tail: Vec<[f64; 2]>,
    work: Vec<C>,
    sum: Vec<C>,
    scratch: Vec<C>,
    velocity: f64,
}
impl Body {
    fn new(data: Arc<BodyData>) -> Self {
        Self {
            z: vec![C::default(); data.nm],
            local_tail: vec![[0.; 2]; data.local.len() - 1],
            data,
            work: vec![C::default(); N],
            sum: vec![C::default(); N],
            scratch: vec![C::default(); plan().scratch],
            velocity: 0.,
        }
    }
    fn render(&mut self, forces: &[[f64; B]; 4], output: &mut [[f64; 2]; B]) {
        let d = &self.data;
        for t in 0..B {
            for ch in 0..2 {
                let mut free = 0.;
                for mode in 0..d.nm {
                    free +=
                        (d.read[ch * d.nm + mode] * self.z[mode] * d.powers[mode * (B + 1) + t]).re;
                }
                output[t][ch] = free as f32 as f64;
            }
        }
        for (i, tail) in self.local_tail.iter_mut().enumerate() {
            for ch in 0..2 {
                output[i][ch] = (output[i][ch] + tail[ch]) as f32 as f64;
            }
            *tail = [0.; 2];
        }
        for mode in 0..d.nm {
            self.z[mode] *= d.powers[mode * (B + 1) + B];
        }
        let p = plan();
        for axis in 0..4 {
            let f = &forces[axis];
            let Some(first) = f.iter().position(|v| *v != 0.) else {
                continue;
            };
            let end = f.iter().rposition(|v| *v != 0.).unwrap() + 1;
            let weight = if axis < 2 { 0.26 } else { 0.74 };
            let scale = d.local_scale * if axis % 2 == 0 { 1. } else { 0.17 };
            for t in first..end + d.local.len() - 1 {
                let mut local = 0.;
                for k in 0..d.local.len() {
                    if t >= k && t - k >= first && t - k < end {
                        local += f[t - k] * d.local[k];
                    }
                }
                for ch in 0..2 {
                    let value = local * scale * if ch == 0 { 1. - weight } else { weight };
                    if t < B {
                        output[t][ch] = (output[t][ch] + value) as f32 as f64;
                    } else {
                        self.local_tail[t - B][ch] += value;
                    }
                }
            }
            self.work.fill(C::default());
            for i in first..end {
                self.work[i].re = f[i];
            }
            p.forward
                .process_with_scratch(&mut self.work, &mut self.scratch);
            for ch in 0..2 {
                for i in 0..N {
                    self.sum[i] = self.work[i] * d.kernels[(axis * 2 + ch) * N + i];
                }
                p.inverse
                    .process_with_scratch(&mut self.sum, &mut self.scratch);
                for i in first..B {
                    output[i][ch] = (output[i][ch] + self.sum[i].re / N as f64) as f32 as f64;
                }
            }
            for mode in 0..d.nm {
                let mut state = C::default();
                for i in (first..end).rev() {
                    state += d.powers[mode * (B + 1) + B - 1 - i] * f[i];
                }
                self.z[mode] += d.drive[axis * d.nm + mode] * state;
            }
        }
        self.velocity = 0.;
        for mode in 0..d.nm {
            self.velocity +=
                d.tangent[mode] * (self.z[mode].re - d.decay[mode] * self.z[mode].im / d.wd[mode]);
        }
    }
}
#[derive(Clone, Copy)]
struct Rubber {
    g: f64,
    density: f64,
    mus: f64,
    muk: f64,
    t1: f64,
    t2: f64,
    mass: f64,
}
const RUBBERS: [Rubber; 4] = [
    Rubber {
        g: 0.34e6,
        density: 940.,
        mus: 1.23,
        muk: 0.57,
        t1: 0.0018,
        t2: 0.038,
        mass: 1.,
    },
    Rubber {
        g: 0.85e6,
        density: 1140.,
        mus: 1.06,
        muk: 0.48,
        t1: 0.0011,
        t2: 0.022,
        mass: 1.15,
    },
    Rubber {
        g: 0.20e6,
        density: 1090.,
        mus: 1.39,
        muk: 0.68,
        t1: 0.0032,
        t2: 0.065,
        mass: 0.92,
    },
    Rubber {
        g: 2.4e6,
        density: 1190.,
        mus: 0.83,
        muk: 0.39,
        t1: 0.00065,
        t2: 0.014,
        mass: 1.35,
    },
];
struct Shear {
    e: f64,
    b: f64,
    c: f64,
    u: f64,
    age: f64,
    stuck: bool,
    had: bool,
}
impl Shear {
    fn new() -> Self {
        Self {
            e: 0.,
            b: 0.,
            c: 0.,
            u: 0.,
            age: 0.,
            stuck: true,
            had: false,
        }
    }
    fn sample(
        &mut self,
        drive: f64,
        normal: f64,
        k: f64,
        m: f64,
        adhesion: f64,
        rough: f64,
        surface: f64,
        rubber: Rubber,
        neighbor: f64,
    ) -> [f64; 5] {
        let dt = 1. / RATE;
        let a1 = (-dt / rubber.t1).exp();
        let a2 = (-dt / rubber.t2).exp();
        let recovery = 1. - (-dt / 0.0037).exp();
        if normal < 0.005 {
            self.e *= 0.991;
            self.b *= a1;
            self.c *= a2;
            self.u = drive;
            self.age = 0.;
            self.stuck = false;
            self.had = false;
            return [0., 0., 0., 0., self.e];
        }
        if !self.had {
            self.u = 0.;
            self.age = 0.18;
            self.stuck = true;
            self.had = true;
        }
        let muk = rubber.muk * (1. + 0.22 * rough * surface);
        let mus = muk
            + (rubber.mus - rubber.muk)
                * adhesion
                * (0.22 + 0.78 * self.age)
                * (1. + 0.28 * rough * surface);
        let fs = (mus * normal).max(0.04);
        let de = dt * (drive - self.u);
        self.e += de;
        self.b = a1 * self.b + de * 0.5 * (1. + a1);
        self.c = a2 * self.c + de * 0.5 * (1. + a2);
        let hard = 1. + (14500. * self.e * self.e).min(2.4);
        let traction = k * (self.e * hard + 0.52 * self.b + 0.29 * self.c)
            + 0.055 * (k * m).sqrt() * (drive - self.u)
            + 0.11 * k * (self.e - neighbor);
        let force;
        if self.stuck && traction.abs() <= fs {
            force = traction;
            self.u = 0.;
            self.age += (1. - self.age) * recovery;
        } else {
            let mut direction = if self.u > 1e-6 || (self.u.abs() <= 1e-6 && traction >= 0.) {
                1.
            } else {
                -1.
            };
            let slip = self.u.abs();
            let mut fk = normal
                * (muk
                    + (mus - muk) / (1. + (slip / (0.045 + 0.075 * (1. - adhesion))).powi(2))
                    + 0.025 * slip.min(12.));
            if self.stuck {
                fk = normal * (muk + 0.25 * (mus - muk));
                self.stuck = false;
            }
            let trial = self.u + dt * (traction - direction * fk) / m;
            if trial * direction <= 0. && traction.abs() <= fs {
                self.u = 0.;
                force = traction;
                self.stuck = true;
            } else if trial * direction <= 0. {
                direction = if traction >= 0. { 1. } else { -1. };
                force = direction * fk.min(0.98 * traction.abs());
                self.u = dt * (traction - force) / m;
            } else {
                force = direction * fk;
                self.u = trial;
            }
            self.u = self.u.clamp(-25., 25.);
            self.age = (self.age
                / (1. + dt * self.u.abs() / (0.00013 + 0.00016 * (1. - adhesion))))
                .max(0.);
        }
        [
            force,
            self.u,
            if self.stuck { 1. } else { 0. },
            (force * self.u).abs(),
            self.e,
        ]
    }
}
struct Model {
    rubber: Rubber,
    patches: [Shear; 2],
    body: Body,
    scene: Acoustic,
    ceiling: Ceiling,
    filters: [Filter; 4],
    rng: Rng,
    surface_phase: [[f64; 5]; 2],
    params: [f64; 12],
    phase: f64,
    travel: f64,
    neighbor: [f64; 2],
    vmetal: f64,
    last_slip: [f64; 2],
    last_force: [f64; 2],
    last_normal: f64,
    load: f64,
    slip: f64,
    stick: f64,
    peak: f64,
    controls: Box<[[f64; 12]; B]>,
    travel_samples: Box<[f64; B]>,
    compression: Box<[f64; B]>,
    forces: Box<[[f64; B]; 4]>,
    slips: Box<[[f64; B]; 2]>,
    powers: Box<[f64; B]>,
    source: Box<[[f64; 5]; B]>,
    steel: Box<[[f64; 2]; B]>,
    pressure: Box<[[f64; 2]; B]>,
    filter_input: Box<[f64; B]>,
    filtered: Box<[[f64; B]; 4]>,
}
impl Model {
    fn new(key: [usize; 3]) -> Self {
        let [rubber, steel, space] = key;
        let bank = bank();
        let mut rng = Rng::new(4207);
        let surface_phase = std::array::from_fn(|_| std::array::from_fn(|_| rng.uniform() * TAU));
        Self {
            rubber: RUBBERS[rubber],
            patches: [Shear::new(), Shear::new()],
            body: Body::new(bank.bodies[steel].clone()),
            scene: Acoustic::new(room(steel * 3 + space)),
            ceiling: Ceiling::new(),
            filters: std::array::from_fn(|i| Filter::new(bank.filters[i].clone())),
            rng,
            surface_phase,
            params: DEFAULT,
            phase: 0.,
            travel: 0.,
            neighbor: [0.; 2],
            vmetal: 0.,
            last_slip: [0.; 2],
            last_force: [0.; 2],
            last_normal: 0.,
            load: 0.,
            slip: 0.,
            stick: 0.,
            peak: 0.,
            controls: Box::new([[0.; 12]; B]),
            travel_samples: Box::new([0.; B]),
            compression: Box::new([0.; B]),
            forces: Box::new([[0.; B]; 4]),
            slips: Box::new([[0.; B]; 2]),
            powers: Box::new([0.; B]),
            source: Box::new([[0.; 5]; B]),
            steel: Box::new([[0.; 2]; B]),
            pressure: Box::new([[0.; 2]; B]),
            filter_input: Box::new([0.; B]),
            filtered: Box::new([[0.; B]; 4]),
        }
    }
    fn block(&mut self, target: [f64; 12], out: &mut [[f64; 2]; B]) {
        let mut phase = 0.;
        let mut travel = 0.;
        for i in 0..B {
            let p = std::array::from_fn(|j| {
                self.params[j] + ((target[j] - self.params[j]) / B as f64) * (i + 1) as f64
            });
            self.controls[i] = p;
            phase += p[7] / RATE;
            travel += p[1] / RATE;
            self.compression[i] = p[0] + p[6] * (TAU * (self.phase + phase)).sin();
            self.travel_samples[i] = self.travel + travel;
        }
        self.params = target;
        self.phase = (self.phase + phase).rem_euclid(1.);
        self.travel += travel;
        let feedback = (0.06 * self.vmetal).clamp(-0.22, 0.22);
        self.powers.fill(0.);
        self.slip = 0.;
        self.stick = 0.;
        let mut neighbor = [0.; 2];
        let wavelengths = [0.017, 0.0057, 0.0019, 0.00063, 0.00021];
        let weights = [0.34, 0.28, 0.19, 0.12, 0.07];
        let r = self.rubber;
        for side in 0..2 {
            for i in 0..B {
                let p = self.controls[i];
                let mut surface = 0.;
                for j in 0..5 {
                    let x = self.travel_samples[i] / wavelengths[j];
                    let weight = (0.34 * RATE * wavelengths[j] / p[1].max(0.001))
                        .powi(3)
                        .min(1.);
                    surface += (TAU * x + self.surface_phase[side][j]).sin() * weight * weights[j];
                }
                let eps = (self.compression[i]
                    + if side == 0 { -1. } else { 1. } * p[8] * 0.055
                    + 0.025 * p[3] * surface)
                    .clamp(0., 0.55);
                let lam = 1. - eps;
                let area = PI * (p[4] * 0.001).powi(2);
                let h = p[5] * 0.001;
                let normal = r.g * area * 0.5 * (lam.powi(-2) - lam) * p[10];
                let k = r.g * area * 0.5 / (h * lam * lam)
                    * (1. + if side == 0 { -0.08 } else { 0.08 });
                let mass =
                    (r.density * area * 0.5 * h * r.mass * if side == 0 { 0.80 } else { 1.13 })
                        .max(k / (TAU * 4200.).powi(2));
                let q = self.patches[side].sample(
                    p[1] - feedback,
                    normal,
                    k,
                    mass,
                    p[2],
                    p[3],
                    surface,
                    r,
                    self.neighbor[1 - side],
                );
                self.forces[side * 2][i] = normal;
                self.forces[side * 2 + 1][i] = q[0];
                self.slips[side][i] = q[1];
                self.powers[i] += q[3];
                self.slip += q[1].abs();
                self.stick += q[2];
                if i >= B - 64 {
                    neighbor[side] += q[4] / 64.;
                }
            }
        }
        self.neighbor = neighbor;
        self.slip /= (B * 2) as f64;
        self.stick /= (B * 2) as f64;
        self.body.render(&self.forces, &mut self.steel);
        self.vmetal = if self.body.velocity.is_finite() {
            self.body.velocity
        } else {
            0.
        };
        self.load = 0.;
        self.peak = 0.;
        for i in 0..B {
            let normal = self.forces[0][i] + self.forces[2][i];
            self.load += normal / B as f64;
            self.peak = self.peak.max(normal);
            self.filter_input[i] = self.forces[1][i] + self.forces[3][i] + 0.21 * normal;
        }
        self.filters[0].run(&self.filter_input, &mut self.filtered[0]);
        let mut previous_force = self.last_force[0] + self.last_force[1];
        let mut previous_normal = self.last_normal;
        for i in 0..B {
            let force = self.forces[1][i] + self.forces[3][i];
            let normal = self.forces[0][i] + self.forces[2][i];
            self.filter_input[i] = (force - previous_force) + 0.47 * (normal - previous_normal);
            previous_force = force;
            previous_normal = normal;
        }
        self.last_normal = previous_normal;
        self.last_force = [self.forces[1][B - 1], self.forces[3][B - 1]];
        self.filters[1].run(&self.filter_input, &mut self.filtered[1]);
        for i in 0..B {
            self.filter_input[i] =
                self.rng.normal() * self.powers[i].max(0.).sqrt() * self.controls[i][3];
        }
        self.filters[2].run(&self.filter_input, &mut self.filtered[2]);
        let mut previous_slip = self.last_slip;
        for i in 0..B {
            let a = self.slips[0][i] - previous_slip[0];
            let b = self.slips[1][i] - previous_slip[1];
            previous_slip = [self.slips[0][i], self.slips[1][i]];
            self.filter_input[i] = a + b;
            self.source[i][2] = 0.055 * a;
            self.source[i][3] = 0.055 * b;
        }
        self.last_slip = previous_slip;
        self.filters[3].run(&self.filter_input, &mut self.filtered[3]);
        for i in 0..B {
            self.source[i][0] = self.steel[i][0] * self.controls[i][11] * 1.4;
            self.source[i][1] = self.steel[i][1] * self.controls[i][11] * 1.4;
            self.source[i][2] += 0.21 * self.filtered[3][i];
            self.source[i][3] += 0.21 * self.filtered[3][i];
            self.source[i][4] = 0.048 * self.filtered[0][i]
                + 0.13 * self.filtered[1][i]
                + 0.027 * self.filtered[2][i];
        }
        self.scene.block(&self.source, &mut self.pressure);
        for i in 0..B {
            let y = self
                .ceiling
                .sample(self.pressure[i].map(|v| v * self.controls[i][9] / 1.2));
            out[i] = y.map(|v| (0.96 * (v / 0.96).tanh() * 32767.).round_ties_even() / 32768.);
        }
    }
}
/// Each voice owns its continuous contact state. The fixed prototype clock
/// is reconstructed at the host rate; MIDI changes the normal-motion actuator.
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
        let patch = Patch::new(Engine::Elasticized);
        let key = [0, 0, 1];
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
            .zip(super::SPECS[Engine::Elasticized as usize])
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
        let key = std::array::from_fn(|i| p.values[11 + i] as usize);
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
        self.pitch = hz.map(|h| h.clamp(0., 900.));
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
            let mut target = std::array::from_fn(|i| {
                self.patch.values[match i {
                    10 => 14,
                    11 => 10,
                    _ => i,
                }]
            });
            if let Some(hz) = self.pitch {
                target[7] = hz;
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
        View {
            a: self
                .model
                .patches
                .iter()
                .flat_map(|p| {
                    [
                        p.e,
                        p.b,
                        p.c,
                        p.u,
                        p.age,
                        if p.stuck { 1. } else { 0. },
                        if p.had { 1. } else { 0. },
                    ]
                })
                .collect(),
            b: vec![
                self.model.load,
                self.model.slip,
                self.model.stick,
                self.model.body.data.mass,
                self.model.vmetal,
                self.model.phase,
                self.model.travel,
                self.key[1] as f64,
                self.model.params[0],
                self.model.params[10],
            ],
            info: format!(
                "Elasticized · {:.1} N · {:.0}% stick · {:.2} m/s slip · {:.2} kg steel",
                self.model.load,
                100. * self.model.stick,
                self.model.slip,
                self.model.body.data.mass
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
            serde_json::from_str(include_str!("../../reference/elasticized/provenance.json"))
                .unwrap();
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("reference/elasticized");
        let param_keys = [
            "compression",
            "speed",
            "adhesion",
            "roughness",
            "radius",
            "thickness",
            "motion",
            "rate",
            "tilt",
            "volume",
            "contact",
            "ring",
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
                index("rubbers", case["rubber"].as_str().unwrap()),
                index("steels", case["steel"].as_str().unwrap()),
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
            let mut strain = 0f64;
            let mut metal = 0f64;
            for block in 0..80 {
                target[10] = if block < 2 || block >= 60 { 0. } else { 1. };
                if block == 40 {
                    target[0] *= 0.8;
                    target[1] *= 1.2;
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
                    strain = strain.max(
                        (m.patches[side].e - states[block]["patches"][side]["e"].as_f64().unwrap())
                            .abs(),
                    );
                }
                metal = metal.max((m.vmetal - states[block]["vmetal"].as_f64().unwrap()).abs());
            }
            let rms = (square / (80 * B * 2) as f64).sqrt();
            eprintln!("Elasticized {name}: rms {rms:.9}, max {max:.9}, strain {strain:.12}, metal {metal:.12}");
            assert!(rms < 0.000005 && max <= 1. / 32768., "{name} PCM parity");
            assert!(
                strain < 1e-11 && metal < 1e-11,
                "{name} physical feedback parity"
            );
        }
    }
    #[test]
    fn all_rubbers_steels_and_spaces_are_finite_at_extremes() {
        let mut out = [[0.; 2]; B];
        for rubber in 0..4 {
            for steel in 0..4 {
                for space in 0..3 {
                    let mut m = Model::new([rubber, steel, space]);
                    let mut p = [0.55, 6., 1., 1., 13., 3., 0.55, 900., 1., 1., 1., 1.];
                    for step in 0..12 {
                        if step == 4 {
                            p[0] = -0.05;
                            p[1] = 0.;
                            p[4] = 3.;
                            p[5] = 20.;
                            p[2] = 0.;
                            p[6] = 0.;
                        }
                        if step == 8 {
                            p[10] = 0.;
                        }
                        m.block(p, &mut out);
                        assert!(out
                            .iter()
                            .flatten()
                            .all(|x| x.is_finite() && x.abs() <= 0.96001));
                        assert!(m
                            .body
                            .z
                            .iter()
                            .all(|z| z.re.is_finite() && z.im.is_finite()));
                        for patch in &m.patches {
                            assert!(
                                patch.e.is_finite() && patch.u.is_finite() && patch.age.is_finite()
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn unloading_retains_mechanical_state_and_reset_is_fresh() {
        let mut m = Model::new([0, 0, 1]);
        let mut p = DEFAULT;
        p[10] = 1.;
        let mut out = [[0.; 2]; B];
        for _ in 0..8 {
            m.block(p, &mut out);
        }
        assert!(m.patches.iter().all(|p| p.had));
        let travel = m.travel;
        let e = m.patches[0].e;
        p[10] = 0.;
        m.block(p, &mut out);
        m.block(p, &mut out);
        assert!(m.travel > travel);
        assert_eq!(m.load, 0.);
        assert_eq!(m.slip, 0.);
        assert!(m.forces.iter().flatten().all(|f| *f == 0.));
        assert!(m.patches.iter().all(|p| !p.had && p.age == 0.));
        assert!(m.patches[0].e.abs() < e.abs());
        assert!(m.body.z.iter().any(|z| z.norm() > 1e-14));
        let mut instrument = Instrument::new(48000.);
        instrument.action(Action::Trigger(1.));
        for _ in 0..B * 3 {
            instrument.sample();
        }
        instrument.action(Action::Reset);
        assert_eq!(instrument.generated, 0);
        assert_eq!(instrument.model.travel, 0.);
        assert!(instrument.model.patches.iter().all(|p| p.e == 0. && !p.had));
    }
    #[test]
    fn host_rates_midi_clock_and_live_control_continuity() {
        for rate in [8000., 44100., 48000., 96000., 192000.] {
            let mut e = Instrument::new(rate);
            e.action(Action::Note(69, true, 1.));
            for _ in 0..(rate * 0.035) as usize {
                assert!(e.sample().iter().all(|x| x.is_finite()));
            }
            assert_eq!(e.model.params[7], 440.);
            assert_eq!(e.model.params[10], 1.);
            let n = e.generated as f64;
            let expected = (n * 440. / RATE - (440. - 2.) * 255.5 / RATE).fract();
            assert!((e.model.phase - expected).abs() < 1e-8);
            let old = e.model.patches[0].e;
            let phase = e.model.phase;
            let mut patch = e.patch;
            patch.values[2] = 0.4;
            patch.values[3] = 0.8;
            e.configure(patch);
            assert_eq!(e.model.phase, phase);
            assert_eq!(e.model.patches[0].e, old);
            e.action(Action::Note(69, false, 0.));
            let generated = e.generated;
            while e.generated == generated {
                e.sample();
            }
            assert_eq!(e.model.params[10], 0.);
        }
    }
}
