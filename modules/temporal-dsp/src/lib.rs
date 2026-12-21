//! Temporal: complementary spectral bands with continuous causal travel times.
use rustfft::{num_complex::Complex64 as C, Fft, FftPlanner};
use std::{f64::consts::TAU, sync::Arc};
pub const FFT: usize = 2048;
pub const HOP: usize = 512;
pub const BINS: usize = 1025;
pub const BANDS: usize = 16;
pub const MAX_DENSITY: f64 = 1.5;
pub type Stereo = [f32; 2];
pub type Hop = [Stereo; HOP];
pub const LABELS: [&str; 9] = [
    "Temporal density",
    "Dispersion / direction",
    "Delay curvature",
    "Attack compression",
    "Early recombination",
    "Time turbulence",
    "Turbulence rate",
    "Wet mix",
    "Wet trim",
];
pub const RANGES: [(f64, f64); 9] = [
    (0., 1.5),
    (-1., 1.),
    (-1., 1.),
    (0., 1.),
    (0., 1.),
    (0., 1.),
    (0.05, 2.),
    (0., 1.),
    (-18., 6.),
];
pub const PRESET_NAMES: [&str; 4] = ["Prism", "Shatter", "Reverse", "Liquid"];
pub const PRESETS: [Params; 4] = [
    Params([0.16, 0.9, 0., 0.12, 0.05, 0., 0.24, 1., -2.]),
    Params([0.65, 0.98, 0.35, 0., 0., 0., 0.24, 1., -4.]),
    Params([0.40, -0.93, -0.25, 0.05, 0.12, 0., 0.24, 1., -3.]),
    Params([0.48, 0.78, 0., 0.32, 0.20, 0.38, 0.36, 1., -4.]),
];
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params(pub [f64; 9]);
impl Default for Params {
    fn default() -> Self {
        PRESETS[0]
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
    pub delays: [f32; 16],
    pub energy: [f32; 16],
    pub spread: f32,
    pub maximum: f32,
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
    masks: Vec<f32>,
    ring: Vec<Stereo>,
    ringlen: usize,
    write: usize,
    total: u64,
    previous_mag: Vec<f64>,
    has_mag: bool,
    onset: f64,
    phase: f64,
    delay: [f64; 16],
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    work: Vec<C>,
    scratch: Vec<C>,
    spec: Vec<[C; 2]>,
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
        self.ola.resize(BANDS * n, [0.; 2]);
        self.win.resize(n, 0.);
        self.work.resize(n, C::default());
        self.spec.resize(b, [C::default(); 2]);
        self.previous_mag.resize(b, 0.);
        self.masks.resize(BANDS * b, 0.);
        let fs = self.fs;
        for i in 0..n {
            self.win[i] = ((0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) / 2.).sqrt() as f32;
        }
        let lo = 45f64.max(2. * fs / n as f64);
        let hi = fs * 0.46;
        let centers: [f64; 16] = std::array::from_fn(|i| lo * (hi / lo).powf(i as f64 / 15.));
        self.masks.fill(0.);
        for i in 0..b {
            let hz = (i as f64 * fs / n as f64).max(centers[0]);
            let k = centers.partition_point(|c| *c <= hz);
            let u = if k == 0 {
                0.
            } else if k >= BANDS {
                15.
            } else {
                (k - 1) as f64
                    + (hz.ln() - centers[k - 1].ln()) / (centers[k].ln() - centers[k - 1].ln())
            };
            let left = u.floor() as usize;
            let frac = u - left as f64;
            let frac = frac * frac * (3. - 2. * frac);
            self.masks[left * b + i] = (1. - frac) as f32;
            self.masks[(left + 1).min(15) * b + i] += frac as f32;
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
        let lo = 45f64.max(2. * fs / n as f64);
        let hi = fs * 0.46;
        let centers: [f64; 16] = std::array::from_fn(|i| lo * (hi / lo).powf(i as f64 / 15.));
        let mut masks = vec![0f32; BANDS * b];
        for i in 0..b {
            let hz = (i as f64 * fs / n as f64).max(centers[0]);
            let k = centers.partition_point(|c| *c <= hz);
            let u = if k == 0 {
                0.
            } else if k >= BANDS {
                15.
            } else {
                (k - 1) as f64
                    + (hz.ln() - centers[k - 1].ln()) / (centers[k].ln() - centers[k - 1].ln())
            };
            let left = u.floor() as usize;
            let frac = u - left as f64;
            let frac = frac * frac * (3. - 2. * frac);
            masks[left * b + i] = (1. - frac) as f32;
            masks[(left + 1).min(15) * b + i] += frac as f32;
        }
        let ringlen = (MAX_DENSITY * fs).ceil() as usize + h + 4;
        let p = p.validated();
        let mut c = Self {
            n,
            h,
            b,
            plans,
            fs,
            dt: h as f64 / fs,
            p,
            win: (0..n)
                .map(|i| ((0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) / 2.).sqrt() as f32)
                .collect(),
            history: vec![[0.; 2]; n],
            ola: vec![[0.; 2]; BANDS * n],
            masks,
            ring: vec![[0.; 2]; BANDS * ringlen],
            ringlen,
            write: 0,
            total: 0,
            previous_mag: vec![0.; b],
            has_mag: false,
            onset: 0.,
            phase: 0.,
            delay: [0.; 16],
            forward,
            inverse,
            work: vec![C::default(); n],
            scratch: vec![C::default(); size],
            spec: vec![[C::default(); 2]; b],
            meter: Meter::default(),
        };
        c.delay = c.delay_law(p, 0., 0.);
        c.update_meter([0.; 16]);
        c.reserve_window_storage();
        c
    }
    pub fn delay_law(&self, p: Params, onset: f64, phase: f64) -> [f64; 16] {
        let p = p.0;
        std::array::from_fn(|i| {
            let u = i as f64 / 15.;
            let x = if p[1] >= 0. { 1. - u } else { u };
            let curve = x.powf(2f64.powf(2. * p[2]));
            let ripple = (phase + 2.4 * std::f64::consts::PI * u).sin()
                * (std::f64::consts::PI * u).sin().powf(0.7);
            let shape = (p[1].abs() * curve + 0.4 * p[5] * ripple).clamp(0., 1.)
                * (1. - 0.88 * p[3] * onset);
            p[0] * self.fs * shape
        })
    }
    pub fn reset(&mut self) {
        self.restart(self.p);
    }
    pub fn restart(&mut self, p: Params) {
        self.p = p.validated();
        self.history.fill([0.; 2]);
        self.ola.fill([0.; 2]);
        self.write = 0;
        self.total = 0;
        self.has_mag = false;
        self.previous_mag.fill(0.);
        self.onset = 0.;
        self.phase = 0.;
        self.delay = self.delay_law(self.p, 0., 0.);
        self.update_meter([0.; 16]);
    }
    pub fn tail_frames(&self, p: Params) -> usize {
        let p = p.validated().0;
        if p[7] <= 1e-6 || p[4] >= 1. - 1e-6 {
            return 0;
        }
        let actual = self.delay.into_iter().fold(0f64, f64::max);
        let goal = p[0] * self.fs * (p[1].abs() + 0.4 * p[5]).min(1.);
        let n = actual.max(goal);
        if n > 0.01 {
            n.ceil() as usize + 2
        } else {
            0
        }
    }
    fn update_meter(&mut self, energy: [f32; 16]) {
        let min = self.delay.into_iter().fold(f64::INFINITY, f64::min);
        let max = self.delay.into_iter().fold(0f64, f64::max);
        self.meter = Meter {
            delays: self.delay.map(|d| (d / self.fs) as f32),
            energy,
            spread: ((max - min) / self.fs) as f32,
            maximum: (max / self.fs) as f32,
        };
    }
    fn read(&self, band: usize, base: i64) -> Stereo {
        let h = self.h;
        let absolute = self.total as i64 + base - self.write as i64;
        let oldest = (self.total as i64 + h as i64 - self.ringlen as i64).max(0);
        if absolute < oldest || absolute >= self.total as i64 + h as i64 {
            [0.; 2]
        } else {
            self.ring[band * self.ringlen + base.rem_euclid(self.ringlen as i64) as usize]
        }
    }
    fn delay_bands(&mut self, goal: [f64; 16], delayed: &mut [Stereo]) {
        let n = self.n;
        let h = self.h;
        delayed.fill([0.; 2]);
        for band in 0..BANDS {
            for i in 0..h {
                self.ring[band * self.ringlen + (self.write + i) % self.ringlen] =
                    self.ola[band * n + i];
            }
            let delta = (goal[band] - self.delay[band]).clamp(-1.35 * h as f64, 0.88 * h as f64);
            for i in 0..h {
                let delay = self.delay[band] + delta * ((i + 1) as f64 / h as f64);
                let pos = self.write as f64 + i as f64 - delay;
                let base = pos.floor() as i64;
                let frac = (pos - base as f64) as f32;
                let a = self.read(band, base);
                let b = self.read(band, base + 1);
                for ch in 0..2 {
                    delayed[i][ch] += a[ch] + frac * (b[ch] - a[ch]);
                }
            }
            self.delay[band] += delta;
        }
        self.write = (self.write + h) % self.ringlen;
        self.total += h as u64;
    }
    pub fn process_hop(&mut self, input: &[Stereo], target: Params, output: &mut [Stereo]) {
        let n = self.n;
        let h = self.h;
        let b = self.b;
        let target = target.validated();
        let a = -(-self.dt / 0.035).exp_m1();
        for i in 0..9 {
            let v = self.p.0[i] + a * (target.0[i] - self.p.0[i]);
            self.p.0[i] = if (v - target.0[i]).abs() < 1e-7 {
                target.0[i]
            } else {
                v
            };
        }
        let p = self.p.0;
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
        let mut flux = 0.;
        let mut mag_sum = 0.;
        for i in 0..b {
            let mag = ((self.spec[i][0].norm_sqr() + self.spec[i][1].norm_sqr()) * 0.5).sqrt();
            if self.has_mag {
                flux += (mag - self.previous_mag[i]).max(0.);
            }
            self.previous_mag[i] = mag;
            mag_sum += mag;
        }
        self.has_mag = true;
        flux /= mag_sum + 1e-12;
        self.onset = ((flux - 0.10) / 0.6)
            .clamp(0., 1.)
            .max(self.onset * (-self.dt / 0.18).exp());
        self.phase = (self.phase + TAU * p[6] * self.dt).rem_euclid(TAU);
        let goal = self.delay_law(self.p, self.onset, self.phase);
        // Inverse-transform L+iR together. This halves the band's inverse
        // n count while retaining independent real stereo band signals.
        let active =
            std::array::from_fn::<_, 2, _>(|ch| self.spec.iter().any(|s| s[ch] != C::default()));
        for band in 0..BANDS {
            for i in 0..b {
                let mask = self.masks[band * b + i] as f64;
                let l = self.spec[i][0] * mask;
                let r = self.spec[i][1] * mask;
                self.work[i] = l + C::new(-r.im, r.re);
                if i > 0 && i < n / 2 {
                    self.work[n - i] = l.conj() + C::new(r.im, r.re);
                }
            }
            self.inverse
                .process_with_scratch(&mut self.work, &mut self.scratch);
            for i in 0..n {
                let scale = self.win[i] as f64 / n as f64;
                if active[0] {
                    self.ola[band * n + i][0] += (self.work[i].re * scale) as f32;
                }
                if active[1] {
                    self.ola[band * n + i][1] += (self.work[i].im * scale) as f32;
                }
            }
        }
        let mut delayed = [[0.; 2]; HOP];
        self.delay_bands(goal, &mut delayed[..h]);
        let gain = 10f64.powf(p[8] / 20.) as f32;
        for i in 0..h {
            for ch in 0..2 {
                let early = self.history[i][ch];
                let wet = (delayed[i][ch] + p[4] as f32 * (early - delayed[i][ch])) * gain;
                let over = (wet.abs() - 0.88).max(0.);
                let limited = if wet.abs() > 0.88 {
                    wet.signum() * (0.88 + 0.119 * over / (0.119 + over))
                } else {
                    wet
                };
                output[i][ch] = ((1. - p[7] as f32) * early + p[7] as f32 * limited).clamp(-1., 1.);
            }
        }
        let mut energy = [0.; 16];
        for band in 0..BANDS {
            let mut power = 0f64;
            for i in 0..h {
                for ch in 0..2 {
                    let x = self.ola[band * n + i][ch];
                    power += (x * x) as f64;
                }
            }
            let power = (power / (h * 2) as f64) as f32;
            energy[band] = ((10. * power.max(1e-12).log10() + 65.) / 65.).clamp(0., 1.);
            self.ola.copy_within(band * n + h..(band + 1) * n, band * n);
            self.ola[(band + 1) * n - h..(band + 1) * n].fill([0.; 2]);
        }
        self.update_meter(energy);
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
            let states: serde_json::Value = serde_json::from_slice(
                &std::fs::read(folder.join(format!("{name}.json"))).unwrap(),
            )
            .unwrap();
            let mut c = Core::new(48000., if case < 4 { PRESETS[case] } else { PRESETS[0] });
            let mut max = 0f32;
            let mut sum = 0f64;
            let mut delay_error = 0f64;
            let mut tail_diffs = 0;
            let mut out = [[0.; 2]; HOP];
            for (hop, block) in input.chunks_exact(HOP).enumerate() {
                let mut p = if case < 4 {
                    PRESETS[case]
                } else {
                    PRESETS[(hop / 40) % 4]
                };
                if case == 4 {
                    p.0[0] = if hop % 80 < 40 { 1.5 } else { 0. };
                    p.0[1] = if hop % 120 < 40 {
                        -1.
                    } else if hop % 120 < 80 {
                        1.
                    } else {
                        0.
                    };
                    p.0[2] = if hop % 60 < 30 { -1. } else { 1. };
                    p.0[3] = (hop % 2) as f64;
                    p.0[4] = (hop % 3 == 0) as u8 as f64;
                    p.0[5] = (hop % 4 < 2) as u8 as f64;
                    p.0[6] = if hop % 80 < 40 { 0.05 } else { 2. };
                    p.0[8] = 6.;
                    p.0[7] = (hop % 5) as f64 / 4.;
                }
                c.process_hop(block.try_into().unwrap(), p, &mut out);
                for i in 0..HOP {
                    for ch in 0..2 {
                        let j = ((hop * HOP + i) * 2 + ch) * 4;
                        let expected = f32::from_le_bytes(bytes[j..j + 4].try_into().unwrap());
                        let e = (out[i][ch] - expected).abs();
                        max = max.max(e);
                        sum += (e as f64).powi(2);
                    }
                }
                for band in 0..16 {
                    delay_error = delay_error
                        .max((c.delay[band] - states[hop]["delays"][band].as_f64().unwrap()).abs());
                }
                if c.tail_frames(p) != states[hop]["tail"].as_u64().unwrap() as usize {
                    tail_diffs += 1;
                }
            }
            let rms = (sum / (input.len() * 2) as f64).sqrt();
            eprintln!("Temporal {name}: max {max}, rms {rms}, delay {delay_error}, tail differences {tail_diffs}");
            assert!(max < 1e-6);
            assert!(delay_error < 1e-5);
            assert_eq!(tail_diffs, 0);
        }
    }
}

