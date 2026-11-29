use crate::{transformer::Transformer, true_peak::TruePeakLimiter};
use mirror_rack_modulation::{
    Offsets, Signals, ACTIVITY, INPUT_AMPLITUDE, OUTPUT_AUDIO, SOURCE_COUNT,
};
use nih_plug::prelude::*;
use realtape_dsp::Processor;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc,
};

#[derive(Clone, Copy, Eq, PartialEq, Enum)]
pub enum Saturation {
    #[id = "tape"]
    Tape,
    #[id = "transformer"]
    Transformer,
    #[id = "clean"]
    Clean,
}

#[derive(Params)]
pub struct RealSummerControls {
    #[id = "mode"]
    pub mode: EnumParam<Saturation>,
    #[id = "input"]
    pub input_trim: FloatParam,
    #[id = "output"]
    pub output_trim: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "speed"]
    pub speed: IntParam,
    #[id = "bias"]
    pub bias: FloatParam,
    #[id = "mat"]
    pub quality: BoolParam,
    #[id = "temp"]
    pub temperature: FloatParam,
    #[id = "color"]
    pub color: FloatParam,
    #[id = "auto"]
    pub auto_gain: BoolParam,
    #[id = "delta"]
    pub delta: BoolParam,
    #[id = "link"]
    pub link_trims: BoolParam,
    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "xdrive"]
    pub transformer_drive: FloatParam,
    #[id = "xtone"]
    pub transformer_tone: FloatParam,
    #[id = "limit"]
    pub limiter: BoolParam,
    #[id = "ceil"]
    pub ceiling: FloatParam,
    #[id = "rel"]
    pub release: FloatParam,
}

impl Default for RealSummerControls {
    fn default() -> Self {
        Self {
            mode: EnumParam::new("Saturation", Saturation::Tape),
            input_trim: knob("Input Trim", 0.0, -10.0, 10.0, " dB"),
            output_trim: knob("Output Trim", 0.0, -10.0, 10.0, " dB"),
            mix: knob("Mix", 100.0, 0.0, 100.0, "%"),
            drive: knob("Tape Drive", 35.0, 0.0, 100.0, "%"),
            speed: IntParam::new("Tape Speed", 3, IntRange::Linear { min: 0, max: 4 })
                .with_value_to_string(Arc::new(|index| {
                    ["3.75 ips", "7.5 ips", "15 ips", "30 ips", "60 ips"][index as usize].to_owned()
                })),
            bias: knob("Bias", 1.0, 0.5, 1.42, ""),
            quality: BoolParam::new("Refined Material", false),
            temperature: knob("Temperature", 293.15, 0.0, 400.0, " K"),
            color: knob("Tape Color", 35.0, 0.0, 100.0, "%"),
            auto_gain: BoolParam::new("Tape Auto Gain", true),
            delta: BoolParam::new("Tape Delta", false),
            link_trims: BoolParam::new("Link Trims", false),
            bypass: BoolParam::new("Bypass Real Summer", false),
            transformer_drive: knob("Transformer Drive", 12.0, 0.0, 30.0, " dB"),
            transformer_tone: knob("Transformer Tone", 50.0, 0.0, 100.0, "%"),
            limiter: BoolParam::new("True-Peak Limiter", false),
            ceiling: knob("Ceiling", -1.0, -18.0, 0.0, " dBTP"),
            release: knob("Release", 80.0, 10.0, 500.0, " ms"),
        }
    }
}

impl RealSummerControls {
    // Stable rack destination IDs. Never use the GUI order or a parameter address
    // in saved cross-module routes.
    fn rack_parameter(&self, id: u32) -> Option<&FloatParam> {
        Some(match id {
            1 => &self.input_trim,
            2 => &self.output_trim,
            3 => &self.mix,
            4 => &self.drive,
            5 => &self.bias,
            6 => &self.temperature,
            7 => &self.color,
            8 => &self.transformer_drive,
            9 => &self.transformer_tone,
            10 => &self.ceiling,
            11 => &self.release,
            _ => return None,
        })
    }

    pub fn rack_targets(&self) -> Vec<(u32, String)> {
        (1..=11)
            .map(|id| (id, self.rack_parameter(id).unwrap().name().to_owned()))
            .collect()
    }

    pub fn rack_target(&self, parameter: &FloatParam) -> Option<u32> {
        (1..=11).find(|id| std::ptr::eq(self.rack_parameter(*id).unwrap(), parameter))
    }
}

