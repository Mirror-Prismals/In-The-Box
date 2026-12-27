//! Desktop adapter for the shared, allocation-free MIDI/MPE controller.
use super::SynthesisMode;
use super::{blend_engines, ColorEngine, Controls, EngineSettings};
use crate::ultra::EngineMod;
use crate::ultra_modulation::{Envelope, EnvelopeConfig};
use ifs_dsp::midi::{Config, Controller, Event, MAX_VOICES};
use ifs_dsp::Snapshot;
use nih_plug::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct VoiceOutputMod<'a> {
    pub envelopes: &'a [EnvelopeConfig; 4],
    pub depths: [f32; 4],
    pub other_offset: f32,
}

#[derive(Clone, Copy, Default)]
struct VoiceEnvelopes {
    stages: [Envelope; 4],
    started: bool,
    output_level: f32,
}

#[derive(Clone, Copy)]
struct OutputCurve<'a> {
    routing: VoiceOutputMod<'a>,
    max_level: f32,
    positive_depth: f32,
    legacy_peak: f32,
    envelope_peak: f32,
}

impl OutputCurve<'_> {
    fn advance(
        self,
        voice: &mut VoiceEnvelopes,
        sample_rate: f32,
        legacy_envelope: f32,
        gated: bool,
    ) -> (f32, bool) {
        let trigger = !voice.started && gated;
        voice.started |= gated;
        let mut positive = 0.0;
        let mut negative = 0.0;
        for (i, stage) in voice.stages.iter_mut().enumerate() {
            let value = stage.frame(self.routing.envelopes[i], sample_rate, trigger, !gated);
            let depth = self.routing.depths[i];
            positive += value * depth.max(0.0);
            negative -= value * depth.min(0.0);
        }
        let legacy = self.legacy_peak * legacy_envelope;
        let shaped = if self.positive_depth > 0.0 {
            self.envelope_peak * (positive / self.positive_depth)
        } else {
            0.0
        };
        let level = (legacy + shaped - self.max_level * negative).clamp(0.0, self.max_level);
        voice.output_level = level;
        // A ducking envelope may cancel the output momentarily. Keep the
        // voice only as long as a contributing positive or legacy tail exists.
        (level, legacy > 0.0 || shaped > 0.0)
    }
}

pub(crate) struct MidiEngine {
    pub locked: bool,
    controller: Controller,
    voices: Box<[ColorEngine; MAX_VOICES]>,
    voice_envelopes: [VoiceEnvelopes; MAX_VOICES],
    shaped_output: bool,
    output_modulated: bool,
    sample_rate: f32,
    normalization: f32,
    wet: f32,
    level: f32,
    bypass: f32,
    step: f32,
    smooth: f32,
}

impl MidiEngine {
    pub fn new(sample_rate: f32, controls: &Controls) -> Self {
        let (wet, level) = mix_controls(controls);
        Self {
            locked: false,
            controller: Controller::new(f64::from(sample_rate)),
            // Collect one engine at a time into heap storage. Boxing an inline
            // array would still construct the entire voice bank on the stack.
            voices: (0..MAX_VOICES)
                .map(|_| ColorEngine::new(sample_rate, controls))
                .collect::<Vec<_>>()
                .into_boxed_slice()
                .try_into()
                .unwrap_or_else(|_| unreachable!("constructed exactly MAX_VOICES engines")),
            voice_envelopes: [VoiceEnvelopes::default(); MAX_VOICES],
            shaped_output: false,
            output_modulated: false,
            sample_rate,
            normalization: 1.0,
            wet,
            level,
            bypass: if controls.bypass.value() { 1.0 } else { 0.0 },
            step: 1.0 / (0.020 * sample_rate),
            smooth: 1.0 - (-1.0 / (0.015 * sample_rate)).exp(),
        }
    }

    fn config(&self, controls: &Controls) -> Config {
        Config {
            min_rate: if self.locked { 0.001 } else { 2.0 },
            max_rate: if self.locked {
                100000.0
            } else {
                f64::from(blend_engines(
                    4000.0_f32.min(self.sample_rate / 8.0),
                    2000.0,
                    controls.effective_engine_blend(),
                ))
            },
            mpe: controls.mpe.value(),
            bend_range: f64::from(controls.bend_range.value()),
            mpe_bend_range: f64::from(controls.mpe_bend_range.value()),
        }
    }

