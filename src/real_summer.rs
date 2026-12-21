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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Enum)]
pub enum Saturation {
    #[id = "tape"]
    Tape,
    #[id = "transformer"]
    Transformer,
    #[id = "clean"]
    Clean,
    #[id = "class_d"]
    ClassD,
}

#[derive(Params)]
pub struct RealSummerControls {
    #[id = "screen_input_vu"]
    pub screen_vu: BoolParam,
    #[id = "clip_edit_screen"]
    pub clip_screen: BoolParam,
    #[id = "limiter_edit_screen"]
    pub limiter_screen: BoolParam,
    #[id = "limiter_attack"]
    pub limiter_attack: FloatParam,
    #[id = "limiter_lookahead"]
    pub limiter_lookahead: FloatParam,
    #[id = "clip_threshold"]
    pub clip_threshold: FloatParam,
    #[id = "clip_softness"]
    pub clip_softness: FloatParam,
    #[id = "clip_ceiling"]
    pub clip_ceiling: FloatParam,
    #[id = "class_gain"]
    pub class_gain: FloatParam,
    #[id = "class_bass"]
    pub class_bass: FloatParam,
    #[id = "class_mid"]
    pub class_mid: FloatParam,
    #[id = "class_treble"]
    pub class_treble: FloatParam,
    #[id = "class_feedback"]
    pub class_feedback: FloatParam,
    #[id = "class_stiffness"]
    pub class_stiffness: FloatParam,
    #[id = "class_recovery"]
    pub class_recovery: FloatParam,
    #[id = "class_bass_cut"]
    pub class_bass_cut: FloatParam,
    #[id = "class_output"]
    pub class_output: FloatParam,
    #[id = "class_tone_position"]
    pub class_tone_position: IntParam,
    #[id = "class_preamp"]
    pub class_preamp: IntParam,
    #[id = "class_load"]
    pub class_load: IntParam,
    #[id = "class_supply"]
    pub class_supply: IntParam,
    #[id = "class_tap"]
    pub class_tap: IntParam,
    #[id = "class_bridge"]
    pub class_bridge: IntParam,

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
    #[id = "peak_catch"]
    pub peak_catch: BoolParam,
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
            screen_vu: BoolParam::new("Screen VU view", false).non_automatable(),
            clip_screen: BoolParam::new("Soft clipper screen", false).non_automatable(),
            limiter_screen: BoolParam::new("True peak limiter screen", false).non_automatable(),
            limiter_attack: knob("Limiter Attack", 1.2, 0.1, 10., " ms"),
            limiter_lookahead: knob("Limiter Lookahead", 3., 0.25, 20., " ms"),
            clip_threshold: knob("Clip Threshold", 0.9, 0.031622777, 1., "")
                .with_value_to_string(Arc::new(|v| format!("{:.2} dB", util::gain_to_db(v))))
                .with_string_to_value(Arc::new(|s: &str| {
                    s.trim()
                        .trim_end_matches("dB")
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .map(util::db_to_gain)
                })),
            clip_softness: knob("Clip Softness", 0.1, 0.001, 1., "")
                .with_value_to_string(Arc::new(|v| format!("{:.1}%", v * 100.)))
                .with_string_to_value(Arc::new(|s: &str| {
                    s.trim()
                        .trim_end_matches('%')
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .map(|v| v * 0.01)
                })),
            clip_ceiling: knob("Clip Ceiling", 1., 0.12589254, 1., "")
                .with_value_to_string(Arc::new(|v| format!("{:.2} dB", util::gain_to_db(v))))
                .with_string_to_value(Arc::new(|s: &str| {
                    s.trim()
                        .trim_end_matches("dB")
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .map(util::db_to_gain)
                })),
            class_gain: knob("Class D Gain", 12.0, 0.0, 30.0, " dB"),
            class_bass: knob("Class D Bass", 0.0, -12.0, 12.0, " dB"),
            class_mid: knob("Class D Mid", 0.0, -12.0, 12.0, " dB"),
            class_treble: knob("Class D Treble", 0.0, -12.0, 12.0, " dB"),
            class_feedback: knob("Class D Feedback", 80.0, 0.0, 100.0, " %"),
            class_stiffness: knob("Class D Supply stiffness", 90.0, 0.0, 100.0, " %"),
            class_recovery: knob("Class D Rail recovery", 90.0, 20.0, 500.0, " ms"),
            class_bass_cut: knob("Class D Bass cut", 5.0, 2.0, 240.0, " Hz"),
            class_output: knob("Class D Amplifier output", -3.0, -24.0, 6.0, " dB"),
            class_tone_position: choice(
                "Class D Tone position",
                1,
                &["Before preamp", "Before power", "After output"],
            ),
            class_preamp: choice(
                "Class D FET preamp",
                0,
                &["Single stage", "Two in series", "Two in parallel"],
            ),
            class_load: choice(
                "Class D Output load",
                0,
                &["Reference load", "Inductive load", "Low-Z load"],
            ),
            class_supply: choice("Class D Supply wiring", 0, &["Shared rails", "Split rails"]),
            class_tap: choice(
                "Class D Feedback tap",
                1,
                &["Power output", "Load terminals"],
            ),
            class_bridge: choice("Class D Power stage", 0, &["Full bridge", "Half bridge"]),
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
            auto_gain: BoolParam::new("Auto Gain", true),
            peak_catch: BoolParam::new("Soft Clipper", false),
            delta: BoolParam::new("Delta", false),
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
    pub fn amp_response(&self) -> Option<usize> {
        let current = [
            self.class_feedback.value(),
            self.class_stiffness.value(),
            self.class_recovery.value(),
        ];
        [[100., 100., 20.], [0., 0., 500.]]
            .iter()
            .position(|state| {
                state
                    .iter()
                    .zip(current)
                    .all(|(a, b)| (a - b).abs() < 0.001)
            })
    }
    pub fn set_amp_response(&self, index: usize, host: &dyn GuiContext) {
        let values = if index == 0 {
            [100., 100., 20.]
        } else {
            [0., 0., 500.]
        };
        let setter = ParamSetter::new(host);
        for (param, value) in [
            &self.class_feedback,
            &self.class_stiffness,
            &self.class_recovery,
        ]
        .into_iter()
        .zip(values)
        {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, value);
            setter.end_set_parameter(param);
        }
    }
    pub fn amp_config(&self) -> Option<usize> {
        let current = [
            self.class_preamp.value(),
            self.class_tone_position.value(),
            self.class_load.value(),
            self.class_supply.value(),
            self.class_tap.value(),
            self.class_bridge.value(),
        ];
        [[1, 0, 0, 1, 0, 0], [2, 2, 1, 0, 1, 1]]
            .iter()
            .position(|v| *v == current)
    }
    pub fn set_amp_config(&self, index: usize, host: &dyn GuiContext) {
        let values = if index == 0 {
            [1, 0, 0, 1, 0, 0]
        } else {
            [2, 2, 1, 0, 1, 1]
        };
        let setter = ParamSetter::new(host);
        for (param, value) in [
            &self.class_preamp,
            &self.class_tone_position,
            &self.class_load,
            &self.class_supply,
            &self.class_tap,
            &self.class_bridge,
        ]
        .into_iter()
        .zip(values)
        {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, value);
            setter.end_set_parameter(param);
        }
    }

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
            12 => &self.class_gain,
            13 => &self.class_bass,
            14 => &self.class_mid,
            15 => &self.class_treble,
            16 => &self.class_feedback,
            17 => &self.class_stiffness,
            18 => &self.class_recovery,
            19 => &self.class_bass_cut,
            20 => &self.class_output,
            21 => &self.clip_threshold,
            22 => &self.clip_softness,
            23 => &self.clip_ceiling,
            _ => return None,
        })
    }

    pub fn rack_targets(&self) -> Vec<(u32, String)> {
        (1..=23)
            .map(|id| (id, self.rack_parameter(id).unwrap().name().to_owned()))
            .collect()
    }

    pub fn rack_target(&self, parameter: &FloatParam) -> Option<u32> {
        (1..=23).find(|id| std::ptr::eq(self.rack_parameter(*id).unwrap(), parameter))
    }
}