fn knob(name: &str, default: f32, min: f32, max: f32, unit: &'static str) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_unit(unit)
        .with_smoother(SmoothingStyle::Linear(10.0))
        .with_value_to_string(formatters::v2s_f32_rounded(2))
}

pub struct RealSummerMeters {
    gain_reduction_bits: AtomicU32,
    mean_square_bits: [AtomicU32; 2],
    has_tape: AtomicBool,
    rack: [AtomicU32; SOURCE_COUNT],
}

impl Default for RealSummerMeters {
    fn default() -> Self {
        Self {
            gain_reduction_bits: AtomicU32::new(0),
            mean_square_bits: Default::default(),
            has_tape: AtomicBool::new(true),
            rack: [(); SOURCE_COUNT].map(|()| AtomicU32::new(0)),
        }
    }
}

impl RealSummerMeters {
    pub fn rack_signals(&self) -> Signals {
        self.rack
            .each_ref()
            .map(|v| f32::from_bits(v.load(Ordering::Relaxed)))
    }
    pub fn gain_reduction_db(&self) -> f32 {
        f32::from_bits(self.gain_reduction_bits.load(Ordering::Relaxed))
    }

    pub fn tape_supported(&self) -> bool {
        self.has_tape.load(Ordering::Relaxed)
    }

    pub fn rms_levels_db(&self) -> [f32; 2] {
        self.mean_square_bits.each_ref().map(|level| {
            let mean_square = f32::from_bits(level.load(Ordering::Relaxed));
            10.0 * mean_square.max(1e-9).log10()
        })
    }
}

/// A unity-gain delay for aligning bypass and alternate saturation paths.
pub(crate) struct StereoDelay {
    frames: Box<[[f32; 2]]>,
    index: usize,
}

impl StereoDelay {
    pub(crate) fn new(samples: usize) -> Self {
        Self {
            frames: vec![[0.; 2]; samples].into_boxed_slice(),
            index: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.frames.fill([0.; 2]);
        self.index = 0;
    }

    pub(crate) fn frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.frame_at(input, self.frames.len())
    }

    pub(crate) fn frame_at(&mut self, input: [f32; 2], delay: usize) -> [f32; 2] {
        if self.frames.is_empty() {
            return input;
        }
        debug_assert!(delay <= self.frames.len());
        let output = if delay == 0 {
            input
        } else {
            let read = (self.index + self.frames.len() - delay) % self.frames.len();
            self.frames[read]
        };
        self.frames[self.index] = input;
        self.index += 1;
        if self.index == self.frames.len() {
            self.index = 0;
        }
        output
    }
}

pub struct RealSummerAudio {
    controls: Arc<RealSummerControls>,
    meters: Arc<RealSummerMeters>,
    tape: Option<Processor>,
    tape_pad: StereoDelay,
    transformer: Transformer,
    transformer_pad: StereoDelay,
    saturation_dry: StereoDelay,
    limiter: TruePeakLimiter,
    bypass: StereoDelay,
    latency: usize,
    tail: u32,
    transition: f32,
    mode: Saturation,
    tape_weight: f32,
    transformer_weight: f32,
    bypass_weight: f32,
    meter_decay: f32,
    vu_decay: f32,
    signal_energy: [f32; 2],
    samples: usize,
    rack: Signals,
    tape_modulated: [bool; 7],
    tape_modulation_cache: [f64; 7],
}

impl RealSummerAudio {
    pub fn new(
        controls: Arc<RealSummerControls>,
        meters: Arc<RealSummerMeters>,
        sample_rate: f32,
    ) -> Self {
        let tape = Processor::new(sample_rate.into()).ok();
        let has_tape = tape.is_some();
        let tape_delay = tape.as_ref().map_or(0, Processor::latency);
        let transformer = Transformer::new(sample_rate);
        let transformer_delay = transformer.latency();
        let saturation_delay = tape_delay.max(transformer_delay);
        let limiter = TruePeakLimiter::new(sample_rate);
        let latency = saturation_delay + limiter.latency();
        let tail = tape
            .as_ref()
            .map_or(latency, |tape| tape.tail_samples() + (latency - tape_delay))
            as u32;
        meters.has_tape.store(has_tape, Ordering::Relaxed);
        let mode = selected_mode(&controls, has_tape);
        let bypass_weight = bool_float(controls.bypass.value());
        let mut audio = Self {
            controls,
            meters,
            tape,
            tape_pad: StereoDelay::new(saturation_delay - tape_delay),
            transformer,
            transformer_pad: StereoDelay::new(saturation_delay - transformer_delay),
            saturation_dry: StereoDelay::new(saturation_delay),
            limiter,
            bypass: StereoDelay::new(latency),
            latency,
            tail,
            transition: 1.0 - (-1.0 / (sample_rate * 0.008)).exp(),
            mode,
            tape_weight: bool_float(mode == Saturation::Tape),
            transformer_weight: bool_float(mode == Saturation::Transformer),
            bypass_weight,
            meter_decay: (-1.0 / (sample_rate * 0.35)).exp(),
            vu_decay: (-1.0 / (sample_rate * 0.15)).exp(),
            signal_energy: [0.0; 2],
            samples: 0,
            rack: [0.; SOURCE_COUNT],
            tape_modulated: [false; 7],
            tape_modulation_cache: [f64::NAN; 7],
        };
        audio.begin_block();
        audio.reset();
        audio
    }