    pub fn reset(&mut self, controls: &Controls) {
        self.controller.reset();
        self.voice_envelopes.fill(VoiceEnvelopes::default());
        self.shaped_output = false;
        self.output_modulated = false;
        for engine in self.voices.iter_mut() {
            engine.reset_voice(controls, f64::from(controls.visual_rate()));
        }
        let (wet, level) = mix_controls(controls);
        self.normalization = 1.0;
        self.wet = wet;
        self.level = level;
        self.bypass = if controls.bypass.value() { 1.0 } else { 0.0 };
    }

    fn sync_voice_controls(&mut self, controls: &Controls) {
        self.controller.set_voice_limit(controls.voice_limit.value() as usize);
        let glissando_ms = if self.locked { 0.0 } else { controls.glissando_ms.value() };
        self.controller.set_glissando_ms(glissando_ms);
    }

    pub fn handle(&mut self, event: NoteEvent<()>, controls: &Controls) {
        let event = match event {
            NoteEvent::NoteOn {
                voice_id,
                channel,
                note,
                velocity,
                ..
            } => Event::NoteOn {
                voice_id,
                channel,
                note,
                velocity,
            },
            NoteEvent::NoteOff {
                voice_id,
                channel,
                note,
                ..
            } => Event::NoteOff {
                voice_id,
                channel,
                note,
            },
            NoteEvent::Choke {
                voice_id,
                channel,
                note,
                ..
            } => Event::Choke {
                voice_id,
                channel,
                note,
            },
            NoteEvent::MidiPitchBend { channel, value, .. } => Event::PitchBend { channel, value },
            NoteEvent::MidiChannelPressure {
                channel, pressure, ..
            } => Event::ChannelPressure { channel, pressure },
            NoteEvent::MidiCC {
                channel, cc, value, ..
            } => Event::ControlChange { channel, cc, value },
            NoteEvent::PolyTuning {
                voice_id,
                channel,
                note,
                tuning,
                ..
            } => Event::PolyTuning {
                voice_id,
                channel,
                note,
                tuning,
            },
            NoteEvent::PolyPressure {
                voice_id,
                channel,
                note,
                pressure,
                ..
            } => Event::PolyPressure {
                voice_id,
                channel,
                note,
                pressure,
            },
            NoteEvent::PolyVolume {
                voice_id,
                channel,
                note,
                gain,
                ..
            } => Event::PolyVolume {
                voice_id,
                channel,
                note,
                gain,
            },
            NoteEvent::PolyPan {
                voice_id,
                channel,
                note,
                pan,
                ..
            } => Event::PolyPan {
                voice_id,
                channel,
                note,
                pan,
            },
            NoteEvent::PolyBrightness {
                voice_id,
                channel,
                note,
                brightness,
                ..
            } => Event::PolyTimbre {
                voice_id,
                channel,
                note,
                timbre: brightness,
            },
            NoteEvent::PolyExpression {
                voice_id,
                channel,
                note,
                expression,
                ..
            } => Event::PolyExpression {
                voice_id,
                channel,
                note,
                expression,
            },
            _ => return,
        };
        self.sync_voice_controls(controls);
        let config = self.config(controls);
        if let Some(slot) = self.controller.handle(event, &config) {
            let rate = if self.locked { f64::from(controls.visual_rate()) } else { self.controller.latest_rate(&config).unwrap_or(440.0) };
            self.voices[slot].reset_voice(controls, rate);
            self.voice_envelopes[slot] = VoiceEnvelopes::default();
        }
    }

    pub fn frame(&mut self, left: f32, right: f32, controls: &Controls) -> [f32; 2] {
        self.frame_ultra(left, right, controls, EngineMod::default(), None)
    }

    pub fn frame_ultra(
        &mut self,
        left: f32,
        right: f32,
        controls: &Controls,
        modulation: EngineMod,
        output_routing: Option<VoiceOutputMod<'_>>,
    ) -> [f32; 2] {
        self.frame_prepared(
            left,
            right,
            controls,
            &EngineSettings::read(controls, None),
            modulation,
            output_routing,
        )
    }