fn soft_clip(x: f32, settings: [f32; 3]) -> f32 {
    crate::soft_clipper::transfer(x, settings)
}

fn choice(name: &str, default: i32, values: &'static [&'static str]) -> IntParam {
    IntParam::new(
        name,
        default,
        IntRange::Linear {
            min: 0,
            max: values.len() as i32 - 1,
        },
    )
    .with_value_to_string(Arc::new(move |v| values[v as usize].to_owned()))
}

fn knob(name: &str, default: f32, min: f32, max: f32, unit: &'static str) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_unit(unit)
        .with_smoother(SmoothingStyle::Linear(10.0))
        .with_value_to_string(formatters::v2s_f32_rounded(2))
}

pub struct RealSummerMeters {
    limiter_latency_bits: AtomicU32,
    gain_reduction_bits: AtomicU32,
    mean_square_bits: [AtomicU32; 2],
    has_tape: AtomicBool,
    rack: [AtomicU32; SOURCE_COUNT],
}

impl Default for RealSummerMeters {
    fn default() -> Self {
        Self {
            limiter_latency_bits: AtomicU32::new(0),
            gain_reduction_bits: AtomicU32::new(0),
            mean_square_bits: Default::default(),
            has_tape: AtomicBool::new(true),
            rack: [(); SOURCE_COUNT].map(|()| AtomicU32::new(0)),
        }
    }
}