    pub fn latency(&self) -> usize {
        self.latency
    }

    pub fn tail_samples(&self) -> u32 {
        self.tail
    }

    pub fn reset(&mut self) {
        if let Some(tape) = &mut self.tape {
            tape.activate();
        }
        self.mode = selected_mode(&self.controls, self.tape.is_some());
        self.tape_weight = bool_float(self.mode == Saturation::Tape);
        self.transformer_weight = bool_float(self.mode == Saturation::Transformer);
        self.bypass_weight = bool_float(self.controls.bypass.value());
        self.tape_pad.reset();
        self.transformer.reset();
        self.transformer_pad.reset();
        self.saturation_dry.reset();
        self.limiter.reset();
        self.bypass.reset();
        self.samples = 0;
        self.signal_energy = [0.0; 2];
        self.rack = [0.; SOURCE_COUNT];
        // Keep the active-mask until the next frame can restore base values.
        self.tape_modulation_cache = [f64::NAN; 7];
        for level in &self.meters.mean_square_bits {
            level.store(0, Ordering::Relaxed);
        }
        self.meters.gain_reduction_bits.store(0, Ordering::Relaxed);
        for value in &self.meters.rack {
            value.store(0, Ordering::Relaxed);
        }
    }

    pub fn begin_block(&mut self) {
        // The normal block update restores the tape's base parameters.
        self.tape_modulation_cache.fill(f64::NAN);
        let c = &self.controls;
        let new_mode = selected_mode(c, self.tape.is_some());
        if let Some(tape) = &mut self.tape {
            let boolean = |value: bool| f64::from(u8::from(value));
            let values = [
                f64::from(c.input_trim.value()),
                f64::from(c.output_trim.value()),
                f64::from(c.drive.value()),
                f64::from(c.speed.value()),
                f64::from(c.bias.value()),
                boolean(c.quality.value()),
                f64::from(c.temperature.value()),
                f64::from(c.mix.value()),
                boolean(c.auto_gain.value()),
                f64::from(c.color.value()),
                0.0, // The enclosing module owns gain-matched bypass.
                boolean(c.delta.value()),
            ];
            let normalized: [(u32, f64); 12] = std::array::from_fn(|index| {
                let id = index as u32;
                (id, realtape_dsp::normalize(id, values[index]))
            });
            tape.set_parameters(&normalized);
            if new_mode == Saturation::Tape && self.tape_weight == 0.0 {
                tape.activate();
                self.tape_pad.reset();
            }
        }
        self.mode = new_mode;
    }

    pub fn rack_signals(&self) -> Signals {
        self.rack
    }

