//! Gravity: native peak-locked attraction and repulsion of stereo spectral lobes.
use rustfft::{num_complex::Complex64 as C, Fft, FftPlanner};
use std::{
    f64::consts::{PI, TAU},
    sync::Arc,
};
pub const FFT: usize = 2048;
pub const HOP: usize = 512;
pub const BINS: usize = 1025;
pub type Stereo = [f32; 2];
pub type Hop = [Stereo; HOP];
pub const LABELS: [&str; 8] = [
    "Gravity center",
    "Gravity / repulsion",
    "Event horizon",
    "Inertia",
    "Spectral mass",
    "Preserve transients",
    "Wet mix",
    "Wet trim",
];
pub const RANGES: [(f64, f64); 8] = [
    (45., 12000.),
    (-1., 1.),
    (0.25, 12.),
    (0.012, 2.),
    (0., 1.),
    (0., 1.),
    (0., 1.),
    (-18., 6.),
];
pub const PRESET_NAMES: [&str; 4] = ["Lens", "Collapse", "Repel", "Drift"];
pub const PRESETS: [Params; 4] = [
    Params([950., 0.42, 2.5, 0.065, 0.2, 0.65, 1., -2.]),
    Params([440., 0.93, 8., 0.15, 0., 0.12, 1., -3.]),
    Params([1500., -0.56, 2.5, 0.08, 0.1, 0.4, 1., -3.]),
    Params([650., 0.66, 5., 0.85, 0.6, 0.3, 0.85, -2.]),
];
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params(pub [f64; 8]);
impl Default for Params {
    fn default() -> Self {
        PRESETS[1]
    }
}
impl Params {
    fn validated(mut self) -> Self {
        for (i, v) in self.0.iter_mut().enumerate() {
            *v = if v.is_finite() {
                v.clamp(RANGES[i].0, RANGES[i].1)
            } else {
                Self::default().0[i]
            };
        }
        self
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Meter {
    pub input: [f32; 16],
    pub output: [f32; 16],
    pub bend: f32,
    pub center: f32,
}
pub struct Core {
    n: usize,
    h: usize,
    b: usize,
    plans: Vec<(Arc<dyn Fft<f64>>, Arc<dyn Fft<f64>>)>,
    fs: f64,
    dt: f64,
    p: Params,
    win: Vec<f32>,
    history: Vec<Stereo>,
    ola: Vec<Stereo>,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    work: Vec<C>,
    scratch: Vec<C>,
    spec: Vec<[C; 2]>,
    warped: Vec<[C; 2]>,
    previous: Vec<[C; 2]>,
    has_previous: bool,
    previous_mag: Vec<f64>,
    shift: Vec<f64>,
    phase: Vec<f64>,
    energy_gain: f64,
    onset: f64,
    meter_index: Vec<usize>,
    energy: Vec<f64>,
    mag: Vec<f64>,
    freq: Vec<f64>,
    peaks: Vec<usize>,
    owners: Vec<usize>,
    next_shift: Vec<f64>,
    next_phase: Vec<f64>,
    wet: Vec<[f64; 2]>,
    pub meter: Meter,
}
impl Core {
    fn reserve_window_storage(&mut self) {
        let size = self
            .plans
            .iter()
            .map(|(f, i)| f.get_inplace_scratch_len().max(i.get_inplace_scratch_len()))
            .max()
            .unwrap();
        self.scratch.resize(size, C::default());
    }
    /// Reuses maximum-size storage and preplanned transforms; never allocates.
    pub fn set_window(&mut self, size: usize) {
        let n = match size {
            512 | 1024 => size,
            _ => 2048,
        };
        if n == self.n {
            return;
        }
        let h = n / 4;
        let b = n / 2 + 1;
        self.n = n;
        self.h = h;
        self.b = b;
        self.dt = h as f64 / self.fs;
        let index = match n {
            512 => 0,
            1024 => 1,
            _ => 2,
        };
        self.forward = self.plans[index].0.clone();
        self.inverse = self.plans[index].1.clone();
        self.history.resize(n, [0.; 2]);
        self.ola.resize(n, [0.; 2]);
        self.win.resize(n, 0.);
        self.work.resize(n, C::default());
        self.spec.resize(b, [C::default(); 2]);
        self.previous_mag.resize(b, 0.);
        self.warped.resize(b, [C::default(); 2]);
        self.previous.resize(b, [C::default(); 2]);
        self.shift.resize(b, 0.);
        self.phase.resize(b, 0.);
        self.meter_index.resize(b, 0);
        self.energy.resize(b, 0.);
        self.mag.resize(b, 0.);
        self.freq.resize(b, 0.);
        self.owners.resize(b, 0);
        self.next_shift.resize(b, 0.);
        self.next_phase.resize(b, 0.);
        self.wet.resize(n, [0.; 2]);
        let fs = self.fs;
        for i in 0..n {
            self.win[i] = ((0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) / 2.).sqrt() as f32;
        }
        let lo = (fs / n as f64).max(35.).min(fs * 0.1);
        let hi = fs * 0.5;
        let edges: [f64; 17] = std::array::from_fn(|i| lo * (hi / lo).powf(i as f64 / 16.));
        for i in 0..b {
            let hz = i as f64 * fs / n as f64;
            self.meter_index[i] = edges
                .partition_point(|e| *e <= hz)
                .saturating_sub(1)
                .min(15);
        }
        self.restart(self.p);
    }

    pub fn new(fs: f64, p: Params) -> Self {
        let (n, h, b) = (FFT, HOP, BINS);
        let fs = fs.clamp(8000., 768000.);
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(n);
        let inverse = planner.plan_fft_inverse(n);
        let plans: Vec<_> = [512, 1024, 2048]
            .into_iter()
            .map(|size| {
                (
                    planner.plan_fft_forward(size),
                    planner.plan_fft_inverse(size),
                )
            })
            .collect();
        let size = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        let lo = (fs / n as f64).max(35.).min(fs * 0.1);
        let hi = fs * 0.5;
        let edges: [f64; 17] = std::array::from_fn(|i| lo * (hi / lo).powf(i as f64 / 16.));
        let hz = |i: usize| i as f64 * fs / n as f64;
        let mut c = Self {
            n,
            h,
            b,
            plans,
            fs,
            dt: h as f64 / fs,
            p: p.validated(),
            win: (0..n)
                .map(|i| ((0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) / 2.).sqrt() as f32)
                .collect(),
            history: vec![[0.; 2]; n],
            ola: vec![[0.; 2]; n],
            forward,
            inverse,
            work: vec![C::default(); n],
            scratch: vec![C::default(); size],
            spec: vec![[C::default(); 2]; b],
            warped: vec![[C::default(); 2]; b],
            previous: vec![[C::default(); 2]; b],
            has_previous: false,
            previous_mag: vec![0.; b],
            shift: vec![0.; b],
            phase: vec![0.; b],
            energy_gain: 1.,
            onset: 0.,
            meter_index: (0..b)
                .map(|i| {
                    edges
                        .partition_point(|e| *e <= hz(i))
                        .saturating_sub(1)
                        .min(15)
                })
                .collect(),
            energy: vec![0.; b],
            mag: vec![0.; b],
            freq: vec![0.; b],
            peaks: Vec::with_capacity(b),
            owners: vec![0; b],
            next_shift: vec![0.; b],
            next_phase: vec![0.; b],
            wet: vec![[0.; 2]; n],
            meter: Meter::default(),
        };
        c.restart(p);
        c.reserve_window_storage();
        c
    }
    pub fn reset(&mut self) {
        self.restart(self.p);
    }
    pub fn restart(&mut self, p: Params) {
        self.p = p.validated();
        self.history.fill([0.; 2]);
        self.ola.fill([0.; 2]);
        self.previous.fill([C::default(); 2]);
        self.has_previous = false;
        self.previous_mag.fill(0.);
        self.shift.fill(0.);
        self.phase.fill(0.);
        self.energy_gain = 1.;
        self.onset = 0.;
        self.meter = Meter {
            center: self.p.0[0] as f32,
            ..Meter::default()
        };
    }
    fn inverse_channel(&mut self, ch: usize) {
        let n = self.n;
        let b = self.b;
        for i in 0..b {
            self.work[i] = self.warped[i][ch];
        }
        for i in b..n {
            self.work[i] = self.work[n - i].conj();
        }
        self.inverse
            .process_with_scratch(&mut self.work, &mut self.scratch);
        for i in 0..n {
            self.wet[i][ch] = self.work[i].re / n as f64;
        }
    }
    pub fn process_hop(&mut self, input: &[Stereo], target: Params, output: &mut [Stereo]) {
        let n = self.n;
        let h = self.h;
        let b = self.b;
        let target = target.validated();
        let a = -(-self.dt / 0.025).exp_m1();
        for i in 0..8 {
            let old = self.p.0[i];
            let goal = target.0[i];
            self.p.0[i] = if (old - goal).abs() < 1e-7 {
                goal
            } else if i == 0 || i == 3 {
                old * (a * (goal / old).ln()).exp()
            } else {
                old + a * (goal - old)
            };
        }
        self.history.copy_within(h..n, 0);
        self.history[n - h..].copy_from_slice(input);
        for ch in 0..2 {
            for i in 0..n {
                self.work[i] = C::new((self.history[i][ch] * self.win[i]) as f64, 0.);
            }
            self.forward
                .process_with_scratch(&mut self.work, &mut self.scratch);
            for i in 0..b {
                self.spec[i][ch] = self.work[i];
            }
        }
        let advance = TAU * h as f64 / n as f64;
        for i in 0..b {
            self.energy[i] = (self.spec[i][0].norm_sqr() + self.spec[i][1].norm_sqr()) * 0.5;
            self.mag[i] = self.energy[i].sqrt();
            self.freq[i] = i as f64;
            if self.has_previous {
                let cross = self.spec[i][0] * self.previous[i][0].conj()
                    + self.spec[i][1] * self.previous[i][1].conj();
                let delta = (cross.arg() - advance * i as f64 + PI).rem_euclid(TAU) - PI;
                if self.mag[i] > 1e-6 && self.previous_mag[i] > 1e-6 && cross.norm() > 1e-12 {
                    self.freq[i] += (delta / advance).clamp(-0.75, 0.75);
                }
            }
        }
        self.previous.copy_from_slice(&self.spec);
        let flux = self
            .mag
            .iter()
            .zip(&self.previous_mag)
            .map(|(m, old)| (m - old).max(0.))
            .sum::<f64>()
            / (self.mag.iter().sum::<f64>() + 1e-12);
        self.onset = ((flux - 0.12) / 0.53)
            .clamp(0., 1.)
            .max(self.onset * (-self.dt / 0.028).exp());
        self.previous_mag.copy_from_slice(&self.mag);
        self.has_previous = true;
        self.peaks.clear();
        self.peaks.push(0);
        for i in 1..b - 1 {
            if self.mag[i] >= self.mag[i - 1] && self.mag[i] > self.mag[i + 1] {
                self.peaks.push(i);
            }
        }
        self.peaks.push(b - 1);
        let mut k = 0;
        for i in 0..b {
            while k + 1 < self.peaks.len()
                && i as f64 > (self.peaks[k] + self.peaks[k + 1]) as f64 * 0.5
            {
                k += 1;
            }
            self.owners[i] = self.peaks[k];
        }
        let p = self.p.0;
        let center = p[0].clamp(self.fs / n as f64, self.fs * 0.46);
        // NumPy float32 reductions of the three supported analysis windows.
        let win_sum = match n {
            512 => 230.48025512695312,
            1024 => 460.9615783691406,
            _ => 921.9237060546875,
        };
        self.next_shift.fill(0.);
        self.next_phase.fill(0.);
        for &i in &self.peaks {
            let peak_freq = self.freq[i].max(0.25) * self.fs / n as f64;
            let distance = (center / peak_freq).log2();
            let influence = (-0.5 * (distance / p[2]).powi(2)).exp();
            let relative = (2. * self.mag[i] / win_sum).clamp(0., 1.);
            let heavy = p[4] * relative.sqrt();
            let octaves = (p[1] * distance * influence * (1. - 0.8 * heavy)).clamp(-5., 5.);
            let mut desired = (self.freq[i] * (2f64.powf(octaves) - 1.)).clamp(
                -(self.freq[i] - 0.7).max(0.),
                (b as f64 - 1.7 - self.freq[i]).max(0.),
            );
            if i == 0 || i == b - 1 {
                desired = 0.;
            }
            let old = self.shift[i];
            let a = -(-self.dt / (p[3] * (1. + 3. * heavy))).exp_m1();
            let movement = if i == 0 || i == b - 1 {
                0.
            } else {
                old + a * (desired - old)
            };
            self.next_shift[i] = movement;
            self.next_phase[i] = if i == 0 || i == b - 1 {
                0.
            } else {
                (self.phase[i] + advance * 0.5 * (old + movement) + PI).rem_euclid(TAU) - PI
            };
        }
        let mut activity = 0.;
        let mut mass = 0.;
        for i in 0..b {
            self.shift[i] = self.next_shift[self.owners[i]];
            self.phase[i] = self.next_phase[self.owners[i]];
            activity += self.mag[i] * self.shift[i].abs();
            mass += self.mag[i];
        }
        activity /= mass + 1e-12;
        let amount = (30. * p[1].abs()).max(activity / 0.3).clamp(0., 1.);
        if amount < 1e-5 {
            self.phase.fill(0.);
            self.shift.fill(0.);
            self.energy_gain = 1.;
            self.warped.copy_from_slice(&self.spec);
        } else {
            self.warped.fill([C::default(); 2]);
            // Preserve NumPy bincount's accumulation order: all bins of each kernel tap.
            for tap in 0..4 {
                for i in 0..b {
                    let dest = i as f64 + self.shift[i];
                    let lo = dest.floor() as isize;
                    let x = dest - lo as f64;
                    let x2 = x * x;
                    let x3 = x2 * x;
                    let w = match tap {
                        0 => -0.5 * x + x2 - 0.5 * x3,
                        1 => 1. - 2.5 * x2 + 1.5 * x3,
                        2 => 0.5 * x + 2. * x2 - 1.5 * x3,
                        _ => -0.5 * x2 + 0.5 * x3,
                    };
                    let j = lo + tap as isize - 1;
                    if j >= 0 && (j as usize) < b {
                        let factor =
                            C::from_polar(if i % 2 == 0 { 1. } else { -1. }, self.phase[i]) * w;
                        for ch in 0..2 {
                            self.warped[j as usize][ch] += self.spec[i][ch] * factor;
                        }
                    }
                }
            }
            for i in 0..b {
                if i % 2 == 1 {
                    for v in &mut self.warped[i] {
                        *v = -*v;
                    }
                }
            }
            for ch in 0..2 {
                self.warped[0][ch].im = 0.;
                self.warped[b - 1][ch].im = 0.;
            }
            let mut e0 = 0.;
            let mut e1 = 0.;
            for i in 0..b {
                for ch in 0..2 {
                    e0 += self.spec[i][ch].norm_sqr();
                    e1 += self.warped[i][ch].norm_sqr();
                }
            }
            let goal = ((e0 + 1e-12) / (e1 + 1e-12)).sqrt().clamp(0.04, 1.41);
            let a = -(-self.dt / if goal < self.energy_gain { 0.012 } else { 0.11 }).exp_m1();
            self.energy_gain += a * (goal - self.energy_gain);
            let gain = self.energy_gain.min(1.1 * goal);
            for i in 0..b {
                for ch in 0..2 {
                    self.warped[i][ch] = self.spec[i][ch]
                        + amount
                            * (1. - p[5] * self.onset)
                            * (self.warped[i][ch] * gain - self.spec[i][ch]);
                }
            }
        }
        let mut bp = [0.; 16];
        let mut out_bands = [0.; 16];
        for i in 0..b {
            bp[self.meter_index[i]] += self.energy[i];
            out_bands[self.meter_index[i]] +=
                (self.warped[i][0].norm_sqr() + self.warped[i][1].norm_sqr()) * 0.5;
        }
        let norm = bp.into_iter().chain(out_bands).fold(1e-10, f64::max);
        let bars = |a: [f64; 16]| {
            a.map(|v| ((10. * (v / norm).max(1e-8).log10() + 48.) / 48.).clamp(0., 1.) as f32)
        };
        let mut bend = 0.;
        for i in 0..b {
            bend += self.mag[i]
                * ((i as f64 + self.shift[i]).max(0.5) / (i as f64).max(0.5))
                    .log2()
                    .abs();
        }
        self.meter = Meter {
            input: bars(bp),
            output: bars(out_bands),
            bend: (bend / (mass + 1e-12)) as f32,
            center: center as f32,
        };
        for ch in 0..2 {
            self.inverse_channel(ch);
        }
        let gain = 10f64.powf(p[7] / 20.);
        for i in 0..n {
            for ch in 0..2 {
                self.ola[i][ch] += (self.wet[i][ch] * self.win[i] as f64 * gain) as f32;
            }
        }
        for i in 0..h {
            for ch in 0..2 {
                let wet = self.ola[i][ch];
                let over = (wet.abs() - 0.88).max(0.);
                let limited = if wet.abs() > 0.88 {
                    wet.signum() * (0.88 + 0.119 * over / (0.119 + over))
                } else {
                    wet
                };
                output[i][ch] = ((1. - p[6] as f32) * self.history[i][ch] + p[6] as f32 * limited)
                    .clamp(-1., 1.);
            }
        }
        self.ola.copy_within(h..n, 0);
        self.ola[n - h..].fill([0.; 2]);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_python_reference() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("reference");
        let input = std::fs::read(folder.join("input.f32le")).unwrap();
        let input: Vec<Stereo> = input
            .chunks_exact(8)
            .map(|c| {
                [
                    f32::from_le_bytes(c[..4].try_into().unwrap()),
                    f32::from_le_bytes(c[4..].try_into().unwrap()),
                ]
            })
            .collect();
        for case in 0..5 {
            let name = if case < 4 {
                PRESET_NAMES[case].to_lowercase()
            } else {
                "automation".into()
            };
            let bytes = std::fs::read(folder.join(format!("{name}.f32le"))).unwrap();
            let mut core = Core::new(48000., if case < 4 { PRESETS[case] } else { PRESETS[1] });
            let mut max = 0f32;
            let mut sum = 0f64;
            let mut out = [[0.; 2]; HOP];
            for (hop, block) in input.chunks_exact(HOP).enumerate() {
                let mut p = if case < 4 {
                    PRESETS[case]
                } else {
                    PRESETS[(hop / 30) % 4]
                };
                if case == 4 {
                    p.0[0] = if hop % 60 < 30 { 45. } else { 12000. };
                    p.0[1] = if hop % 90 < 30 {
                        -1.
                    } else if hop % 90 < 60 {
                        1.
                    } else {
                        0.
                    };
                    p.0[2] = if hop % 20 < 10 { 0.25 } else { 12. };
                    p.0[3] = if hop % 40 < 20 { 0.012 } else { 2. };
                    p.0[4] = (hop % 2) as f64;
                    p.0[5] = if hop % 3 == 0 { 1. } else { 0. };
                    p.0[7] = 6.;
                    p.0[6] = (hop % 5) as f64 / 4.;
                }
                core.process_hop(block.try_into().unwrap(), p, &mut out);
                for i in 0..HOP {
                    for ch in 0..2 {
                        let j = ((hop * HOP + i) * 2 + ch) * 4;
                        let expected = f32::from_le_bytes(bytes[j..j + 4].try_into().unwrap());
                        let error = (out[i][ch] - expected).abs();
                        max = max.max(error);
                        sum += (error as f64).powi(2);
                    }
                }
            }
            let rms = (sum / (input.len() * 2) as f64).sqrt();
            eprintln!("Gravity {name}: max {max}, rms {rms}");
            assert!(max < 1e-6);
        }
    }
}

#[cfg(test)]
mod behavior_tests {
    use super::*;
    fn render(fs: f64, p: Params, frequency: f64, hops: usize) -> Vec<Stereo> {
        let mut c = Core::new(fs, p);
        let mut y = Vec::with_capacity(hops * HOP);
        let mut out = [[0.; 2]; HOP];
        for hop in 0..hops {
            let input: Hop = std::array::from_fn(|i| {
                let x = (0.2 * (TAU * frequency * (hop * HOP + i) as f64 / fs).sin()) as f32;
                [x, -0.7 * x]
            });
            c.process_hop(&input, p, &mut out);
            y.extend_from_slice(&out);
        }
        y
    }
    #[test]
    fn attraction_repulsion_and_stereo_phase() {
        for fs in [44100., 48000.] {
            for frequency in [220., 440., 1500., 3000.] {
                for gravity in [0.7, -0.4] {
                    let mut p = PRESETS[1];
                    p.0[0] = 1000.;
                    p.0[1] = gravity;
                    p.0[2] = 8.;
                    p.0[3] = 0.02;
                    p.0[5] = 0.;
                    p.0[7] = 0.;
                    let y = render(fs, p, frequency, (2. * fs / HOP as f64).ceil() as usize);
                    assert!(y.iter().all(|s| (s[1] + 0.7 * s[0]).abs() < 1e-5));
                    let n = fs as usize;
                    let mut data: Vec<C> = y[y.len() - n..]
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            C::new(
                                s[0] as f64 * (0.5 - 0.5 * (TAU * i as f64 / (n - 1) as f64).cos()),
                                0.,
                            )
                        })
                        .collect();
                    let mut planner = FftPlanner::new();
                    planner.plan_fft_forward(n).process(&mut data);
                    let measured = data[..n / 2]
                        .iter()
                        .enumerate()
                        .max_by(|(_, a), (_, b)| a.norm_sqr().total_cmp(&b.norm_sqr()))
                        .unwrap()
                        .0 as f64;
                    let d = (1000. / frequency).log2();
                    let expected =
                        frequency * 2f64.powf(gravity * d * (-0.5 * (d / 8.).powi(2)).exp());
                    assert!(
                        (measured - expected).abs() < 3f64.max(0.005 * expected),
                        "{fs}, {frequency}, {gravity}: {measured} vs {expected}"
                    );
                }
            }
        }
    }
    #[test]
    fn dry_neutral_release_and_silence() {
        for dry in [false, true] {
            let mut p = PRESETS[1];
            p.0[1] = 0.;
            p.0[7] = 0.;
            if dry {
                p.0[6] = 0.;
            }
            let y = render(48000., p, 530., 30);
            for (i, s) in y.iter().enumerate() {
                let expected = if i < FFT - HOP {
                    0.
                } else {
                    (0.2 * (TAU * 530. * (i - (FFT - HOP)) as f64 / 48000.).sin()) as f32
                };
                assert!((s[0] - expected).abs() < 2e-6);
            }
        }
        let mut p = PRESETS[3];
        p.0[7] = 0.;
        let mut c = Core::new(48000., p);
        let mut out = [[0.; 2]; HOP];
        for h in 0..30 {
            let input: Hop = std::array::from_fn(|i| {
                [
                    (0.2 * (TAU * 440. * (h * HOP + i) as f64 / 48000.).sin()) as f32,
                    0.,
                ]
            });
            c.process_hop(&input, p, &mut out);
        }
        assert!(c.meter.bend > 0.);
        p.0[1] = 0.;
        c.process_hop(&[[0.; 2]; HOP], p, &mut out);
        assert!(c.meter.bend > 0.);
        for _ in 0..12 {
            c.process_hop(&[[0.; 2]; HOP], p, &mut out);
        }
        assert!(out.iter().all(|s| *s == [0.; 2]));
    }
    #[test]
    fn extreme_controls_are_bounded() {
        for fs in [8000., 44100., 48000., 96000., 192000., 768000.] {
            let mut c = Core::new(fs, PRESETS[1]);
            let mut out = [[0.; 2]; HOP];
            for hop in 0..80 {
                let p = Params([
                    if hop % 2 == 0 { 45. } else { 12000. },
                    if hop % 3 == 0 { -1. } else { 1. },
                    if hop % 2 == 0 { 0.25 } else { 12. },
                    if hop % 2 == 0 { 0.012 } else { 2. },
                    (hop % 2) as f64,
                    (hop % 3 == 0) as u8 as f64,
                    (hop % 5) as f64 / 4.,
                    6.,
                ]);
                let input: Hop =
                    std::array::from_fn(|i| [0.3 * ((i + hop * HOP) as f32 * 0.13).sin(), 0.]);
                c.process_hop(&input, p, &mut out);
                assert!(out
                    .iter()
                    .all(|s| s[0].is_finite() && s[0].abs() <= 1. && s[1] == 0.));
            }
        }
    }
}
