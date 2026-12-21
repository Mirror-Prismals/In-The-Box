//! Audio-band model of an original solid-state amplifier. The bridge computes
//! mean output voltage over a switching cycle. Its finite rails, feedback tap,
//! series output impedance and moving-coil load determine terminal voltage.
use std::f64::consts::TAU;

const OVERSAMPLE: usize = 1;
const BRIDGE_VOLTS: f64 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub gain_db: f32,
    pub bass_db: f32,
    pub mid_db: f32,
    pub treble_db: f32,
    pub feedback: f32,
    pub stiffness: f32,
    pub recovery_ms: f32,
    pub output_db: f32,
    pub bass_cut_hz: f32,
    pub tone_position: u8,
    pub supply: u8,
    pub speaker: u8,
    pub stages: u8,
    pub parallel: bool,
    pub feedback_tap: u8,
    pub half_bridge: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            gain_db: 12.0,
            bass_db: 0.0,
            mid_db: 0.0,
            treble_db: 0.0,
            feedback: 0.8,
            stiffness: 0.9,
            recovery_ms: 90.0,
            output_db: -3.0,
            bass_cut_hz: 5.0,
            tone_position: 1,
            supply: 0,
            speaker: 0,
            stages: 1,
            parallel: false,
            feedback_tap: 1,
            half_bridge: false,
        }
    }
}

fn bounded(value: f32, min: f32, max: f32, fallback: f32) -> f64 {
    if value.is_finite() {
        value.clamp(min, max) as f64
    } else {
        fallback as f64
    }
}

