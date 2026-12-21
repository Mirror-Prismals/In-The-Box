//! Independent model instances for explicit MIDI polyphony. All work is on the
//! existing render worker; no voice allocation occurs in the host callback.
use super::{learning, Action, Engine, Rack, ENGINE_COUNT};
use super::amp_envelope::VoiceAmpConfig;
struct Voice {
    rack: Rack,
    note: u8,
    age: u64,
    held: bool,
    sustained: bool,
    native_note_released: bool,
    learning: Option<learning::Voice>,
}
impl Voice {
    fn release_native_note(&mut self) {
        if self.native_note_released {
            return;
        }
        self.native_note_released = true;
        if self.learning.is_some() {
            self.rack.midi.note(self.rack.engine, self.note, false, 0.);
        } else {
            self.rack.action(Action::Note(self.note, false, 0.));
        }
    }

    fn prepare_amp(&mut self, config: Option<VoiceAmpConfig>) {
        let config = config.filter(|_| !self.native_note_released);
        if config.is_none() && !self.held {
            self.release_native_note();
        }
        self.rack.midi.set_voice_amp(config, self.held || self.sustained);
    }
}
pub(super) struct Bank {
    voices: Vec<Voice>,
    idle: Vec<Rack>,
    limit: usize,
    age: u64,
    pedal: [bool; ENGINE_COUNT],
    pub rhythm: [u8; 16],
    gain: f64,
}
impl Bank {
    pub fn new(limit: usize) -> Self { Self { voices: Vec::with_capacity(16), idle: Vec::with_capacity(16), limit: limit.clamp(1,16), age:0, pedal:[false;ENGINE_COUNT], rhythm:[0;16], gain:1. } }
    pub fn limit(&self)->usize {self.limit}
    pub fn set_limit(&mut self, limit: usize) {
        self.limit=limit.clamp(1,16);
        while self.voices.len()>self.limit {
            let index=self.voices.iter().enumerate().min_by_key(|(_,v)|(v.held,v.age)).unwrap().0;
            self.idle.push(self.voices.remove(index).rack);
        }
    }
    pub fn clear(&mut self) { self.idle.extend(self.voices.drain(..).map(|v|v.rack));self.pedal.fill(false);self.gain=1.; }
    pub fn action(&mut self, owner: &Rack, action: Action) {
        let engine=owner.engine;
        match action {
            Action::Note(note,true,velocity) if note<128 && velocity>0. => {
                self.age=self.age.wrapping_add(1);
                let mut rack=if self.voices.len()<self.limit {
                    if let Some(index)=self.idle.iter().position(|r|r.engine==engine) {self.idle.swap_remove(index)}
                    else {self.idle.pop().unwrap_or_else(||Rack::new(owner.sr))}
                } else {
                    let index=self.voices.iter().enumerate().min_by_key(|(_,v)|(v.held,v.age)).unwrap().0;
                    self.voices.remove(index).rack
                };
                rack.engine=engine;
                rack.set_rate_lock(owner.midi.locked,owner.lock_note);
                if engine==Engine::Snow {let phase=owner.snow.as_ref().map_or(0.,|s|s.motor_phase());rack.snow().inherit_motor(phase);}
                let learning = if engine == Engine::Learning {
                    // A new note gets fresh playback state. The parent rack owns the
                    // trained model, and restarting a voice must never reset it.
                    rack.midi.clear();
                    rack.set_midi_mode(true);
                    rack.midi.pedal(engine, self.pedal[engine as usize]);
                    rack.midi.note(engine, note, true, velocity);
                    Some(if owner.midi.locked { learning::Voice::for_manual(owner.sr) } else {learning::Voice::for_note(owner.sr, note)})
                } else {
                    rack.action(Action::TransportReset);
                    rack.set_midi_mode(true);
                    rack.set_omni_realtime(owner.omni_realtime);
                    rack.field_tuning_patch = owner.field_tuning_patch;
                    rack.configure(engine,owner.manual_patches[engine as usize],true);
                    rack.material.configure(owner.material.p);
                    rack.set_rhythm(self.rhythm);
                    rack.action(Action::Reset);
                    rack.action(Action::MidiPedal(self.pedal[engine as usize]));
                    rack.action(Action::Note(note,true,velocity));
                    None
                };
                self.voices.push(Voice {
                    rack,
                    note,
                    age: self.age,
                    held: true,
                    sustained: false,
                    native_note_released: false,
                    learning,
                });
            }
            Action::Note(note,_,_) => for voice in &mut self.voices {
                if voice.rack.engine == engine && voice.note == note {
                    if voice.held {
                        voice.sustained = self.pedal[engine as usize];
                    }
                    voice.held = false;
                    if !owner.voice_amp.is_some_and(|config| config.engine == engine) {
                        voice.release_native_note();
                    }
                }
            },
            Action::MidiPedal(on)|Action::Hold(on) => {
                self.pedal[engine as usize]=on;
                for voice in &mut self.voices {
                    if voice.rack.engine == engine {
                        if !on {
                            voice.sustained = false;
                        }
                        voice.rack.action(Action::MidiPedal(on));
                    }
                }
            }
            Action::TransportReset|Action::Reset => {self.voices.retain(|v|v.rack.engine!=engine);self.pedal[engine as usize]=false;}
            _ if engine == Engine::Learning => {}
            _ => for voice in &mut self.voices {if voice.rack.engine==engine {voice.rack.action(action);}},
        }
    }
    pub fn latest(&mut self, engine: Engine) -> Option<&mut Rack> {
        self.voices.iter_mut().filter(|v|v.rack.engine==engine).max_by_key(|v|v.age).map(|v|&mut v.rack)
    }
    pub fn latest_snow(&mut self)->Option<super::View>{self.voices.iter_mut().rev().find(|v|v.rack.engine==Engine::Snow).map(|v|v.rack.view())}
    pub fn latest_learning(&self) -> Option<&learning::Voice> {
        self.voices
            .iter()
            .filter(|voice| voice.learning.is_some())
            .max_by_key(|voice| voice.age)
            .and_then(|voice| voice.learning.as_ref())
    }
    pub fn excite(&mut self, engine: Engine,input:usize,x:[f64;2]) {
        for v in &mut self.voices {if v.rack.engine==engine {v.rack.graph_excite(input,x);}}
    }
    pub fn tap(&self, engine: Engine,signal:crate::graph::Signal)->f64 {
        let mut sum=0.;let mut count=0.;
        for v in &self.voices {if v.rack.engine==engine {sum+=v.rack.graph_tap(signal);count+=1.;}}
        if count>0. {sum/count}else{0.}
    }
    pub fn voice_amp_gain(&self, engine: Engine) -> f64 {
        self.voices
            .iter()
            .filter(|voice| voice.rack.engine == engine)
            .filter_map(|voice| voice.rack.midi.voice_amp_gain())
            .fold(0.0, f64::max)
    }
    pub fn render(&mut self, owner:&mut Rack, out:&mut [[f32;2]]) {
        out.fill([0.;2]);
        let amp = owner.voice_amp.filter(|config| config.engine == owner.engine);
        for voice in &mut self.voices {
            if voice.rack.engine == owner.engine {
                voice.prepare_amp(amp);
            }
        }
        let count=self.voices.iter().filter(|v|v.rack.engine==owner.engine).count().max(1);
        let target=1./(count as f64).sqrt();
        if owner.engine == Engine::Learning {
            self.render_learning(owner, out, target);
        } else {
            self.render_independent(owner, out, target);
        }
        let mut index=0;
        while index<self.voices.len() {
            if !self.voices[index].held && self.voices[index].rack.midi.silent(self.voices[index].rack.engine) {
                self.voices[index].release_native_note();
                self.idle.push(self.voices.remove(index).rack);
            } else {index+=1;}
        }
    }
    fn render_learning(&mut self, owner: &mut Rack, out: &mut [[f32;2]], target: f64) {
        let model = owner
            .learning
            .get_or_insert_with(|| Box::new(learning::Instrument::new(owner.sr)));
        for dst in out {
            if owner.running {
                model.tick_model();
            }
            for voice in &mut self.voices {
                let Some(playback) = &mut voice.learning else {
                    continue;
                };
                let gate = voice.rack.midi.gain(Engine::Learning, owner.sr);
                if owner.running && (gate != 0. || voice.rack.midi.voice_amp_active(Engine::Learning)) {
                    let [left, right] = model.sample_voice(playback);
                    dst[0] += (left * gate) as f32;
                    dst[1] += (right * gate) as f32;
                }
            }
            if owner.running {
                model.advance_bank();
            }
            self.gain += (target - self.gain).clamp(-1. / (0.02 * owner.sr), 1. / (0.02 * owner.sr));
            dst[0] *= self.gain as f32;
            dst[1] *= self.gain as f32;
            owner.scope[owner.scope_pos] = (dst[0] + dst[1]) * 0.5;
            owner.scope_pos = (owner.scope_pos + 1) % 256;
        }
    }
    fn render_independent(&mut self, owner: &mut Rack, out: &mut [[f32;2]], target: f64) {
        for chunk in out.chunks_mut(128) {
            let mut temp=[[0f32;2];128];
            let snow_phase=if owner.engine==Engine::Snow {Some(owner.snow().motor_phase())}else{None};
            for v in &mut self.voices {
                if v.rack.engine!=owner.engine {continue;}
                if owner.manual_patches[owner.engine as usize].values[10]>=0.5 {if let Some(phase)=snow_phase{v.rack.snow().inherit_motor(phase);}}
                v.rack.field_tuning_patch = owner.field_tuning_patch;
                v.rack.configure(owner.engine,owner.manual_patches[owner.engine as usize],owner.running);
                v.rack.material.configure(owner.material.p);
                v.rack.render(&mut temp[..chunk.len()]);
                owner.fault |= v.rack.fault;
                for (dst,src) in chunk.iter_mut().zip(&temp) {dst[0]+=src[0];dst[1]+=src[1];}
            }
            if owner.running {if snow_phase.is_some(){owner.snow().advance_motor(chunk.len());}}
            for dst in chunk {
                self.gain+=(target-self.gain).clamp(-1./(0.02*owner.sr),1./(0.02*owner.sr));
                dst[0]*=self.gain as f32;dst[1]*=self.gain as f32;
                owner.scope[owner.scope_pos]=(dst[0]+dst[1])*0.5;
                owner.scope_pos=(owner.scope_pos+1)%256;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::amp_envelope::EnvelopeConfig;
    use crate::engines::Patch;
    fn setup(engine:Engine,limit:usize)->Rack {
        let mut r=Rack::new(48000.);r.set_midi_mode(true);r.set_voice_limit(limit);
        r.configure(engine,Patch::new(engine),true);r.set_rhythm([0;16]);r
    }

    fn amp(engine: Engine, depth: f32) -> VoiceAmpConfig {
        let parameter = crate::graph::specs(engine as usize)
            .iter()
            .position(|spec| matches!(spec.key, "level" | "volume"))
            .unwrap();
        VoiceAmpConfig {
            engine,
            parameter: Some(parameter),
            envelopes: [
                EnvelopeConfig { attack: 0.01, decay: 0.0, sustain: 1.0, release: 0.1 };
                4
            ],
            depths: [depth, 0.0, 0.0, 0.0],
        }
    }

    #[test]
    fn amp_envelope_tracks_each_attack_and_keeps_released_pitch() {
        let engine = Engine::Garden;
        let mut rack = setup(engine, 4);
        let config = amp(engine, 1.0);
        rack.set_voice_amp(Some(config));
        let base_db = rack.manual_patches[engine as usize].values[config.parameter.unwrap()] as f32;
        let mut frames = [[0.; 2]; 240];
        rack.action(Action::Note(48, true, 1.));
        rack.render(&mut frames);
        let (_, first_db) = rack.voice_amp_readout().unwrap();
        assert!((first_db - (base_db - 6.0206)).abs() < 0.01);

        rack.action(Action::Note(67, true, 1.));
        rack.render(&mut frames);
        let voices = &rack.poly.as_ref().unwrap().voices;
        assert_eq!(voices.len(), 2);
        assert!((voices[0].rack.midi.voice_amp_gain().unwrap() - 1.0).abs() < 0.00001);
        assert!((voices[1].rack.midi.voice_amp_gain().unwrap() - 0.5).abs() < 0.00001);

        rack.action(Action::Note(48, false, 0.));
        for _ in 0..6 {
            rack.render(&mut frames);
        }
        let voices = &rack.poly.as_ref().unwrap().voices;
        assert_eq!(voices.len(), 2);
        assert!((voices[0].rack.midi.voice_amp_gain().unwrap() - 0.7).abs() < 0.001);
        assert_eq!(voices[0].rack.midi.note[engine as usize], 48);
        assert!(!voices[0].native_note_released);
        assert!((voices[1].rack.midi.voice_amp_gain().unwrap() - 1.0).abs() < 0.00001);
        for _ in 0..16 {
            rack.render(&mut frames);
        }
        assert!(rack.poly.as_ref().unwrap().voices.iter().all(|voice| voice.note == 67));
    }

    #[test]
    fn amp_envelope_audio_survives_the_old_gate_and_respects_pedal_and_panic() {
        for engine in [Engine::Garden, Engine::Learning, Engine::Loom,
            Engine::Memory, Engine::Piano, Engine::Contact, Engine::Ember] {
            let mut rack = setup(engine, 4);
            rack.set_voice_amp(Some(amp(engine, 1.0)));
            let mut frames = [[0.; 2]; 480];
            rack.action(Action::MidiPedal(true));
            rack.action(Action::Note(60, true, 0.8));
            rack.render(&mut frames);
            rack.action(Action::Note(60, false, 0.));
            for _ in 0..15 {
                rack.render(&mut frames);
            }
            let voices = &rack.poly.as_ref().unwrap().voices;
            assert_eq!(voices.len(), 1);
            assert!(!voices[0].native_note_released);
            assert!((voices[0].rack.midi.voice_amp_gain().unwrap() - 1.0).abs() < 0.00001);

            rack.action(Action::MidiPedal(false));
            for _ in 0..6 {
                rack.render(&mut frames);
            }
            assert!(frames.iter().flatten().any(|sample| sample.abs() > 1e-5), "{engine:?}");
            rack.action(Action::TransportReset);
            rack.render(&mut frames);
            assert!(frames.iter().flatten().all(|sample| *sample == 0.0));
        }
    }

    #[test]
    fn amp_envelope_partial_depth_keeps_native_gain_and_negative_depth_ducks() {
        let engine = Engine::Garden;
        let mut rack = setup(engine, 4);
        let mut frames = [[0.; 2]; 60];
        rack.set_voice_amp(Some(amp(engine, 0.5)));
        rack.action(Action::Note(60, true, 1.));
        rack.render(&mut frames);
        let gain = rack.poly.as_ref().unwrap().voices[0].rack.midi.voice_amp_gain().unwrap();
        assert!((gain - 0.1875).abs() < 0.00001);
        let mut ducked = amp(engine, 1.0);
        ducked.depths[1] = -1.0;
        ducked.envelopes[1].release = 0.0;
        rack.set_voice_amp(Some(ducked));
        for _ in 0..9 {
            rack.render(&mut frames);
        }
        assert!(frames.iter().flatten().all(|sample| *sample == 0.0));
        rack.action(Action::Note(60, false, 0.));
        rack.render(&mut frames);
        assert!(frames.iter().flatten().any(|sample| sample.abs() > 1e-5));
    }

    #[test]
    fn amp_envelope_pedal_never_restarts_an_already_releasing_voice() {
        let engine = Engine::Garden;
        let mut rack = setup(engine, 4);
        rack.set_voice_amp(Some(amp(engine, 1.0)));
        let mut frames = [[0.; 2]; 480];
        rack.action(Action::Note(60, true, 1.0));
        rack.render(&mut frames);
        rack.action(Action::Note(60, false, 0.0));
        rack.render(&mut frames);
        let read_level = |rack: &Rack| {
            rack.poly.as_ref().unwrap().voices[0].rack.midi.voice_amp_gain().unwrap()
        };
        let released = read_level(&rack);
        rack.action(Action::MidiPedal(true));
        rack.render(&mut frames);
        assert!(read_level(&rack) < released);
    }
    #[test]
    fn every_engine_plays_independent_chords_and_releases() {
        for index in 0..ENGINE_COUNT {
            let engine=Engine::from_index(index);if matches!(engine,Engine::Percolation|Engine::Ubiquitin|Engine::Quadrature) {continue;}let mut r=setup(engine,3);
            for note in [48,55,60,64] {r.action(Action::Note(note,true,0.8));}
            let voices=&r.poly.as_ref().unwrap().voices;
            assert_eq!(voices.len(),3);assert!(!voices.iter().any(|v|v.note==48));
            let mut out=[[0.;2];512];let mut energy=0.;
            for _ in 0..120 {r.render(&mut out);for x in out {assert!(x.iter().all(|v|v.is_finite()));energy+=(x[0] as f64).powi(2)+(x[1] as f64).powi(2);}}
            assert!(energy>1e-12,"silent chord in {}",engine.name());
            r.set_voice_limit(2);assert_eq!(r.poly.as_ref().unwrap().voices.len(),2);
            for note in [48,55,60,64] {r.action(Action::Note(note,false,0.));}
            for _ in 0..6 {r.render(&mut out);}
            assert!(out.iter().flatten().all(|x|*x==0.),"stuck chord in {}",engine.name());
            assert!(r.poly.as_ref().unwrap().voices.is_empty());
        }
    }
    #[test]
    fn snow_free_motor_advances_in_silence_and_new_recycled_voices_inherit_it(){
        let mut r=setup(Engine::Snow,2);let mut p=Patch::new(Engine::Snow);p.values[7]=1.;p.values[8]=360.;p.values[10]=1.;r.configure(Engine::Snow,p,true);
        let mut out=[[0.;2];4800];r.render(&mut out);let phase=r.snow().motor_phase();assert!((phase-36.).abs()<1e-8);
        for note in [60,64,67] {r.action(Action::Note(note,true,1.));let child=r.poly.as_mut().unwrap().voices.last_mut().unwrap();assert!((child.rack.snow().motor_phase()-phase).abs()<1e-8);assert!((r.view().b[0]-53.).abs()<1e-8);}
        r.render(&mut out[..128]);assert!((r.snow().motor_phase()-(phase+0.96)).abs()<1e-8);
    }
    #[test]
    fn snow_random_crystals_survive_polyphonic_updates_and_voice_reuse() {
        let mut rack=setup(Engine::Snow,2);let mut patch=Patch::new(Engine::Snow);patch.values[9]=1.;rack.configure(Engine::Snow,patch,true);
        rack.action(Action::Note(60,true,1.));
        let first=rack.poly.as_mut().unwrap().voices[0].rack.view().lines;
        rack.action(Action::Note(64,true,1.));
        let bank=rack.poly.as_mut().unwrap();assert_eq!(first,bank.voices[0].rack.view().lines);assert_ne!(first,bank.voices[1].rack.view().lines);
        let mut out=[[0.;2];128];rack.render(&mut out);assert!(out.iter().flatten().all(|v|v.is_finite()));
        assert_eq!(first,rack.poly.as_mut().unwrap().voices[0].rack.view().lines);
        rack.action(Action::Note(67,true,1.));
        assert!(rack.poly.as_mut().unwrap().voices.iter_mut().all(|v|v.rack.view().lines!=first));
        assert_eq!(rack.view().lines,rack.poly.as_mut().unwrap().voices.last_mut().unwrap().rack.view().lines);
    }
    #[test]
    fn single_voice_retains_the_engine_sound() {
        for index in 0..ENGINE_COUNT {
            let engine=Engine::from_index(index);let mut original=setup(engine,0);let mut poly=setup(engine,1);
            original.action(Action::Reset);original.action(Action::Note(60,true,0.8));poly.action(Action::Note(60,true,0.8));
            let mut a=[[0.;2];128];let mut b=a;
            for _ in 0..30 {original.render(&mut a);poly.render(&mut b);
                for (x,y) in a.iter().flatten().zip(b.iter().flatten()) {assert!((x-y).abs()<1e-6,"single voice changed {}: {} {}",engine.name(),x,y);}
            }
        }
    }
    #[test]
    fn sustain_and_panic_cover_all_polyphonic_notes() {
        let mut r=setup(Engine::Memory,4);r.action(Action::MidiPedal(true));
        for note in [48,55,60] {r.action(Action::Note(note,true,1.));r.action(Action::Note(note,false,0.));}
        let mut out=[[0.;2];512];for _ in 0..6 {r.render(&mut out);}
        assert_eq!(r.poly.as_ref().unwrap().voices.len(),3);
        r.action(Action::MidiPedal(false));for _ in 0..6 {r.render(&mut out);}
        assert!(r.poly.as_ref().unwrap().voices.is_empty());
        r.action(Action::Note(60,true,1.));r.action(Action::TransportReset);r.render(&mut out);
        assert!(out.iter().flatten().all(|x|*x==0.));
    }

    #[test]
    fn learning_accumulates_through_short_midi_notes_and_silence() {
        let mut rack = setup(Engine::Learning, 4);
        let mut patch = Patch::new(Engine::Learning);
        patch.values[3] = 0.9; // Curiosity
        patch.values[6] = 5.; // Training speed
        patch.values[7] = 0.12; // Initial reluctance
        rack.configure(Engine::Learning, patch, true);
        let mut held = [[0.; 2]; 480];
        let mut released = [[0.; 2]; 1440];
        for note in [48, 55, 60, 64, 72] {
            let memory = rack.view().a;
            rack.action(Action::Note(note, true, 0.8));
            assert_eq!(&rack.view().a[6..], &memory[6..]);
            rack.render(&mut held);
            assert!(held.iter().flatten().any(|sample| sample.abs() > 0.005));
            rack.action(Action::Note(note, false, 0.));
            rack.render(&mut released);
            assert!(rack.poly.as_ref().unwrap().voices.is_empty());
        }
        let learned = rack.view().a;
        assert!(learned[9] > 0.01, "Curiosity training was lost: {}", learned[9]);
        assert!(learned[15] > 0.4, "Curiosity did not reach the model: {}", learned[15]);

        rack.action(Action::TransportReset);
        assert_eq!(&rack.view().a[6..], &learned[6..]);
        rack.action(Action::Reset);
        let reset = rack.view().a;
        assert_eq!(reset[9], 0.);
        assert_eq!(reset[15], 0.);
        assert_ne!(&reset[18..], &learned[18..]);
    }

    #[test]
    fn learning_curiosity_edits_reach_held_notes_and_respect_freeze() {
        let mut rack = setup(Engine::Learning, 4);
        let mut patch = Patch::new(Engine::Learning);
        patch.values[6] = 5.;
        patch.values[7] = 0.1;
        rack.configure(Engine::Learning, patch, true);
        rack.action(Action::Note(48, true, 0.8));
        rack.action(Action::Note(64, true, 0.8));
        let mut out = [[0.; 2]; 480];
        rack.render(&mut out);
        let sine = rack.view().a;
        patch.values[3] = 0.9;
        rack.configure(Engine::Learning, patch, true);
        for _ in 0..16 {
            rack.render(&mut out);
        }
        let curious = rack.view().a;
        assert!(curious[15] > 0.4);
        assert_ne!(&curious[18..], &sine[18..]);
        assert!(out.iter().flatten().any(|sample| sample.abs() > 0.005));

        patch.values[15] = 1.; // Freeze timbre
        patch.values[3] = 0.2;
        rack.configure(Engine::Learning, patch, true);
        for _ in 0..16 {
            rack.render(&mut out);
        }
        let frozen = rack.view().a;
        assert_eq!(frozen[15], curious[15]);
        assert_eq!(&frozen[18..], &curious[18..]);
        assert_eq!(rack.poly.as_ref().unwrap().voices.len(), 2);
    }
}
