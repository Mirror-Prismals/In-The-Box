//! Shared causal prediction/residual filter. The input is observed only after
//! the current forecast. Host streaming adds bounded worker lead to WOLA delay.
use rustfft::{num_complex::Complex64 as C, Fft, FftPlanner};
use std::f64::consts::TAU;
use std::sync::{
    atomic::{AtomicU32, AtomicU64, Ordering},
    Arc,
};
pub const FFT: usize = 2048;
pub const HOP: usize = 512;
pub const BINS: usize = FFT / 2 + 1;
pub const BANDS: usize = 16;
pub const ANALYSIS_DELAY: usize = FFT - HOP;
pub const WORKER_HEADROOM: usize = HOP;
pub const STREAM_DELAY: usize = HOP + WORKER_HEADROOM;
pub const WORKER_LATENCY: usize = ANALYSIS_DELAY + STREAM_DELAY;
pub const DIRECT_LATENCY: usize = ANALYSIS_DELAY + HOP;
pub const MAX_LATENCY: usize = 2 * WORKER_LATENCY;
pub type Stereo = [f32; 2];
pub type Hop = [Stereo; HOP];
pub const KEYS: [&str; 9] = [
    "focus",
    "expectation",
    "strictness",
    "learning",
    "memory",
    "forgetting",
    "recurrence",
    "mix",
    "trim",
];
pub const LABELS: [&str; 9] = [
    "Expected ↔ Surprise",
    "Expectation depth",
    "Familiarity / strictness",
    "Learning response time",
    "Pattern memory length",
    "Forgetting half-life",
    "Recurring pattern influence",
    "Wet mix",
    "Wet trim",
];
pub const RANGES: [(f64, f64); 9] = [
    (-1., 1.),
    (0., 1.),
    (0., 1.),
    (0.035, 1.5),
    (0.5, 12.),
    (0.5, 120.),
    (0., 1.),
    (0., 1.),
    (-18., 6.),
];
pub const PRESET_NAMES: [&str; 4] = ["Surprise", "Loops", "Expected", "Transient"];
pub const PRESETS: [Params; 4] = [
    Params([1., 1., 0.48, 0.18, 8., 60., 1., 1., 0.]),
    Params([1., 1., 0.72, 0.10, 12., 120., 1., 1., 0.]),
    Params([-1., 1., 0.40, 0.13, 8., 60., 0.9, 1., 0.]),
    Params([1., 1., 0.30, 0.065, 4., 15., 0., 1., 3.]),
];
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params(pub [f64; 9]);
impl Default for Params {
    fn default() -> Self {
        PRESETS[0]
    }
}
impl Params {
    pub fn validated(mut self) -> Self {
        for (i, v) in self.0.iter_mut().enumerate() {
            *v = if v.is_finite() {
                v.clamp(RANGES[i].0, RANGES[i].1)
            } else {
                PRESETS[0].0[i]
            };
        }
        self
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Meter {
    pub input: [f32; 16],
    pub surprise: [f32; 16],
    pub confidence: f32,
    pub lag: f32,
    pub repeat: f32,
    pub weights: [f32; 4],
}
pub struct MeterBus {
    values: [AtomicU32; 39],
    schedule_rate: AtomicU32,
    schedule_maximum: AtomicU32,
    schedule_latency: [AtomicU32; 4],
    pub underruns: AtomicU64,
}
impl Default for MeterBus {
    fn default() -> Self {
        Self {
            values: std::array::from_fn(|_| AtomicU32::new(0)),
            schedule_rate: AtomicU32::new(0),
            schedule_maximum: AtomicU32::new(0),
            schedule_latency: std::array::from_fn(|_| AtomicU32::new(0)),
            underruns: AtomicU64::new(0),
        }
    }
}
impl MeterBus {
    pub fn configure_schedule(&self, rate: f32, latencies: [usize; 4]) {
        for (i, latency) in latencies.into_iter().enumerate() {
            self.schedule_latency[i].store(latency as u32, Ordering::Relaxed);
        }
        self.schedule_rate.store(rate.to_bits(), Ordering::Release);
    }
    pub fn configure_host_schedule(&self, rate: f32, maximum_block: usize) {
        self.schedule_maximum
            .store(maximum_block as u32, Ordering::Relaxed);
        self.schedule_rate.store(rate.to_bits(), Ordering::Release);
    }
    pub fn latency_ms(&self, kind: Kind) -> Option<f32> {
        let rate = f32::from_bits(self.schedule_rate.load(Ordering::Acquire));
        if rate > 0. {
            Some(self.schedule_latency[kind as usize].load(Ordering::Relaxed) as f32 * 1000. / rate)
        } else {
            None
        }
    }
    pub fn latency_ms_for(&self, kind: Kind, window: Window) -> Option<f32> {
        let rate = f32::from_bits(self.schedule_rate.load(Ordering::Acquire));
        if rate <= 0. {
            return None;
        }
        let maximum = self.schedule_maximum.load(Ordering::Relaxed) as usize;
        if maximum > 0 {
            return Some(
                kind_latency_window(kind, window, rate as f64, maximum) as f32 * 1000. / rate,
            );
        }
        let original = self.schedule_latency[kind as usize].load(Ordering::Relaxed) as usize;
        let headroom = if original == DIRECT_LATENCY {
            0
        } else {
            window.worker_headroom(kind)
        };
        Some((window.samples() + headroom) as f32 * 1000. / rate)
    }
    pub fn publish(&self, m: Meter) {
        for (i, v) in m
            .input
            .into_iter()
            .chain(m.surprise)
            .chain([m.confidence, m.lag, m.repeat])
            .chain(m.weights)
            .enumerate()
        {
            self.values[i].store(v.to_bits(), Ordering::Relaxed);
        }
    }
    pub fn read(&self) -> Meter {
        Meter {
            input: std::array::from_fn(|i| f32::from_bits(self.values[i].load(Ordering::Relaxed))),
            surprise: std::array::from_fn(|i| {
                f32::from_bits(self.values[16 + i].load(Ordering::Relaxed))
            }),
            confidence: f32::from_bits(self.values[32].load(Ordering::Relaxed)),
            lag: f32::from_bits(self.values[33].load(Ordering::Relaxed)),
            repeat: f32::from_bits(self.values[34].load(Ordering::Relaxed)),
            weights: std::array::from_fn(|i| {
                f32::from_bits(self.values[35 + i].load(Ordering::Relaxed))
            }),
        }
    }
}
struct History {
    data: Box<[Stereo]>,
    total: usize,
}
impl History {
    fn new(cap: usize) -> Self {
        Self {
            data: vec![[0.; 2]; cap].into_boxed_slice(),
            total: 0,
        }
    }
    fn clear(&mut self) {
        self.total = 0;
    }
    fn available(&self) -> usize {
        self.total.min(self.data.len())
    }
    fn push(&mut self, x: &[Stereo]) {
        for sample in x {
            let at = self.total % self.data.len();
            self.data[at] = *sample;
            self.total += 1;
        }
    }
    fn back(&self, n: usize, age: usize, i: usize) -> Stereo {
        debug_assert!(n + age <= self.available() && i < n);
        self.data[(self.total - age - n + i) % self.data.len()]
    }
}
struct Plan {
    n: usize,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
}
struct Correlation {
    plans: Vec<Plan>,
    a: Vec<C>,
    b: Vec<C>,
    sum: Vec<C>,
    scratch: Vec<C>,
    energy: Vec<f64>,
    score: Vec<f64>,
    reference_key: Option<(usize, usize, usize, usize, usize)>,
    reference_energy: f64,
}
impl Correlation {
    fn new(maximum: usize) -> Self {
        let max = maximum.next_power_of_two().max(FFT);
        let mut planner = FftPlanner::new();
        let mut plans = Vec::new();
        let mut n = 1;
        let mut scratch = 0;
        while n <= max {
            let forward = planner.plan_fft_forward(n);
            let inverse = planner.plan_fft_inverse(n);
            scratch = scratch
                .max(forward.get_inplace_scratch_len())
                .max(inverse.get_inplace_scratch_len());
            plans.push(Plan {
                n,
                forward,
                inverse,
            });
            n *= 2;
        }
        Self {
            plans,
            a: vec![C::default(); max],
            b: vec![C::default(); max],
            sum: vec![C::default(); max],
            scratch: vec![C::default(); scratch],
            energy: vec![0.; max + 1],
            score: vec![0.; max],
            reference_key: None,
            reference_energy: 0.,
        }
    }
    fn run(
        &mut self,
        history: &History,
        n: usize,
        age: usize,
        reference: &History,
        m: usize,
        ref_age: usize,
    ) -> usize {
        let size = n.next_power_of_two();
        let p = &self.plans[size.trailing_zeros() as usize];
        debug_assert_eq!(p.n, size);
        // A complex correlation of L+iR has the desired stereo dot product
        // in its real component. Pack both channels to replace four forward
        // transforms with two, preserving the full-rate matching law.
        self.a[..size].fill(C::default());
        self.energy[0] = 0.;
        for i in 0..n {
            let x = history.back(n, age, i);
            self.a[i] = C::new(x[0] as f64, x[1] as f64);
            self.energy[i + 1] =
                self.energy[i] + x.into_iter().map(|v| (v as f64).powi(2)).sum::<f64>();
        }
        p.forward
            .process_with_scratch(&mut self.a[..size], &mut self.scratch);
        let key = (
            reference.data.as_ptr() as usize,
            reference.total,
            size,
            m,
            ref_age,
        );
        if self.reference_key != Some(key) {
            self.b[..size].fill(C::default());
            self.reference_energy = 0.;
            for i in 0..m {
                let x = reference.back(m, ref_age, i);
                self.b[i] = C::new(x[0] as f64, x[1] as f64);
                self.reference_energy += x.into_iter().map(|v| (v as f64).powi(2)).sum::<f64>();
            }
            p.forward
                .process_with_scratch(&mut self.b[..size], &mut self.scratch);
            self.reference_key = Some(key);
        }
        for i in 0..size {
            self.sum[i] = self.a[i] * self.b[i].conj();
        }
        p.inverse
            .process_with_scratch(&mut self.sum[..size], &mut self.scratch);
        let reference_energy = self.reference_energy;
        let count = n - m + 1;
        for i in 0..count {
            let energy = (self.energy[i + m] - self.energy[i]).max(0.);
            let denom = (energy * reference_energy).sqrt();
            self.score[i] = if energy > (reference_energy * 0.025).max(1e-10) && denom > 1e-10 {
                (self.sum[i].re / size as f64 / denom.max(1e-10)).clamp(-1., 1.)
            } else {
                0.
            };
        }
        count
    }
}
pub struct Core {
    n: usize,
    h: usize,
    b: usize,
    plans: Vec<(Arc<dyn Fft<f64>>, Arc<dyn Fft<f64>>)>,
    fs: f64,
    dt: f64,
    p: Params,
    history: Vec<Stereo>,
    ola: Vec<Stereo>,
    win: Vec<f32>,
    raw: History,
    coarse: History,
    context: usize,
    decim: usize,
    previous: Vec<C>,
    older: Vec<C>,
    has_previous: bool,
    has_older: bool,
    error: Vec<f64>,
    power: Vec<f64>,
    lag: usize,
    search_count: i32,
    repeat_weight: f64,
    repeat_gain: f64,
    correlation: Correlation,
    rank: Vec<f64>,
    plan: Plan,
    scratch: Vec<C>,
    work: Vec<C>,
    spec: Vec<C>,
    local: Vec<C>,
    predicted: Vec<C>,
    residual: Vec<C>,
    coarse_hop: Vec<Stereo>,
    bands: Vec<usize>,
    normalizer: f64,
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
        self.plan.n = n;
        self.plan.forward = self.plans[index].0.clone();
        self.plan.inverse = self.plans[index].1.clone();
        self.history.resize(n, [0.; 2]);
        self.ola.resize(n, [0.; 2]);
        self.win.resize(n, 0.);
        self.work.resize(n, C::default());
        self.spec.resize(b * 2, C::default());
        self.previous.resize(b * 2, C::default());
        self.older.resize(b * 2, C::default());
        self.error.resize(b, 0.);
        self.power.resize(b, 0.);
        self.local.resize(b * 2, C::default());
        self.predicted.resize(b * 2, C::default());
        self.residual.resize(b * 2, C::default());
        self.coarse_hop.resize(h / self.decim, [0.; 2]);
        self.bands.resize(b, 0);
        let fs = self.fs;
        for i in 0..n {
            self.win[i] = ((0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()) / 2.).sqrt() as f32;
        }
        self.context = (2 * h).max((0.12 * fs / h as f64).round_ties_even() as usize * h);
        let high = (0.5 * fs).max(36.);
        let mut edges = [0.; 15];
        for i in 0..15 {
            edges[i] = (35f64.ln() + (high.ln() - 35f64.ln()) * i as f64 / 14.).exp();
        }
        edges[0] = 35.;
        edges[14] = high;
        for i in 0..b {
            let f = i as f64 * fs / n as f64;
            self.bands[i] = edges.partition_point(|v| *v < f).min(15);
        }
        self.normalizer = n as f64 * self.win.iter().map(|v| v * v).sum::<f32>() as f64 / 2.;
        self.restart(self.p);
    }

    pub fn new(fs: f64, params: Params) -> Self {
        let (n, h, b) = (FFT, HOP, BINS);
        let fs = if fs.is_finite() {
            fs.clamp(8000., 768000.)
        } else {
            48000.
        };
        let context = (2 * h).max((0.12 * fs / h as f64).round_ties_even() as usize * h);
        let decim = 1usize << ((fs / 1500.).log2().round_ties_even().clamp(2., 7.) as u32);
        let cap = ((12. * fs + context as f64 + 4. * n as f64) / h as f64).ceil() as usize * h;
        let correlation = Correlation::new((cap / decim).max(context + 2 * decim + 8));
        let maximum = correlation.score.len();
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
        let scratch = vec![
            C::default();
            forward
                .get_inplace_scratch_len()
                .max(inverse.get_inplace_scratch_len())
        ];
        let win: Vec<f32> = (0..n)
            .map(|i| {
                (((0.5 - 0.5 * (2. * std::f64::consts::PI * i as f64 / n as f64).cos()) / 2.)
                    .sqrt()) as f32
            })
            .collect();
        let window_power = win.iter().map(|v| v * v).sum::<f32>() as f64;
        let high = (0.5 * fs).max(36.);
        let mut edges = [0.; 15];
        for i in 0..15 {
            edges[i] = (35f64.ln() + (high.ln() - 35f64.ln()) * i as f64 / 14.).exp();
        }
        edges[0] = 35.;
        edges[14] = high;
        let bands = (0..b)
            .map(|i| {
                let f = i as f64 * fs / n as f64;
                edges.partition_point(|&v| v < f).min(15)
            })
            .collect();
        let mut c = Self {
            n,
            h,
            b,
            plans,
            fs,
            dt: h as f64 / fs,
            p: params.validated(),
            history: vec![[0.; 2]; n],
            ola: vec![[0.; 2]; n],
            win,
            raw: History::new(cap),
            coarse: History::new(cap / decim),
            context,
            decim,
            previous: vec![C::default(); b * 2],
            older: vec![C::default(); b * 2],
            has_previous: false,
            has_older: false,
            error: vec![0.; b],
            power: vec![0.; b],
            lag: 0,
            search_count: 0,
            repeat_weight: 0.,
            repeat_gain: 1.,
            correlation,
            rank: vec![0.; maximum],
            plan: Plan {
                n: n,
                forward,
                inverse,
            },
            scratch,
            work: vec![C::default(); n],
            spec: vec![C::default(); b * 2],
            local: vec![C::default(); b * 2],
            predicted: vec![C::default(); b * 2],
            residual: vec![C::default(); b * 2],
            coarse_hop: vec![[0.; 2]; h / decim],
            bands,
            normalizer: n as f64 * window_power / 2.,
            meter: Meter::default(),
        };
        c.reserve_window_storage();
        c
    }
    pub fn reset_model(&mut self) {
        self.correlation.reference_key = None;
        self.raw.clear();
        self.coarse.clear();
        self.has_previous = false;
        self.has_older = false;
        self.error.fill(0.);
        self.power.fill(0.);
        self.lag = 0;
        self.search_count = 0;
        self.repeat_weight = 0.;
        self.repeat_gain = 1.;
        self.meter = Meter::default();
    }
    pub fn restart(&mut self, params: Params) {
        self.reset_model();
        self.p = params.validated();
        self.history.fill([0.; 2]);
        self.ola.fill([0.; 2]);
    }
    fn smooth(&mut self, target: Params) {
        let target = target.validated();
        let a = -(-self.dt / 0.04).exp_m1();
        for i in 0..9 {
            let old = self.p.0[i];
            let goal = target.0[i];
            self.p.0[i] = if (old - goal).abs() < 1e-7 {
                goal
            } else if (3..=5).contains(&i) {
                old * (a * (goal / old).ln()).exp()
            } else {
                old + a * (goal - old)
            };
        }
    }
    fn trust(&self, quality: f64) -> f64 {
        let s = self.p.0[2];
        let lo = 0.08 + 0.66 * s;
        let hi = 0.61 + 0.38 * s;
        let x = ((quality - lo) / (hi - lo)).clamp(0., 1.);
        x * x * (3. - 2. * x)
    }
    fn limits(&self) -> (usize, i64) {
        let n = self.n;
        let h = self.h;
        let low = (n + h).max((0.22 * self.fs) as usize);
        let high = ((self.p.0[4] * self.fs) as i64)
            .min(self.raw.total as i64 - self.context as i64)
            .min(self.raw.data.len() as i64 - self.context as i64);
        (low, high)
    }
    fn quality(&self, lag: usize, m: usize) -> (f64, f64) {
        if lag == 0 || lag + m > self.raw.available() {
            return (0., 1.);
        }
        let mut aa = 0.;
        let mut bb = 0.;
        let mut dot = 0.;
        for i in 0..m {
            let a = self.raw.back(m, 0, i);
            let b = self.raw.back(m, lag, i);
            for ch in 0..2 {
                aa += (a[ch] * a[ch]) as f64;
                bb += (b[ch] * b[ch]) as f64;
                dot += (a[ch] * b[ch]) as f64;
            }
        }
        if aa.min(bb) < 1e-8 * m as f64 {
            return (0., 1.);
        }
        (
            (dot / (aa * bb).sqrt()).clamp(0., 1.),
            (dot / bb).clamp(0.25, 2.),
        )
    }
    fn search(&mut self) -> usize {
        let (lo, hi) = self.limits();
        if hi < lo as i64 {
            return 0;
        }
        let hi = hi as usize;
        let high = hi / self.decim;
        let low = lo.div_ceil(self.decim);
        if high < low {
            return 0;
        }
        let mut best_lag = 0;
        let mut best_score = 0.;
        if self.lag >= lo && self.lag <= hi {
            let q = self.quality(self.lag, self.context).0;
            best_lag = self.lag;
            best_score = q;
            if q > 0.998 {
                return self.lag;
            }
        }
        let m = self.context / self.decim;
        let energy = (0..m)
            .map(|i| {
                self.coarse
                    .back(m, 0, i)
                    .into_iter()
                    .map(|v| v * v)
                    .sum::<f32>()
            })
            .sum::<f32>()
            / (m * 2) as f32;
        if energy < 1e-11 {
            return 0;
        }
        self.correlation
            .run(&self.coarse, m + high, 0, &self.coarse, m, 0);
        let count = high - low + 1;
        for i in 0..count {
            let lag = (high - i) * self.decim;
            self.rank[i] = self.correlation.score[i]
                - 0.04 * (1. - (-(lag as f64) / (self.fs * self.p.0[5])).exp());
        }
        for _ in 0..4 {
            let mut k = 0;
            for i in 1..count {
                if self.rank[i] > self.rank[k] {
                    k = i;
                }
            }
            if self.rank[k] < 0.12 {
                break;
            }
            let approx = (high - k) * self.decim;
            for i in k.saturating_sub(3)..(k + 4).min(count) {
                self.rank[i] = -2.;
            }
            let small = lo.max(approx.saturating_sub(self.decim + 3));
            let large = hi.min(approx + self.decim + 3);
            let n = self.correlation.run(
                &self.raw,
                self.context + large - small,
                small,
                &self.raw,
                self.context,
                0,
            );
            let mut j = 0;
            for i in 1..n {
                if self.correlation.score[i] > self.correlation.score[j] {
                    j = i;
                }
            }
            let q = self.correlation.score[j];
            if q > best_score + 0.003 || best_lag == 0 {
                best_lag = large - j;
                best_score = q;
            }
            if best_score > 0.998 {
                break;
            }
        }
        if best_score > 0.30 {
            best_lag
        } else {
            0
        }
    }
    fn forecast(&mut self) -> f64 {
        let n = self.n;
        let h = self.h;
        let b = self.b;
        self.local.fill(C::default());
        if self.has_previous && self.has_older {
            for i in 0..b * 2 {
                let step = self.previous[i] * self.older[i].conj();
                self.local[i] = self.previous[i] * step / step.norm().max(1e-14);
            }
        }
        for bin in 0..b {
            let quality =
                (1. - (self.error[bin] / self.power[bin].max(1e-12)).sqrt()).clamp(0., 1.);
            let trust = self.trust(quality) * (self.power[bin] / 1e-8).clamp(0., 1.);
            for ch in 0..2 {
                let i = bin * 2 + ch;
                self.predicted[i] = self.local[i] * trust;
            }
        }
        let before = self.lag;
        self.search_count -= 1;
        let (lo, hi) = self.limits();
        if self.p.0[6] > 0.0005 && self.search_count <= 0 {
            self.lag = self.search();
            self.search_count = (0.105 / self.dt).round_ties_even().max(1.) as i32;
        }
        if self.lag < lo || self.lag as i64 > hi || self.p.0[6] < 0.0005 {
            self.lag = 0;
        }
        let (q, gain) = self.quality(self.lag, self.context.min(4 * h));
        let desired = if self.lag != 0 {
            self.trust(q) * (-(self.lag as f64) / (self.fs * self.p.0[5])).exp2()
        } else {
            0.
        };
        let tau = if desired < self.repeat_weight {
            0.045f64.min(self.p.0[3])
        } else {
            self.p.0[3]
        };
        self.repeat_weight += -(-self.dt / tau).exp_m1() * (desired - self.repeat_weight);
        if self.lag != 0 && self.lag != before {
            self.repeat_gain = gain;
        } else {
            self.repeat_gain += -(-self.dt / 0.04).exp_m1() * (gain - self.repeat_gain);
        }
        let mut weight = self.repeat_weight * self.p.0[6];
        if self.lag != 0 && weight > 1e-6 {
            for ch in 0..2 {
                for i in 0..n {
                    let sample = self.raw.back(n, self.lag - h, i);
                    self.work[i] = C::new((sample[ch] * self.win[i]) as f64, 0.);
                }
                self.plan
                    .forward
                    .process_with_scratch(&mut self.work, &mut self.scratch);
                for i in 0..b {
                    self.predicted[i * 2 + ch] = self.predicted[i * 2 + ch] * (1. - weight)
                        + self.work[i] * (self.repeat_gain * weight);
                }
            }
        } else {
            weight = 0.;
        }
        for ch in 0..2 {
            self.predicted[ch].im = 0.;
            self.predicted[(b - 1) * 2 + ch].im = 0.;
        }
        weight
    }
    pub fn process_hop(&mut self, input: &[Stereo], target: Params, output: &mut [Stereo]) {
        let n = self.n;
        let h = self.h;
        let b = self.b;
        self.smooth(target);
        let weight = self.forecast();
        self.history.copy_within(h..n, 0);
        self.history[n - h..].copy_from_slice(input);
        for ch in 0..2 {
            for i in 0..n {
                self.work[i] = C::new((self.history[i][ch] * self.win[i]) as f64, 0.);
            }
            self.plan
                .forward
                .process_with_scratch(&mut self.work, &mut self.scratch);
            for i in 0..b {
                let index = i * 2 + ch;
                let spec = self.work[i];
                self.spec[index] = spec;
                let estimate = self.predicted[index] * self.p.0[1];
                self.residual[index] = spec - estimate;
                let focus = self.p.0[0];
                self.work[i] = if focus >= 0. {
                    spec - estimate * focus
                } else {
                    spec * (1. + focus) - estimate * focus
                };
            }
            for i in b..n {
                self.work[i] = self.work[n - i].conj();
            }
            self.plan
                .inverse
                .process_with_scratch(&mut self.work, &mut self.scratch);
            for i in 0..n {
                self.ola[i][ch] += (self.work[i].re / n as f64 * self.win[i] as f64) as f32;
            }
        }
        let gain = 10f64.powf(self.p.0[8] / 20.) as f32;
        let mix = self.p.0[7] as f32;
        for i in 0..h {
            for ch in 0..2 {
                let wet = self.ola[i][ch] * gain;
                let magnitude = wet.abs();
                let over = (magnitude - 0.88).max(0.);
                let limited = if magnitude > 0.88 {
                    wet.signum() * (0.88 + 0.119 * over / (0.119 + over))
                } else {
                    wet
                };
                output[i][ch] = ((1. - mix) * self.history[i][ch] + mix * limited).clamp(-1., 1.);
            }
        }
        self.ola.copy_within(h..n, 0);
        self.ola[n - h..].fill([0.; 2]);
        let a = -(-self.dt / self.p.0[3]).exp_m1();
        let mut ib = [0.; 16];
        let mut rb = [0.; 16];
        let mut total_input = 0.;
        let mut total_residual = 0.;
        for bin in 0..b {
            let mut err = 0.;
            let mut power = 0.;
            let mut local_power = 0.;
            let mut residual = 0.;
            for ch in 0..2 {
                let i = bin * 2 + ch;
                err += (self.spec[i] - self.local[i]).norm().powi(2) * 0.5;
                power += self.spec[i].norm().powi(2) * 0.5;
                local_power += self.local[i].norm().powi(2) * 0.5;
                residual += self.residual[i].norm().powi(2) * 0.5;
            }
            self.error[bin] += a * (err - self.error[bin]);
            self.power[bin] += a * (power.max(local_power) - self.power[bin]);
            ib[self.bands[bin]] += power;
            rb[self.bands[bin]] += residual;
            total_input += power;
            total_residual += residual;
        }
        std::mem::swap(&mut self.older, &mut self.previous);
        self.previous.copy_from_slice(&self.spec);
        self.has_older = self.has_previous;
        self.has_previous = true;
        self.raw.push(input);
        for (i, group) in input.chunks_exact(self.decim).enumerate() {
            for ch in 0..2 {
                self.coarse_hop[i][ch] =
                    group.iter().map(|s| s[ch]).sum::<f32>() / self.decim as f32;
            }
        }
        self.coarse.push(&self.coarse_hop);
        let bars = |values: [f64; 16]| {
            values.map(|v| {
                ((10. * (v / self.normalizer).max(1e-12).log10() + 66.) / 66.).clamp(0., 1.) as f32
            })
        };
        self.meter = Meter {
            input: bars(ib),
            surprise: bars(rb),
            confidence: (1. - (total_residual / total_input.max(1e-12)).sqrt()).clamp(0., 1.)
                as f32,
            lag: (self.lag as f64 / self.fs) as f32,
            repeat: weight as f32,
            weights: [0.; 4],
        };
    }
}
mod stream;
pub use stream::{
    kind_latency, kind_latency_window, kinds_latency, Delay, Kind, Processor, Rack, Settings,
    Window,
};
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
            let mut core = Core::new(48000., if case < 4 { PRESETS[case] } else { PRESETS[0] });
            let mut max = 0f32;
            let mut sum = 0f64;
            let mut lag_differences = 0;
            let mut out = [[0.; 2]; HOP];
            for (hop, block) in input.chunks_exact(HOP).enumerate() {
                let mut p = if case < 4 {
                    PRESETS[case]
                } else {
                    PRESETS[(hop / 40) % 4]
                };
                if case == 4 && hop % 120 >= 80 {
                    p.0[0] = 0.;
                    p.0[7] = if hop % 120 >= 100 { 0. } else { 0.5 };
                    p.0[8] = 6.;
                }
                core.process_hop(block.try_into().unwrap(), p, &mut out);
                for i in 0..HOP {
                    for ch in 0..2 {
                        let index = ((hop * HOP + i) * 2 + ch) * 4;
                        let expected =
                            f32::from_le_bytes(bytes[index..index + 4].try_into().unwrap());
                        let error = (out[i][ch] - expected).abs();
                        max = max.max(error);
                        sum += (error as f64).powi(2);
                    }
                }
                if core.lag != states[hop]["lag"].as_u64().unwrap() as usize {
                    lag_differences += 1;
                }
            }
            let rms = (sum / (input.len() * 2) as f64).sqrt();
            eprintln!("Surprise {name}: max {max}, rms {rms}, lag differences {lag_differences}");
            assert!(max < 1e-6);
            assert_eq!(lag_differences, 0);
        }
    }
}

