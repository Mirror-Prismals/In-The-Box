//! Katana: native continuous ContactField. Coefficients are generated from the
//! supplied structural solver; all excitation, motion and audio are live.
use super::{Action, Engine, Patch, View};
use rustfft::{num_complex::Complex64 as C, Fft, FftPlanner};
use std::f64::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};
const RATE: f64 = 48000.;
const B: usize = 512;
const N: usize = 1024;
struct Reader {
    bytes: Vec<u8>,
    at: usize,
}
impl Reader {
    fn compressed(bytes: &[u8]) -> Self {
        Self {
            bytes: miniz_oxide::inflate::decompress_to_vec_zlib(bytes)
                .expect("embedded Katana coefficients"),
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
struct Modal {
    rotation: C,
    drive: [C; 2],
    read: [C; 2],
}
struct Body {
    mass: f64,
    radius: f64,
    young: f64,
    nu: f64,
    local_scale: f64,
    pos: f64,
    modes: Vec<Modal>,
    instant: [[f64; 2]; 2],
    local: Vec<f64>,
}
fn bodies() -> &'static Vec<Arc<Body>> {
    static DATA: OnceLock<Vec<Arc<Body>>> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut r = Reader::compressed(include_bytes!("data/katana/bodies.z"));
        let n = r.u32();
        (0..n)
            .map(|_| {
                let mass = r.f64();
                let _hardness = r.f64();
                let radius = r.f64();
                let young = r.f64();
                let nu = r.f64();
                let local_scale = r.f64();
                let pos = r.f64();
                let count = r.u32();
                let mut instant = [[0.; 2]; 2];
                let modes = (0..count)
                    .map(|_| {
                        let freq = r.f64();
                        let loss = r.f64();
                        let mm = r.f64();
                        let normal = r.f64();
                        let tangent = r.f64();
                        let rad = [C::new(r.f64(), r.f64()), C::new(r.f64(), r.f64())];
                        let wd = ((TAU * freq).powi(2) - loss * loss).sqrt();
                        let pole = C::new(-loss, wd);
                        let rotation = (pole / RATE).exp();
                        let factor = C::new(1., loss / wd);
                        let response = (rotation - C::new(1., 0.)) / pole;
                        let drive = [response * (normal / mm), response * (tangent / mm)];
                        let read = rad.map(|v| v * factor * (rotation - C::new(1., 0.)) * RATE);
                        for ch in 0..2 {
                            for axis in 0..2 {
                                instant[ch][axis] += (rad[ch] * RATE * factor * drive[axis]).re;
                            }
                        }
                        Modal {
                            rotation,
                            drive,
                            read,
                        }
                    })
                    .collect();
                let local = r.vec();
                Arc::new(Body {
                    mass,
                    radius,
                    young,
                    nu,
                    local_scale,
                    pos,
                    modes,
                    instant,
                    local,
                })
            })
            .collect()
    })
}
struct Fir {
    h: Vec<f64>,
    history: Vec<f64>,
    at: usize,
}
impl Fir {
    fn new(h: Vec<f64>) -> Self {
        let n = h.len();
        Self {
            h,
            history: vec![0.; n],
            at: 0,
        }
    }
    fn sample(&mut self, x: f64) -> f64 {
        self.at = if self.at == 0 {
            self.h.len() - 1
        } else {
            self.at - 1
        };
        self.history[self.at] = x;
        let split = self.h.len() - self.at;
        self.h[..split]
            .iter()
            .zip(&self.history[self.at..])
            .map(|(a, b)| a * b)
            .sum::<f64>()
            + self.h[split..]
                .iter()
                .zip(&self.history[..self.at])
                .map(|(a, b)| a * b)
                .sum::<f64>()
    }
}
struct BodyState {
    body: Arc<Body>,
    z: Vec<C>,
    local_n: Fir,
    local_t: Fir,
}
impl BodyState {
    fn new(body: Arc<Body>) -> Self {
        Self {
            z: vec![C::default(); body.modes.len()],
            local_n: Fir::new(body.local.clone()),
            local_t: Fir::new(body.local.clone()),
            body,
        }
    }
    fn sample(&mut self, force: f64, tangent: f64) -> [f64; 2] {
        let b = &self.body;
        let mut out = [0.; 2];
        for (z, m) in self.z.iter_mut().zip(&b.modes) {
            for ch in 0..2 {
                out[ch] += (m.read[ch] * *z).re;
            }
            *z = *z * m.rotation + m.drive[0] * force + m.drive[1] * tangent;
        }
        let weight = (2. * b.pos - 0.5).clamp(0., 1.);
        let local_n = self.local_n.sample(force) * b.local_scale;
        let local_t = self.local_t.sample(tangent) * b.local_scale * 0.17;
        for ch in 0..2 {
            let split = if ch == 0 { 1. - weight } else { weight };
            out[ch] = ((out[ch] as f32 as f64)
                + split * (local_n + local_t)
                + b.instant[ch][0] * force
                + b.instant[ch][1] * tangent) as f32 as f64;
        }
        out
    }
}
struct Rng {
    state: [u32; 624],
    index: usize,
    cached: Option<f64>,
}
impl Rng {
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
fn packets(key: usize) -> ([Fir; 4], Rng) {
    let bank = include_bytes!("data/katana/packets.bin");
    let word = |i: usize| u32::from_le_bytes(bank[i..i + 4].try_into().unwrap()) as usize;
    let count = word(0);
    let base = 4 + (count + 1) * 4;
    let lo = word(4 + key * 4);
    let hi = word(8 + key * 4);
    let mut r = Reader::compressed(&bank[base + lo..base + hi]);
    let filters = std::array::from_fn(|_| Fir::new(r.vec()));
    let state = std::array::from_fn(|_| r.u32() as u32);
    let index = r.u32();
    let cached = r.u32() != 0;
    let value = r.f64();
    (
        filters,
        Rng {
            state,
            index,
            cached: cached.then_some(value),
        },
    )
}
struct Room {
    parts: usize,
    kernel: Vec<C>,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    scratch: usize,
}
struct Rooms {
    room: Vec<Arc<Room>>,
    friction: Vec<f64>,
}
fn rooms() -> &'static Rooms {
    static DATA: OnceLock<Rooms> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut r = Reader::compressed(include_bytes!("data/katana/rooms.z"));
        let count = r.u32();
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(N);
        let inverse = planner.plan_fft_inverse(N);
        let scratch = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        let mut temp = vec![C::default(); scratch];
        let room = (0..count)
            .map(|_| {
                let len = r.u32();
                let parts = len.div_ceil(B);
                let mut kernel = vec![C::default(); 10 * parts * N];
                for channel in 0..10 {
                    for i in 0..len {
                        kernel[(channel * parts + i / B) * N + i % B] = C::new(r.f64(), 0.);
                    }
                }
                for block in kernel.chunks_mut(N) {
                    forward.process_with_scratch(block, &mut temp);
                }
                Arc::new(Room {
                    parts,
                    kernel,
                    forward: forward.clone(),
                    inverse: inverse.clone(),
                    scratch,
                })
            })
            .collect();
        let friction = r.vec();
        Rooms { room, friction }
    })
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
        old.map(|v| ((v * gain).clamp(-0.98, 0.98) * 32767.).round_ties_even() / 32768.)
    }
}
struct Model {
    bodies: [BodyState; 2],
    filters: [Fir; 4],
    rng: Rng,
    friction: Fir,
    ears: Acoustic,
    ceiling: Ceiling,
    k: f64,
    radius: f64,
    mass: f64,
    params: [f64; 8],
    phase: f64,
    micro: f64,
    held: f64,
    last_force: f64,
    source: Box<[[f64; 5]; B]>,
    pressure: Box<[[f64; 2]; B]>,
}
impl Model {
    fn new(key: [usize; 5]) -> Self {
        let [pair, ma, sa, mb, sb] = key;
        let variants = [(0, 1), (2, 3), (0, 3)][pair];
        let a = bodies()[variants.0 * 24 + ma * 4 + sa].clone();
        let b = bodies()[variants.1 * 24 + mb * 4 + sb].clone();
        let radius = 1. / (1. / a.radius + 1. / b.radius);
        let young = 1. / ((1. - a.nu * a.nu) / a.young + (1. - b.nu * b.nu) / b.young);
        let k = 4. / 3. * young * radius.sqrt();
        let mass = 1. / (1. / a.mass + 1. / b.mass);
        let packet = ((((pair * 6 + ma) * 4 + sa) * 6 + mb) * 4) + sb;
        let (filters, rng) = packets(packet);
        let rooms = rooms();
        Self {
            bodies: [BodyState::new(a), BodyState::new(b)],
            filters,
            rng,
            friction: Fir::new(rooms.friction.clone()),
            ears: Acoustic::new(rooms.room[pair].clone()),
            ceiling: Ceiling::new(),
            k,
            radius,
            mass,
            params: [-0.55, 1., 2., 10., 61., 0.32, 0.035, 0.75],
            phase: 0.,
            micro: 0.,
            held: 0.,
            last_force: 0.,
            source: Box::new([[0.; 5]; B]),
            pressure: Box::new([[0.; 2]; B]),
        }
    }
    fn block(&mut self, target: [f64; 8], out: &mut [[f64; 2]; B]) {
        let mut volume = [0.; B];
        let mut phase_sum = 0.;
        let mut micro_sum = 0.;
        let decay = (-1. / (0.0035 * RATE)).exp();
        // NumPy draws the whole uniform vector before drawing the Gaussian vector.
        let uniform: [f64; B] = std::array::from_fn(|_| 2. * self.rng.uniform() - 1.);
        let mut tangents = [0.; B];
        for i in 0..B {
            let t = i as f64 / (B - 1) as f64;
            let p: [f64; 8] =
                std::array::from_fn(|j| self.params[j] + t * (target[j] - self.params[j]));
            volume[i] = p[7];
            phase_sum += p[2] / RATE;
            let phase = self.phase + phase_sum;
            let compression = ((p[0] + p[1] * (TAU * phase).cos()) / p[6].max(0.002)).clamp(0., 1.);
            let angle = p[4] * PI / 180.;
            let v = p[3] * angle.sin();
            let delta = (1.25 * self.mass * v * v / self.k).powf(0.4);
            let peak = self.k * delta.powf(1.5) / (1. + delta / (0.0015 + self.radius * 0.15));
            micro_sum += (430. + 2900. * compression + 75. * p[3]) / RATE;
            let micro = TAU * (self.micro + micro_sum);
            let rough = 0.5 + 0.27 * micro.sin() + 0.13 * (2. * micro).sin() + 0.1 * uniform[i];
            let force = peak * compression.powf(1.5) * (1. - p[5] + p[5] * rough);
            let tangent = 0.22 * p[5] * force * angle.cos() * micro.sin();
            tangents[i] = tangent;
            let old = self.held * decay;
            let launch = (force - old).max(0.);
            self.held = old.max(force);
            self.last_force = force;
            let a = self.bodies[0].sample(force, tangent);
            let b = self.bodies[1].sample(-force, -tangent);
            let mut src = [a[0], a[1], b[0], b[1], 0.];
            for side in 0..2 {
                let scatter = self.filters[side * 2 + 1].sample(launch);
                let pos = self.bodies[side].body.pos;
                let w = ((pos - 0.25) * 2.).clamp(0., 1.);
                src[side * 2] += scatter * (1. - w);
                src[side * 2 + 1] += scatter * w;
                src[4] += self.filters[side * 2].sample(launch);
            }
            self.source[i] = src;
        }
        self.params = target;
        self.phase = (self.phase + phase_sum).rem_euclid(1.);
        self.micro = (self.micro + micro_sum).rem_euclid(1.);
        for i in 0..B {
            self.source[i][4] +=
                0.00012 * self.friction.sample(self.rng.normal() * tangents[i].abs());
        }
        self.ears.block(&self.source, &mut self.pressure);
        for i in 0..B {
            out[i] = self
                .ceiling
                .sample(self.pressure[i].map(|v| v / 7. * volume[i]));
        }
    }
}