fn gain(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

fn pole(hz: f64, rate: f64) -> f64 {
    -(-TAU * hz / rate).exp_m1()
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Wiring {
    position: u8,
    split_supply: bool,
    load: usize,
    stages: u8,
    parallel: bool,
    terminal_sense: bool,
    half_bridge: bool,
}

impl From<&Settings> for Wiring {
    fn from(s: &Settings) -> Self {
        Self {
            position: s.tone_position.min(2),
            split_supply: s.supply != 0,
            load: usize::from(s.speaker.min(2)),
            stages: s.stages.clamp(1, 2),
            parallel: s.parallel,
            terminal_sense: s.feedback_tap != 0,
            half_bridge: s.half_bridge,
        }
    }
}

#[derive(Clone, Copy)]
struct Knobs {
    gain: f64,
    bass: f64,
    mid: f64,
    treble: f64,
    loop_gain: f64,
    compliance: f64,
    recovery: f64,
    output: f64,
    cut: f64,
}

impl Knobs {
    fn new(s: &Settings, rate: f64) -> Self {
        let feedback = bounded(s.feedback, 0.0, 1.0, 0.8);
        let recovery_s = bounded(s.recovery_ms, 20.0, 500.0, 90.0) * 0.001;
        Self {
            gain: gain(bounded(s.gain_db, 0.0, 30.0, 12.0)),
            bass: gain(bounded(s.bass_db, -12.0, 12.0, 0.0)),
            mid: gain(bounded(s.mid_db, -12.0, 12.0, 0.0)),
            treble: gain(bounded(s.treble_db, -12.0, 12.0, 0.0)),
            loop_gain: 15.0 * feedback * feedback,
            compliance: 1.0 - bounded(s.stiffness, 0.0, 1.0, 0.9),
            recovery: -(-1.0 / (recovery_s * rate)).exp_m1(),
            output: gain(bounded(s.output_db, -24.0, 6.0, -3.0)),
            cut: pole(bounded(s.bass_cut_hz, 2.0, 240.0, 5.0), rate),
        }
    }

    fn approach(&mut self, target: Self, speed: f64) {
        macro_rules! update {
            ($($field:ident),+) => { $(self.$field += speed * (target.$field - self.$field);)+ };
        }
        update!(gain, bass, mid, treble, loop_gain, compliance, recovery, output, cut);
    }
}

#[derive(Clone, Copy, Default)]
struct Pole(f64);
impl Pole {
    #[inline]
    fn low(&mut self, x: f64, a: f64) -> f64 {
        self.0 += a * (x - self.0);
        self.0
    }
}

#[derive(Clone, Copy, Default)]
struct Tone {
    cut: Pole,
    low: Pole,
    high: Pole,
}
impl Tone {
    fn tick(&mut self, x: f64, k: Knobs, c: &Circuit) -> f64 {
        let filtered = x - self.cut.low(x, k.cut);
        let low = self.low.low(filtered, c.bass);
        let high = filtered - self.high.low(filtered, c.treble);
        low * k.bass + (filtered - low - high) * k.mid + high * k.treble
    }
}

// Input-buffer voltage gain followed by asymmetric overload. Inside the
// linear range a stronger pick remains a stronger pick at the output.
#[inline]
fn preamp(x: f64, rail: f64, bias: f64) -> f64 {
    let limit = if x < 0.0 {
        rail * (1.0 - bias)
    } else {
        rail * (1.0 + bias)
    };
    let knee = limit * 0.58;
    let excess = x.abs() - knee;
    if excess <= 0.0 {
        return x;
    }
    let span = limit - knee;
    (knee + span * excess / (span + excess)).copysign(x)
}

// Solve y = bridge(target + loop_gain * (target - sensed_voltage)).
// The sensed voltage is either the bridge output or the estimated speaker
// terminal voltage after the output resistance. Solve the smooth rail knee
// analytically, so high loop gains do not require iterative convergence.
#[inline]
fn bridge(target: f64, sensed_loss: f64, rail: f64, loop_gain: f64) -> f64 {
    let command = (1.0 + loop_gain) * target + loop_gain * sensed_loss;
    let knee = 0.70 * rail;
    let excess = command.abs() - (1.0 + loop_gain) * knee;
    if excess <= 0.0 {
        return command / (1.0 + loop_gain);
    }
    let span = rail - knee;
    let b = excess + span * (1.0 + loop_gain);
    let root = (b * b - 4.0 * loop_gain * span * excess).max(0.0).sqrt();
    (knee + (2.0 * span * excess) / (b + root)).copysign(command)
}

#[derive(Clone, Copy)]
struct Load {
    coil_memory: f64,
    voltage_to_current: f64,
    force: f64,
    mass: f64,
    spring: f64,
    inverse_mass_term: f64,
    half_dt: f64,
    velocity_to_output: f64,
    source_r: f64,
    cone_rolloff: f64,
    presence_gain: f64,
}

impl Load {
    fn new(model: usize, half_bridge: bool, rate: f64) -> Self {
        // Effective parameters for each cabinet's driven mode: coil DC ohms,
        // inductance H, moving mass kg, force factor N/A, cabinet resonance
        // Hz, mechanical loss Ns/m, cone rolloff Hz, upper-mid voicing.
        let (ohms, inductance, mass, force, resonance, loss, top, presence) = match model {
            1 => (6.5, 0.00038, 0.029, 7.0, 103.0, 2.7, 4450.0, 0.32),
            2 => (5.8, 0.00016, 0.020, 6.7, 120.0, 2.0, 6400.0, 0.48),
            _ => (6.0, 0.00003, 0.034, 4.0, 38.0, 6.0, 18000.0, 0.0),
        };
        // The load sees the output network plus one conducting switch in a
        // half bridge, or two conducting switches in a full bridge.
        let source_r = if half_bridge { 0.015 } else { 0.020 };
        let dt = 0.5 / rate;
        let spring = mass * (TAU * resonance).powi(2);
        let denominator = inductance + dt * (ohms + source_r);
        let voltage_to_current = dt / denominator;
        Self {
            coil_memory: inductance / denominator,
            voltage_to_current,
            force,
            mass,
            spring,
            inverse_mass_term: 1.0
                / (mass + dt * (loss + dt * spring + force * force * voltage_to_current)),
            half_dt: dt,
            velocity_to_output: mass * ohms / (force * BRIDGE_VOLTS * dt),
            source_r,
            cone_rolloff: pole(top, rate),
            presence_gain: presence,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Speaker {
    current: f64,
    velocity: f64,
    position: f64,
    cone: Pole,
    edge_low: Pole,
    edge_high: Pole,
}
impl Speaker {
    fn tick(&mut self, voltage: f64, load: &Load, c: &Circuit) -> f64 {
        // Implicit midpoint integration of L di/dt = V - Ri - Bℓv,
        // M dv/dt = Bℓi - Rm v - Kx, dx/dt = v. Cone motion feeds back EMF
        // into the same current used for supply draw and terminal sensing.
        let free_current =
            load.coil_memory * self.current + load.voltage_to_current * BRIDGE_VOLTS * voltage;
        let velocity = (load.mass * self.velocity
            + load.half_dt * (load.force * free_current - load.spring * self.position))
            * load.inverse_mass_term;
        let current = free_current - load.voltage_to_current * load.force * velocity;
        let pressure = (velocity - self.velocity) * load.velocity_to_output;
        self.velocity = 2.0 * velocity - self.velocity;
        self.current = 2.0 * current - self.current;
        self.position += 2.0 * load.half_dt * velocity;

        let cone = self.cone.low(pressure, load.cone_rolloff);
        let edge = self.edge_high.low(cone, c.edge_high) - self.edge_low.low(cone, c.edge_low);
        cone + load.presence_gain * edge
    }
}

#[derive(Clone, Copy, Default)]
struct Reservoir(f64);
impl Reservoir {
    fn follow(&mut self, draw: f64, attack: f64, release: f64) {
        let target = draw.clamp(0.0, 1.0);
        let coeff = if target > self.0 { attack } else { release };
        self.0 += coeff * (target - self.0);
    }
}

#[derive(Clone, Copy, Default)]
struct Channel {
    dc: Pole,
    split: Pole,
    tone: Tone,
    speaker: Speaker,
}

impl Channel {
    fn tick(
        &mut self,
        x: f64,
        wiring: Wiring,
        k: Knobs,
        c: &Circuit,
        rails: [f64; 2],
    ) -> (f64, f64, f64) {
        let x = x - self.dc.low(x, c.coupling);
        let x = if wiring.position == 0 {
            self.tone.tick(x, k, c)
        } else {
            x
        };
        let x = x * k.gain;
        let headroom = rails[0] * 4096.0;
        let (pre, draw) = if wiring.stages == 2 && wiring.parallel {
            let body = self.split.low(x, c.crossover);
            let low = preamp(body, headroom, 0.04);
            let high = preamp(1.55 * (x - body), 0.75 * headroom, 0.14) / 1.55;
            (low + high, low.abs() + high.abs())
        } else {
            let first = preamp(x, headroom, 0.04);
            if wiring.stages == 2 {
                let second = preamp(first * 1.55, 0.75 * headroom, 0.14);
                (second, first.abs() + second.abs())
            } else {
                (first, first.abs())
            }
        };
        let drive = if wiring.position == 1 {
            self.tone.tick(pre, k, c)
        } else {
            pre
        };
        let load = &c.loads[usize::from(wiring.half_bridge)][wiring.load];
        let loss = if wiring.terminal_sense {
            self.speaker.current * load.source_r / BRIDGE_VOLTS
        } else {
            0.0
        };
        // The full bridge drives opposite ends of the coil. With the same
        // DC bus a single-ended half bridge has half its peak voltage swing.
        let swing = if wiring.half_bridge {
            2048.0 * rails[1]
        } else {
            4096.0 * rails[1]
        };
        let voltage = bridge(drive * 1.25, loss, swing, k.loop_gain);
        // A full-range power amplifier delivers terminal voltage. The load
        // affects current, feedback and supply draw. Acoustic cone response
        // belongs to the playback speakers, outside this amplifier.
        self.speaker.tick(voltage, load, c);
        let acoustic = voltage - self.speaker.current * load.source_r / BRIDGE_VOLTS;
        let out = if wiring.position == 2 {
            self.tone.tick(acoustic, k, c)
        } else {
            acoustic
        };
        (out, draw * 0.5, self.speaker.current.abs() * 0.55)
    }
}
#[derive(Clone, Copy)]
struct Amplifier {
    wiring: Wiring,
    channels: [Channel; 2],
    pre: Reservoir,
    output: Reservoir,
    shared: Reservoir,
}
impl Amplifier {
    fn new(wiring: Wiring) -> Self {
        Self {
            wiring,
            channels: Default::default(),
            pre: Reservoir::default(),
            output: Reservoir::default(),
            shared: Reservoir::default(),
        }
    }
    fn tick(&mut self, input: [f64; 2], k: Knobs, c: &Circuit) -> [f64; 2] {
        let (pre_draw, power_draw) = if self.wiring.split_supply {
            (self.pre.0, self.output.0)
        } else {
            (self.shared.0, self.shared.0)
        };
        let rails = [
            1.0 - 0.58 * k.compliance * pre_draw,
            1.20 - 0.62 * k.compliance * power_draw,
        ];
        let mut y = [0.0; 2];
        let mut pre = 0.0;
        let mut power = 0.0;
        for ch in 0..2 {
            let (v, p, w) = self.channels[ch].tick(input[ch], self.wiring, k, c, rails);
            y[ch] = v;
            pre += p * 0.5;
            power += w * 0.5;
        }
        self.pre.follow(pre, c.supply_attack, k.recovery);
        self.output.follow(power, c.supply_attack, k.recovery);
        self.shared
            .follow(power + 0.45 * pre, c.supply_attack, k.recovery);
        y
    }
}

struct Circuit {
    bass: f64,
    treble: f64,
    coupling: f64,
    crossover: f64,
    supply_attack: f64,
    edge_low: f64,
    edge_high: f64,
    loads: [[Load; 3]; 2],
}
impl Circuit {
    fn new(rate: f64) -> Self {
        Self {
            bass: pole(180.0, rate),
            treble: pole(2300.0, rate),
            coupling: pole(1.0, rate),
            crossover: pole(460.0, rate),
            supply_attack: -(-1.0 / (0.003 * rate)).exp_m1(),
            edge_low: pole(1300.0, rate),
            edge_high: pole(3300.0, rate),
            loads: std::array::from_fn(|half| {
                std::array::from_fn(|i| Load::new(i, half != 0, rate))
            }),
        }
    }
}

pub struct Engine {
    rate: f64,
    circuit: Circuit,
    settings: Settings,
    desired: Wiring,
    target: Knobs,
    knobs: Knobs,
    active: Amplifier,
    old: Amplifier,
    fade_frames: usize,
    fade_left: usize,
    smooth: f64,
    last_input: [f64; 2],
    fresh: bool,
    silent_frames: usize,
    silence_limit: usize,
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        let host = bounded(sample_rate, 8000.0, 768000.0, 48000.0);
        let rate = host * OVERSAMPLE as f64;
        let settings = Settings::default();
        let desired = Wiring::from(&settings);
        let knobs = Knobs::new(&settings, rate);
        Self {
            rate,
            circuit: Circuit::new(rate),
            settings,
            desired,
            target: knobs,
            knobs,
            active: Amplifier::new(desired),
            old: Amplifier::new(desired),
            fade_frames: (host * 0.015).round() as usize,
            fade_left: 0,
            smooth: -(-1.0 / (0.007 * host)).exp_m1(),
            last_input: [0.0; 2],
            fresh: true,
            silent_frames: 0,
            silence_limit: (host * 3.0) as usize,
        }
    }

    pub fn set_settings(&mut self, settings: &Settings) {
        if *settings == self.settings {
            return;
        }
        self.settings = *settings;
        self.desired = Wiring::from(settings);
        self.target = Knobs::new(settings, self.rate);
        if self.fresh {
            self.active.wiring = self.desired;
            self.knobs = self.target;
        }
    }

    pub fn reset(&mut self) {
        self.active = Amplifier::new(self.desired);
        self.old = self.active;
        self.fade_left = 0;
        self.knobs = self.target;
        self.last_input = [0.0; 2];
        self.fresh = true;
        self.silent_frames = 0;
    }

    #[inline]
    pub fn process_frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        let x = input.map(|v| {
            if v.is_finite() {
                (v as f64).clamp(-16.0, 16.0)
            } else {
                0.0
            }
        });
        if x == [0.0; 2] {
            if self.silent_frames >= self.silence_limit {
                return [0.0; 2];
            }
            self.silent_frames += 1;
            if self.silent_frames == self.silence_limit {
                self.reset();
                self.silent_frames = self.silence_limit;
                return [0.0; 2];
            }
        } else {
            self.silent_frames = 0;
        }
        self.fresh = false;
        self.knobs.approach(self.target, self.smooth);
        if self.fade_left == 0 && self.active.wiring != self.desired {
            self.old = self.active;
            self.active.wiring = self.desired;
            self.fade_left = self.fade_frames;
        }
        let blend = 1.0 - self.fade_left as f64 / self.fade_frames as f64;
        let mut output = [0.0; 2];
        for n in 1..=OVERSAMPLE {
            let t = n as f64 / OVERSAMPLE as f64;
            let sub = std::array::from_fn(|i| self.last_input[i] + t * (x[i] - self.last_input[i]));
            let mut y = self.active.tick(sub, self.knobs, &self.circuit);
            if self.fade_left > 0 {
                let old = self.old.tick(sub, self.knobs, &self.circuit);
                for i in 0..2 {
                    y[i] = old[i] + blend * (y[i] - old[i]);
                }
            }
            for i in 0..2 {
                output[i] = y[i] * self.knobs.output;
            }
        }
        self.last_input = x;
        self.fade_left = self.fade_left.saturating_sub(1);
        output.map(|v| v as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn render(s: Settings, rate: usize, level: f32, hz: f64) -> Vec<f64> {
        let mut e = Engine::new(rate as f32);
        e.set_settings(&s);
        (0..rate)
            .map(|i| {
                e.process_frame(
                    [(level as f64 * (TAU * hz * i as f64 / rate as f64).sin()) as f32; 2],
                )[0] as f64
            })
            .skip(rate / 2)
            .collect()
    }
    fn rms(y: &[f64]) -> f64 {
        (y.iter().map(|v| v * v).sum::<f64>() / y.len() as f64).sqrt()
    }
    #[test]
    fn full_range_default_response_stays_within_half_a_db() {
        for rate in [44100, 48000, 96000] {
            let reference = rms(&render(Settings::default(), rate, 0.03, 1000.));
            for hz in [20., 40., 80., 200., 1000., 5000., 10000., 16000., 20000.] {
                let y = render(Settings::default(), rate, 0.03, hz);
                let db = 20. * (rms(&y) / reference).log10();
                assert!(db.abs() < 0.5, "rate={rate}, Hz={hz}, relative dB={db}");
            }
        }
    }
    #[test]
    fn full_scale_and_maximum_controls_do_not_overdrive_the_amplifier() {
        for position in 0..3 {
            for stages in 1..=2 {
                for half_bridge in [false, true] {
                    let settings = Settings {
                        gain_db: 30.,
                        bass_db: 12.,
                        mid_db: 12.,
                        treble_db: 12.,
                        output_db: 6.,
                        stiffness: 0.,
                        tone_position: position,
                        stages,
                        half_bridge,
                        ..Default::default()
                    };
                    for hz in [40., 440., 5000.] {
                        let low = render(settings, 48000, 0.01, hz);
                        let high = render(settings, 48000, 0.95, hz);
                        let error = (low
                            .iter()
                            .zip(&high)
                            .map(|(a, b)| (a * 95. - b).powi(2))
                            .sum::<f64>()
                            / low.len() as f64)
                            .sqrt()
                            / rms(&high);
                        assert!(error<0.0001,"nonlinear error {error}, tone {position}, stages {stages}, half {half_bridge}, hz {hz}");
                    }
                }
            }
        }
    }
    #[test]
    fn clean_headroom_includes_complex_stereo_and_rewiring() {
        for rate in [8000., 44100., 48000., 96000., 192000., 384000.] {
            let mut e = Engine::new(rate);
            let mut s = Settings::default();
            for i in 0..12000 {
                if i % 200 == 0 {
                    s.speaker = ((i / 200) % 3) as u8;
                    s.tone_position = ((i / 600) % 3) as u8;
                    e.set_settings(&s);
                }
                let y = e.process_frame([(i as f32 * 0.123).sin(), (i as f32 * 0.057).sin()]);
                assert!(y.iter().all(|v| v.is_finite()));
            }
            e.reset();
            assert_eq!(e.process_frame([0.; 2]), [0.; 2]);
        }
    }
}
