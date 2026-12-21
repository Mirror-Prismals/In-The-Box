//! Native port of monstrous_moonshine.py. Reference JavaScript and exact tables
//! live alongside this module. Display refresh uses a deterministic 95 ms clock.
use super::{Action, Engine, Patch, View};
use std::{f64::consts::TAU, sync::OnceLock};
mod masks {
    include!("data/moonshine_masks.rs");
}
const H: usize = 48;
const N: usize = 196883;
const T: usize = 299;
const L: usize = 98280;
const S: usize = 4096;
const W: usize = 2048;
struct Tables {
    orders: [usize; 12],
    ratios: [[f64; H]; 12],
    signs: [Vec<i8>; 2],
    bins: [Vec<usize>; 2],
    counts: [[usize; H]; 2],
    basis: Vec<(f64, f64)>,
}
fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("data/moonshine.json")).unwrap();
        let mut t = Tables {
            orders: std::array::from_fn(|i| data["classes"][i]["p"].as_u64().unwrap() as usize),
            ratios: std::array::from_fn(|i| {
                std::array::from_fn(|h| data["classes"][i]["ratio"][h].as_f64().unwrap())
            }),
            signs: std::array::from_fn(|_| vec![0; N]),
            bins: std::array::from_fn(|_| vec![0; N]),
            counts: [[0; H]; 2],
            basis: Vec::with_capacity(W * H),
        };
        let mut seed = 0x7f43a3b1u32;
        let mut rand = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for side in 0..2 {
            for i in 0..N {
                t.signs[side][i] = if rand() & 1 != 0 { 1 } else { -1 };
                let b = rand() as usize % H;
                t.bins[side][i] = b;
                t.counts[side][b] += 1;
            }
        }
        for k in 0..W {
            for h in 1..=H {
                let (s, c) = (TAU * k as f64 * h as f64 / W as f64).sin_cos();
                t.basis.push((c, s));
            }
        }
        t
    })
}
fn parity(x: u32) -> u32 {
    x.count_ones() & 1
}
fn product(a: u32, b: u32) -> u32 {
    ((a ^ b) & 0xffffff)
        | ((((a >> 24) ^ (b >> 24) ^ parity(((a >> 12) & 4095) & (b & 4095))) & 1) << 24)
}
fn order(g: u32) -> usize {
    if g == 0 {
        1
    } else if parity((g & 4095) & ((g >> 12) & 4095)) != 0 {
        4
    } else {
        2
    }
}
fn trace(g: u32) -> i32 {
    let (x, z, c) = (g & 4095, (g >> 12) & 4095, g >> 24);
    T as i32
        + masks::MASKS
            .iter()
            .map(|&m| 1 - 2 * parity((m & x) ^ ((m >> 12) & z)) as i32)
            .sum::<i32>()
        + if x == 0 && z == 0 {
            (1 - 2 * c as i32) * 24 * S as i32
        } else {
            0
        }
}
struct Probe {
    group: u32,
    trace: i32,
    order: usize,
    weights: [f64; 4],
    acc: [[f64; H]; 2],
}
impl Probe {
    fn new(g: u32) -> Self {
        let t = tables();
        let (x, z, c) = ((g & 4095) as usize, ((g >> 12) & 4095) as usize, g >> 24);
        let mut acc = [[0.; H]; 2];
        for i in 0..T {
            for j in 0..2 {
                acc[j][t.bins[j][i]] += 1.;
            }
        }
        for (i, &m) in masks::MASKS.iter().enumerate() {
            let s = 1. - 2. * parity((m & x as u32) ^ ((m >> 12) & z as u32)) as f64;
            for j in 0..2 {
                acc[j][t.bins[j][T + i]] += s;
            }
        }
        for b in (T + L..N).step_by(S) {
            for i in 0..S {
                let k = b + i;
                let q = b + (i ^ x);
                let s = 1. - 2. * (parity(((i ^ x) & z) as u32) ^ c) as f64;
                for j in 0..2 {
                    acc[j][t.bins[j][k]] += s * t.signs[j][k] as f64 * t.signs[j][q] as f64;
                }
            }
        }
        for j in 0..2 {
            for h in 0..H {
                acc[j][h] /= t.counts[j][h] as f64;
            }
        }
        let p = order(g);
        let tr = trace(g);
        let traces = [N as i32, tr, trace(product(g, g)), tr];
        let weights: [f64; 4] = std::array::from_fn(|j| {
            if j < p {
                (0..p)
                    .map(|k| traces[k] as f64 * (TAU * j as f64 * k as f64 / p as f64).cos())
                    .sum::<f64>()
                    / p as f64
            } else {
                0.
            }
        });
        // JavaScript rounds the multiplicity after division by the order.
        let weights = std::array::from_fn(|j| {
            if j < p {
                (weights[j]).round() / N as f64
            } else {
                0.
            }
        });
        Self {
            group: g,
            trace: tr,
            order: p,
            weights,
            acc,
        }
    }
}
fn orbit(cls: usize, h: usize, s: f64, focus: f64, pr: &Probe) -> (f64, f64) {
    let t = tables();
    let p = if cls == 12 { pr.order } else { t.orders[cls] };
    if cls != 12 && p == 1 {
        return (1., 0.);
    }
    let r = if cls < 12 { t.ratios[cls][h - 1] } else { 0. };
    let b = r
        + (r.signum() * r.abs().powf(0.22))
            .max(-1. / (p - 1).max(1) as f64)
            .mul_add(focus, -r * focus);
    let mut out = (0., 0.);
    for k in 0..p {
        let w = if cls == 12 {
            pr.weights[k]
        } else if k == 0 {
            (1. + (p - 1) as f64 * b) / p as f64
        } else {
            (1. - b) / p as f64
        };
        let theta = TAU
            * (if k > p / 2 {
                k as i32 - p as i32
            } else {
                k as i32
            }) as f64
            / p as f64;
        out.0 += w * (theta * s).cos();
        out.1 += w * (theta * s).sin();
    }
    out
}
pub struct Instrument {
    sr: f64,
    patch: Patch,
    probe: Probe,
    pitch: Option<f64>,
    hz: f64,
    phase: f64,
    clock: u64,
    waves: [Vec<[f64; 2]>; 2],
    active: usize,
    fade_start: u64,
    initialized: bool,
    spectrum: [[f64; H]; 2],
    dirty: bool,
    muted: bool,
    level: f64,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        Self {
            sr,
            patch: Patch::new(Engine::Moonshine),
            probe: Probe::new(4097),
            pitch: None,
            hz: 110.,
            phase: 0.,
            clock: 0,
            waves: std::array::from_fn(|_| vec![[0.; 2]; W]),
            active: 0,
            fade_start: 0,
            initialized: false,
            spectrum: [[0.; H]; 2],
            dirty: true,
            muted: false,
            level: 0.,
        }
    }
    pub fn configure(&mut self, p: Patch) {
        if p != self.patch {
            self.patch = p;
            self.dirty = true;
        }
    }
    pub fn set_midi_pitch(&mut self, hz: Option<f64>) {
        if self.pitch != hz {
            self.pitch = hz;
            self.dirty = true;
        }
    }
    pub fn action(&mut self, a: Action) {
        match a {
            Action::Reset | Action::TransportReset => {
                self.phase = 0.;
                self.clock = 0;
                self.initialized = false;
                self.level = 0.;
                self.dirty = true;
                self.muted = false;
            }
            Action::Quiet => self.muted = true,
            Action::Note(n, true, _) if n < 128 => {
                self.set_midi_pitch(Some(440. * 2f64.powf((n as f64 - 69.) / 12.)));
                self.muted = false;
            }
            Action::Trigger(_) => self.muted = false,
            _ => {}
        }
    }
    fn target_hz(&self) -> f64 {
        self.pitch
            .unwrap_or_else(|| 440. * 2f64.powf((self.patch.values[13] - 69.) / 12.))
    }
    fn update(&mut self) {
        let p = self.patch.values;
        // Coalesce subgroup automation on the source's refresh clock. A probe
        // visits all 196,883 coordinates and must not run per control quantum.
        let g = (p[12].round().clamp(0., 16777215.) as u32)
            | ((p[14].round().clamp(0., 1.) as u32) << 24);
        if g != self.probe.group {
            self.probe = Probe::new(g);
        }
        let cls = p[0].round().clamp(0., 12.) as usize;
        let hz = self.target_hz();
        let phase = p[3] + 0.55 * p[7] * (self.clock as f64 / self.sr * TAU * 0.21).sin();
        let mut coeff = [[[0.; 2]; H]; 2];
        for side in 0..2 {
            for h in 1..=H {
                if h as f64 * hz > self.sr * 0.45 {
                    continue;
                }
                let off = if side == 0 { -1. } else { 1. } * p[6] * 0.44;
                let step = h as f64 * p[2] + phase + off;
                let a = orbit(cls, h, step, p[5], &self.probe);
                let b = orbit((cls + 1).min(11), h, step, p[5], &self.probe);
                let m = if cls == 12 { 0. } else { p[1] };
                let x = a.0 + m * (b.0 - a.0);
                let y = a.1 + m * (b.1 - a.1);
                let corr = (self.probe.acc[side][h - 1] * 10.).tanh();
                let form = 1.
                    + p[8] * 2.8 * (-0.5 * ((h as f64 - p[9]) / (1.5 + p[9] * 0.24)).powi(2)).exp();
                let amp = (h as f64).powf(-(2.1 - 1.55 * p[4]))
                    * form
                    * (0.15 + 0.85 * x.hypot(y))
                    * (1. + p[10] * 0.70 * corr);
                let angle = y.atan2(x) + p[10] * corr * 1.8 + off * (h as f64 * 1.618).sin() * 0.8;
                coeff[side][h - 1] = if h == 1 {
                    [0., (0.8 + 0.15 * amp) as f32 as f64]
                } else {
                    [
                        (amp * angle.sin()) as f32 as f64,
                        (amp * angle.cos()) as f32 as f64,
                    ]
                };
            }
        }
        let other = 1 - self.active;
        let basis = &tables().basis;
        for k in 0..W {
            for side in 0..2 {
                self.waves[other][k][side] = (0..H)
                    .map(|h| {
                        coeff[side][h][0] * basis[k * H + h].0
                            + coeff[side][h][1] * basis[k * H + h].1
                    })
                    .sum();
            }
        }
        let peak = (0..W)
            .step_by(4)
            .flat_map(|k| self.waves[other][k])
            .fold(0f64, |a, b| a.max(b.abs()));
        let gain = 0.72 / peak.max(0.72);
        // Match PeriodicWave's Float32 coefficient input, including final scaling.
        for side in 0..2 {
            for h in 0..H {
                for v in &mut coeff[side][h] {
                    *v = (*v * gain) as f32 as f64;
                }
                self.spectrum[side][h] = coeff[side][h][0].hypot(coeff[side][h][1]);
            }
        }
        for k in 0..W {
            for side in 0..2 {
                self.waves[other][k][side] = (0..H)
                    .map(|h| {
                        coeff[side][h][0] * basis[k * H + h].0
                            + coeff[side][h][1] * basis[k * H + h].1
                    })
                    .sum();
            }
        }
        if !self.initialized {
            self.waves[self.active] = self.waves[other].clone();
            self.initialized = true;
            self.hz = hz;
        }
        self.active = other;
        self.fade_start = self.clock + (self.sr * 0.006).round() as u64;
        self.dirty = false;
    }
    pub fn sample(&mut self) -> [f64; 2] {
        let interval = (self.sr * 0.095).round().max(1.) as u64;
        if !self.initialized
            || (self.clock % interval == 0 && (self.dirty || self.patch.values[7] > 0.))
        {
            self.update();
        }
        self.hz += (self.target_hz() - self.hz) * (1. - (-1. / (self.sr * 0.008)).exp());
        let target = if self.muted {
            0.
        } else {
            self.patch.values[11]
        };
        self.level += (target - self.level) * (1. - (-1. / (self.sr * 0.015)).exp());
        let f =
            (self.clock.saturating_sub(self.fade_start) as f64 / (self.sr * 0.045)).clamp(0., 1.);
        let x = self.phase * W as f64;
        let i = x as usize % W;
        let frac = x.fract();
        let j = (i + 1) % W;
        let out = std::array::from_fn(|side| {
            let read = |bank: usize| {
                self.waves[bank][i][side]
                    + frac * (self.waves[bank][j][side] - self.waves[bank][i][side])
            };
            (read(1 - self.active) * (1. - f) + read(self.active) * f) * self.level
        });
        self.phase = (self.phase + self.hz / self.sr).fract();
        self.clock += 1;
        out
    }
    pub fn view(&self) -> View {
        View {
            a: self.spectrum[0].to_vec(),
            b: self.spectrum[1].to_vec(),
            lines: (0..512)
                .map(|i| {
                    [
                        i as f64 / 511.,
                        self.waves[self.active][i * W / 512][0],
                        0.,
                        self.waves[self.active][i * W / 512][1],
                    ]
                })
                .collect(),
            info: format!(
                "Moonshine · subgroup {} · order {} · trace {}",
                self.probe.group, self.probe.order, self.probe.trace
            ),
            ..View::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spectra_and_probes_match_original_javascript() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("data/moonshine_reference.json")).unwrap();
        for case in cases.as_array().unwrap() {
            let mut e = Instrument::new(48000.);
            let cls = case["cls"].as_u64().unwrap() as usize;
            let g = case["group"].as_u64().unwrap() as u32;
            e.probe = Probe::new(g);
            assert_eq!(e.probe.trace, case["trace"].as_i64().unwrap() as i32);
            assert_eq!(e.probe.order, case["order"].as_u64().unwrap() as usize);
            for k in 0..e.probe.order {
                assert!((e.probe.weights[k] - case["weights"][k].as_f64().unwrap()).abs() < 1e-12);
            }
            for side in 0..2 {
                for h in 0..H {
                    assert!(
                        (e.probe.acc[side][h] - case["acc"][side][h].as_f64().unwrap()).abs()
                            < 1e-12
                    );
                }
            }
            e.patch.values[..14].copy_from_slice(&[
                cls as f64,
                if cls == 11 { 0. } else { 0.23 },
                0.75,
                -0.18,
                0.83,
                0.6,
                0.65,
                0.,
                0.54,
                6.,
                0.9,
                0.28,
                g as f64,
                45.,
            ]);
            e.patch.values[12]=(g&0xffffff) as f64;
            e.patch.values[14]=(g>>24) as f64;
            e.update();
            for k in 0..16 {
                for side in 0..2 {
                    let expected = case["wave"][k][side].as_f64().unwrap();
                    let actual = e.waves[e.active][k * W / 16][side];
                    assert!(
                        (actual - expected).abs() < 2e-7,
                        "class {cls}, group {g}, side {side}, point {k}: {actual} vs {expected}"
                    );
                }
            }
        }
    }
    #[test]
    fn midi_pitch_release_and_sample_rates() {
        use super::super::Rack;
        for sr in [44100., 48000., 96000.] {
            let mut rack = Rack::new(sr);
            rack.set_midi_mode(true);
            rack.set_voice_limit(0);
            rack.configure(Engine::Moonshine, Patch::new(Engine::Moonshine), true);
            rack.action(Action::Note(69, true, 0.8));
            let mut block = [[0.; 2]; 128];
            for _ in 0..100 {
                rack.render(&mut block);
            }
            let e = rack.moonshine();
            assert!((e.hz - 440.).abs() < 0.01);
            assert!(block.iter().flatten().all(|x| x.is_finite()));
            assert!(block.iter().flatten().any(|x| x.abs() > 1e-4));
            rack.action(Action::Note(69, false, 0.));
            for _ in 0..100 {
                rack.render(&mut block);
            }
            assert!(block.iter().flatten().all(|x| *x == 0.));
        }
    }
}