#[cfg(test)]
mod behavior_tests {
    use super::*;
    fn render(input: &[Stereo], fs: f64, p: Params, frames: usize) -> Vec<Stereo> {
        let mut c = Core::new(fs, p);
        let mut y = Vec::new();
        let mut out = [[0.; 2]; HOP];
        for start in (0..frames).step_by(HOP) {
            let x: Hop = std::array::from_fn(|i| input.get(start + i).copied().unwrap_or([0.; 2]));
            c.process_hop(&x, p, &mut out);
            y.extend_from_slice(&out);
        }
        y
    }
    fn centroid(x: &[Stereo], fs: f64) -> f64 {
        let mut energy = 0.;
        let mut moment = 0.;
        for (i, s) in x.iter().enumerate() {
            let power = (s[0] as f64).powi(2);
            energy += power;
            moment += i as f64 / fs * power;
        }
        moment / energy
    }
    fn flat_params() -> Params {
        let mut p = PRESETS[0];
        p.0[0] = 0.3;
        p.0[1] = 1.;
        p.0[2] = 0.;
        p.0[3] = 0.;
        p.0[4] = 0.;
        p.0[5] = 0.;
        p.0[8] = 0.;
        p
    }
    #[test]
    fn measured_band_travel_times_follow_both_directions() {
        for fs in [44100., 48000.] {
            for direction in [1., -1.] {
                let mut measured = Vec::new();
                for frequency in [100., 500., 3000., 9000.] {
                    let mut p = flat_params();
                    p.0[1] = direction;
                    let mut x = vec![[0.; 2]; (0.5 * fs) as usize];
                    for i in 0..(0.18 * fs) as usize {
                        let t = i as f64 / fs;
                        let sample = (0.22
                            * (TAU * frequency * t).sin()
                            * (std::f64::consts::PI * t / 0.18).sin().powi(2))
                            as f32;
                        x[(0.08 * fs) as usize + i] = [sample, -0.7 * sample];
                    }
                    let y = render(&x, fs, p, (0.8 * fs) as usize + 2 * FFT);
                    assert!(y.iter().all(|s| (s[1] + 0.7 * s[0]).abs() < 2e-6));
                    let delay = centroid(&y, fs) - centroid(&x, fs) - (FFT - HOP) as f64 / fs;
                    let lo = 45f64.max(2. * fs / FFT as f64);
                    let mut expected = 0.3
                        * (1. - ((frequency / lo).ln() / ((fs * 0.46) / lo).ln()).clamp(0., 1.));
                    if direction < 0. {
                        expected = 0.3 - expected;
                    }
                    assert!(
                        (delay - expected).abs() < 0.025,
                        "{fs}, {frequency}, {direction}: {delay} vs {expected}"
                    );
                    measured.push(delay);
                }
                assert!(measured
                    .windows(2)
                    .all(|w| (w[1] - w[0]) * direction < -0.03));
            }
        }
    }
    #[test]
    fn fractional_delay_compression_and_audible_tail() {
        let fs = 48000.;
        let p = flat_params();
        let mut c = Core::new(fs, p);
        c.delay.fill(123.25);
        c.ola[0] = [0.4, -0.2];
        let mut out = [[0.; 2]; HOP];
        c.delay_bands(c.delay, &mut out);
        assert!((out[123][0] - 0.3).abs() < 1e-6 && (out[124][0] - 0.1).abs() < 1e-6);
        assert_eq!(out.iter().filter(|s| s[0] != 0.).count(), 2);
        let mut compressed = p;
        compressed.0[3] = 1.;
        let a = c.delay_law(compressed, 1., 0.);
        let b = c.delay_law(p, 0., 0.);
        assert!(a.into_iter().fold(0f64, f64::max) < 0.13 * b.into_iter().fold(0f64, f64::max));
        let mut x = vec![[0.; 2]; 4800];
        for i in 0..2400 {
            let t = i as f64 / fs;
            let v = (0.2 * (TAU * 100. * t).sin() * (std::f64::consts::PI * t / 0.05).sin().powi(2))
                as f32;
            x[2400 + i] = [v, 0.];
        }
        let y = render(&x, fs, p, x.len() + c.tail_frames(p) + FFT);
        assert!(y[x.len()..].iter().any(|s| s[0].abs() > 0.09));
        let mut dry = p;
        dry.0[7] = 0.;
        assert_eq!(c.tail_frames(dry), 0);
        dry.0[7] = 1.;
        dry.0[4] = 1.;
        assert_eq!(c.tail_frames(dry), 0);
    }
    #[test]
    fn neutral_bypass_and_restart_are_clean() {
        let fs = 48000.;
        let x: Vec<Stereo> = (0..HOP * 40)
            .map(|i| [(0.2 * (TAU * 530. * i as f64 / fs).sin()) as f32, 0.])
            .collect();
        for bypass in [false, true] {
            let mut p = flat_params();
            if bypass {
                p.0[7] = 0.;
            } else {
                p.0[1] = 0.;
            }
            let y = render(&x, fs, p, x.len() + FFT);
            for (i, s) in y.iter().enumerate() {
                let expected = if i < FFT - HOP {
                    0.
                } else {
                    x.get(i - (FFT - HOP)).map_or(0., |s| s[0])
                };
                if bypass {
                    assert_eq!(s[0], expected);
                } else {
                    assert!((s[0] - expected).abs() < 2e-6);
                }
            }
        }
        let p = flat_params();
        let mut c = Core::new(fs, p);
        let mut out = [[0.; 2]; HOP];
        for _ in 0..100 {
            c.process_hop(&[[0.2, -0.1]; HOP], p, &mut out);
        }
        c.restart(p);
        for _ in 0..100 {
            c.process_hop(&[[0.; 2]; HOP], p, &mut out);
            assert!(out.iter().all(|s| *s == [0.; 2]));
        }
    }
    #[test]
    fn extremes_and_ring_wrap_remain_bounded() {
        for fs in [8000., 44100., 48000., 96000., 192000., 768000.] {
            let mut c = Core::new(fs, PRESETS[0]);
            let mut out = [[0.; 2]; HOP];
            for hop in 0..100 {
                let p = Params([
                    if hop % 2 == 0 { 1.5 } else { 0. },
                    if hop % 3 == 0 { -1. } else { 1. },
                    if hop % 2 == 0 { -1. } else { 1. },
                    (hop % 2) as f64,
                    (hop % 3 == 0) as u8 as f64,
                    (hop % 4 < 2) as u8 as f64,
                    2.,
                    (hop % 5) as f64 / 4.,
                    6.,
                ]);
                let x: Hop =
                    std::array::from_fn(|i| [0.3 * ((hop * HOP + i) as f32 * 0.13).sin(), 0.]);
                c.process_hop(&x, p, &mut out);
                assert!(out
                    .iter()
                    .all(|s| s[0].is_finite() && s[0].abs() <= 1. && s[1] == 0.));
                assert!(c.delay.iter().all(|d| *d >= 0. && *d <= 1.5 * fs + 1e-6));
            }
        }
    }
}