impl RealSummerMeters {
    pub fn limiter_latency_ms(&self) -> f32 {
        f32::from_bits(self.limiter_latency_bits.load(Ordering::Relaxed))
    }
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

// Each input renders independently. Consuming a host parameter's smoother
// from multiple lanes would advance the ramp once per lane for each sample.
struct LaneSmoothing {
    ramps: [Smoother<f32>; 5],
    targets: [f32; 5],
    rate: f32,
}
impl LaneSmoothing {
    fn values(c: &RealSummerControls) -> [f32; 5] {
        [
            c.input_trim.value(),
            c.output_trim.value(),
            c.mix.value(),
            c.transformer_drive.value(),
            c.transformer_tone.value(),
        ]
    }
    fn sync(&mut self, c: &RealSummerControls, reset: bool) {
        for (i, value) in Self::values(c).into_iter().enumerate() {
            if reset {
                self.ramps[i].reset(value);
            } else if self.targets[i] != value {
                self.ramps[i].set_target(self.rate, value);
            }
            self.targets[i] = value;
        }
    }
}
pub struct RealSummerAudio {
    lane_smoothing: Option<LaneSmoothing>,
    controls: Arc<RealSummerControls>,
    meters: Arc<RealSummerMeters>,
    tape: Option<Processor>,
    tape_pad: StereoDelay,
    transformer: Transformer,
    class_d: crate::class_d::Engine,
    class_pad: StereoDelay,
    class_weight: f32,
    transformer_pad: StereoDelay,
    saturation_dry: StereoDelay,
    limiter: TruePeakLimiter,
    clipper: crate::soft_clipper::SoftClipper,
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
    match_power: [f32; 2],
    match_weighting: [crate::loudness_weight::KWeight; 2],
    weighted_match_power: [f64; 2],
    match_gain: f32,
    match_coefficient: f32,
    delta_weight: f32,
    peak_catch_weight: f32,
    clip_settings: [f32; 3],
    tape_modulated: [bool; 7],
    tape_modulation_cache: [f64; 7],
}

impl RealSummerAudio {
    pub(crate) fn new_lane(
        controls: Arc<RealSummerControls>,
        meters: Arc<RealSummerMeters>,
        rate: f32,
    ) -> Self {
        let mut audio = Self::new(controls, meters, rate);
        let mut smoothing = LaneSmoothing {
            ramps: std::array::from_fn(|_| Smoother::new(SmoothingStyle::Linear(10.0))),
            targets: [0.; 5],
            rate,
        };
        smoothing.sync(&audio.controls, true);
        audio.lane_smoothing = Some(smoothing);
        audio
    }

