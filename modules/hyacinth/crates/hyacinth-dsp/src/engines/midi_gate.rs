use super::amp_envelope::{VoiceAmp, VoiceAmpConfig};
use super::{Engine, Patch, ENGINE_COUNT};
pub struct MidiGate {
    pub enabled: bool,
    pub locked: bool,
    counts: [[u16; 128]; ENGINE_COUNT],
    pedal: [bool; ENGINE_COUNT],
    started: [bool; ENGINE_COUNT],
    pub note: [u8; ENGINE_COUNT],
    level: [f64; ENGINE_COUNT],
    velocity: [f64; ENGINE_COUNT],
    voice_amp: Option<VoiceAmp>,
    shared_voice_amp: bool,
}
impl Default for MidiGate {
    fn default() -> Self {
        Self {
            enabled: false,
            locked: false,
            counts: [[0; 128]; ENGINE_COUNT],
            pedal: [false; ENGINE_COUNT],
            started: [false; ENGINE_COUNT],
            note: [60; ENGINE_COUNT],
            level: [0.; ENGINE_COUNT],
            velocity: [1.; ENGINE_COUNT],
            voice_amp: None,
            shared_voice_amp: false,
        }
    }
}
impl MidiGate {
    pub fn set_enabled(&mut self, on: bool) {
        if self.enabled != on {
            let locked=self.locked;
            *self = Self::default();
            self.enabled = on;
            self.locked=locked;
        }
    }
    pub fn counts(&self) -> [[u16; 128]; ENGINE_COUNT] {
        self.counts
    }
    pub fn clear(&mut self) {
        let on = self.enabled;
        let locked=self.locked;
        let shared = self
            .shared_voice_amp
            .then(|| self.voice_amp.as_ref().map(|amp| amp.config))
            .flatten();
        *self = Self::default();
        self.enabled = on;
        self.locked=locked;
        self.set_shared_voice_amp(shared);
    }
    pub fn note(&mut self, e: Engine, n: u8, on: bool, v: f64) {
        let i = e as usize;
        let c = &mut self.counts[i][n as usize];
        *c = if on {
            if e == Engine::Piano {
                c.saturating_add(1)
            } else {
                1
            }
        } else {
            if e == Engine::Piano {
                c.saturating_sub(1)
            } else {
                0
            }
        };
        if on {
            self.started[i] = true;
            self.note[i] = n;
            self.velocity[i] = v.clamp(0., 1.);
        }
    }
    pub fn pedal(&mut self, e: Engine, on: bool) {
        self.pedal[e as usize] = on;
    }
    pub fn held(&self,e:Engine)->bool{self.counts[e as usize].iter().any(|n|*n>0)||(self.pedal[e as usize]&&self.started[e as usize])}
    pub fn pitch_hz(&self, e: Engine) -> Option<f64> {
        (self.enabled && !self.locked && self.started[e as usize])
            .then(|| 440. * 2f64.powf((self.note[e as usize] as f64 - 69.) / 12.))
    }
    pub fn patch(&self, e: Engine, mut p: Patch) -> Patch {
        if !self.enabled || self.locked
            || !(self.counts[e as usize].iter().any(|c| *c > 0)
                || (self.pedal[e as usize] && self.started[e as usize]))
        {
            return p;
        }
        let n = self.note[e as usize] as f64;
        match e {
            Engine::Kick => p.values[3] = (n - 48.).clamp(-12., 12.),
            Engine::Egress => p.values[4] = n,
            _ => {}
        }
        p
    }
    pub fn material_rate(&self) -> Option<f64> {
        (self.enabled && !self.locked
            && (self.counts[0].iter().any(|c| *c > 0) || (self.pedal[0] && self.started[0])))
            .then(|| (440. * 2f64.powf((self.note[0] as f64 - 69.) / 12.)).clamp(20., 1200.))
    }
    /// Only the child rack of a polyphonic note gets a per-voice envelope.
    /// Separate logical key state from the native note, kept alive through release.
    pub fn set_voice_amp(&mut self, config: Option<VoiceAmpConfig>, held: bool) {
        self.shared_voice_amp = false;
        match config {
            Some(config) => match &mut self.voice_amp {
                Some(amp) if amp.config.engine == config.engine => {
                    amp.config = config;
                    amp.held = held;
                }
                previous => *previous = Some(VoiceAmp::new(config, held)),
            },
            None => self.voice_amp = None,
        }
    }
    pub fn set_shared_voice_amp(&mut self, config: Option<VoiceAmpConfig>) {
        let held = config.is_some_and(|config| {
            let index = config.engine as usize;
            self.counts[index].iter().any(|count| *count > 0)
                || (self.pedal[index] && self.started[index])
        });
        self.set_voice_amp(config, held);
        self.shared_voice_amp = config.is_some();
    }
    pub fn voice_amp_gain(&self) -> Option<f64> {
        self.voice_amp.as_ref().map(|amp| amp.gain)
    }
    pub fn voice_amp_active(&self, e: Engine) -> bool {
        self.voice_amp
            .as_ref()
            .is_some_and(|amp| amp.config.engine == e)
    }
    pub fn silent(&self, e: Engine) -> bool {
        if let Some(amp) = self.voice_amp.as_ref().filter(|amp| amp.config.engine == e) {
            return !amp.held && amp.pre_duck_gain == 0.;
        }
        self.level[e as usize] == 0.
            && !self.counts[e as usize].iter().any(|c| *c > 0)
            && !(self.pedal[e as usize] && self.started[e as usize])
    }
    pub fn gain(&mut self, e: Engine, sr: f64) -> f64 {
        if !self.enabled {
            return 1.;
        }
        let i = e as usize;
        let mut amp = self.voice_amp.as_mut().filter(|amp| amp.config.engine == e);
        if self.shared_voice_amp {
            if let Some(amp) = amp.as_deref_mut() {
                amp.held = self.counts[i].iter().any(|count| *count > 0)
                    || (self.pedal[i] && self.started[i]);
            }
        }
        let held = amp.as_ref().map_or_else(
            || self.counts[i].iter().any(|c| *c > 0) || (self.pedal[i] && self.started[i]),
            |amp| amp.held,
        );
        self.level[i] = if held {
            (self.level[i] + 1. / (0.005 * sr)).min(1.)
        } else {
            (self.level[i] - 1. / (0.025 * sr)).max(0.)
        };
        amp.map_or(self.level[i], |amp| amp.frame(self.level[i], sr))
            * if matches!(
                e,
                Engine::Memory
                    | Engine::Pneuma
                    | Engine::Airtrace
                    | Engine::Egress
                    | Engine::Tube
                    | Engine::Excitable
                    | Engine::Soliton
            ) {
                self.velocity[i]
            } else {
                1.
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pedal_does_not_start_an_idle_engine_and_duplicate_notes_release() {
        let mut gate = MidiGate::default();
        gate.set_enabled(true);
        gate.pedal(Engine::Memory, true);
        assert_eq!(gate.gain(Engine::Memory, 48000.), 0.);
        gate.pedal(Engine::Memory, false);
        gate.note(Engine::Memory, 60, true, 1.);
        gate.note(Engine::Memory, 60, true, 1.);
        for _ in 0..1000 {
            gate.gain(Engine::Memory, 48000.);
        }
        gate.note(Engine::Memory, 60, false, 0.);
        for _ in 0..2000 {
            gate.gain(Engine::Memory, 48000.);
        }
        assert_eq!(gate.gain(Engine::Memory, 48000.), 0.);
    }
}

#[cfg(test)]mod lock_tests{use super::*;#[test]fn lock_does_not_disable_midi_gate_or_change_its_note_ownership(){let mut g=MidiGate::default();g.locked=true;g.set_enabled(true);g.note(Engine::Memory,72,true,1.);assert_eq!(g.pitch_hz(Engine::Memory),None);assert_eq!(g.material_rate(),None);for _ in 0..1000{g.gain(Engine::Memory,48000.);}assert!(g.gain(Engine::Memory,48000.)>0.9);g.note(Engine::Memory,72,false,0.);for _ in 0..2000{g.gain(Engine::Memory,48000.);}assert_eq!(g.gain(Engine::Memory,48000.),0.);g.clear();assert!(g.locked);}}
