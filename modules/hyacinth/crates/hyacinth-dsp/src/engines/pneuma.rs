//! PNEUMA Live 2.0's supplied reduced-order pneumatic jet-feedback model.
//! Native f64 port, advancing once per host sample. This is not a CFD solver.
//! The Pythonista file/recording bridge is replaced by Hyacinth's host services.
use super::{Action, Engine, Patch, View};
const RHO: f64 = 1.204;
const NU: f64 = 1.50e-5;
const SOUND_SPEED: f64 = 343.;
const PARAMETERS: usize = 13;
struct Jet {
    rate: f64,
    dt: f64,
    history: Vec<f64>,
    write: usize,
    ports: Vec<f64>,
    pwrite: usize,
    seed: u32,
    u: f64,
    v: f64,
    q: f64,
    uq: f64,
    pressure: f64,
    port: f64,
    port_filtered: f64,
    noise_filtered: f64,
    eta: f64,
    delay: f64,
    started: bool,
    dc_x: f64,
    dc_y: f64,
    audio: f64,
    dc_coefficient: f64,
    resets: u64,
}
impl Jet {
    fn new(rate: f64, seed: u32) -> Self {
        Self {
            rate,
            dt: 1. / rate,
            history: vec![0.; 16384],
            write: 0,
            ports: vec![0.; 256],
            pwrite: 0,
            seed: seed.max(1),
            u: 0.,
            v: 0.,
            q: 0.,
            uq: 0.,
            pressure: 0.,
            port: 0.,
            port_filtered: 0.,
            noise_filtered: 0.,
            eta: 0.,
            delay: 0.,
            started: false,
            dc_x: 0.,
            dc_y: 0.,
            audio: 0.,
            dc_coefficient: (-std::f64::consts::TAU * 15. / rate).exp(),
            resets: 0,
        }
    }
    fn reset(&mut self, seed: u32) {
        self.history.fill(0.);
        self.ports.fill(0.);
        self.write = 0;
        self.pwrite = 0;
        self.seed = seed.max(1);
        self.u = 0.;
        self.v = 0.;
        self.q = 0.;
        self.uq = 0.;
        self.pressure = 0.;
        self.port = 0.;
        self.port_filtered = 0.;
        self.noise_filtered = 0.;
        self.eta = 0.;
        self.delay = 0.;
        self.started = false;
        self.dc_x = 0.;
        self.dc_y = 0.;
        self.audio = 0.;
        self.resets = 0;
    }
    fn random(&mut self) -> f64 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        self.seed as f64 / 2147483648. - 1.
    }
    fn read(arr: &[f64], write: usize, delay: f64) -> f64 {
        let mask = arr.len() - 1;
        let d = delay.clamp(1., (mask - 2) as f64);
        let a = d.floor() as usize;
        let f = d - a as f64;
        arr[write.wrapping_sub(a) & mask] * (1. - f) + arr[write.wrapping_sub(a + 1) & mask] * f
    }
    fn step(
        &mut self,
        supply: f64,
        cross: f64,
        gap: f64,
        h: f64,
        loss: f64,
        offset: f64,
        noise: f64,
        port_mm: f64,
    ) {
        let dt = self.dt;
        let pressure = (supply - cross).max(0.);
        let ell = 0.0025;
        let a = dt / (2. * ell);
        let b0 = 1. + dt * 12. * NU / (h * h);
        let c = self.u + dt * pressure / (RHO * ell);
        self.u = 2. * c / (b0 + (b0 * b0 + 4. * a * c).sqrt());
        let u = self.u;
        let rnd = self.random();
        self.noise_filtered += 0.22 * (rnd - self.noise_filtered);
        if u < 0.15 {
            self.v *= 0.98;
            self.q *= 0.98;
            self.uq *= 0.98;
            self.pressure = 0.;
            self.eta = 0.;
            self.started = false;
            self.history[self.write] = 0.;
            self.delay = (gap / (0.4 * u.max(0.03)) * self.rate).min(16380.);
        } else {
            if !self.started {
                self.v += 1e-4 * u;
                self.started = true;
            }
            let perturb = self.v + noise * 0.002 * u * self.noise_filtered;
            self.history[self.write] = (h / u) * perturb;
            self.delay = (gap / (0.4 * u) * self.rate).clamp(1., 16380.);
            let eta0 = Self::read(&self.history, self.write, self.delay);
            self.eta = eta0 * (0.4 * gap / h).min(8.).exp();
            let b = 0.4 * h;
            let split = (self.eta / b - offset).tanh();
            let aq = dt / (dt + 0.4 * h / u);
            self.q += aq * (split - self.q);
            let uq = u * self.q;
            let delta = uq - self.uq;
            self.uq = uq;
            let delta_d = 4. / std::f64::consts::PI * (2. * h * gap).sqrt();
            let coefficient = RHO * delta_d * b / gap;
            self.pressure = coefficient * delta / dt;
            let decay = dt * u / (gap * (10. - 8. * loss));
            let nonlinear = dt * self.v.abs() / (2. * delta_d * 0.6 * 0.6);
            self.v = (self.v - (b / gap) * delta) / (1. + decay + nonlinear);
            if !self.v.is_finite() || self.v.abs() > 200. {
                self.v = 0.;
                self.q = 0.;
                self.uq = 0.;
                self.pressure = 0.;
                self.resets += 1;
            }
        }
        self.write = (self.write + 1) & 16383;
        let ap = dt / (dt + 0.00008);
        self.port_filtered += ap * (self.pressure - self.port_filtered);
        self.ports[self.pwrite] = self.port_filtered;
        self.port = Self::read(
            &self.ports,
            self.pwrite,
            port_mm * 0.001 / SOUND_SPEED * self.rate,
        );
        self.pwrite = (self.pwrite + 1) & 255;
        let x = self.pressure;
        let y = x - self.dc_x + self.dc_coefficient * self.dc_y;
        self.dc_x = x;
        self.dc_y = y;
        self.audio = 0.85 * (y / 60.).tanh();
    }
    fn state(&self) -> Vec<f64> {
        vec![
            self.u,
            self.pressure,
            self.port,
            self.delay / self.rate * 1000.,
            self.eta * 1000.,
            self.v,
            self.audio,
            self.resets as f64,
        ]
    }
}
pub(super) struct Instrument {
    sr: f64,
    pitch: Option<f64>,
    converter: Option<super::RateConverter>,
    jets: [Jet; 2],
    target: [f64; PARAMETERS],
    current: [f64; PARAMETERS],
    smooth: f64,
    gate_smooth: f64,
    monitor: usize,
    wa: f64,
    wb: f64,
    mix_smooth: f64,
    frames: u64,
    seed: u32,
    patch: Patch,
}
impl Instrument {
    pub fn new(sr: f64) -> Self {
        let sr = if sr.is_finite() {
            sr.clamp(8000., 384000.)
        } else {
            48000.
        };
        let patch = Patch::new(Engine::Pneuma);
        let target = std::array::from_fn(|i| patch.values[i]);
        let mut current = target;
        current[12] = 0.;
        Self {
            sr,
            pitch:None,
            converter:None,
            jets: [Jet::new(sr, 7 ^ 0x9e3779b9), Jet::new(sr, 7 ^ 0x85ebca6b)],
            target,
            current,
            smooth: 1. - (-1. / (sr * 0.012)).exp(),
            gate_smooth: 1. - (-1. / (sr * 0.006)).exp(),
            monitor: 0,
            wa: 1.,
            wb: 0.,
            mix_smooth: 1. - (-1. / (sr * 0.008)).exp(),
            frames: 0,
            seed: 7,
            patch,
        }
    }
    pub fn configure(&mut self, patch: Patch) {
        let specs = super::SPECS[Engine::Pneuma as usize];
        for i in 0..PARAMETERS {
            if patch.values[i].is_finite() {
                self.target[i] = patch.values[i].clamp(specs[i].lo, specs[i].hi);
            }
            if self.frames == 0 && i != 12 {
                self.current[i] = self.target[i];
            }
        }
        if patch.values[13].is_finite() {
            self.monitor = patch.values[13].round().clamp(0., 2.) as usize;
        }
        if self.seed != patch.seed[0] {
            self.seed = patch.seed[0];
            self.reset_jets();
        }
        self.patch = patch;
    }
    fn reset_jets(&mut self) {
        self.jets[0].reset(self.seed ^ 0x9e3779b9);
        self.jets[1].reset(self.seed ^ 0x85ebca6b);
        self.frames = 0;
        self.current = self.target;
        self.current[12] = 0.;
    }
    pub fn action(&mut self, a: Action) {
        match a {
            Action::Reset | Action::Cold | Action::Clear => self.reset_jets(),
            Action::Quiet => {
                self.target[12] = 0.;
            }
            _ => {}
        }
    }
    pub(super) fn set_midi_pitch(&mut self,hz:Option<f64>) {
        if self.pitch==hz{return;}self.pitch=hz;
        self.converter=hz.and_then(|hz|{let ratio=(hz/261.6255653006).clamp(1./32.,32.);if (ratio-1.).abs()<1e-9{None}else{Some(super::RateConverter::new(self.sr,self.sr/ratio))}});
    }
    pub fn sample(&mut self) -> [f64;2] {
        if let Some(mut converter)=self.converter.take(){
            while converter.needs(){converter.push(self.native_sample());}
            let out=converter.output();self.converter=Some(converter);out
        }else{self.native_sample()}
    }
    fn native_sample(&mut self) -> [f64; 2] {
        for i in 0..PARAMETERS {
            let alpha = if i == 12 {
                self.gate_smooth
            } else {
                self.smooth
            };
            self.current[i] += alpha * (self.target[i] - self.current[i]);
        }
        let p = &self.current;
        let old0 = self.jets[0].port;
        let old1 = self.jets[1].port;
        let gate = p[12];
        let h = p[4] * 0.001;
        self.jets[0].step(
            p[0] * gate,
            p[5] * old1,
            p[2] * 0.001,
            h,
            p[8],
            p[9],
            p[10],
            p[7],
        );
        self.jets[1].step(
            p[1] * gate,
            p[5] * p[6] * old0,
            p[3] * 0.001,
            h,
            p[8],
            p[9],
            p[10],
            p[7],
        );
        let (a, b) = match self.monitor {
            1 => (0., 1.),
            2 => (0.5, 0.5),
            _ => (1., 0.),
        };
        self.wa += self.mix_smooth * (a - self.wa);
        self.wb += self.mix_smooth * (b - self.wb);
        let output = ((self.jets[0].audio * self.wa + self.jets[1].audio * self.wb) * p[11] * gate)
            .clamp(-0.98, 0.98);
        self.frames = self.frames.wrapping_add(1);
        [output; 2]
    }
    pub fn view(&self) -> View {
        View{a:self.jets[0].state(),b:self.jets[1].state(),info:format!("Reduced jet feedback | carrier {:.2} m/s / {:.2} ms | modulator {:.2} m/s / {:.2} ms | MIDI transposes from C4; Lock keeps physical pitch",self.jets[0].u,self.jets[0].delay/self.sr*1000.,self.jets[1].u,self.jets[1].delay/self.sr*1000.),..Default::default()}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supplied_javascript_equations_match_native_at_four_rates_and_live_changes() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../../reference/pneuma_golden.json")).unwrap();
        for case in cases.as_array().unwrap() {
            let sr = case["rate"].as_f64().unwrap();
            let mut e = Instrument::new(sr);
            let mut p = Patch::new(Engine::Pneuma);
            e.configure(p);
            let mut probes = case["samples"].as_array().unwrap().iter().peekable();
            for frame in 0..8192 {
                if frame == 4096 {
                    p.values[0] = 310.;
                    p.values[5] = 0.8;
                    p.values[6] = 0.4;
                    p.values[9] = -0.2;
                    e.configure(p);
                }
                let sample = e.sample();
                if probes
                    .peek()
                    .is_some_and(|probe| probe[0].as_u64() == Some(frame))
                {
                    let expected = probes.next().unwrap()[1].as_f64().unwrap();
                    assert!(
                        (sample[0] - expected).abs() < 1e-7,
                        "rate {sr}, frame {frame}: {} != {expected}",
                        sample[0]
                    );
                    assert_eq!(sample[0], sample[1]);
                }
            }
            for side in 0..2 {
                assert!((e.jets[side].u - case["speed"][side].as_f64().unwrap()).abs() < 1e-5);
            }
        }
    }
    #[test]
    fn range_extremes_are_finite_and_silent_without_air() {
        for sr in [8000., 48000., 192000.] {
            for high in [false, true] {
                let mut e = Instrument::new(sr);
                let mut p = Patch::new(Engine::Pneuma);
                for (i, spec) in super::super::SPECS[Engine::Pneuma as usize]
                    .iter()
                    .enumerate()
                {
                    p.values[i] = if high { spec.hi } else { spec.lo };
                }
                e.configure(p);
                for _ in 0..24000 {
                    assert!(e.sample().iter().all(|x| x.is_finite() && x.abs() <= 0.98));
                }
                p.values[0] = 0.;
                p.values[1] = 0.;
                p.values[12] = 0.;
                e.configure(p);
                for _ in 0..(sr as usize / 2) {
                    e.sample();
                }
                assert!(e.sample()[0].abs() < 1e-10);
            }
        }
    }
    #[test]
    fn host_midi_release_silences_and_render_partition_does_not_change_model() {
        use super::super::Rack;
        let mut a = Rack::new(48000.);
        let mut b = Rack::new(48000.);
        for rack in [&mut a, &mut b] {
            rack.set_midi_mode(true);
            rack.configure(Engine::Pneuma, Patch::new(Engine::Pneuma), true);
            rack.action(Action::Note(60, true, 0.8));
        }
        let mut whole = vec![[0.; 2]; 8192];
        a.render(&mut whole);
        let mut chunks = vec![[0.; 2]; 8192];
        for block in chunks.chunks_mut(37) {
            b.render(block);
        }
        assert_eq!(whole, chunks);
        assert!(whole.iter().any(|x| x[0].abs() > 1e-5));
        b.action(Action::Note(60, false, 0.));
        let mut tail = vec![[0.; 2]; 4800];
        b.render(&mut tail);
        assert_eq!(tail.last().unwrap(), &[0.; 2]);
    }
}