    pub(crate) fn rebind(
        &mut self,
        controls: Arc<RealSummerControls>,
        meters: Arc<RealSummerMeters>,
    ) {
        self.controls = controls;
        self.meters = meters;
        self.reset();
    }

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
        let mut limiter = TruePeakLimiter::new(sample_rate);
        limiter.set_timing(
            controls.limiter_attack.value(),
            controls.limiter_lookahead.value(),
        );
        let latency =
            saturation_delay + crate::soft_clipper::SoftClipper::LATENCY + limiter.latency();
        let maximum_latency = saturation_delay
            + crate::soft_clipper::SoftClipper::LATENCY
            + limiter.maximum_latency();
        meters.limiter_latency_bits.store(
            (1000. * limiter.latency() as f32 / sample_rate).to_bits(),
            Ordering::Relaxed,
        );
        let tail = tape
            .as_ref()
            .map_or(latency, |tape| tape.tail_samples() + (latency - tape_delay))
            as u32;
        // The amplifier drains its filter/load state for up to three seconds,
        // including rates where the tape processor is unavailable.
        let tail = tail.max((sample_rate * 3.).ceil() as u32 + latency as u32);
        meters.has_tape.store(has_tape, Ordering::Relaxed);
        let mode = selected_mode(&controls, has_tape);
        let bypass_weight = bool_float(controls.bypass.value());
        let mut audio = Self {
            lane_smoothing: None,
            controls,
            meters,
            tape,
            tape_pad: StereoDelay::new(saturation_delay - tape_delay),
            transformer,
            class_d: crate::class_d::Engine::new(sample_rate),
            class_pad: StereoDelay::new(saturation_delay),
            class_weight: bool_float(mode == Saturation::ClassD),
            transformer_pad: StereoDelay::new(saturation_delay - transformer_delay),
            saturation_dry: StereoDelay::new(saturation_delay),
            limiter,
            clipper: Default::default(),
            bypass: StereoDelay::new(maximum_latency),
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
            match_power: [0.; 2],
            match_weighting: std::array::from_fn(|_| {
                crate::loudness_weight::KWeight::new(sample_rate)
            }),
            weighted_match_power: [0.; 2],
            match_gain: 1.,
            match_coefficient: 1. - (-1. / (sample_rate * 0.2)).exp(),
            delta_weight: 0.,
            peak_catch_weight: 0.,
            clip_settings: [0.9, 0.1, 1.],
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

    pub fn maximum_latency(&self) -> usize {
        self.saturation_dry.frames.len()
            + crate::soft_clipper::SoftClipper::LATENCY
            + self.limiter.maximum_latency()
    }

    pub fn configure_limiter_timing(&mut self) {
        if self.limiter.set_timing(
            self.controls.limiter_attack.value(),
            self.controls.limiter_lookahead.value(),
        ) {
            let latency = self.saturation_dry.frames.len()
                + crate::soft_clipper::SoftClipper::LATENCY
                + self.limiter.latency();
            self.tail = self
                .tail
                .saturating_sub(self.latency as u32)
                .saturating_add(latency as u32);
            self.latency = latency;
            self.bypass.reset();
        }
        self.meters
            .limiter_latency_bits
            .store(self.limiter.latency_ms().to_bits(), Ordering::Relaxed);
    }

    pub fn tail_samples(&self) -> u32 {
        self.tail
    }

    pub fn reset(&mut self) {
        if let Some(local) = &mut self.lane_smoothing {
            local.sync(&self.controls, true);
        }
        if let Some(tape) = &mut self.tape {
            tape.activate();
        }
        self.mode = selected_mode(&self.controls, self.tape.is_some());
        self.tape_weight = bool_float(self.mode == Saturation::Tape);
        self.transformer_weight = bool_float(self.mode == Saturation::Transformer);
        self.bypass_weight = bool_float(self.controls.bypass.value());
        self.tape_pad.reset();
        self.transformer.reset();
        self.class_d.reset();
        self.class_pad.reset();
        self.class_weight = bool_float(self.mode == Saturation::ClassD);
        self.transformer_pad.reset();
        self.saturation_dry.reset();
        self.limiter.reset();
        self.clipper.reset();
        self.bypass.reset();
        self.match_power = [0.; 2];
        self.weighted_match_power = [0.; 2];
        for filter in &mut self.match_weighting {
            filter.reset();
        }
        self.match_gain = 1.;
        self.delta_weight = bool_float(self.controls.delta.value());
        self.peak_catch_weight = bool_float(self.controls.peak_catch.value());
        self.clip_settings = [
            self.controls.clip_threshold.value(),
            self.controls.clip_softness.value(),
            self.controls.clip_ceiling.value(),
        ];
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
        if let Some(local) = &mut self.lane_smoothing {
            local.sync(&self.controls, false);
        }
        self.configure_limiter_timing();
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
                0.0, // Delta is auditioned after the shared output chain.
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
        if new_mode == Saturation::ClassD && self.class_weight == 0. {
            self.class_d.reset();
            self.class_pad.reset();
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
        let bypass = self.bypass.frame_at(input, self.latency);
        let next = |index: usize, param: &FloatParam| match &self.lane_smoothing {
            Some(local) => local.ramps[index].next(),
            None => param.smoothed.next(),
        };
        let input_gain = util::db_to_gain(effective(1, next(0, &c.input_trim)));
        let output_gain = util::db_to_gain(effective(2, next(1, &c.output_trim)));
        let mix = effective(3, next(2, &c.mix)) * 0.01;
        let drive = effective(8, next(3, &c.transformer_drive));
        let tone = effective(9, next(4, &c.transformer_tone)) * 0.01;
        let wet = self.transformer_pad.frame(self.transformer.frame(
            input.map(|x| x * input_gain),
            drive,
            tone,
        ));
        let clean = dry.map(|x| (x * input_gain) * output_gain);
        let settings = crate::class_d::Settings {
            gain_db: effective(12, c.class_gain.value()),
            bass_db: effective(13, c.class_bass.value()),
            mid_db: effective(14, c.class_mid.value()),
            treble_db: effective(15, c.class_treble.value()),
            feedback: effective(16, c.class_feedback.value()) * 0.01,
            stiffness: effective(17, c.class_stiffness.value()) * 0.01,
            recovery_ms: effective(18, c.class_recovery.value()),
            bass_cut_hz: effective(19, c.class_bass_cut.value()),
            output_db: effective(20, c.class_output.value()),
            tone_position: c.class_tone_position.value() as u8,
            stages: if c.class_preamp.value() == 0 { 1 } else { 2 },
            parallel: c.class_preamp.value() == 2,
            speaker: c.class_load.value() as u8,
            supply: c.class_supply.value() as u8,
            feedback_tap: c.class_tap.value() as u8,
            half_bridge: c.class_bridge.value() == 1,
        };
        self.class_d.set_settings(&settings);
        let class_wet = if self.mode == Saturation::ClassD || self.class_weight > 0. {
            self.class_pad
                .frame(self.class_d.process_frame(input.map(|v| v * input_gain)))
        } else {
            [0.; 2]
        };
        follow(
            &mut self.class_weight,
            self.mode == Saturation::ClassD,
            self.transition,
        );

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
        let mut saturated: [f32; 2] = std::array::from_fn(|index| {
            let transformer = mix * (wet[index] * output_gain - clean[index]);
            clean[index]
                + self.tape_weight * (tape[index] - clean[index])
                + self.transformer_weight * transformer
                + self.class_weight * mix * (class_wet[index] * output_gain - clean[index])
        });
        // The transformer redistributes energy into harmonics, so matching
        // unweighted RMS can leave it perceptually louder. Both detectors stay
        // warm; only Transformer selects K-weighted energy. Amp keeps its RMS
        // matching and Tape retains its source compensation law.
        let weighted = [
            self.match_weighting[0].frame(clean),
            self.match_weighting[1].frame(saturated),
        ];
        for (power, frame) in self.weighted_match_power.iter_mut().zip(weighted) {
            let target = (frame[0] * frame[0] + frame[1] * frame[1]) * 0.5;
            *power += f64::from(self.match_coefficient) * (target - *power);
        }
        let reference_power = clean.iter().map(|x| x * x).sum::<f32>() * 0.5;
        let wet_power = saturated.iter().map(|x| x * x).sum::<f32>() * 0.5;
        for (value, target) in self
            .match_power
            .iter_mut()
            .zip([reference_power, wet_power])
        {
            *value += self.match_coefficient * (target - *value);
        }
        let goal = if c.auto_gain.value() && self.mode == Saturation::Transformer {
            if self.weighted_match_power.iter().all(|p| *p > 1e-10) {
                (self.weighted_match_power[0] / self.weighted_match_power[1])
                    .sqrt()
                    .clamp(0.05, 8.) as f32
            } else {
                1.
            }
        } else if c.auto_gain.value()
            && self.mode != Saturation::Tape
            && self.match_power[1] > 1e-10
        {
            (self.match_power[0] / self.match_power[1])
                .sqrt()
                .clamp(0.05, 8.)
        } else {
            1.
        };
        self.match_gain += self.transition * (goal - self.match_gain);
        saturated = saturated.map(|x| x * self.match_gain);
        follow(
            &mut self.peak_catch_weight,
            c.peak_catch.value(),
            self.transition,
        );
        let goals = [
            effective(21, c.clip_threshold.value()),
            effective(22, c.clip_softness.value()),
            effective(23, c.clip_ceiling.value()),
        ];
        for (value, goal) in self.clip_settings.iter_mut().zip(goals) {
            *value += self.transition * (goal - *value);
        }
        saturated = self
            .clipper
            .frame(saturated, self.clip_settings, self.peak_catch_weight);
        let limited = self.limiter.frame(
            saturated,
            c.limiter.value() && self.bypass_weight < 1.0,
            effective(10, c.ceiling.value()),
            effective(11, c.release.value()),
        );
        follow(&mut self.delta_weight, c.delta.value(), self.transition);
        let removed = self.limiter.removed();
        let limited: [f32; 2] =
            std::array::from_fn(|i| limited[i] + self.delta_weight * (removed[i] - limited[i]));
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
    fn class_d_matches_original_amplifier_with_real_summer_latency() {
        for rate in [8000., 44100., 48000., 96000., 192000.] {
            let controls = Arc::<RealSummerControls>::default();
            unsafe {
                controls
                    .mode
                    .as_ptr()
                    .set_normalized_value(controls.mode.preview_normalized(Saturation::ClassD));
            }
            unsafe {
                controls.auto_gain.as_ptr().set_normalized_value(0.);
            }
            controls.mix.smoothed.reset(100.);
            let mut summer = RealSummerAudio::new(controls, Arc::default(), rate);
            assert!(summer.tail_samples() >= (rate * 3.) as u32);
            let mut reference = crate::class_d::Engine::new(rate);
            let mut delay = StereoDelay::new(summer.latency());
            for i in 0..4096 {
                let input = sample(i);
                let expected = delay.frame(reference.process_frame(input));
                let actual = summer.frame(input);
                for ch in 0..2 {
                    assert!((expected[ch]-actual[ch]).abs()<2e-6,"rate={rate} sample={i}: {expected:?} != {actual:?}, weights {} {} {}, gain {} feedback {} mix {}",summer.class_weight,summer.tape_weight,summer.transformer_weight,summer.controls.class_gain.value(),summer.controls.class_feedback.value(),summer.controls.mix.smoothed.previous_value());
                }
            }
            summer.reset();
            assert_eq!(summer.frame([0.; 2]), [0.; 2]);
        }
    }

    #[test]
    fn empty_rack_modulation_is_sample_identical_in_every_saturation_mode() {
        for mode in [
            Saturation::Tape,
            Saturation::Transformer,
            Saturation::Clean,
            Saturation::ClassD,
        ] {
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

#[cfg(test)]
mod common_output_tests {
    use super::*;
    #[test]
    fn transformer_auto_gain_matches_weighted_level_on_bass_rich_material() {
        for rate in [44100_f32, 48000., 96000.] {
            for profile in 0..2 {
                let c = Arc::<RealSummerControls>::default();
                let mix = if profile == 0 { 100. } else { 50. };
                let tone = if profile == 0 { 50. } else { 100. };
                unsafe {
                    c.mode
                        .as_ptr()
                        .set_normalized_value(c.mode.preview_normalized(Saturation::Transformer));
                    c.transformer_drive
                        .as_ptr()
                        .set_normalized_value(c.transformer_drive.preview_normalized(24.));
                    c.transformer_tone
                        .as_ptr()
                        .set_normalized_value(c.transformer_tone.preview_normalized(tone));
                    c.mix
                        .as_ptr()
                        .set_normalized_value(c.mix.preview_normalized(mix));
                }
                c.mix.smoothed.reset(mix);
                c.transformer_drive.smoothed.reset(24.);
                c.transformer_tone.smoothed.reset(tone);
                let mut audio = RealSummerAudio::new(c, Arc::default(), rate);
                let mut reference = StereoDelay::new(audio.latency());
                let mut dry_weight = crate::loudness_weight::KWeight::new(rate);
                let mut wet_weight = crate::loudness_weight::KWeight::new(rate);
                let (mut dry_power, mut wet_power) = (0_f64, 0_f64);
                let mut seed = 591_u32;
                for i in 0..(rate as usize * 3) {
                    let t = i as f64 / rate as f64;
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let x = if profile == 0 {
                        (0.35 * (std::f64::consts::TAU * 45. * t).sin()
                            + 0.025 * (std::f64::consts::TAU * 1000. * t).sin()
                            + 0.01 * (std::f64::consts::TAU * 5000. * t).sin())
                            as f32
                    } else {
                        (seed as f64 / u32::MAX as f64 - 0.5) as f32 * 0.4
                    };
                    let input = [x, if profile == 0 { x } else { -0.7 * x }];
                    let y = audio.frame(input);
                    let dry = dry_weight.frame(reference.frame(input));
                    let wet = wet_weight.frame(y);
                    if i >= rate as usize * 2 {
                        for ch in 0..2 {
                            dry_power += dry[ch] * dry[ch];
                            wet_power += wet[ch] * wet[ch];
                        }
                    }
                }
                let delta = 10. * (wet_power / dry_power).log10();
                println!(
                    "Transformer weighted matching: {rate} Hz, profile {profile}, {delta:.4} dB"
                );
                assert!(delta.abs()<0.15,"transformer changed weighted level by {delta:.3} dB with Auto Gain on at {rate} Hz / profile {profile}");
            }
        }
    }

    #[test]
    fn clean_delta_nulls_and_peak_catch_is_independent_of_limiter() {
        for delta in [false, true] {
            let c = Arc::<RealSummerControls>::default();
            unsafe {
                c.mode
                    .as_ptr()
                    .set_normalized_value(c.mode.preview_normalized(Saturation::Clean));
                c.delta.as_ptr().set_normalized_value(bool_float(delta));
                c.peak_catch
                    .as_ptr()
                    .set_normalized_value(bool_float(!delta));
            }
            let mut a = RealSummerAudio::new(c, Arc::default(), 48000.);
            for i in 0..a.latency() + 4096 {
                let out = a.frame([2., -2.]);
                if delta {
                    assert_eq!(out, [0.; 2]);
                } else {
                    assert!(out.iter().all(|x| x.is_finite()));
                    // Reconstruction filtering may ring on the initial step. The clipper's
                    // ceiling defines its transfer curve; the separate limiter holds true peaks.
                    if i > a.latency() + 256 {
                        assert!((out[0] - soft_clip(2., [0.9, 0.1, 1.])).abs() < 2e-5);
                        assert!((out[0] + out[1]).abs() < 1e-6);
                    }
                }
            }
        }
    }
    #[test]
    fn auto_gain_matches_amplifier_rms_without_peak_limiting() {
        let render = |enabled| {
            let c = Arc::<RealSummerControls>::default();
            unsafe {
                c.mode
                    .as_ptr()
                    .set_normalized_value(c.mode.preview_normalized(Saturation::ClassD));
                c.auto_gain
                    .as_ptr()
                    .set_normalized_value(bool_float(enabled));
                c.class_output
                    .as_ptr()
                    .set_normalized_value(c.class_output.preview_normalized(6.));
            }
            c.mix.smoothed.reset(100.);
            let mut a = RealSummerAudio::new(c, Arc::default(), 48000.);
            let mut energy = 0.;
            for i in 0..96000 {
                let x = (i as f32 * 0.0576).sin() * 0.05;
                let y = a.frame([x, x]);
                if i >= 72000 {
                    energy += y[0] * y[0];
                }
            }
            (energy / 24000.).sqrt()
        };
        let target = 0.05 / 2f32.sqrt();
        let matched = render(true);
        let original = render(false);
        assert!(
            (matched - target).abs() < target * 0.1,
            "{matched} vs {target}"
        );
        assert!((original - target).abs() > (matched - target).abs());
    }
}

#[cfg(test)]
mod correction_tests {
    use super::*;
    struct Host;
    impl GuiContext for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            false
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, p: ParamPtr, v: f32) {
            p.set_normalized_value(v);
        }
        unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
        fn get_state(&self) -> PluginState {
            unimplemented!()
        }
        fn set_state(&self, _: PluginState) {
            unimplemented!()
        }
    }
    #[test]
    fn amplifier_configs_change_wiring_without_moving_knobs() {
        let controls = RealSummerControls::default();
        let params = controls.param_map();
        let before: Vec<_> = params
            .iter()
            .map(|(id, p, _)| (id.clone(), unsafe { p.unmodulated_normalized_value() }))
            .collect();
        let topology = [
            "class_preamp",
            "class_tone_position",
            "class_load",
            "class_supply",
            "class_tap",
            "class_bridge",
        ];
        for config in 0..2 {
            controls.set_amp_config(config, &Host);
            assert_eq!(controls.amp_config(), Some(config));
            for (id, v) in &before {
                if !topology.contains(&id.as_str()) {
                    let p = params.iter().find(|(key, _, _)| key == id).unwrap().1;
                    unsafe {
                        assert_eq!(p.unmodulated_normalized_value(), *v, "config moved {id}");
                    }
                }
            }
        }
    }
    #[test]
    fn amplifier_response_changes_only_the_three_grouped_controls() {
        let controls = RealSummerControls::default();
        let params = controls.param_map();
        assert_eq!(controls.amp_response(), None);
        let before: Vec<_> = params
            .iter()
            .map(|(id, p, _)| (id.clone(), unsafe { p.unmodulated_normalized_value() }))
            .collect();
        for response in [0, 1, 0] {
            controls.set_amp_response(response, &Host);
            assert_eq!(controls.amp_response(), Some(response));
            for (id, value) in &before {
                if !["class_feedback", "class_stiffness", "class_recovery"].contains(&id.as_str()) {
                    let p = params.iter().find(|(key, _, _)| key == id).unwrap().1;
                    unsafe {
                        assert_eq!(
                            p.unmodulated_normalized_value(),
                            *value,
                            "response moved {id}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn amplifier_wiring_configs_sound_different_with_identical_knob_positions() {
        let mut rendered = Vec::new();
        for config in 0..2 {
            let controls = Arc::new(RealSummerControls::default());
            controls.set_amp_config(config, &Host);
            unsafe {
                controls
                    .mode
                    .as_ptr()
                    .set_normalized_value(controls.mode.preview_normalized(Saturation::ClassD));
                controls.auto_gain.as_ptr().set_normalized_value(0.);
                controls.limiter.as_ptr().set_normalized_value(0.);
            }
            controls.mix.smoothed.reset(100.);
            let mut audio = RealSummerAudio::new(controls, Arc::default(), 48000.);
            let mut samples = Vec::new();
            for i in 0..48000 {
                if i % 256 == 0 {
                    audio.begin_block();
                }
                let x = (i as f32 * std::f32::consts::TAU * 220. / 48000.).sin() * 0.25
                    + (i as f32 * std::f32::consts::TAU * 1300. / 48000.).sin() * 0.05;
                let y = audio.frame([x, x]);
                if i > 12000 {
                    samples.push(y[0]);
                }
            }
            rendered.push(samples);
        }
        let difference: f32 = rendered[0]
            .iter()
            .zip(&rendered[1])
            .map(|(a, b)| (a - b) * (a - b))
            .sum();
        let reference: f32 = rendered[0].iter().map(|x| x * x).sum();
        assert!(
            (difference / reference).sqrt() > 0.01,
            "circuit configurations were inaudibly close"
        );
    }
}

#[cfg(test)]
mod delta_reference_tests {
    use super::*;
    fn processor(mode: Saturation, limit: bool, delta: bool) -> RealSummerAudio {
        let c = Arc::new(RealSummerControls::default());
        unsafe {
            c.mode
                .as_ptr()
                .set_normalized_value(c.mode.preview_normalized(mode));
            c.limiter.as_ptr().set_normalized_value(bool_float(limit));
            c.delta.as_ptr().set_normalized_value(bool_float(delta));
            c.auto_gain.as_ptr().set_normalized_value(0.);
        }
        c.mix.smoothed.reset(100.);
        RealSummerAudio::new(c, Arc::default(), 48000.)
    }
    #[test]
    fn limiter_delta_excludes_the_saturation_change_and_reconstructs_its_input() {
        for mode in [
            Saturation::Tape,
            Saturation::Transformer,
            Saturation::Clean,
            Saturation::ClassD,
        ] {
            let mut before = processor(mode, false, false);
            let mut normal = processor(mode, true, false);
            let mut delta = processor(mode, true, true);
            let mut removed = 0.;
            for i in 0..16000 {
                let x = (i as f32 * 0.071).sin() * 2.;
                let input = [x, x * 0.7];
                let reference = before.frame(input);
                let output = normal.frame(input);
                let difference = delta.frame(input);
                for ch in 0..2 {
                    assert!(
                        (reference[ch] - output[ch] - difference[ch]).abs() < 3e-6,
                        "wrong Delta reference in {mode:?}"
                    );
                    removed += difference[ch].abs();
                }
            }
            if mode == Saturation::Clean {
                assert!(
                    removed > 1.,
                    "limiter removed nothing from overloaded input"
                );
            }
            let mut no_reduction = processor(mode, false, true);
            for i in 0..12000 {
                assert_eq!(
                    no_reduction.frame([(i as f32 * 0.03).sin() * 0.5; 2]),
                    [0.; 2],
                    "Delta leaked saturation with limiter disabled in {mode:?}"
                );
            }
        }
    }
    #[test]
    fn peak_catch_switch_is_smoothed_instead_of_jumping_to_clipping() {
        let c = Arc::new(RealSummerControls::default());
        unsafe {
            c.mode
                .as_ptr()
                .set_normalized_value(c.mode.preview_normalized(Saturation::Clean));
            c.auto_gain.as_ptr().set_normalized_value(0.);
        }
        let mut audio = RealSummerAudio::new(c.clone(), Arc::default(), 48000.);
        for _ in 0..2048 {
            audio.frame([2.; 2]);
        }
        unsafe {
            c.peak_catch.as_ptr().set_normalized_value(1.);
        }
        audio.frame([2.; 2]);
        assert!(audio.peak_catch_weight > 0. && audio.peak_catch_weight < 0.01);
        for _ in 0..6000 {
            audio.frame([2.; 2]);
        }
        assert!(audio.peak_catch_weight > 0.99);
    }
}

#[cfg(test)]
mod clip_parameter_tests {
    use super::*;
    #[test]
    fn default_transfer_matches_original_and_exposed_controls_change_the_curve() {
        for i in -2000..=2000 {
            let x = i as f32 * 0.002;
            let over = (x.abs() - 0.9).max(0.);
            let original = if over > 0. {
                x.signum() * (0.9 + 0.1 * over / (0.1 + over))
            } else {
                x
            };
            assert!((soft_clip(x, [0.9, 0.1, 1.]) - original).abs() < 2e-7);
        }
        assert_ne!(
            soft_clip(0.8, [0.9, 0.1, 1.]),
            soft_clip(0.8, [0.5, 0.1, 1.])
        );
        assert_ne!(
            soft_clip(1.2, [0.9, 0.1, 1.]),
            soft_clip(1.2, [0.9, 0.4, 1.])
        );
        assert_ne!(
            soft_clip(1.2, [0.9, 0.1, 1.]),
            soft_clip(1.2, [0.9, 0.1, 0.7])
        );
        for threshold in [0.03, 0.5, 1.] {
            for softness in [0.001, 0.1, 1.] {
                for ceiling in [0.12589254, 0.5, 1.] {
                    for x in [-10., -0.1, 0., 0.1, 10.] {
                        let out = soft_clip(x, [threshold, softness, ceiling]);
                        assert!(out.is_finite() && out.abs() <= ceiling + 1e-6);
                    }
                }
            }
        }
    }
    #[test]
    fn clip_parameters_have_stable_ids_and_cross_module_targets() {
        let c = RealSummerControls::default();
        let ids: Vec<_> = c.param_map().into_iter().map(|(id, _, _)| id).collect();
        for key in [
            "clip_threshold",
            "clip_softness",
            "clip_ceiling",
            "clip_edit_screen",
        ] {
            assert!(ids.iter().any(|id| id == key));
        }
        for (id, p) in [
            (21, &c.clip_threshold),
            (22, &c.clip_softness),
            (23, &c.clip_ceiling),
        ] {
            assert_eq!(c.rack_target(p), Some(id));
        }
    }
}
