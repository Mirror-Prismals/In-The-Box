//! Thermal: the supplied peak-locked spectral material law, in native stereo.
use rustfft::{num_complex::Complex64 as C, Fft, FftPlanner};
use std::{
    f64::consts::{PI, TAU},
    sync::Arc,
};
include!("rng.rs");
pub const FFT: usize = 2048;
pub const HOP: usize = 512;
pub const BINS: usize = 1025;
pub type Stereo = [f32; 2];
pub type Hop = [Stereo; HOP];
pub const LABELS: [&str; 9] = [
    "Temperature",
    "Pressure",
    "Viscosity",
    "Crystallization",
    "Lattice fundamental",
    "Turbulence",
    "Ionization / cross-mod",
    "Wet mix",
    "Wet trim",
];
pub const RANGES: [(f64, f64); 9] = [
    (0., 1.),
    (0., 1.),
    (0., 1.),
    (0., 1.),
    (50., 1000.),
    (0., 1.),
    (0., 1.),
    (0., 1.),
    (-18., 6.),
];
pub const PRESET_NAMES: [&str; 4] = ["Solid", "Liquid", "Gas", "Plasma"];
pub const PRESETS: [Params; 4] = [
    Params([0., 0.5, 0.55, 0.98, 220., 0.25, 0.85, 1., -3.]),
    Params([1. / 3., 0.5, 0.72, 0.8, 220., 0.8, 0.85, 1., -3.]),
    Params([2. / 3., 0.5, 0.28, 0.8, 220., 0.9, 0.85, 1., -3.]),
    Params([1., 0.5, 0.2, 0.8, 220., 0.7, 0.95, 1., -5.]),
];
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params(pub [f64; 9]);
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
pub fn phase_weights(temperature: f64, pressure: f64) -> [f64; 4] {
    let t = (temperature + 0.40 * (0.5 - pressure)).clamp(0., 1.) * 3.;
    let i = (t as usize).min(2);
    let u = t - i as f64;
    let u = u * u * (3. - 2. * u);
    let mut w = [0.; 4];
    w[i] = 1. - u;
    w[i + 1] = u;
    w
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Meter {
    pub input: [f32; 16],
    pub output: [f32; 16],
    pub weights: [f32; 4],
    pub motion: f32,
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
    thermal: Vec<f64>,
    fluid: [f64; 16],
    clock: f64,
    energy_gain: f64,
    meter_index: Vec<usize>,
    coord: Vec<f64>,
    lowmask: Vec<f64>,
    highmask: Vec<f64>,
    energy: Vec<f64>,
    mag: Vec<f64>,
    freq: Vec<f64>,
    peaks: Vec<usize>,
    owners: Vec<usize>,
    next_shift: Vec<f64>,
    next_phase: Vec<f64>,
    next_thermal: Vec<f64>,
    wet: Vec<[f64; 2]>,
    low: Vec<[f64; 2]>,
    high: Vec<[f64; 2]>,
    rng: Rng,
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
        self.thermal.resize(b, 0.);
        self.coord.resize(b, 0.);
        self.lowmask.resize(b, 0.);
        self.highmask.resize(b, 0.);
        self.next_thermal.resize(b, 0.);
        self.low.resize(n, [0.; 2]);
        self.high.resize(n, [0.; 2]);
        let fs = self.fs;
        for i in 0..n {
            self.win[i] = ((0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) / 2.).sqrt() as f32;
        }
        let lo = (fs / n as f64).max(35.).min(fs * 0.1);
        let hi = fs * 0.5;
        // Match geomspace's base-10 construction, including boundary rounding:
        // exact FFT-bin boundaries otherwise change the driven band currents.
        let step = (hi.log10() - lo.log10()) / 16.;
        let mut edges: [f64; 17] =
            std::array::from_fn(|i| 10f64.powf(i as f64 * step + lo.log10()));
        edges[0] = lo;
        edges[16] = hi;
        for i in 0..b {
            let hz = i as f64 * fs / n as f64;
            self.meter_index[i] = edges
                .partition_point(|e| *e <= hz)
                .saturating_sub(1)
                .min(15);
            let centers: [f64; 16] = std::array::from_fn(|j| (edges[j] * edges[j + 1]).sqrt());
            let f = hz.max(lo);
            let k = centers.partition_point(|c| *c <= f);
            self.coord[i] = if k == 0 {
                0.
            } else if k >= 16 {
                15.
            } else {
                (k - 1) as f64
                    + (f.log2() - centers[k - 1].log2())
                        / (centers[k].log2() - centers[k - 1].log2())
            };
            let split = 1000f64.min(fs * 0.035);
            self.lowmask[i] = 1. - ((hz - 0.75 * split) / (0.5 * split)).clamp(0., 1.);
            self.highmask[i] =
                (1. - self.lowmask[i]) * ((0.43 * fs - hz) / (0.03 * fs)).clamp(0., 1.);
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
        let centers: [f64; 16] = std::array::from_fn(|i| (edges[i] * edges[i + 1]).sqrt());
        let hz = |i: usize| i as f64 * fs / n as f64;
        let split = 1000f64.min(fs * 0.035);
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
            thermal: vec![0.; b],
            fluid: [0.; 16],
            clock: 0.,
            energy_gain: 1.,
            meter_index: (0..b)
                .map(|i| {
                    edges
                        .partition_point(|e| *e <= hz(i))
                        .saturating_sub(1)
                        .min(15)
                })
                .collect(),
            coord: (0..b)
                .map(|i| {
                    let f = hz(i).max(lo);
                    let k = centers.partition_point(|c| *c <= f);
                    if k == 0 {
                        0.
                    } else if k >= 16 {
                        15.
                    } else {
                        (k - 1) as f64
                            + (f.log2() - centers[k - 1].log2())
                                / (centers[k].log2() - centers[k - 1].log2())
                    }
                })
                .collect(),
            lowmask: (0..b)
                .map(|i| 1. - ((hz(i) - 0.75 * split) / (0.5 * split)).clamp(0., 1.))
                .collect(),
            highmask: (0..b)
                .map(|i| {
                    ((hz(i) - 0.75 * split) / (0.5 * split)).clamp(0., 1.)
                        * ((0.43 * fs - hz(i)) / (0.03 * fs)).clamp(0., 1.)
                })
                .collect(),
            energy: vec![0.; b],
            mag: vec![0.; b],
            freq: vec![0.; b],
            peaks: Vec::with_capacity(b),
            owners: vec![0; b],
            next_shift: vec![0.; b],
            next_phase: vec![0.; b],
            next_thermal: vec![0.; b],
            wet: vec![[0.; 2]; n],
            low: vec![[0.; 2]; n],
            high: vec![[0.; 2]; n],
            rng: Rng::new(2050),
            meter: Meter::default(),
        };
        c.reset_motion();
        c.reserve_window_storage();
        c
    }
    pub fn reset_motion(&mut self) {
        self.fluid.fill(0.);
        self.thermal.fill(0.);
        self.clock = 0.;
        self.meter = Meter {
            weights: phase_weights(self.p.0[0], self.p.0[1]).map(|v| v as f32),
            ..Meter::default()
        };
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
        self.rng = Rng::new(2050);
        self.reset_motion();
    }
    fn inverse_channel(&mut self, ch: usize, mask: u8) {
        let n = self.n;
        let b = self.b;
        for i in 0..b {
            let m = match mask {
                1 => self.lowmask[i],
                2 => self.highmask[i],
                _ => 1.,
            };
            self.work[i] = self.warped[i][ch] * m;
        }
        for i in b..n {
            self.work[i] = self.work[n - i].conj();
        }
        self.inverse
            .process_with_scratch(&mut self.work, &mut self.scratch);
        for i in 0..n {
            let v = self.work[i].re / n as f64;
            match mask {
                1 => self.low[i][ch] = v,
                2 => self.high[i][ch] = v,
                _ => self.wet[i][ch] = v,
            }
        }
    }
    pub fn process_hop(&mut self, input: &[Stereo], target: Params, output: &mut [Stereo]) {
        let n = self.n;
        let h = self.h;
        let b = self.b;
        let target = target.validated();
        let a = -(-self.dt / 0.055).exp_m1();
        for i in 0..9 {
            let old = self.p.0[i];
            let goal = target.0[i];
            self.p.0[i] = if (old - goal).abs() < 1e-7 {
                goal
            } else if i == 4 {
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
        let weights = phase_weights(p[0], p[1]);
        let [solid, liquid, gas, plasma] = weights;
        let mut bp = [0f64; 16];
        for i in 0..b {
            bp[self.meter_index[i]] += self.energy[i];
        }
        let norm = bp.into_iter().fold(1e-9, f64::max);
        let density = bp.map(|x| (x / norm).sqrt());
        self.clock += self.dt;
        let old_fluid = self.fluid;
        let a = -(-self.dt / (0.085 + 0.8 * p[2])).exp_m1();
        for i in 0usize..16 {
            let left = i.saturating_sub(1);
            let right = (i + 1).min(15);
            let gradient = 0.5 * (density[left] - density[right]);
            let wave = (TAU * (0.42 + 1.3 * (1. - p[2])) * self.clock + 0.52 * i as f64).sin();
            let force = 0.62 * gradient + 0.48 * wave;
            self.fluid[i] += a
                * (force - old_fluid[i]
                    + 0.42 * (old_fluid[left] + old_fluid[right] - 2. * old_fluid[i]));
        }
        self.next_shift.fill(0.);
        self.next_phase.fill(0.);
        self.next_thermal.fill(0.);
        let decay = (-self.dt / (0.065 + 0.55 * p[2])).exp();
        let a = -(-self.dt / (0.018 + 0.32 * p[2] * p[2])).exp_m1();
        let mut maximum_desired = 0f64;
        for &i in &self.peaks {
            let peak_freq = self.freq[i].max(0.25) * self.fs / n as f64;
            let lattice = p[4].min(0.2 * self.fs);
            let snapped =
                ((peak_freq / lattice + 0.5).floor().max(1.) * lattice).min(0.46 * self.fs);
            let lock = p[3] * (snapped - peak_freq) / (self.fs / n as f64);
            let c = self.coord[i];
            let ci = c.floor() as usize;
            let flow =
                self.fluid[ci] + (self.fluid[(ci + 1).min(15)] - self.fluid[ci]) * (c - ci as f64);
            let thermal = (decay * self.thermal[i]
                + (1. - decay * decay).sqrt() * self.rng.normal())
            .clamp(-2.8, 2.8);
            self.next_thermal[i] = thermal;
            let octaves = (1.35 - 0.7 * p[1])
                * p[5]
                * (liquid * 0.24 * flow + (gas * 0.16 + plasma * 0.26) * thermal);
            let drift = self.freq[i] * (2f64.ln() * octaves.clamp(-0.8, 0.8)).exp_m1();
            let mut desired = ((solid + 0.13 * liquid) * lock + drift).clamp(
                -(self.freq[i] - 0.7).max(0.),
                (b as f64 - 1.7 - self.freq[i]).max(0.),
            );
            if i == 0 || i == b - 1 {
                desired = 0.;
            }
            maximum_desired = maximum_desired.max(desired.abs());
            let old = self.shift[i];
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
        let mut maximum_shift = 0f64;
        for i in 0..b {
            let owner = self.owners[i];
            self.shift[i] = self.next_shift[owner];
            self.phase[i] = self.next_phase[owner];
            self.thermal[i] = self.next_thermal[owner];
            maximum_shift = maximum_shift.max(self.shift[i].abs());
        }
        let amount = (maximum_desired.max(maximum_shift) * 5.).clamp(0., 1.);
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
                    self.warped[i][ch] =
                        self.spec[i][ch] + amount * (self.warped[i][ch] * gain - self.spec[i][ch]);
                }
            }
        }
        let plasma = weights[3] * p[6];
        for ch in 0..2 {
            self.inverse_channel(ch, 0);
            if plasma >= 1e-7 {
                self.inverse_channel(ch, 1);
                self.inverse_channel(ch, 2);
                let power = self.low.iter().map(|x| x[ch] * x[ch]).sum::<f64>() / n as f64;
                let drive = (1. / power.sqrt().max(0.10)).min(9.);
                for i in 0..n {
                    self.wet[i][ch] = self.wet[i][ch] * (1. - 0.18 * plasma)
                        + self.low[i][ch] * self.high[i][ch] * drive * (1.25 * plasma);
                }
            }
        }
        let mut out_bands = [0.; 16];
        for ch in 0..2 {
            for i in 0..n {
                self.work[i] = C::new(self.wet[i][ch], 0.);
            }
            self.forward
                .process_with_scratch(&mut self.work, &mut self.scratch);
            for i in 0..b {
                out_bands[self.meter_index[i]] += self.work[i].norm_sqr() * 0.5;
            }
        }
        let norm = bp.into_iter().chain(out_bands).fold(1e-10, f64::max);
        let bars = |a: [f64; 16]| {
            a.map(|v| ((10. * (v / norm).max(1e-8).log10() + 48.) / 48.).clamp(0., 1.) as f32)
        };
        let mut motion = 0.;
        let mut mass = 0.;
        for i in 0..b {
            motion += self.mag[i]
                * ((i as f64 + self.shift[i]).max(0.5) / (i as f64).max(0.5))
                    .log2()
                    .abs();
            mass += self.mag[i];
        }
        self.meter = Meter {
            input: bars(bp),
            output: bars(out_bands),
            weights: weights.map(|v| v as f32),
            motion: (12. * motion / (mass + 1e-12)) as f32,
        };
        let gain = 10f64.powf(p[8] / 20.);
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
                output[i][ch] = ((1. - p[7] as f32) * self.history[i][ch] + p[7] as f32 * limited)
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
                    p.0[0] = (hop % 90) as f64 / 89.;
                    p.0[1] = ((hop / 20) % 2) as f64;
                    p.0[4] = if hop % 60 < 30 { 50. } else { 1000. };
                    p.0[8] = 6.;
                    p.0[7] = (hop % 5) as f64 / 4.;
                }
                if hop == 190 {
                    core.reset_motion();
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
            eprintln!("Thermal {name}: max {max}, rms {rms}");
            assert!(max < 1e-6);
        }
    }
}

