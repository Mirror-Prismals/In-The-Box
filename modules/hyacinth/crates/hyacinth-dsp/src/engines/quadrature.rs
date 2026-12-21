//! Native port of the supplied Quadrature encoder/receiver signal graph.
use super::{Action, Engine, Patch, View};
use std::f64::consts::{PI, TAU};
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}
impl Biquad {
    fn coefficients(&mut self, sr: f64, hz: f64, q: f64, high: bool) {
        let w = TAU * hz.min(sr * 0.49) / sr;
        let c = w.cos();
        let a = w.sin() / (2. * q);
        let d = 1. + a;
        self.b = if high {
            [(1. + c) / 2. / d, -(1. + c) / d, (1. + c) / 2. / d]
        } else {
            [(1. - c) / 2. / d, (1. - c) / d, (1. - c) / 2. / d]
        };
        self.a = [-2. * c / d, (1. - a) / d];
    }
    fn sample(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}
#[derive(Clone, Copy)]
struct Voice {
    note: u8,
    held: bool,
    active: bool,
    phase: [f64; 2],
    frequency: [f64; 2],
    envelope: f64,
    age: u64,
    release: u32,
    start: f64,
}
impl Default for Voice {
    fn default() -> Self {
        Self {
            note: 48,
            held: false,
            active: false,
            phase: [0.; 2],
            frequency: [0.; 2],
            envelope: 0.,
            age: 0,
            release: 0,
            start: 0.,
        }
    }
}
#[derive(Clone, Copy)]
struct Spectrum {
    coeff: [f64; 65],
}
impl Default for Spectrum {
    fn default() -> Self {
        Self { coeff: [0.; 65] }
    }
}
fn spectrum(wave: usize, f: f64, band: f64, brightness: f64) -> Spectrum {
    let mut s = Spectrum::default();
    let max = (band / f).floor().clamp(0., 64.) as usize;
    let mut sum = 0.;
    for n in 1..=max {
        let a = match wave {
            0 => {
                if n % 2 == 1 {
                    (if n % 4 == 1 { 1. } else { -1. }) / ((n * n) as f64)
                } else {
                    0.
                }
            }
            1 => {
                if n == 1 {
                    1.
                } else {
                    0.
                }
            }
            2 => (if n % 2 == 1 { 1. } else { -1. }) / n as f64,
            3 => {
                if n % 2 == 1 {
                    1. / n as f64
                } else {
                    0.
                }
            }
            _ => {
                if [1, 3, 5, 8, 11, 15].contains(&n) {
                    1. / (n as f64).sqrt()
                } else {
                    0.
                }
            }
        } / (n as f64).powf(2. * (1. - brightness));
        s.coeff[n] = a as f32 as f64;
        sum += a.abs();
    }
    if sum > 0. {
        for a in &mut s.coeff {
            *a = (*a / sum) as f32 as f64;
        }
    }
    s
}
fn tone(s: &Spectrum, phase: f64) -> f64 {
    s.coeff
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, a)| **a != 0.)
        .map(|(n, a)| a * (phase * n as f64).sin())
        .sum()
}
fn frequency(n: f64) -> f64 {
    440. * 2f64.powf((n - 69.) / 12.)
}
pub(super) struct Core {
    sr: f64,
    wideband: bool,
    p: Patch,
    pub input: [f64; 2],
    voices: [Voice; 64],
    spectra: [[Spectrum; 2]; 64],
    phase: f64,
    carrier: f64,
    carrier_render: f64,
    cutoff_render: f64,
    filter_tuned: f64,
    frames: u64,
    band: f64,
    cutoff: f64,
    filters: [[Biquad; 4]; 2],
    dc: [Biquad; 2],
    smooth: [f64; 15],
    theta: f64,
    rotation: f64,
    weights: [f64; 4],
    gamma: [f64; 2],
    rx: [[f64; 2]; 2],
    levels: [f64; 2],
    compressor: super::quadrature_compressor::Compressor,
    scope: [f32; 256],
    encoded: [f32; 256],
    at: usize,
    age: u64,
    hold: bool,
    limit: usize,
}
impl Core {
    pub fn new(sr: f64) -> Self {
        let p = Patch::new(Engine::Quadrature);
        let mut dc = [Biquad::default(); 2];
        for f in &mut dc {
            f.coefficients(sr, 16., std::f64::consts::FRAC_1_SQRT_2, true);
        }
        let mut s = Self {
            sr,
            wideband: false,
            p,
            input: [0.; 2],
            voices: [Voice::default(); 64],
            spectra: [[Spectrum::default(); 2]; 64],
            phase: 0.,
            carrier: 6000.,
            carrier_render: 6000.,
            cutoff_render: 2280.,
            filter_tuned: 2280.,
            frames: 0,
            band: 1500.,
            cutoff: 2280.,
            filters: [[Biquad::default(); 4]; 2],
            dc,
            smooth: [0.; 15],
            theta: 0.,
            rotation: 0.,
            weights: [1., 0., 0., 0.],
            gamma: [0., 1.],
            rx: [[1., 0.], [0., 1.]],
            levels: [0.; 2],
            compressor: super::quadrature_compressor::Compressor::new(sr),
            scope: [0.; 256],
            encoded: [0.; 256],
            at: 0,
            age: 0,
            hold: false,
            limit: 4,
        };
        s.smooth.copy_from_slice(&p.values[..15]);
        s.plan();
        s.phase = -TAU * s.carrier / sr;
        s
    }
    pub fn set_limit(&mut self, n: usize) {
        self.limit = if n == 0 { 4 } else { n.min(4) };
        while self.voices.iter().filter(|v| v.active && v.held).count() > self.limit {
            let i = self
                .voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.active && v.held)
                .min_by_key(|(_, v)| v.age)
                .unwrap()
                .0;
            let v = &mut self.voices[i];
            v.held = false;
            v.start = v.envelope;
            v.release = 1;
        }
    }
    pub fn configure(&mut self, p: Patch) {
        let changed = [2, 3, 4, 5, 6, 9]
            .iter()
            .any(|&i| p.values[i] != self.p.values[i]);
        if p.values[0] != self.p.values[0] {
            self.rotation = 0.;
        }
        if p.values[14] != self.p.values[14] {
            self.input = [0.; 2];
        }
        self.p = p;
        if changed {
            self.plan();
        }
        if self.frames == 0 {
            self.carrier_render = self.carrier;
            self.cutoff_render = self.cutoff;
            self.phase = -TAU * self.carrier / self.sr;
            self.tune_filters();
        }
    }
    fn tune_filters(&mut self) {
        for chain in &mut self.filters {
            for (k, f) in chain.iter_mut().enumerate() {
                f.coefficients(
                    self.sr,
                    self.cutoff_render,
                    1. / (2. * ((2 * k + 1) as f64 * PI / 16.).cos()),
                    false,
                );
            }
        }
        self.filter_tuned = self.cutoff_render;
    }
    fn plan(&mut self) {
        let high = self
            .voices
            .iter()
            .filter(|v| v.active && v.held)
            .map(|v| frequency(v.note as f64 + self.p.values[9].max(0.)))
            .fold(frequency(48. + self.p.values[9].max(0.)), f64::max);
        self.carrier = self.p.values[2]
            .max(high * 4.15)
            .min(self.sr * 0.185)
            .max(1800.);
        let blend = if self.wideband {
            ((self.carrier - 8000.) / 32000.).clamp(0., 1.)
        } else {
            0.
        };
        self.band = self.carrier * (0.25 + 0.25 * blend);
        self.cutoff = self.carrier * (0.38 + 0.22 * blend);
        if self.frames == 0 {
            self.cutoff_render = self.cutoff;
            self.tune_filters();
        }
        for (i, v) in self.voices.iter().enumerate() {
            if !v.active || !v.held {
                continue;
            }
            for ch in 0..2 {
                self.spectra[i][ch] = spectrum(
                    self.p.values[3 + ch].round() as usize,
                    frequency(v.note as f64 + if ch == 1 { self.p.values[9] } else { 0. }),
                    self.band,
                    self.p.values[5 + ch],
                );
            }
        }
    }
    pub fn action(&mut self, a: Action) {
        match a {
            Action::Reset | Action::TransportReset | Action::Quiet => {
                self.voices = [Voice::default(); 64];
                self.hold = false;
                self.input = [0.; 2];
                for f in self.filters.iter_mut().flatten().chain(self.dc.iter_mut()) {
                    f.z = [0.; 2];
                }
                self.compressor.reset();
                self.rotation = 0.;
                self.phase = -TAU * self.carrier / self.sr;
            }
            Action::Hold(on) | Action::MidiPedal(on) => {
                self.hold = on;
                if !on {
                    for v in &mut self.voices {
                        if !v.held {
                            v.start = v.envelope;
                            v.release = 1;
                        }
                    }
                }
            }
            Action::Trigger(_) => {
                for v in &mut self.voices {
                    if v.active && v.held {
                        v.phase = [0.; 2];
                        v.envelope = 0.;
                    }
                }
                self.plan();
            }
            Action::Note(note, true, velocity) if velocity > 0. => {
                if self
                    .voices
                    .iter()
                    .any(|v| v.active && v.held && v.note == note)
                {
                    return;
                }
                if self.voices.iter().filter(|v| v.active && v.held).count() >= self.limit {
                    let i = self
                        .voices
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| v.active && v.held)
                        .min_by_key(|(_, v)| v.age)
                        .unwrap()
                        .0;
                    let old = &mut self.voices[i];
                    old.held = false;
                    old.start = old.envelope;
                    old.release = 1;
                }
                self.age += 1;
                let i = self
                    .voices
                    .iter()
                    .position(|v| !v.active)
                    .unwrap_or_else(|| {
                        self.voices
                            .iter()
                            .enumerate()
                            .min_by_key(|(_, v)| v.age)
                            .unwrap()
                            .0
                    });
                self.voices[i] = Voice {
                    note,
                    held: true,
                    active: true,
                    age: self.age,
                    frequency: [
                        frequency(note as f64),
                        frequency(note as f64 + self.p.values[9]),
                    ],
                    ..Voice::default()
                };
                self.plan();
            }
            Action::Note(note, false, _) => {
                for v in &mut self.voices {
                    if v.active && v.note == note {
                        v.held = false;
                        if !self.hold {
                            v.start = v.envelope;
                            v.release = 1;
                        }
                    }
                }
                self.plan();
            }
            _ => {}
        }
    }
    fn sample_uncompressed(&mut self) -> [f64; 2] {
        let alpha = 1. - (-1. / (self.sr * 0.018)).exp();
        self.frames += 1;
        self.smooth[0] = self.p.values[0];
        self.smooth[1] = self.p.values[1];
        self.smooth[10] +=
            (1. - (-1. / (self.sr * 0.02)).exp()) * (self.p.values[10] - self.smooth[10]);
        let band_alpha = 1. - (-1. / (self.sr * 0.04)).exp();
        self.carrier_render += band_alpha * (self.carrier - self.carrier_render);
        self.cutoff_render += band_alpha * (self.cutoff - self.cutoff_render);
        if (self.cutoff_render - self.filter_tuned).abs() > 0.01 {
            self.tune_filters();
        }
        if self.p.values[12] >= 0.5 {
            self.rotation = (self.rotation + self.p.values[13] * TAU / self.sr).rem_euclid(TAU);
        }
        self.theta = self.smooth[0].to_radians() + self.rotation;
        let gamma = self.smooth[1].to_radians();
        let external = self.p.values[14] >= 0.5;
        let mut source = if external {
            self.input.map(|v| if v.is_finite() { v } else { 0. })
        } else {
            [0.; 2]
        };
        if !external {
            for (i, v) in self.voices.iter_mut().enumerate() {
                if !v.active {
                    continue;
                }
                if v.held || self.hold {
                    v.envelope = (v.envelope + 0.28 / (self.sr * 0.025)).min(0.28);
                } else {
                    if v.release == 0 {
                        v.start = v.envelope;
                        v.release = 1;
                    }
                    v.envelope = v.start * (-5. * v.release as f64 / (self.sr * 0.25)).exp();
                    v.release += 1;
                    if v.release as f64 > self.sr * 0.28 {
                        v.active = false;
                        continue;
                    }
                }
                for ch in 0..2 {
                    source[ch] += tone(&self.spectra[i][ch], v.phase[ch]) * v.envelope;
                    if v.held {
                        v.frequency[ch] += alpha
                            * (frequency(
                                v.note as f64 + if ch == 1 { self.p.values[9] } else { 0. },
                            ) - v.frequency[ch]);
                    }
                    v.phase[ch] = (v.phase[ch] + TAU * v.frequency[ch] / self.sr).rem_euclid(TAU);
                }
            }
        }
        let n = self
            .voices
            .iter()
            .filter(|v| v.active && v.held)
            .count()
            .max(1) as f64;
        for ch in 0..2 {
            let target = self.p.values[7 + ch] / if external { 1. } else { n.sqrt() };
            self.levels[ch] += (1. - (-1. / (self.sr * 0.02)).exp()) * (target - self.levels[ch]);
            source[ch] *= self.levels[ch];
        }
        let c = self.phase.cos();
        let s = self.phase.sin();
        self.phase = (self.phase + TAU * self.carrier_render / self.sr).rem_euclid(TAU);
        self.gamma[0] += alpha * (gamma.cos() - self.gamma[0]);
        self.gamma[1] += alpha * (gamma.sin() - self.gamma[1]);
        let encoded = source[0] * c + source[1] * (self.gamma[0] * c + self.gamma[1] * s);
        let mut decoded = [0.; 2];
        for ch in 0..2 {
            let t = self.theta + ch as f64 * PI / 2.;
            self.rx[ch][0] += alpha * (t.cos() - self.rx[ch][0]);
            self.rx[ch][1] += alpha * (t.sin() - self.rx[ch][1]);
            let mut y = encoded * 2. * (self.rx[ch][0] * c + self.rx[ch][1] * s);
            for f in &mut self.filters[ch] {
                y = f.sample(y);
            }
            decoded[ch] = y;
        }
        let target = self.p.values[11].round().clamp(0., 3.) as usize;
        let mut out = [0.; 2];
        for mode in 0..4 {
            self.weights[mode] +=
                alpha * ((if mode == target { 1. } else { 0. }) - self.weights[mode]);
            for ch in 0..2 {
                out[ch] += self.weights[mode]
                    * match mode {
                        0 => decoded[0],
                        1 => decoded[ch],
                        2 => encoded,
                        _ => source[ch],
                    };
            }
        }
        for ch in 0..2 {
            out[ch] = self.dc[ch].sample(out[ch] * self.smooth[10]);
        }

        self.scope[self.at] = decoded[0] as f32;
        self.encoded[self.at] = encoded as f32;
        self.at = (self.at + 1) % 256;
        out
    }
    pub fn view(&self) -> View {
        View {
            a: vec![
                self.theta,
                self.smooth[1].to_radians(),
                self.carrier,
                self.band,
                self.cutoff,
                self.theta.cos(),
                (self.smooth[1].to_radians() - self.theta).cos(),
            ],
            b: self.encoded.iter().map(|v| *v as f64).collect(),
            scope: self.scope.to_vec(),
            info: format!(
                "A {:+.1}% · B {:+.1}% · {:.0} Hz carrier{}",
                100. * self.theta.cos(),
                100. * (self.smooth[1].to_radians() - self.theta).cos(),
                self.carrier,
                if self.p.values[14] >= 0.5 {
                    " · AUDIO L/R"
                } else {
                    ""
                }
            ),
            ..View::default()
        }
    }
}
// Keep the supplied 2–8 kHz path unchanged. Higher carrier settings run the
// real encoder/receiver graph above 240 kHz, with matched sinc rate conversion.
pub struct Instrument {
    normal: Core,
    wide: Option<Box<Wide>>,
    pub input: [f64; 2],
    sr: f64,
    active_wide: bool,
    low_delay: [[f64; 2]; RATE_TAPS],
    low_at: usize,
    blend: f64,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        Self {
            normal: Core::new(sr),
            wide: None,
            input: [0.; 2],
            sr,
            active_wide: false,
            low_delay: [[0.; 2]; RATE_TAPS],
            low_at: 0,
            blend: 0.,
        }
    }
    pub fn set_limit(&mut self, n: usize) {
        self.normal.set_limit(n);
        if let Some(w) = &mut self.wide {
            w.core.set_limit(n);
        }
    }
    pub fn configure(&mut self, p: Patch) {
        let high = p.values[2] > 8000.;
        self.normal.configure(p);
        if high && self.wide.is_none() {
            let mut w = Box::new(Wide::new(self.sr));
            w.core.set_limit(self.normal.limit);
            w.core.voices = self.normal.voices;
            w.core.spectra = self.normal.spectra;
            w.core.hold = self.normal.hold;
            w.core.age = self.normal.age;
            w.core.levels = self.normal.levels;
            for v in &mut w.core.voices {
                v.release = v.release.saturating_mul(w.factor as u32);
            }
            self.wide = Some(w);
        }
        if let Some(w) = &mut self.wide {
            w.core.configure(p);
        }
        self.active_wide = high;
    }
    pub fn action(&mut self, a: Action) {
        if matches!(a, Action::Reset | Action::TransportReset | Action::Quiet) {
            self.low_delay.fill([0.; 2]);
            self.low_at = 0;
            self.input = [0.; 2];
        }
        self.normal.action(a);
        if let Some(w) = &mut self.wide {
            w.core.action(a);
            if matches!(a, Action::Reset | Action::TransportReset | Action::Quiet) {
                w.reset_filters();
            }
        }
    }
    pub fn sample(&mut self) -> [f64; 2] {
        self.normal.input = self.input;
        let current = self.normal.sample_uncompressed();
        let low = self.low_delay[self.low_at];
        self.low_delay[self.low_at] = current;
        self.low_at = (self.low_at + 1) % RATE_TAPS;
        let target = if self.active_wide { 1. } else { 0. };
        let step = 1. / (self.sr * 0.005);
        self.blend += (target - self.blend).clamp(-step, step);
        let raw = if self.blend > 0. {
            let high = self.wide.as_mut().unwrap().sample(self.input);
            std::array::from_fn(|ch| low[ch] * (1. - self.blend) + high[ch] * self.blend)
        } else {
            low
        };
        self.normal.compressor.sample(raw)
    }
    pub fn view(&self) -> View {
        let mut v = if self.active_wide {
            self.wide.as_ref().unwrap().core.view()
        } else {
            self.normal.view()
        };
        if self.active_wide {
            v.info.push_str(&format!(
                " · WIDE BAND / {:.1} kHz",
                self.wide.as_ref().unwrap().core.band / 1000.
            ));
        }
        v
    }
}
pub(super) const RATE_TAPS: usize = 96;
struct Wide {
    core: Core,
    factor: usize,
    coefficients: Vec<f64>,
    input: [[f64; 2]; RATE_TAPS + 1],
    input_at: usize,
    output: Vec<[f64; 2]>,
    output_at: usize,
    synth_delay: [[f64; 2]; RATE_TAPS / 2],
    synth_at: usize,
}
impl Wide {
    fn new(sr: f64) -> Self {
        let factor = (240000. / sr).ceil().max(1.) as usize;
        let rate = sr * factor as f64;
        let len = RATE_TAPS * factor + 1;
        let cutoff = 0.477 / factor as f64;
        let mut coefficients: Vec<f64> = (0..len)
            .map(|i| {
                let x = i as f64 - (len - 1) as f64 / 2.;
                let sinc = if x.abs() < 1e-12 {
                    2. * cutoff
                } else {
                    (TAU * cutoff * x).sin() / (PI * x)
                };
                let a = TAU * i as f64 / (len - 1) as f64;
                sinc * (0.42 - 0.5 * a.cos() + 0.08 * (2. * a).cos())
            })
            .collect();
        let sum: f64 = coefficients.iter().sum();
        for x in &mut coefficients {
            *x /= sum;
        }
        let mut core = Core::new(rate);
        core.wideband = true;
        Self {
            core,
            factor,
            coefficients,
            input: [[0.; 2]; RATE_TAPS + 1],
            input_at: 0,
            output: vec![[0.; 2]; len],
            output_at: 0,
            synth_delay: [[0.; 2]; RATE_TAPS / 2],
            synth_at: 0,
        }
    }
    fn reset_filters(&mut self) {
        self.input.fill([0.; 2]);
        self.output.fill([0.; 2]);
        self.synth_delay.fill([0.; 2]);
        self.input_at = 0;
        self.output_at = 0;
        self.synth_at = 0;
    }
    fn sample(&mut self, input: [f64; 2]) -> [f64; 2] {
        self.input_at = (self.input_at + RATE_TAPS) % (RATE_TAPS + 1);
        self.input[self.input_at] = input.map(|x| if x.is_finite() { x } else { 0. });
        let mut out = [0.; 2];
        let len = self.coefficients.len();
        for phase in 0..self.factor {
            let mut up = [0.; 2];
            for k in 0..=RATE_TAPS {
                let i = k * self.factor + phase;
                if i >= len {
                    break;
                }
                let c = self.coefficients[i] * self.factor as f64;
                let x = self.input[(self.input_at + k) % (RATE_TAPS + 1)];
                for ch in 0..2 {
                    up[ch] += c * x[ch];
                }
            }
            self.core.input = up;
            let y = self.core.sample_uncompressed();
            self.output_at = (self.output_at + len - 1) % len;
            self.output[self.output_at] = y;
            if phase == 0 {
                for (i, &c) in self.coefficients.iter().enumerate() {
                    let x = self.output[(self.output_at + i) % len];
                    for ch in 0..2 {
                        out[ch] += c * x[ch];
                    }
                }
            }
        }
        if self.core.p.values[14] < 0.5 {
            let old = self.synth_delay[self.synth_at];
            self.synth_delay[self.synth_at] = out;
            self.synth_at = (self.synth_at + 1) % (RATE_TAPS / 2);
            out = old;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identical_sources_cancel_at_135_degrees() {
        let mut p = Patch::new(Engine::Quadrature);
        p.values[0] = 135.;
        p.values[14] = 1.;
        let mut q = Instrument::new(48000.);
        q.configure(p);
        let mut energy = 0.;
        for i in 0..48000 {
            let x = (TAU * 220. * i as f64 / 48000.).sin() * 0.2;
            q.input = [x, x];
            let y = q.sample();
            if i > 24000 {
                energy += y[0] * y[0];
            }
        }
        assert!(energy < 1e-9, "null energy {energy}");
    }
    #[test]
    fn audio_input_needs_no_notes_and_preserves_stereo_receivers() {
        let mut p = Patch::new(Engine::Quadrature);
        p.values[14] = 1.;
        p.values[11] = 1.;
        let mut q = Instrument::new(48000.);
        q.configure(p);
        let mut e = [0.; 2];
        for i in 0..24000 {
            q.input = [(TAU * 220. * i as f64 / 48000.).sin() * 0.2, 0.];
            let y = q.sample();
            if i > 12000 {
                for ch in 0..2 {
                    e[ch] += y[ch] * y[ch];
                }
            }
        }
        assert!(e[0] > 1.);
        assert!(e[1] < e[0] * 1e-6, "crosstalk {e:?}");
    }
    #[test]
    fn synth_notes_release_and_track_silence_stays_silent() {
        let mut q = Instrument::new(48000.);
        for _ in 0..1000 {
            assert_eq!(q.sample(), [0.; 2]);
        }
        q.action(Action::Note(48, true, 1.));
        let mut e = 0.;
        for _ in 0..16000 {
            e += q.sample()[0].abs();
        }
        assert!(e > 10.);
        q.action(Action::Note(48, false, 0.));
        for _ in 0..24000 {
            q.sample();
        }
        assert!(q.sample()[0].abs() < 1e-8);
    }
}

#[cfg(test)]
mod webkit_tests {
    use super::*;
    #[test]
    fn all_listening_modes_match_original_web_audio_graph() {
        let cases: serde_json::Value = serde_json::from_str(include_str!(
            "../../reference/quadrature/engine_webkit.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            let mut p = Patch::new(Engine::Quadrature);
            p.values[0] = case["theta"].as_f64().unwrap();
            p.values[1] = case["gamma"].as_f64().unwrap();
            p.values[11] = match case["mode"].as_str().unwrap() {
                "decode" => 0.,
                "stereo" => 1.,
                "encoded" => 2.,
                _ => 3.,
            };
            p.values[14] = 1.;
            let mut q = Core::new(48000.);
            q.configure(p);
            let mut max = 0f64;
            for i in 0..44000 {
                q.input = std::array::from_fn(|ch| {
                    (0.2 * (TAU * (if ch == 0 { 220. } else { 330. }) * i as f64 / 48000.).sin())
                        as f32 as f64
                });
                let y = {
                    let raw = q.sample_uncompressed();
                    q.compressor.sample(raw)
                };
                if i >= 36000 && (i - 36000) % 16 == 0 {
                    for ch in 0..2 {
                        let expected = case[if ch == 0 { "left" } else { "right" }]
                            [(i - 36000) / 16]
                            .as_f64()
                            .unwrap();
                        max = max.max((expected - y[ch]).abs());
                    }
                }
            }
            assert!(
                max < 0.0001,
                "mode {} angle {} gamma {} max difference {max}",
                case["mode"],
                case["theta"],
                case["gamma"]
            );
        }
    }
}

#[cfg(test)]
mod synth_webkit_tests {
    use super::*;
    #[test]
    fn all_five_source_spectra_match_original_web_audio() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../../reference/quadrature/synth_webkit.json"))
                .unwrap();
        for (wave, case) in cases.as_array().unwrap().iter().enumerate() {
            let mut p = Patch::new(Engine::Quadrature);
            p.values[3] = wave as f64;
            p.values[4] = wave as f64;
            p.values[11] = 1.;
            let mut q = Core::new(48000.);
            q.configure(p);
            let mut error = 0f64;
            for i in 0..44000 {
                if i == 576 {
                    q.action(Action::Note(48, true, 1.));
                }
                let y = {
                    let raw = q.sample_uncompressed();
                    q.compressor.sample(raw)
                };
                if i >= 36000 && (i - 36000) % 16 == 0 {
                    for ch in 0..2 {
                        let expected = case[if ch == 0 { "left" } else { "right" }]
                            [(i - 36000) / 16]
                            .as_f64()
                            .unwrap();
                        error = error.max((expected - y[ch]).abs());
                    }
                }
            }
            assert!(error < 0.0001, "wave {} error {error}", case["wave"]);
        }
    }
}

#[cfg(test)]
mod wide_tests {
    use super::*;
    fn response(sr: f64, hz: f64) -> [f64; 2] {
        let mut p = Patch::new(Engine::Quadrature);
        p.values[2] = 40000.;
        p.values[14] = 1.;
        p.values[11] = 1.;
        let mut q = Instrument::new(sr);
        q.configure(p);
        let mut energy = [0.; 2];
        let start = (sr * 0.12) as usize;
        let end = (sr * 0.17) as usize;
        for i in 0..end {
            q.input = [0.2 * (TAU * hz * i as f64 / sr).sin(), 0.];
            let y = q.sample();
            assert!(y.iter().all(|x| x.is_finite()));
            if i >= start {
                for ch in 0..2 {
                    energy[ch] += y[ch] * y[ch];
                }
            }
        }
        assert_eq!(q.wide.as_ref().unwrap().core.carrier, 40000.);
        energy.map(|e| (e / (end - start) as f64).sqrt())
    }
    #[test]
    fn forty_k_carrier_preserves_twenty_k_audio_at_normal_host_rates() {
        for sr in [44100., 48000., 96000.] {
            let low = response(sr, 1000.);
            let high = response(sr, 20000.);
            let db = 20. * (high[0] / low[0]).log10();
            assert!(db.abs() < 1., "{sr} Hz host: 20k relative gain {db} dB");
            assert!(
                high[1] < high[0] * 0.001,
                "{sr}: receiver crosstalk {high:?}"
            );
        }
    }
    #[test]
    fn high_carrier_does_not_generate_sound_without_input() {
        let mut p = Patch::new(Engine::Quadrature);
        p.values[2] = 40000.;
        p.values[14] = 1.;
        let mut q = Instrument::new(48000.);
        q.configure(p);
        for _ in 0..1000 {
            assert_eq!(q.sample(), [0.; 2]);
        }
    }
}