    pub fn frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.frame_with_modulation(input, &Offsets::default())
    }

    pub fn frame_with_modulation(&mut self, input: [f32; 2], offsets: &Offsets) -> [f32; 2] {
        // Tape owns its own smoothing. Only touch it for an active rack route or
        // to restore a previously routed destination; the no-route path is exact.
        if let Some(tape) = &mut self.tape {
            for (index, (target, tape_id)) in
                [(1, 0), (2, 1), (3, 7), (4, 2), (5, 4), (6, 6), (7, 9)]
                    .into_iter()
                    .enumerate()
            {
                let amount = offsets.get(target);
                let active = amount != 0.;
                if active || self.tape_modulated[index] {
                    let parameter = self.controls.rack_parameter(target).unwrap();
                    let value =
                        (parameter.unmodulated_normalized_value() + amount).clamp(0., 1.) as f64;
                    if value != self.tape_modulation_cache[index] {
                        tape.set_parameter(tape_id, value);
                        self.tape_modulation_cache[index] = value;
                    }
                }
                self.tape_modulated[index] = active;
            }
        }
        let c = &self.controls;
        let effective = |id, base: f32| {
            let offset = offsets.get(id);
            if offset == 0. {
                base
            } else {
                let p = c.rack_parameter(id).unwrap();
                p.preview_plain((p.preview_normalized(base) + offset).clamp(0., 1.))
            }
        };
        let dry = self.saturation_dry.frame(input);
        let bypass = self.bypass.frame(input);
        let input_gain = util::db_to_gain(effective(1, c.input_trim.smoothed.next()));
        let output_gain = util::db_to_gain(effective(2, c.output_trim.smoothed.next()));
        let mix = effective(3, c.mix.smoothed.next()) * 0.01;
        let drive = effective(8, c.transformer_drive.smoothed.next());
        let tone = effective(9, c.transformer_tone.smoothed.next()) * 0.01;
        let wet = self.transformer_pad.frame(self.transformer.frame(
            input.map(|x| x * input_gain),
            drive,
            tone,
        ));
        let clean = dry.map(|x| (x * input_gain) * output_gain);

        follow(
            &mut self.tape_weight,
            self.mode == Saturation::Tape,
            self.transition,
        );
        follow(
            &mut self.transformer_weight,
            self.mode == Saturation::Transformer,
            self.transition,
        );
        follow(&mut self.bypass_weight, c.bypass.value(), self.transition);
        let tape = if self.tape_weight > 0.0 {
            self.tape.as_mut().map_or(clean, |tape| {
                let (wet, _) = tape.process_frame(input.map(f64::from), 2);
                self.tape_pad.frame(wet.map(|x| x as f32))
            })
        } else {
            clean
        };
        let saturated = std::array::from_fn(|index| {
            let transformer = mix * (wet[index] * output_gain - clean[index]);
            clean[index]
                + self.tape_weight * (tape[index] - clean[index])
                + self.transformer_weight * transformer
        });
        let limited = self.limiter.frame(
            saturated,
            c.limiter.value() && self.bypass_weight < 1.0,
            effective(10, c.ceiling.value()),
            effective(11, c.release.value()),
        );
        self.samples += 1;
        let output = if self.bypass_weight == 1.0 {
            bypass
        } else {
            std::array::from_fn(|index| {
                limited[index] + self.bypass_weight * (bypass[index] - limited[index])
            })
        };
        for (energy, frame) in self.signal_energy.iter_mut().zip([input, output]) {
            *energy += (frame[0] * frame[0] + frame[1] * frame[1]) * 0.5;
        }
        self.rack[OUTPUT_AUDIO] = ((output[0] + output[1]) * 0.5).clamp(-1., 1.);
        let amplitude = input[0].abs().max(input[1].abs()).min(1.);
        let previous = self.rack[INPUT_AMPLITUDE];
        self.rack[INPUT_AMPLITUDE] = amplitude.max(previous * 0.999);
        self.rack[ACTIVITY] = (self.limiter.gain_reduction_db() / 24.).clamp(0., 1.);
        output
    }

    pub fn end_block(&mut self) {
        for (target, value) in self.meters.rack.iter().zip(self.rack) {
            target.store(value.to_bits(), Ordering::Relaxed);
        }
        let previous = self.meters.gain_reduction_db();
        let reduction = if self.controls.limiter.value() && !self.controls.bypass.value() {
            self.limiter
                .gain_reduction_db()
                .max(previous * self.meter_decay.powf(self.samples as f32))
        } else {
            0.0
        };
        self.meters
            .gain_reduction_bits
            .store(reduction.to_bits(), Ordering::Relaxed);
        if self.samples > 0 {
            let decay = self.vu_decay.powf(self.samples as f32);
            for (level, energy) in self.meters.mean_square_bits.iter().zip(self.signal_energy) {
                let previous = f32::from_bits(level.load(Ordering::Relaxed));
                let mean = energy / self.samples as f32;
                let value = if mean.is_finite() {
                    previous * decay + mean * (1.0 - decay)
                } else {
                    previous * decay
                };
                level.store(value.to_bits(), Ordering::Relaxed);
            }
        }
        self.signal_energy = [0.0; 2];
        self.samples = 0;
    }
}

fn selected_mode(controls: &RealSummerControls, has_tape: bool) -> Saturation {
    match controls.mode.value() {
        Saturation::Tape if !has_tape => Saturation::Clean,
        mode => mode,
    }
}

fn bool_float(value: bool) -> f32 {
    f32::from(u8::from(value))
}