#[cfg(test)]mod pitch_tests {
 use super::*;
 #[test]fn midi_transposes_model_clock_and_lock_preserves_the_manual_voice(){
  fn render(note:u8,lock:bool,voices:usize)->Vec<[f32;2]>{let mut r=super::super::Rack::new(48000.);r.set_midi_mode(true);r.set_rate_lock(lock,60);r.set_voice_limit(voices);r.configure(Engine::Pneuma,Patch::new(Engine::Pneuma),true);r.action(Action::Note(note,true,0.8));let mut out=vec![[0.;2];6000];r.render(&mut out);assert!(out.iter().flatten().all(|x|x.is_finite()));assert!(out.iter().flatten().any(|x|x.abs()>0.00001));r.action(Action::Note(note,false,0.));let mut tail=vec![[0.;2];4000];r.render(&mut tail);assert_eq!(*tail.last().unwrap(),[0.;2]);out}
  for voices in [0,2]{let low=render(60,false,voices);let high=render(72,false,voices);assert_ne!(low,high);assert_eq!(render(60,true,voices),render(72,true,voices));}
  let mut p=Instrument::new(48000.);p.set_midi_pitch(Some(523.2511306012));assert!(p.converter.is_some());p.sample();assert!(p.frames>=2);p.set_midi_pitch(None);let frame=p.frames;p.sample();assert_eq!(p.frames,frame+1);
 }
}
