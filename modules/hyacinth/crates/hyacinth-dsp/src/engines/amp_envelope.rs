//! Shared ADSR shape and native per-note output envelope.
use super::Engine;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvelopeConfig {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceAmpConfig {
    pub engine: Engine,
    /// A native output knob uses per-note gain. None keeps the native voice
    /// alive while an envelope downstream (the rack mixer/master) releases.
    /// The downstream envelope must be applied only once, after the mix.
    pub parameter: Option<usize>,
    pub envelopes: [EnvelopeConfig; 4],
    pub depths: [f32; 4],
}

pub(super) struct VoiceAmp {
    pub config: VoiceAmpConfig,
    pub held: bool,
    pub gain: f64,
    pub pre_duck_gain: f64,
    was_held: bool,
    last_held_gain: f64,
    release_frames_left: f64,
    envelopes: [Envelope; 4],
}

impl VoiceAmp {
    pub fn new(config: VoiceAmpConfig, held: bool) -> Self {
        Self {
            config,
            held,
            gain: 0.0,
            pre_duck_gain: 0.0,
            was_held: false,
            last_held_gain: 0.0,
            release_frames_left: 0.0,
            envelopes: [Envelope::default(); 4],
        }
    }

    pub fn frame(&mut self, legacy_gain: f64, sample_rate: f64) -> f64 {
        let trigger = self.held && !self.was_held;
        let release = !self.held && self.was_held;
        self.was_held = self.held;
        if trigger {
            self.release_frames_left = 0.0;
        } else if release {
            self.release_frames_left = self.config.envelopes.iter().zip(self.config.depths)
                .filter(|(_, depth)| *depth > 0.0)
                .map(|(envelope, _)| f64::from(envelope.release) * sample_rate)
                .fold(0.0, f64::max);
        }
        let mut positive_depth = 0.0_f64;
        let mut positive_signal = 0.0_f64;
        let mut ducking = 0.0_f64;
        for ((envelope, config), amount) in self
            .envelopes
            .iter_mut()
            .zip(self.config.envelopes)
            .zip(self.config.depths)
        {
            let value = f64::from(envelope.frame(config, sample_rate as f32, trigger, release));
            let amount = f64::from(amount);
            positive_depth += amount.max(0.0);
            positive_signal += amount.max(0.0) * value;
            ducking += (-amount).max(0.0) * value;
        }
        // A single route at 100% has the native knob gain at the ADSR peak.
        // Partial depth retains the unshaped voice underneath that envelope.
        self.pre_duck_gain = (1.0 - positive_depth.min(1.0)) * legacy_gain
            + positive_signal / positive_depth.max(1.0);
        self.gain = if self.config.parameter.is_none() {
            if self.held {
                self.last_held_gain = legacy_gain;
                legacy_gain
            } else if self.pre_duck_gain > 0.0 {
                // Partial-depth mixer routes retain an unshaped baseline.
                // Fade that baseline over the final 5 ms instead of abruptly
                // deleting its native voice at the end of the held tail.
                self.last_held_gain * (self.release_frames_left / (sample_rate * 0.005)).clamp(0.0, 1.0)
            } else {
                0.0
            }
        } else {
            self.pre_duck_gain * (1.0 - ducking.min(1.0))
        };
        if !self.held {
            self.release_frames_left = (self.release_frames_left - 1.0).max(0.0);
        }
        self.gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_downstream_envelope_does_not_cut_its_baseline_in_one_sample() {
        let mut voice = VoiceAmp::new(VoiceAmpConfig {
            engine: Engine::Learning,
            parameter: None,
            envelopes: [EnvelopeConfig { attack: 0., decay: 0., sustain: 1., release: 0.1 }; 4],
            depths: [0.25, 0., 0., 0.],
        }, true);
        assert_eq!(voice.frame(1., 1000.), 1.);
        voice.held = false;
        let mut previous = 1.;
        for _ in 0..102 {
            let output = voice.frame(0., 1000.);
            assert!(previous - output < 0.201, "abrupt gate: {previous} -> {output}");
            previous = output;
        }
        assert_eq!(previous, 0.);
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
pub struct Envelope {
    stage: Stage,
    value: f32,
    release_start: f32,
}

impl Envelope {
    pub fn frame(
        &mut self,
        config: EnvelopeConfig,
        sample_rate: f32,
        trigger: bool,
        release: bool,
    ) -> f32 {
        if trigger {
            self.stage = Stage::Attack;
        } else if release && !matches!(self.stage, Stage::Idle | Stage::Release) {
            self.release_start = self.value;
            self.stage = Stage::Release;
        }
        // As in Color Distortion Ultra, zero-time stages can advance together
        // and retriggering continues from the running amplitude.
        for _ in 0..4 {
            match self.stage {
                Stage::Idle => {
                    self.value = 0.0;
                    break;
                }
                Stage::Attack => {
                    self.value = if config.attack == 0.0 {
                        1.0
                    } else {
                        (self.value + 1.0 / (sample_rate * config.attack)).min(1.0)
                    };
                    if self.value == 1.0 {
                        self.stage = Stage::Decay;
                    }
                    if config.attack > 0.0 {
                        break;
                    }
                }
                Stage::Decay => {
                    self.value = if config.decay == 0.0 {
                        config.sustain
                    } else {
                        (self.value - (1.0 - config.sustain) / (sample_rate * config.decay))
                            .max(config.sustain)
                    };
                    if self.value <= config.sustain {
                        self.stage = Stage::Sustain;
                    }
                    if config.decay > 0.0 {
                        break;
                    }
                }
                Stage::Sustain => {
                    self.value = config.sustain;
                    break;
                }
                Stage::Release => {
                    self.value = if config.release == 0.0 {
                        0.0
                    } else {
                        (self.value - self.release_start / (sample_rate * config.release)).max(0.0)
                    };
                    if self.value == 0.0 {
                        self.stage = Stage::Idle;
                    }
                    break;
                }
            }
        }
        self.value
    }
}