    pub fn frame_prepared(
        &mut self,
        left: f32,
        right: f32,
        controls: &Controls,
        settings: &EngineSettings,
        modulation: EngineMod,
        output_routing: Option<VoiceOutputMod<'_>>,
    ) -> [f32; 2] {
        let dry = [left, right].map(|sample| if sample.is_finite() { sample } else { 0.0 });
        self.sync_voice_controls(controls);
        let mut config = self.config(controls);
        config.bend_range =
            (config.bend_range + f64::from(modulation.bend_offsets[0]) * 96.0).clamp(0.0, 96.0);
        config.mpe_bend_range =
            (config.mpe_bend_range + f64::from(modulation.bend_offsets[1]) * 96.0).clamp(0.0, 96.0);
        let count = self.controller.active_notes().max(1) as f32;
        self.normalization +=
            (count.sqrt().recip() - self.normalization).clamp(-self.step, self.step);
        let (wet, level) = settings.mix_controls();
        let max_level = blend_engines(0.35, 0.3, settings.engine_blend);
        let output_curve = output_routing.map(|routing| {
            let base = (level + routing.other_offset * max_level).clamp(0.0, max_level);
            let positive_depth = routing.depths.iter().map(|depth| depth.max(0.0)).sum::<f32>();
            let legacy_peak = base * (1.0 - positive_depth.min(1.0));
            let peak = (base + positive_depth * max_level).min(max_level);
            OutputCurve {
                routing,
                max_level,
                positive_depth,
                legacy_peak,
                envelope_peak: peak - legacy_peak,
            }
        });
        if self.shaped_output && output_curve.is_none() {
            self.voice_envelopes.fill(VoiceEnvelopes::default());
        }
        self.shaped_output = output_curve.is_some();
        self.output_modulated = modulation.offsets[6] != 0.0;
        // The wet/dry control applies after summing all voices. Envelope
        // routing for the generated voices applies their gain after rendering.
        let mut voice_modulation = modulation;
        voice_modulation.offsets[5] = 0.0;
        if let Some(curve) = output_curve {
            voice_modulation.offsets[6] = curve.routing.other_offset;
            voice_modulation.external_voice_amp = true;
        }
        let mut sum = [0.0; 2];
        for slot in 0..MAX_VOICES {
            let voice = if let Some(curve) = output_curve {
                let state = &mut self.voice_envelopes[slot];
                self.controller.next_voice_frame_shaped(slot, &config, |legacy, gated| {
                    curve.advance(state, self.sample_rate, legacy, gated)
                })
            } else {
                self.controller.next_voice_frame(slot, &config)
            };
            if let Some(voice) = voice {
                voice_modulation.stepped_pitch = voice.glissando;
                self.voices[slot].modulation = voice_modulation;
                let output = self.voices[slot].frame_prepared(
                    dry[0],
                    dry[1],
                    settings,
                    Some((
                        if self.locked { f64::from(controls.visual_rate()) } else { voice.rate },
                        voice.pressure,
                        voice.timbre,
                    )),
                );
                // Preserve the engine's stereo output at center, with equal-power pan.
                sum[0] += output[0] * voice.gain * (1.0 - voice.pan).sqrt();
                sum[1] += output[1] * voice.gain * (1.0 + voice.pan).sqrt();
            }
        }
        let wet = (wet + modulation.offsets[5]).clamp(0.0, 1.0);
        let level = if modulation.offsets[6] == 0.0 {
            level
        } else {
            (level + modulation.offsets[6] * max_level).clamp(0.0, max_level)
        };
        self.wet += (wet - self.wet) * self.smooth;
        self.level += (level - self.level) * self.smooth;
        self.bypass += ((if controls.bypass.value() { 1.0 } else { 0.0 }) - self.bypass)
            .clamp(-self.step, self.step);
        std::array::from_fn(|channel| {
            let processed = sum[channel] * self.normalization * self.wet
                + dry[channel] * (1.0 - self.wet) * self.level;
            let sample = processed * (1.0 - self.bypass) + dry[channel] * self.bypass;
            if sample.is_finite() {
                sample.clamp(-0.98, 0.98)
            } else {
                0.0
            }
        })
    }