/// Each voice owns its continuous mechanical state. The fixed prototype clock
/// is reconstructed at the host rate; MIDI changes the actuator, not the metal.
pub struct Instrument {
    patch: Patch,
    pitch: Option<f64>,
    model: Model,
    key: [usize; 5],
    rate: f64,
    time: f64,
    generated: usize,
    ring: Box<[[f64; 2]]>,
    block: Box<[[f64; 2]; B]>,
    sinc: Vec<f64>,
    fault: bool,
    quiet: bool,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        let patch = Patch::new(Engine::Katana);
        let key = [0, 0, 0, 0, 0];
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
        }
    }
    fn reset(&mut self) {
        self.model = Model::new(self.key);
        self.time = 0.;
        self.generated = 0;
        self.ring.fill([0.; 2]);
        self.fault = false;
        self.quiet = false;
    }
    pub fn configure(&mut self, mut p: Patch) {
        for (v, s) in p
            .values
            .iter_mut()
            .zip(super::SPECS[Engine::Katana as usize])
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
        let key = std::array::from_fn(|i| p.values[8 + i] as usize);
        self.patch = p;
        if key != self.key {
            self.key = key;
            self.reset();
        }
    }
    pub fn set_midi_pitch(&mut self, hz: Option<f64>) {
        self.pitch = hz.map(|h| h.clamp(0., 1200.));
    }
    pub fn action(&mut self, a: Action) {
        match a {
            Action::Reset | Action::TransportReset => self.reset(),
            Action::Quiet => self.quiet = true,
            Action::Trigger(_) => self.quiet = false,
            Action::Note(n, true, _) => {
                self.set_midi_pitch(Some(440. * 2f64.powf((n as f64 - 69.) / 12.)));
                self.quiet = false;
            }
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
                target[2] = hz;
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
            a: vec![
                self.model.phase,
                self.model.last_force,
                self.patch.values[0],
                self.patch.values[1],
                self.key[2] as f64,
                self.key[4] as f64,
            ],
            info: format!(
                "Katana · continuous metal contact · {:.2} Hz · {:.1} N",
                self.pitch.unwrap_or(self.patch.values[2]),
                self.model.last_force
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
    fn python_reference() {
        for (key, reference) in [
            (
                [0, 0, 0, 0, 0],
                include_bytes!("../../reference/katana/swords.i16le").as_slice(),
            ),
            (
                [1, 0, 1, 0, 1],
                include_bytes!("../../reference/katana/pipes.i16le").as_slice(),
            ),
            (
                [2, 0, 0, 0, 1],
                include_bytes!("../../reference/katana/mixed.i16le").as_slice(),
            ),
        ] {
            let mut m = Model::new(key);
            let mut out = [[0.; 2]; B];
            let mut target = [-0.55, 1., 2., 10., 61., 0.32, 0.035, 0.75];
            let mut square = 0.;
            let mut maximum = 0f64;
            for block in 0..16 {
                if block == 6 {
                    target[0] = 0.04;
                    target[1] = 0.;
                    target[2] = 0.;
                    target[5] = 0.8;
                }
                if block == 11 {
                    target[0] = -0.5;
                    target[5] = 0.;
                }
                m.block(target, &mut out);
                for (i, frame) in out.iter().enumerate() {
                    for c in 0..2 {
                        let index = ((block * B + i) * 2 + c) * 2;
                        let expected =
                            i16::from_le_bytes(reference[index..index + 2].try_into().unwrap())
                                as f64
                                / 32768.;
                        let error = (frame[c] - expected).abs();
                        square += error * error;
                        maximum = maximum.max(error);
                    }
                }
            }
            let rms = (square / (16 * B * 2) as f64).sqrt();
            eprintln!("Katana {key:?}: max {maximum}, rms {rms}");
            assert!(rms < 0.000005 && maximum <= 1. / 32768.);
        }
    }
    #[test]
    fn host_rates_preserve_actuator_clock_and_control_changes_preserve_phase() {
        for rate in [8000., 44100., 48000., 96000., 192000.] {
            let mut e = Instrument::new(rate);
            for _ in 0..(rate * 0.03) as usize {
                assert!(e.sample().iter().all(|x| x.is_finite()));
            }
            let native = e.generated as f64;
            assert!((e.model.phase - (native * 2. / RATE).fract()).abs() < 1e-10);
            let phase = e.model.phase;
            let mut patch = e.patch;
            patch.values[0] = 0.02;
            patch.values[5] = 0.9;
            e.configure(patch);
            assert_eq!(e.model.phase, phase);
            e.set_midi_pitch(Some(440.));
            let before = e.generated;
            while e.generated == before {
                e.sample();
            }
            assert_eq!(e.model.params[2], 440.);
        }
    }
    #[test]
    fn material_and_shape_choices_are_live_and_finite() {
        let mut energies = Vec::new();
        for material in 0..6 {
            for shape in 0..4 {
                let mut m = Model::new([material % 3, material, shape, 5 - material, 3 - shape]);
                let mut out = [[0.; 2]; B];
                let mut energy = 0.;
                for _ in 0..3 {
                    m.block([-0.55, 1., 1200., 40., 90., 1., 0.002, 1.], &mut out);
                    for x in out.iter().flatten() {
                        assert!(x.is_finite() && x.abs() <= 0.981);
                        energy += x * x;
                    }
                }
                energies.push(energy);
            }
        }
        assert!(energies.iter().all(|x| *x > 0.));
        assert!(energies.windows(2).any(|w| (w[0] - w[1]).abs() > 0.01));
    }
    #[test]
    fn static_texture_free_load_keeps_force_and_motion_stationary() {
        let mut m = Model::new([0, 0, 0, 0, 0]);
        let mut out = [[0.; 2]; B];
        for _ in 0..4 {
            m.block([0.04, 0., 0., 10., 61., 0., 0.035, 0.75], &mut out);
        }
        let force = m.last_force;
        let phase = m.phase;
        m.block([0.04, 0., 0., 10., 61., 0., 0.035, 0.75], &mut out);
        assert_eq!(m.phase, phase);
        assert_eq!(m.last_force, force);
    }
}
