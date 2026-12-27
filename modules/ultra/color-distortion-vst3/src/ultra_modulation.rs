//! Fixed-capacity modulation sources. Audio never triggers an envelope or a note.
//!
//! Shared envelopes retrigger on the latest note and release with the last key
//! or sustain pedal. MIDI oscillator output can also run an independent copy
//! of each envelope per voice. Pitch is a continuous controller value and
//! never changes the MIDI stream. All state is allocated with the instance.
use nih_plug::prelude::NoteEvent;

pub const SOURCE_COUNT: usize = 10;

/// A modulator must stay below Nyquist even when the host runs below 40 kHz.
pub(crate) fn max_modulator_hz(sr: f32) -> f32 {
    (sr * 0.5 * (1. - f32::EPSILON)).min(crate::ultra_params::MODULATOR_MAX_HZ)
}

#[derive(Clone, Copy, Debug)]
pub struct EnvelopeConfig {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}
impl Default for EnvelopeConfig {
    fn default() -> Self {
        Self {
            attack: 0.01,
            decay: 0.2,
            sustain: 0.7,
            release: 0.3,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct LfoConfig {
    pub hz: f32,
    /// 0 sine, 1 triangle, 2 ascending saw, 3 square, 4 sample and hold.
    pub shape: u8,
    pub retrigger: bool,
    pub start_phase: f32,
    pub sync: bool,
    /// Quarter-note beats per complete LFO cycle.
    pub beats: f32,
}
impl Default for LfoConfig {
    fn default() -> Self {
        Self {
            hz: 1.0,
            shape: 0,
            retrigger: false,
            start_phase: 0.,
            sync: false,
            beats: 1.0,
        }
    }
}
/// Both input pitch and MIDI tracking use the same normalized note scale.
pub(crate) fn pitch_value(hz: f32) -> f32 {
    if hz > 0.0 && hz.is_finite() {
        ((69.0 + 12.0 * (hz / 440.0).log2()) / 127.0).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn finite(v: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        fallback
    }
}

#[derive(Clone, Copy, Default)]
enum Stage {
    #[default]
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Envelope {
    stage: Stage,
    value: f32,
    release_start: f32,
}
impl Envelope {
    pub(crate) fn frame(
        &mut self,
        c: EnvelopeConfig,
        sr: f32,
        trigger: bool,
        release: bool,
    ) -> f32 {
        if trigger {
            self.stage = Stage::Attack;
        } else if release && !matches!(self.stage, Stage::Idle | Stage::Release) {
            self.release_start = self.value;
            self.stage = Stage::Release;
        }
        let sustain = finite(c.sustain, 0.7, 0.0, 1.0);
        // Zero-length stages advance within the same sample.
        for _ in 0..4 {
            match self.stage {
                Stage::Idle => {
                    self.value = 0.0;
                    break;
                }
                Stage::Attack => {
                    let seconds = finite(c.attack, 0.01, 0.0, 60.0);
                    self.value = if seconds <= 0.0 {
                        1.0
                    } else {
                        (self.value + 1.0 / (sr * seconds)).min(1.0)
                    };
                    if self.value >= 1.0 {
                        self.stage = Stage::Decay;
                    }
                    if seconds > 0.0 {
                        break;
                    }
                }
                Stage::Decay => {
                    let seconds = finite(c.decay, 0.2, 0.0, 60.0);
                    self.value = if seconds <= 0.0 {
                        sustain
                    } else {
                        (self.value - (1.0 - sustain) / (sr * seconds)).max(sustain)
                    };
                    if self.value <= sustain {
                        self.stage = Stage::Sustain;
                    }
                    if seconds > 0.0 {
                        break;
                    }
                }
                Stage::Sustain => {
                    self.value = sustain;
                    break;
                }
                Stage::Release => {
                    let seconds = finite(c.release, 0.3, 0.0, 60.0);
                    self.value = if seconds <= 0.0 {
                        0.0
                    } else {
                        (self.value - self.release_start / (sr * seconds)).max(0.0)
                    };
                    if self.value <= 0.0 {
                        self.stage = Stage::Idle;
                    }
                    break;
                }
            }
        }
        self.value
    }
}
pub(crate) const HOLD_STEPS: usize = 8;

pub(crate) fn waveform(shape: u8, phase: f64, held: f32) -> f32 {
    match shape {
        1 => (1.0 - 4.0 * (phase - 0.5).abs()) as f32,
        2 => (2.0 * phase - 1.0) as f32,
        3 => if phase < 0.5 { 1.0 } else { -1.0 },
        4 => held,
        _ => (phase * std::f64::consts::TAU).sin() as f32,
    }
}

#[derive(Clone, Copy)]
struct Lfo {
    phase: f64,
    random: u32,
    held: f32,
    history: [f32; HOLD_STEPS],
    last_phase: f32,
    hz: f32,
}
impl Lfo {
    fn new(seed: u32) -> Self {
        Self {
            phase: 0.0,
            random: seed,
            held: 0.0,
            history: [0.; HOLD_STEPS],
            last_phase: 0.,
            hz: 0.,
        }
    }
    fn randomize(&mut self) {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        self.held = (self.random as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32;
    }
    fn frame(&mut self, c: LfoConfig, sr: f32, tempo: f32, trigger: bool) -> f32 {
        if trigger && c.retrigger {
            self.phase = (f64::from(c.start_phase) / 360.).fract();
            self.randomize();
        }
        self.last_phase = self.phase as f32;
        let value = waveform(c.shape, self.phase, self.held);
        if c.shape == 4 && value != self.history[HOLD_STEPS - 1] {
            self.history.rotate_left(1);
            self.history[HOLD_STEPS - 1] = value;
        }
        let hz = if c.sync {
            finite(tempo, 120.0, 1.0, 1000.0) / 60.0 / finite(c.beats, 1.0, 1.0 / 64.0, 128.0)
        } else {
            finite(c.hz, 1.0, 0.001, crate::ultra_params::MODULATOR_MAX_HZ)
        };
        self.hz = hz.min(max_modulator_hz(sr));
        self.phase += f64::from(self.hz / sr);
        if self.phase >= 1.0 {
            self.phase = self.phase.fract();
            self.randomize();
        }
        value
    }
}

/// Bounded YIN analysis at approximately 11--12 kHz, using a 256-sample comparison window.
/// At 48 kHz, analyses are 10.7 ms apart after about 40 ms initial acquisition.
/// Two low-pass poles precede decimation; analysis and scratch arrays are fixed.
struct PitchTracker {
    sr: f32,
    divisor: usize,
    count: usize,
    filtered: [f32; 2],
    pole: f32,
    ring: [f32; 1024],
    write: usize,
    samples: usize,
    hop: usize,
    curve: [f32; 384],
    hz: f32,
    confidence: f32,
    controller_value: f32,
    silent_hops: usize,
}
impl PitchTracker {
    fn new(sr: f32) -> Self {
        let divisor = (sr / 12000.0).round().max(1.0) as usize;
        let ds = sr / divisor as f32;
        Self {
            sr: ds,
            divisor,
            count: 0,
            filtered: [0.0; 2],
            pole: 1.0 - (-std::f32::consts::TAU * 3200.0 / sr).exp(),
            ring: [0.0; 1024],
            write: 0,
            samples: 0,
            hop: 0,
            curve: [0.0; 384],
            hz: 0.0,
            confidence: 0.0,
            controller_value: 0.0,
            silent_hops: 0,
        }
    }
    fn push(&mut self, input: f32) {
        self.filtered[0] += (input - self.filtered[0]) * self.pole;
        self.filtered[1] += (self.filtered[0] - self.filtered[1]) * self.pole;
        self.count += 1;
        if self.count < self.divisor {
            return;
        }
        self.count = 0;
        self.ring[self.write] = self.filtered[1];
        self.write = (self.write + 1) & 1023;
        self.samples = (self.samples + 1).min(1024);
        self.hop += 1;
        let maximum = ((self.sr / 55.0).ceil() as usize).min(382);
        if self.samples >= 256 + maximum && self.hop >= 128 {
            self.hop = 0;
            self.analyze(maximum);
        }
    }
    fn analyze(&mut self, maximum: usize) {
        let at = |ring: &[f32; 1024], offset: usize| ring[(self.write + 1024 - 1 - offset) & 1023];
        let energy = (0..256).map(|i| at(&self.ring, i).powi(2)).sum::<f32>() / 256.0;
        if energy < 1e-8 {
            self.miss();
            return;
        }
        let mut sum = 0.0;
        self.curve[0] = 1.0;
        for tau in 1..=maximum {
            let difference = (0..256)
                .map(|i| (at(&self.ring, i) - at(&self.ring, i + tau)).powi(2))
                .sum::<f32>();
            sum += difference;
            self.curve[tau] = if sum > 1e-20 {
                difference * tau as f32 / sum
            } else {
                1.0
            };
        }
        let minimum = (self.sr / 2000.0).floor().max(2.0) as usize;
        let mut best = minimum;
        let mut tau = minimum;
        while tau < maximum {
            if self.curve[tau] < self.curve[best] {
                best = tau;
            }
            if self.curve[tau] < 0.18 {
                while tau + 1 <= maximum && self.curve[tau + 1] < self.curve[tau] {
                    tau += 1;
                }
                best = tau;
                break;
            }
            tau += 1;
        }
        if self.curve[best] > 0.3 {
            self.miss();
            return;
        }
        let mut lag = best as f32;
        if best > 1 && best < maximum {
            // Choose the period with YIN, then interpolate the *unnormalized*
            // difference. CMND's cumulative denominator introduces a pitch
            // bias when interpolated at short periods (notably near 2 kHz).
            let difference = |tau: usize| {
                (0..256)
                    .map(|i| (at(&self.ring, i) - at(&self.ring, i + tau)).powi(2))
                    .sum::<f32>()
            };
            let a = difference(best - 1);
            let b = difference(best);
            let c = difference(best + 1);
            let denom = a - 2.0 * b + c;
            if denom.abs() > 1e-12 {
                let omega = std::f32::consts::TAU / lag;
                let offset = (((a - c) / denom) * (omega * 0.5).tan()).atan() / omega;
                lag += offset.clamp(-0.5, 0.5);
            }
        }
        let detected = self.sr / lag;
        if !(53.0..=2100.0).contains(&detected) {
            self.miss();
            return;
        }
        self.silent_hops = 0;
        self.confidence = (1.0 - self.curve[best]).clamp(0.0, 1.0);
        // A fast smooth in log-frequency space preserves continuous pitch.
        self.hz = if self.hz > 0.0 {
            (self.hz.ln() * 0.45 + detected.ln() * 0.55).exp()
        } else {
            detected
        };
        self.controller_value = pitch_value(self.hz);
    }
    fn miss(&mut self) {
        self.silent_hops += 1;
        self.confidence *= 0.5;
        if self.silent_hops >= 3 {
            self.hz = 0.0;
            self.confidence = 0.0;
            self.controller_value = 0.0;
        }
    }
}

pub struct Modulator {
    sr: f32,
    keys: [bool; 2048],
    latched: [bool; 2048],
    sustain: [bool; 16],
    was_gated: bool,
    gated: bool,
    gate_dirty: bool,
    trigger: bool,
    hard_reset: bool,
    envelopes: [Envelope; 4],
    lfos: [Lfo; 4],
    amplitude: f32,
    amp_attack: f32,
    amp_release: f32,
    pitch: PitchTracker,
    pitch_value: f32,
    pitch_smooth: f32,
}
impl Modulator {
    pub fn new(sample_rate: f32) -> Self {
        let sr = finite(sample_rate, 48000.0, 8000.0, 768000.0);
        Self {
            sr,
            keys: [false; 2048],
            latched: [false; 2048],
            sustain: [false; 16],
            was_gated: false,
            gated: false,
            gate_dirty: false,
            trigger: false,
            hard_reset: false,
            envelopes: [Envelope::default(); 4],
            lfos: std::array::from_fn(|i| Lfo::new(0x12345678 ^ (i as u32 + 1) * 7919)),
            amplitude: 0.0,
            amp_attack: 1.0 - (-1.0 / (0.005 * sr)).exp(),
            amp_release: 1.0 - (-1.0 / (0.080 * sr)).exp(),
            pitch: PitchTracker::new(sr),
            pitch_value: 0.0,
            pitch_smooth: 1.0 - (-1.0 / (0.012 * sr)).exp(),
        }
    }
    pub fn reset(&mut self) {
        *self = Self::new(self.sr);
    }
    fn note_off(&mut self, channel: u8, note: u8, choke: bool) {
        if channel >= 16 || note >= 128 {
            return;
        }
        let index = usize::from(channel) * 128 + usize::from(note);
        let was_down = self.keys[index] || self.latched[index];
        self.keys[index] = false;
        self.latched[index] = was_down && !choke && self.sustain[usize::from(channel)];
    }
    pub fn handle(&mut self, event: NoteEvent<()>) {
        self.gate_dirty = true;
        match event {
            NoteEvent::NoteOn {
                channel,
                note,
                velocity,
                ..
            } if channel < 16 && note < 128 => {
                if !velocity.is_finite() {
                    return;
                }
                if velocity <= 0.0 {
                    self.note_off(channel, note, false);
                    return;
                }
                let index = usize::from(channel) * 128 + usize::from(note);
                self.keys[index] = true;
                self.latched[index] = false;
                self.trigger = true;
            }
            NoteEvent::NoteOff { channel, note, .. } => self.note_off(channel, note, false),
            NoteEvent::Choke { channel, note, .. } => self.note_off(channel, note, true),
            NoteEvent::MidiCC {
                channel, cc, value, ..
            } if channel < 16 => {
                let ch = usize::from(channel);
                if cc == 64 {
                    self.sustain[ch] = value >= 0.5;
                    if !self.sustain[ch] {
                        self.latched[ch * 128..(ch + 1) * 128].fill(false);
                    }
                } else if cc == 120 || cc == 123 {
                    self.keys[ch * 128..(ch + 1) * 128].fill(false);
                    self.latched[ch * 128..(ch + 1) * 128].fill(false);
                    if cc == 120 {
                        self.hard_reset = true;
                    }
                }
            }
            _ => {}
        }
    }
    pub fn frame(
        &mut self,
        input: [f32; 2],
        env: &[EnvelopeConfig; 4],
        lfo: &[LfoConfig; 4],
        tempo: f32,
    ) -> [f32; SOURCE_COUNT] {
        // The fixed-size key scan runs only after MIDI events, never per sample.
        if std::mem::take(&mut self.gate_dirty) {
            self.gated = self
                .keys
                .iter()
                .zip(&self.latched)
                .any(|(key, latch)| *key || *latch);
        }
        let gated = self.gated;
        let release = self.was_gated && !gated;
        if self.hard_reset && !gated {
            self.envelopes.fill(Envelope::default());
        }
        let trigger = std::mem::take(&mut self.trigger) && gated;
        self.hard_reset = false;
        self.was_gated = gated;
        let mut values = [0.0; SOURCE_COUNT];
        for i in 0..4 {
            values[i] = self.envelopes[i].frame(env[i], self.sr, trigger, release);
            values[i + 4] = self.lfos[i].frame(lfo[i], self.sr, tempo, trigger);
        }
        let clean = input.map(|v| finite(v, 0.0, -16.0, 16.0));
        let peak = clean[0].abs().max(clean[1].abs()).min(1.0);
        let coefficient = if peak > self.amplitude {
            self.amp_attack
        } else {
            self.amp_release
        };
        self.amplitude += (peak - self.amplitude) * coefficient;
        values[8] = self.amplitude;
        self.pitch.push((clean[0] + clean[1]) * 0.5);
        let pitch_target = self.pitch.controller_value;
        self.pitch_value += (pitch_target - self.pitch_value) * self.pitch_smooth;
        values[9] = self.pitch_value;
        values
    }
    pub(crate) fn lfo_display(&self, index: usize) -> (f32, f32, &[f32; HOLD_STEPS]) {
        let lfo = &self.lfos[index];
        (lfo.last_phase, lfo.hz, &lfo.history)
    }
    pub fn pitch_hz(&self) -> f32 {
        self.pitch.hz
    }
    pub fn pitch_confidence(&self) -> f32 {
        self.pitch.confidence
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn on(channel: u8, note: u8) -> NoteEvent<()> {
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel,
            note,
            velocity: 0.8,
        }
    }
    fn off(channel: u8, note: u8) -> NoteEvent<()> {
        NoteEvent::NoteOff {
            timing: 0,
            voice_id: None,
            channel,
            note,
            velocity: 0.0,
        }
    }
    fn cc(channel: u8, cc: u8, value: f32) -> NoteEvent<()> {
        NoteEvent::MidiCC {
            timing: 0,
            channel,
            cc,
            value,
        }
    }
    fn tick(m: &mut Modulator, n: usize) -> [f32; SOURCE_COUNT] {
        let mut result = [0.0; SOURCE_COUNT];
        for _ in 0..n {
            result = m.frame(
                [0.0; 2],
                &[EnvelopeConfig::default(); 4],
                &[LfoConfig::default(); 4],
                120.0,
            );
        }
        result
    }
    #[test]
    fn lfo_graph_tracks_the_emitted_phase_and_recent_hold_steps() {
        let mut lfo = Lfo::new(42);
        let mut cfg = LfoConfig { retrigger: true, start_phase: 90., ..LfoConfig::default() };
        let sample = lfo.frame(cfg, 48000., 120., true);
        assert_eq!(lfo.last_phase, 0.25);
        assert_eq!(sample, 1.);
        cfg.shape = 4;
        let first = lfo.frame(cfg, 48000., 120., true);
        let next = lfo.frame(cfg, 48000., 120., true);
        assert_eq!(lfo.history[HOLD_STEPS - 2..], [first, next]);
        assert_eq!(lfo.frame(cfg, 48000., 120., false), next);
        assert_eq!(lfo.history[HOLD_STEPS - 2..], [first, next]);
    }

    #[test]
    fn start_phase_is_applied_on_retrigger_only() {
        let mut cfg = LfoConfig::default();
        let mut lfo = Lfo::new(0);
        let sample = |lfo: &mut Lfo, cfg, trigger| lfo.frame(cfg, 48_000., 120., trigger);
        cfg.retrigger = true;
        for sync in [false, true] {
            cfg.sync = sync;
            for (phase, expected) in [(90., 1.), (270., -1.), (360., 0.)] {
                cfg.start_phase = phase;
                assert!((sample(&mut lfo, cfg, true) - expected).abs() < 1e-6);
            }
        }
        cfg.start_phase = 90.;
        cfg.retrigger = false;
        assert!(sample(&mut lfo, cfg, true).abs() < 0.01);
    }

    #[test]
    fn envelopes_release_only_after_last_key_and_pedal() {
        let mut m = Modulator::new(48000.0);
        m.handle(on(0, 60));
        tick(&mut m, 20000);
        m.handle(on(0, 64));
        tick(&mut m, 20000);
        m.handle(off(0, 60));
        assert!(tick(&mut m, 20000)[0] > 0.69);
        m.handle(cc(0, 64, 1.0));
        m.handle(off(0, 64));
        assert!(tick(&mut m, 20000)[0] > 0.69);
        m.handle(cc(0, 64, 0.0));
        assert_eq!(tick(&mut m, 20000)[0], 0.0);
    }
    #[test]
    fn duplicate_note_on_does_not_leave_a_stuck_gate() {
        let mut m = Modulator::new(48000.0);
        m.handle(on(1, 60));
        m.handle(on(1, 60));
        tick(&mut m, 10000);
        m.handle(off(1, 60));
        assert_eq!(tick(&mut m, 20000)[0], 0.0);
    }
    #[test]
    fn lfo_uses_full_cycles_and_tempo_sync() {
        let mut m = Modulator::new(8000.0);
        let mut c = [LfoConfig::default(); 4];
        c[0].hz = 2.0;
        c[1].sync = true;
        c[1].beats = 1.0;
        for i in 0..8000 {
            let v = m.frame([0.0; 2], &[EnvelopeConfig::default(); 4], &c, 120.0);
            let expected = (std::f32::consts::TAU * 2.0 * i as f32 / 8000.0).sin();
            assert!((v[4] - expected).abs() < 2e-5);
            assert!((v[5] - expected).abs() < 2e-5);
        }
    }
    #[test]
    fn audio_drives_follower_and_pitch_without_triggering_envelopes() {
        for sr in [44100.0, 48000.0, 96000.0] {
            for frequency in [55.0, 110.0, 220.0, 440.0, 880.0, 1500.0, 2000.0] {
                let mut m = Modulator::new(sr);
                let mut values = [0.0; SOURCE_COUNT];
                for i in 0..(sr * 0.4) as usize {
                    let x = 0.5 * (std::f32::consts::TAU * frequency * i as f32 / sr).sin();
                    values = m.frame(
                        [x; 2],
                        &[EnvelopeConfig::default(); 4],
                        &[LfoConfig::default(); 4],
                        120.0,
                    );
                }
                assert_eq!(&values[..4], &[0.0; 4]);
                assert!(values[8] > 0.25);
                let cents = 1200.0 * (m.pitch_hz() / frequency).log2();
                assert!(
                    cents.abs() < 15.0,
                    "sr {sr}, target {frequency}, got {}, error {cents} cents",
                    m.pitch_hz()
                );
                assert!(m.pitch_confidence() > 0.7);
                let expected = ((69.0 + 12.0 * (frequency / 440.0).log2()) / 127.0).clamp(0.0, 1.0);
                assert!(
                    (values[9] - expected).abs() < 0.003,
                    "sr {sr}, f {frequency}, value {}, expected {expected}, hz {}",
                    values[9],
                    m.pitch_hz()
                );
                let silent = tick(&mut m, (sr * 0.5) as usize);
                assert_eq!(m.pitch_hz(), 0.0);
                assert_eq!(m.pitch_confidence(), 0.0);
                assert!(silent[8] < 0.002 && silent[9] < 0.002);
            }
        }
    }

    #[test]
    fn stray_note_off_with_sustain_does_not_create_a_gate() {
        let mut m = Modulator::new(48000.0);
        m.handle(cc(0, 64, 1.0));
        m.handle(off(0, 60));
        m.handle(on(0, 64));
        tick(&mut m, 10000);
        m.handle(off(0, 64));
        m.handle(cc(0, 64, 0.0));
        assert_eq!(tick(&mut m, 20000)[0], 0.0);
        assert!(!m.gated);
    }
    #[test]
    fn harmonic_input_reports_fundamental_and_pitch_changes_continuously() {
        let sr = 48000.0;
        let mut m = Modulator::new(sr);
        for frequency in [123.45, 234.56, 467.89] {
            let mut v = [0.0; SOURCE_COUNT];
            for i in 0..24000 {
                let phase = std::f32::consts::TAU * frequency * i as f32 / sr;
                let x =
                    0.35 * phase.sin() + 0.13 * (phase * 2.0).sin() + 0.07 * (phase * 3.0).sin();
                v = m.frame(
                    [x; 2],
                    &[EnvelopeConfig::default(); 4],
                    &[LfoConfig::default(); 4],
                    120.0,
                );
            }
            assert!((1200.0 * (m.pitch_hz() / frequency).log2()).abs() < 15.0);
            let note = 69.0 + 12.0 * (frequency / 440.0).log2();
            assert!((v[9] * 127.0 - note).abs() < 0.1);
        }
    }
    #[test]
    fn non_finite_input_and_parameter_values_stay_finite() {
        let mut m = Modulator::new(f32::NAN);
        m.handle(on(0, 60));
        let env = [EnvelopeConfig {
            attack: f32::NAN,
            decay: -1.0,
            sustain: f32::INFINITY,
            release: 0.0,
        }; 4];
        let lfo = [LfoConfig {
            hz: f32::NAN,
            beats: 0.0,
            sync: true,
            ..LfoConfig::default()
        }; 4];
        for _ in 0..2000 {
            assert!(m
                .frame([f32::NAN, f32::INFINITY], &env, &lfo, f32::NAN)
                .iter()
                .all(|v| v.is_finite()));
        }
    }
}