    pub fn snapshot(&mut self) -> Option<Snapshot> {
        self.controller
            .latest_voice()
            .map(|slot| self.voices[slot].snapshot())
    }
    pub fn peek_snapshot(&self) -> Option<Snapshot> {
        self.controller
            .latest_voice()
            .map(|slot| self.voices[slot].peek_snapshot())
    }
    pub fn active_notes(&self) -> usize {
        self.controller.active_notes()
    }
    pub fn effective_feedback(&self, mode: SynthesisMode) -> Option<f32> {
        self.controller.latest_voice()
            .and_then(|slot| self.voices[slot].modulated_feedback(mode))
    }

    pub fn effective_output_level(&self) -> Option<f32> {
        if self.shaped_output {
            Some(
                self.controller.latest_voice()
                    .map(|slot| self.voice_envelopes[slot].output_level)
                    .unwrap_or(0.0),
            )
        } else {
            self.output_modulated.then(|| {
                self.controller.latest_voice()
                    .map(|slot| self.voices[slot].output_level())
                    .unwrap_or(self.level)
            })
        }
    }
    pub fn latest_rate(&self, controls: &Controls) -> Option<f32> {
        self.latest_rate_with_scale(controls, controls.pitch_scale())
    }

    pub(crate) fn latest_rate_with_scale(&self, controls: &Controls, scale: f64) -> Option<f32> {
        self.controller
            .latest_rate(&self.config(controls))
            .map(|rate| controls.pitched_rate_with_scale(rate as f32, self.sample_rate, scale))
    }
    pub fn keyboard_range(&self, controls: &Controls) -> (u8, u8) {
        self.controller.keyboard_range(&self.config(controls))
    }
}