#[cfg(test)]
mod behavior_tests {
    use super::*;
    #[test]
    fn state_fractions_and_pressure() {
        for i in 0..101 {
            let w = phase_weights(i as f64 / 100., 0.5);
            assert!((w.iter().sum::<f64>() - 1.).abs() < 1e-12);
            assert!(w.iter().all(|v| *v >= 0.));
        }
        assert!(phase_weights(0.5, 0.95)[1] > 0.5);
        assert!(phase_weights(0.5, 0.05)[2] > 0.5);
    }
    #[test]
    fn silence_isolation_neutral_and_extreme_controls() {
        for fs in [8000., 44100., 48000., 96000., 192000., 768000.] {
            let mut c = Core::new(fs, PRESETS[1]);
            let mut out = [[0.; 2]; HOP];
            for hop in 0..60 {
                let mut p = PRESETS[hop % 4];
                p.0[0] = (hop % 5) as f64 / 4.;
                p.0[1] = (hop % 2) as f64;
                p.0[4] = if hop % 2 == 0 { 50. } else { 1000. };
                p.0[5] = 1.;
                p.0[6] = 1.;
                p.0[8] = 6.;
                let input: Hop = std::array::from_fn(|i| {
                    [
                        if hop < 5 {
                            0.
                        } else {
                            0.3 * ((hop * HOP + i) as f64 * TAU * 530. / fs).sin() as f32
                        },
                        0.,
                    ]
                });
                c.process_hop(&input, p, &mut out);
                assert!(out
                    .iter()
                    .all(|y| y[0].is_finite() && y[0].abs() <= 1. && y[1] == 0.));
            }
            c.reset_motion();
            assert!(c.thermal.iter().all(|x| *x == 0.) && c.fluid.iter().all(|x| *x == 0.));
        }
    }
}
