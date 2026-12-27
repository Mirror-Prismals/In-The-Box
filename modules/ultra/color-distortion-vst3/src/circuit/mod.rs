//! Circuit 2050. Both plug-in formats and the rack use this sample stream.
//! The Python players batch 512 frames for I/O. Only the 64-frame coefficient
//! cadence matters to the circuits, so no I/O block needs to be buffered.
mod arc;
mod avalanche;
mod buckle;
mod chaos;
mod crossfire;
mod designs;
mod flux;
mod fold;
mod fracture;
mod load;
mod quench;
pub(crate) use designs::DESIGNS;

pub(crate) struct Field {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub unit: &'static str,
    pub log: bool,
}
pub(crate) struct Patch {
    pub name: &'static str,
    pub values: &'static [f32],
}
pub(crate) struct Design {
    pub name: &'static str,
    pub fields: &'static [Field],
    pub patches: &'static [Patch],
}
pub const FIRST_MODE: u8 = 5;
pub const DELAY: usize = 16;
pub const WIDTH: usize = 12;
pub const COUNT: usize = DESIGNS.len();

#[derive(Clone, Copy, Debug, Default)]
pub struct Settings {
    pub values: [f32; WIDTH],
    pub oversample: bool,
}

// Keep separate state per channel. Only the selected recurrence runs. A graph
// crossfade copies the already allocated Chaos ring into a spare processor.
macro_rules! processors {
    ($($n:literal => $module:ident),*) => {
        #[derive(Clone,Default)]
        struct Cells {$( $module: $module::State, )* crossfire:crossfire::State}
        #[derive(Clone)]
        #[allow(non_camel_case_types)]
        enum Coeff {$( $module($module::Coeff), )* Chaos(chaos::Coeff), Crossfire(crossfire::Coeff) }
        impl Coeff {
            fn new(id:usize,p:&[f64;WIDTH],fs:f64,rate:f64)->Self {
                match id {
                    $( $n=>Self::$module($module::Coeff::new(p,fs,rate)), )*
                    3=>Self::Chaos(chaos::Coeff::new(p,fs,rate)),
                    4=>Self::Crossfire(crossfire::Coeff::new(p,fs,rate)),
                    _=>unreachable!()
                }
            }
            #[inline]
            fn apply(&self,input:f64,channel:&mut Channel,memory:&mut chaos::State)->[f64;2]{
                let x=match self {
                    $( Self::$module(c)=>channel.cells.$module.tick(input,c), )*
                    Self::Chaos(c)=>memory.tick(input,c),
                    Self::Crossfire(c)=>return channel.cells.crossfire.tick_pair(input,c),
                };
                [x,0.]
            }
        }
    }
}
processors!(0=>arc,1=>avalanche,2=>buckle,5=>flux,6=>fold,7=>fracture,8=>load,9=>quench);

#[derive(Clone, Default)]
struct Channel {
    cells: Cells,
    up: [f64; 17],
    down: [[f64; 32]; 2],
    dry: [f32; DELAY],
}

impl Channel {
    // The two 33-tap Blackman FIRs use the exact reference taps. Compute
    // both interpolation phases, then just the even output of the decimator.
    fn sample(&mut self, coeff: &Coeff, memory: &mut chaos::State, x: f32, os: bool) -> [f64; 2] {
        if !os {
            return coeff.apply(x as f64, self, memory);
        }
        self.up.rotate_right(1);
        self.up[0] = x as f64;
        let fir = &designs::FIR;
        let mut even = 0.;
        let mut odd = 0.;
        for i in 0..16 {
            even += self.up[i] * fir[2 * i];
            odd += self.up[i] * fir[2 * i + 1];
        }
        even += self.up[16] * fir[32];
        let a = coeff.apply(2. * even, self, memory);
        let b = coeff.apply(2. * odd, self, memory);
        let mut out = [0.; 2];
        for i in 0..if matches!(coeff, Coeff::Crossfire(_)) {
            2
        } else {
            1
        } {
            let history = &mut self.down[i];
            let mut value = a[i] * fir[0];
            for j in 0..32 {
                value += history[j] * fir[j + 1];
            }
            out[i] = value;
            history.rotate_right(2);
            history[0] = b[i];
            history[1] = a[i];
        }
        out
    }
}