fn follow(value: &mut f32, enabled: bool, coefficient: f32) {
    let target = bool_float(enabled);
    *value += (target - *value) * coefficient;
    if (target - *value).abs() < 0.0001 {
        *value = target;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(index: usize) -> [f32; 2] {
        [
            (index as f32 * 0.143).sin() * 0.3,
            (index as f32 * 0.182).sin() * 0.4,
        ]
    }

    #[test]
    fn rack_modulation_changes_audio_without_editing_controls_and_restores_tape_parameters() {
        let controls = Arc::<RealSummerControls>::default();
        let reference_controls = Arc::<RealSummerControls>::default();
        let mut audio = RealSummerAudio::new(controls.clone(), Arc::default(), 48_000.);
        let mut reference = RealSummerAudio::new(reference_controls, Arc::default(), 48_000.);
        let initial = controls.input_trim.unmodulated_plain_value();
        let mut offsets = Offsets::default();
        offsets.add(1, 0.4);
        let mut difference = 0.0_f64;
        for index in 0..4096 {
            if index % 64 == 0 {
                audio.begin_block();
                reference.begin_block();
            }
            let changed = audio.frame_with_modulation(sample(index), &offsets);
            let original = reference.frame(sample(index));
            assert!(changed.into_iter().all(f32::is_finite));
            difference += (changed[0] - original[0]).abs() as f64;
        }
        assert!(difference > 0.01, "input modulation is inaudible");
        assert_eq!(controls.input_trim.unmodulated_plain_value(), initial);
        assert!((audio.tape.as_ref().unwrap().plain_parameter(0).unwrap() - 8.).abs() < 0.000002);
        audio.frame_with_modulation([0.; 2], &Offsets::default());
        assert_eq!(audio.tape.as_ref().unwrap().plain_parameter(0), Some(0.));
        assert!(audio.rack_signals()[INPUT_AMPLITUDE] > 0.);
    }

    #[test]
    fn empty_rack_modulation_is_sample_identical_in_every_saturation_mode() {
        for mode in [Saturation::Tape, Saturation::Transformer, Saturation::Clean] {
            let make = || {
                let controls = Arc::<RealSummerControls>::default();
                unsafe {
                    controls
                        .mode
                        .as_ptr()
                        .set_normalized_value(controls.mode.preview_normalized(mode));
                }
                RealSummerAudio::new(controls, Arc::default(), 48_000.)
            };
            let mut plain = make();
            let mut routed = make();
            for index in 0..1536 {
                if index % 64 == 0 {
                    plain.begin_block();
                    routed.begin_block();
                }
                assert_eq!(
                    plain.frame(sample(index)),
                    routed.frame_with_modulation(sample(index), &Offsets::default())
                );
            }
        }
    }

    #[test]
    fn tape_mode_keeps_the_original_dsp_with_the_added_output_delay() {
        let controls = Arc::<RealSummerControls>::default();
        let mut summer = RealSummerAudio::new(controls, Arc::default(), 48_000.0);
        let mut tape = Processor::new(48_000.0).unwrap();
        let extra_delay = summer.latency() - tape.latency();
        let mut delay = StereoDelay::new(extra_delay);
        for index in 0..1024 {
            let frame = sample(index);
            let expected = delay.frame(
                tape.process_frame(frame.map(f64::from), 2)
                    .0
                    .map(|x| x as f32),
            );
            let actual = summer.frame(frame);
            for (a, b) in actual.into_iter().zip(expected) {
                assert!((a - b).abs() < 2e-7, "{index}: {a} != {b}");
            }
        }
    }

    #[test]
    fn clean_and_bypass_have_equal_delay_at_supported_and_fallback_rates() {
        for sample_rate in [8_000.0, 48_000.0, 384_000.0] {
            let controls = Arc::<RealSummerControls>::default();
            let meters = Arc::<RealSummerMeters>::default();
            // The rack's shared parameter objects remain alive throughout the test.
            unsafe {
                controls
                    .mode
                    .as_ptr()
                    .set_normalized_value(controls.mode.preview_normalized(Saturation::Clean));
            }
            let mut summer = RealSummerAudio::new(controls.clone(), meters.clone(), sample_rate);
            assert_eq!(meters.tape_supported(), sample_rate == 48_000.0);
            for bypass in [false, true] {
                unsafe {
                    controls
                        .bypass
                        .as_ptr()
                        .set_normalized_value(bool_float(bypass))
                };
                summer.reset();
                summer.begin_block();
                for index in 0..=summer.latency() + 64 {
                    let expected = index.checked_sub(summer.latency()).map_or([0.0; 2], sample);
                    assert_eq!(summer.frame(sample(index)), expected);
                }
            }
        }
    }
}