#[derive(Default)]
pub struct Transport {
    previous: Option<(bool, Option<i64>, usize)>,
}
impl Transport {
    pub fn check(&mut self, playing: bool, position: Option<i64>, frames: usize) -> bool {
        let reset = if let Some((old, previous, n)) = self.previous {
            old != playing
                || match (previous, position) {
                    (Some(a), Some(b)) => b != a + if old { n as i64 } else { 0 },
                    _ => false,
                }
        } else {
            false
        };
        self.previous = Some((playing, position, frames));
        reset
    }
}

#[cfg(test)]
mod behavior_tests {
    use super::*;
    #[test]
    fn sustained_tones_are_predicted_and_reset_forgets_them() {
        let mut p = PRESETS[1];
        p.0[6] = 0.0;
        let mut core = Core::new(48000.0, p);
        let mut out = [[0.0; 2]; HOP];
        let mut energy = 0.0;
        for hop in 0..400 {
            let input: Hop = std::array::from_fn(|i| {
                let t = (hop * HOP + i) as f64 / 48000.0;
                [
                    (0.2 * (std::f64::consts::TAU * 530.0 * t).sin()) as f32,
                    0.0,
                ]
            });
            core.process_hop(&input, p, &mut out);
            if hop > 300 {
                for y in out {
                    energy += (y[0] as f64).powi(2);
                    assert_eq!(y[1], 0.0);
                }
            }
        }
        assert!(energy / ((99 * HOP) as f64) < 0.000002);
        core.reset_model();
        assert_eq!(core.raw.total, 0);
        assert!(!core.has_previous);
        assert_eq!(core.lag, 0);
        core.restart(p);
        for _ in 0..30 {
            core.process_hop(&[[0.0; 2]; HOP], p, &mut out);
            assert!(out.iter().all(|y| *y == [0.0; 2]));
        }
    }
    #[test]
    fn transport_resets_only_on_discontinuities() {
        let mut t = Transport::default();
        assert!(!t.check(true, Some(0), 256));
        assert!(!t.check(true, Some(256), 128));
        assert!(t.check(true, Some(1000), 256));
        assert!(t.check(false, Some(1256), 256));
        assert!(!t.check(false, Some(1256), 256));
        assert!(t.check(true, Some(1256), 256));
    }
}