fn mix_controls(controls: &Controls) -> (f32, f32) {
    EngineSettings::read(controls, None).mix_controls()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls(mode: SynthesisMode) -> Controls {
        Controls {
            mode: EnumParam::new("Engine", mode),
            wet: FloatParam::new("Wet", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 }),
            gain: FloatParam::new(
                "Gain",
                0.2,
                FloatRange::Linear {
                    min: 0.0,
                    max: 0.35,
                },
            ),
            ..Controls::default()
        }
    }
    fn note(channel: u8, note: u8) -> NoteEvent<()> {
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel,
            note,
            velocity: 0.8,
        }
    }

    fn release(note: u8) -> NoteEvent<()> {
        NoteEvent::NoteOff {
            timing: 0,
            voice_id: None,
            channel: 0,
            note,
            velocity: 0.0,
        }
    }

    fn pedal(down: bool) -> NoteEvent<()> {
        NoteEvent::MidiCC {
            timing: 0,
            channel: 0,
            cc: 64,
            value: f32::from(down),
        }
    }

    #[test]
    fn positive_envelope_opens_zero_output_and_releases_beyond_legacy_gate() {
        let sample_rate = 8000.0;
        let envelopes = [EnvelopeConfig {
            attack: 0.05,
            decay: 0.05,
            sustain: 0.5,
            release: 0.30,
        }; 4];
        for (mode, maximum) in [(SynthesisMode::Original, 0.35), (SynthesisMode::Su3, 0.30)] {
            let mut controls = controls(mode);
            controls.gain = FloatParam::new(
                "Gain", 0.0, FloatRange::Linear { min: 0.0, max: 0.35 },
            );
            controls.su3_level = FloatParam::new(
                "Level", 0.0, FloatRange::Linear { min: 0.0, max: 0.30 },
            );
            for locked in [false, true] {
                for depth in [0.25, 1.0] {
                    let routing = Some(VoiceOutputMod {
                        envelopes: &envelopes,
                        depths: [depth, 0.0, 0.0, 0.0],
                        other_offset: 0.0,
                    });
                    let peak = maximum * depth;
                    let mut midi = MidiEngine::new(sample_rate, &controls);
                    midi.locked = locked;
                    let frame = |midi: &mut MidiEngine| {
                        midi.frame_ultra(0.0, 0.0, &controls, EngineMod::default(), routing)
                    };
                    assert_eq!(frame(&mut midi), [0.0; 2]);
                    midi.handle(note(0, 60), &controls);
                    frame(&mut midi);
                    let first = midi.effective_output_level().unwrap();
                    assert!((first - peak / 400.0).abs() < 0.000001, "{mode:?} {locked}");
                    for _ in 1..1000 {
                        frame(&mut midi);
                    }
                    assert!((midi.effective_output_level().unwrap() - peak * 0.5).abs() < 0.00001);
                    midi.handle(release(60), &controls);
                    let mut tail_energy = 0.0;
                    for i in 0..800 {
                        let output = frame(&mut midi);
                        if i > 300 {
                            tail_energy += output[0].abs() + output[1].abs();
                        }
                    }
                    assert!(tail_energy > 0.01, "{mode:?} {locked} output fell silent after NoteOff");
                    assert!((midi.effective_output_level().unwrap() - peak / 3.0).abs() < 0.0001);
                    assert_eq!(midi.active_notes(), 1);
                    for _ in 0..1650 {
                        frame(&mut midi);
                    }
                    assert_eq!(frame(&mut midi), [0.0; 2]);
                    assert_eq!(midi.effective_output_level(), Some(0.0));
                    assert_eq!(midi.active_notes(), 0);
                }
            }
        }
    }

    #[test]
    fn output_envelopes_follow_voice_sustain_choke_and_stealing() {
        let mut controls = controls(SynthesisMode::Original);
        controls.voice_limit = IntParam::new("Voices", 2, IntRange::Linear { min: 1, max: 16 });
        let envelopes = [EnvelopeConfig {
            attack: 0.025,
            decay: 0.025,
            sustain: 1.0,
            release: 0.25,
        }; 4];
        let routing = Some(VoiceOutputMod {
            envelopes: &envelopes,
            depths: [1.0, 0.0, 0.0, 0.0],
            other_offset: 0.0,
        });
        let mut midi = MidiEngine::new(8000.0, &controls);
        let frame = |midi: &mut MidiEngine| {
            midi.frame_ultra(0.0, 0.0, &controls, EngineMod::default(), routing)
        };
        midi.handle(note(0, 60), &controls);
        let first_slot = midi.controller.latest_voice().unwrap();
        for _ in 0..450 {
            frame(&mut midi);
        }
        midi.handle(pedal(true), &controls);
        midi.handle(release(60), &controls);
        for _ in 0..850 {
            frame(&mut midi);
        }
        assert_eq!(midi.effective_output_level(), Some(0.35));
        midi.handle(pedal(false), &controls);
        midi.handle(note(0, 64), &controls);
        let second_slot = midi.controller.latest_voice().unwrap();
        frame(&mut midi);
        assert_eq!(midi.active_notes(), 2);
        assert!(midi.voice_envelopes[first_slot].output_level > 0.34);
        assert!(midi.voice_envelopes[second_slot].output_level < 0.002);
        for _ in 0..450 {
            frame(&mut midi);
        }
        midi.handle(note(0, 67), &controls);
        assert_eq!(midi.controller.latest_voice(), Some(first_slot));
        frame(&mut midi);
        assert!(midi.voice_envelopes[first_slot].output_level < 0.002);
        assert_eq!(midi.voice_envelopes[second_slot].output_level, 0.35);
        midi.handle(NoteEvent::Choke {
            timing: 0, voice_id: None, channel: 0, note: 67,
        }, &controls);
        assert_eq!(midi.active_notes(), 1);
        assert_eq!(midi.effective_output_level(), Some(0.35));
    }

    #[test]
    fn negative_output_depth_ducks_without_extending_the_legacy_gate() {
        let controls = controls(SynthesisMode::Original);
        let envelopes = [EnvelopeConfig {
            attack: 0.001,
            decay: 0.01,
            sustain: 0.5,
            release: 0.25,
        }; 4];
        let routing = Some(VoiceOutputMod {
            envelopes: &envelopes,
            depths: [-0.25, 0.0, 0.0, 0.0],
            other_offset: 0.0,
        });
        let mut midi = MidiEngine::new(8000.0, &controls);
        let frame = |midi: &mut MidiEngine| {
            midi.frame_ultra(0.0, 0.0, &controls, EngineMod::default(), routing)
        };
        midi.handle(note(0, 60), &controls);
        for _ in 0..150 {
            frame(&mut midi);
        }
        let expected = 0.2 - 0.35 * 0.25 * 0.5;
        assert!((midi.effective_output_level().unwrap() - expected).abs() < 0.00001);
        midi.handle(release(60), &controls);
        for _ in 0..256 {
            frame(&mut midi);
        }
        assert_eq!(midi.active_notes(), 0);
        assert_eq!(frame(&mut midi), [0.0; 2]);
    }

    #[test]
    fn gated_output_starts_only_on_valid_notes_and_releases_to_silence() {
        for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
            let controls = controls(mode);
            let mut midi = MidiEngine::new(48000.0, &controls);
            assert_eq!(midi.frame(0.0, 0.0, &controls), [0.0, 0.0]);
            midi.handle(note(0, 127), &controls);
            assert_eq!(midi.active_notes(), 0);
            midi.handle(note(0, 60), &controls);
            let mut energy = 0.0;
            for _ in 0..8000 {
                let out = midi.frame(0.0, 0.0, &controls);
                assert!(out
                    .iter()
                    .all(|sample| sample.is_finite() && sample.abs() <= 0.98));
                energy += out[0].abs() + out[1].abs();
            }
            assert!(energy > 0.01);
            midi.handle(
                NoteEvent::NoteOff {
                    timing: 0,
                    voice_id: None,
                    channel: 0,
                    note: 60,
                    velocity: 0.0,
                },
                &controls,
            );
            for _ in 0..1500 {
                midi.frame(0.0, 0.0, &controls);
            }
            assert_eq!(midi.active_notes(), 0);
            assert_eq!(midi.frame(0.0, 0.0, &controls), [0.0, 0.0]);
        }
    }

    #[test]
    fn glissando_time_reaches_the_midi_rate_readout_in_both_engines() {
        for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
            for voices in [1, 8] {
                let mut controls = controls(mode);
                controls.voice_limit = IntParam::new(
                    "Voices", voices, IntRange::Linear { min: 1, max: 16 },
                );
                controls.glissando_ms = FloatParam::new(
                    "Glissando", 80.0, FloatRange::Linear { min: 0.0, max: 2000.0 },
                );
                let mut midi = MidiEngine::new(8000.0, &controls);
                midi.handle(note(0, 69), &controls);
                midi.frame(0.0, 0.0, &controls);
                assert_eq!(midi.latest_rate(&controls), Some(440.0));

                midi.handle(note(0, 81), &controls);
                for i in 0..=720 {
                    let samples = midi.frame(0.0, 0.0, &controls);
                    assert!(samples.iter().all(|v| v.is_finite()));
                    match i {
                        0 => assert_eq!(midi.latest_rate(&controls), Some(440.0)),
                        200 => {
                            let stepped = 440.0 * 2.0_f32.powf(3.0 / 12.0);
                            assert!((midi.latest_rate(&controls).unwrap() - stepped).abs() < 0.001);
                        }
                        720 => assert_eq!(midi.latest_rate(&controls), Some(880.0)),
                        _ => (),
                    }
                }
                assert_eq!(midi.active_notes(), voices.min(2) as usize);
            }
        }
    }

    #[test]
    fn dry_signal_is_mixed_once_even_with_multiple_voices() {
        let controls = Controls {
            wet: FloatParam::new("Wet", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 }),
            gain: FloatParam::new(
                "Gain",
                0.2,
                FloatRange::Linear {
                    min: 0.0,
                    max: 0.35,
                },
            ),
            ..Controls::default()
        };
        let mut midi = MidiEngine::new(48000.0, &controls);
        for key in 48..64 {
            midi.handle(note(0, key), &controls);
        }
        for _ in 0..1000 {
            let output = midi.frame(0.5, -0.25, &controls);
            assert!((output[0] - 0.1).abs() < 1e-6);
            assert!((output[1] + 0.05).abs() < 1e-6);
        }
    }
}