#[derive(Clone, Default)]
struct Stream {
    channels: [Channel; 2],
    kind: Option<(usize, bool)>,
    tick: usize,
    params: [f64; WIDTH],
    mix: f64,
    mix_delta: f64,
    gain: f64,
    gain_factor: f64,
    balance: f64,
    balance_delta: f64,
    coeff: Option<Coeff>,
    enabled: f64,
}
pub(crate) struct Processor {
    fs: f64,
    smooth: f64,
    memory: [chaos::State; 2],
    stream: Stream,
}
impl Processor {
    pub fn new(fs: f32) -> Self {
        let fs = fs as f64;
        Self {
            fs,
            smooth: -(-64. / (fs * 0.028)).exp_m1(),
            memory: std::array::from_fn(|_| chaos::State::new(fs)),
            stream: Stream::default(),
        }
    }
    pub fn reset(&mut self) {
        self.stream = Stream::default();
        for m in &mut self.memory {
            m.reset();
        }
    }
    pub fn copy_from(&mut self, other: &Self) {
        self.stream.clone_from(&other.stream);
        if matches!(self.stream.kind, Some((3, _))) {
            for (a, b) in self.memory.iter_mut().zip(&other.memory) {
                a.clone_from(b);
            }
        }
    }
    fn prepare(&mut self, id: usize, settings: Settings) {
        let s = &mut self.stream;
        let fields = DESIGNS[id].fields;
        let mix = fields.len() - 2;
        let trim = mix + 1;
        let first = s.coeff.is_none();
        let old = s.params;
        for (i, f) in fields.iter().enumerate() {
            let v = settings.values[i];
            let goal = if v.is_finite() {
                v.clamp(f.min, f.max)
            } else {
                DESIGNS[id].patches[0].values[i]
            } as f64;
            let prev = old[i];
            s.params[i] = if first || (goal - prev).abs() < if id == 3 { 1e-9 } else { 1e-7 } {
                goal
            } else if f.log {
                prev * (self.smooth * (goal / prev).ln()).exp()
            } else {
                prev + self.smooth * (goal - prev)
            };
        }
        let from = if first { s.params } else { old };
        s.mix = from[mix];
        s.mix_delta = (s.params[mix] - s.mix) / 64.;
        s.gain = 10f64.powf(from[trim] / 20.);
        s.gain_factor = 10f64.powf((s.params[trim] - from[trim]) / 1280.);
        if id == 4 {
            s.balance = from[9];
            s.balance_delta = (s.params[9] - s.balance) / 64.;
        }
        s.coeff = Some(Coeff::new(
            id,
            &s.params,
            self.fs,
            if settings.oversample {
                2. * self.fs
            } else {
                self.fs
            },
        ));
    }
    pub fn frame(
        &mut self,
        id: usize,
        input: [f32; 2],
        settings: Settings,
        enabled: bool,
    ) -> [f32; 2] {
        let key = Some((id, settings.oversample));
        let target = f64::from(enabled);
        if self.stream.kind != key {
            self.reset();
            self.stream.kind = key;
            self.stream.enabled = target;
        }
        if self.stream.tick == 0 {
            self.prepare(id, settings);
        }
        let s = &mut self.stream;
        let step = 1. / (self.fs * 0.020);
        s.enabled += (target - s.enabled).clamp(-step, step);
        let mix = s.enabled * s.mix;
        let mut output = [0.; 2];
        for i in 0..2 {
            let ch = &mut s.channels[i];
            let x = if input[i].is_finite() { input[i] } else { 0. };
            let dry = if settings.oversample {
                std::mem::replace(&mut ch.dry[s.tick % DELAY], x)
            } else {
                x
            };
            let [a, b] = ch.sample(
                s.coeff.as_ref().unwrap(),
                &mut self.memory[i],
                x,
                settings.oversample,
            );
            let wet = ((1. - s.balance) * a + s.balance * b) * s.gain;
            // The supplied output guard applies to the wet branch alone.
            let excess = wet.abs() - 0.88;
            let wet = if !wet.is_finite() {
                0.
            } else if excess > 0. {
                wet.signum() * (0.88 + 0.119 * excess / (0.119 + excess))
            } else {
                wet
            };
            output[i] = ((1. - mix) * dry as f64 + mix * wet) as f32;
        }
        s.tick = (s.tick + 1) % 64;
        s.mix += s.mix_delta;
        s.gain *= s.gain_factor;
        s.balance += s.balance_delta;
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_factory_patches_process_stereo_across_host_rates() {
        for rate in [44_100., 48_000., 96_000., 192_000.] {
            let mut proc = Processor::new(rate);
            for (id, design) in DESIGNS.iter().enumerate() {
                assert_eq!(design.patches.len(), 4);
                for patch in design.patches {
                    assert_eq!(patch.values.len(), design.fields.len());
                    for (&v, f) in patch.values.iter().zip(design.fields) {
                        assert!((f.min..=f.max).contains(&v), "{} / {} / {}", design.name, patch.name, f.name);
                    }
                    for oversample in [false, true] {
                        let mut cfg = Settings { oversample, ..Default::default() };
                        cfg.values[..patch.values.len()].copy_from_slice(patch.values);
                        let mut peak = 0_f32;
                        for j in 0..1024 {
                            let x = ((j * 11 % 29) as f32 - 14.) / 32.;
                            let y = proc.frame(id, [x, -x], cfg, true);
                            assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.));
                            peak = peak.max(y[0].abs());
                        }
                        assert!(peak > 1e-6, "{} / {} at {rate}", design.name, patch.name);
                    }
                }
            }
        }
    }

    #[test]
    fn python_reference_stereo_at_both_rates() {
        // Pythonista reference cores at 48 kHz. First supplied patch, parameter
        // values rounded to f32 as in the host. Store every 13th stereo pair.
        let mut data = include_bytes!("reference.f32").chunks_exact(4);
        for (id, design) in DESIGNS.iter().enumerate() {
            for oversample in [false, true] {
                let mut proc = Processor::new(48000.);
                let mut cfg = Settings {
                    oversample,
                    ..Default::default()
                };
                let p = design.patches[0].values;
                cfg.values[..p.len()].copy_from_slice(p);
                let mut max = 0f32;
                for j in 0..2048 {
                    let x = [
                        ((j * 17 % 41) as f32 - 20.) / 32.,
                        ((j * 11 % 29) as f32 - 14.) / 32.,
                    ];
                    let y = proc.frame(id, x, cfg, true);
                    if j % 13 == 0 {
                        for actual in y {
                            let expected =
                                f32::from_le_bytes(data.next().unwrap().try_into().unwrap());
                            assert!(actual.is_finite());
                            max = max.max((expected - actual).abs());
                        }
                    }
                }
                eprintln!("{} 2x={oversample}: max error {max}", design.name);
                assert!(max < 0.00002, "{} 2x={oversample} {max}", design.name);
            }
        }
        assert!(data.next().is_none());
    }
}
