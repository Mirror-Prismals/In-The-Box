use mirror_rack_modulation::{
    Offsets, Signals, ACTIVITY, INPUT_AMPLITUDE, OUTPUT_AUDIO, SOURCE_COUNT,
};
use nih_plug::prelude::*;
use starried_dsp::{params::*, Processor, Telemetry};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        Arc,
    },
};

const ENGINE_COUNT: usize = 4;
const STATE_KEY: &str = "state";

// Size/space changes rebuild delay networks. They remain normal host controls,
// but are deliberately not continuous cross-module modulation destinations.
const RACK_CONTINUOUS_IDS: &[usize] = &[
    QDecay,
    QFlux,
    QDamping,
    QWet,
    QLevel,
    CDecay,
    CDamping,
    CMotion,
    CDrive,
    CCharacter,
    CWet,
    CLevel,
    TDecay,
    THeat,
    TCooling,
    TMotion,
    TColor,
    TWet,
    TOutput,
    TSpeed,
    TMomentum,
    TTension,
    TCuriosity,
    TDamping,
    TWidth,
    TPredelay,
    TInput,
    SMix,
    SDecay,
    SCoupling,
    SDispersion,
    SDamping,
    SWidth,
    SExcite,
    SListen,
    SDrive,
    SOutput,
    SLength1,
    SLength2,
    SLength3,
    SLength4,
    SRightLength1,
    SRightLength2,
    SRightLength3,
    SRightLength4,
    SLeftDelay,
    SRightDelay,
];
pub fn rack_target_supported(id: usize) -> bool {
    RACK_CONTINUOUS_IDS.contains(&id)
}

pub struct StarriedControls {
    parameters: Box<[Option<FloatParam>]>,
    exact_values: [AtomicU64; ParamCapacity],
    edit_generation: AtomicU64,
    commands: AtomicU32,
}

impl Default for StarriedControls {
    fn default() -> Self {
        let defaults = default_values();
        let parameters = (0..ParamCapacity)
            .map(|id| {
                let definition = definition(id)?;
                if matches!(definition.scale, Scale::Action | Scale::Metadata) {
                    return None;
                }
                let mut parameter = FloatParam::new(
                    definition.name,
                    defaults[id] as f32,
                    FloatRange::Linear { min: 0., max: 1. },
                )
                .with_value_to_string(Arc::new(move |value| format_value(id, value as f64)))
                .with_string_to_value(Arc::new(move |value| {
                    parse_value(id, value).map(|v| v as f32)
                }));
                if matches!(definition.scale, Scale::Boolean | Scale::Choice) {
                    parameter =
                        parameter.with_step_size((1. / (definition.hi - definition.lo)) as f32);
                }
                if [
                    LegacyEngine,
                    SevenEngine,
                    OrderSlot0,
                    OrderSlot1,
                    OrderSlot2,
                    SSelected,
                    SPosition,
                ]
                .contains(&id)
                {
                    parameter = parameter.hide();
                }
                Some(parameter)
            })
            .collect();
        Self {
            parameters,
            exact_values: defaults.map(|v| AtomicU64::new(v.to_bits())),
            edit_generation: AtomicU64::new(0),
            commands: AtomicU32::new(0),
        }
    }
}

impl StarriedControls {
    pub fn rack_targets(&self) -> Vec<(u32, String)> {
        DEFINITIONS
            .iter()
            .filter(|d| rack_target_supported(d.id))
            .map(|d| (d.id as u32 + 1, d.name.to_owned()))
            .collect()
    }
    fn parameter(&self, id: usize) -> Option<&FloatParam> {
        self.parameters.get(id)?.as_ref()
    }

    fn store_exact(&self, id: usize, value: f64) {
        self.exact_values[id].store(value.to_bits(), Ordering::Relaxed);
    }

    pub fn value(&self, id: usize) -> f64 {
        let Some(shadow) = self.exact_values.get(id) else {
            return 0.;
        };
        let exact = f64::from_bits(shadow.load(Ordering::Relaxed));
        self.parameter(id).map_or(exact, |parameter| {
            let current = parameter.value();
            if current == exact as f32 {
                exact
            } else if current.is_finite() {
                current.clamp(0., 1.) as f64
            } else {
                exact
            }
        })
    }

    pub fn values(&self) -> Values {
        let mut values = [0.; ParamCapacity];
        for definition in DEFINITIONS {
            values[definition.id] = self.value(definition.id);
        }
        values
    }

    fn audio_values(&self) -> Option<Values> {
        let generation = self.edit_generation.load(Ordering::Acquire);
        if generation % 2 != 0 {
            return None;
        }
        let values = self.values();
        (generation == self.edit_generation.load(Ordering::Acquire)).then_some(values)
    }

    pub fn begin(&self, id: usize, gui: &dyn GuiContext) {
        if let Some(parameter) = self.parameter(id) {
            ParamSetter::new(gui).begin_set_parameter(parameter);
        }
    }

    pub fn set_value(&self, id: usize, value: f64, gui: &dyn GuiContext) {
        let Some(definition) = definition(id) else {
            return;
        };
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(0., 1.);
        let value = match definition.scale {
            Scale::Choice | Scale::Boolean => definition.normalized(definition.plain(value)),
            _ => value,
        };
        if (BranchEnabled0..=BranchEnabled2).contains(&id) || id == SEnabled {
            self.store_exact(ParallelMode, 1.);
        }
        if id == SSelected && self.value(ParallelMode) < 0.5 && value > 0.5 {
            for index in 0..ENGINE_COUNT {
                self.set_once(branch_id(index), f64::from(index == 3), gui);
            }
        }
        if id == Engine && self.value(ParallelMode) < 0.5 {
            self.edit_generation.fetch_add(1, Ordering::AcqRel);
            let engine = definition.plain(value) as usize;
            for index in 0..ENGINE_COUNT {
                self.set_once(branch_id(index), f64::from(index == engine), gui);
            }
            self.write_host_value(id, value, gui);
            self.edit_generation.fetch_add(1, Ordering::Release);
        } else {
            self.write_host_value(id, value, gui);
        }
    }

    pub fn end(&self, id: usize, gui: &dyn GuiContext) {
        if let Some(parameter) = self.parameter(id) {
            ParamSetter::new(gui).end_set_parameter(parameter);
        }
    }

    fn write_host_value(&self, id: usize, value: f64, gui: &dyn GuiContext) {
        if let Some(parameter) = self.parameter(id) {
            self.store_exact(id, value);
            ParamSetter::new(gui).set_parameter_normalized(parameter, value as f32);
        }
    }

    fn set_once(&self, id: usize, value: f64, gui: &dyn GuiContext) {
        self.begin(id, gui);
        self.write_host_value(id, value, gui);
        self.end(id, gui);
    }

    pub fn move_engine(&self, from: usize, to: usize, gui: &dyn GuiContext) {
        if from >= ENGINE_COUNT || to >= ENGINE_COUNT || from == to {
            return;
        }
        let values = self.values();
        if !valid_values(&values) {
            return;
        }
        let mut order = engine_order(&values);
        if from < to {
            order[from..=to].rotate_left(1);
        } else {
            order[to..=from].rotate_right(1);
        }
        self.edit_generation.fetch_add(1, Ordering::AcqRel);
        let pos = order.iter().position(|e| *e == 3).unwrap();
        self.set_once(SPosition, pos as f64 / 3., gui);
        for (slot, e) in order.into_iter().filter(|e| *e != 3).enumerate() {
            self.set_once(OrderSlot0 + slot, e as f64 / 2., gui);
        }
        self.edit_generation.fetch_add(1, Ordering::Release);
    }

    pub fn command(&self, id: usize) {
        if id == NewPattern {
            let engine = selected_engine(&self.values());
            // Change the stored pattern so the session can immediately save the new seed,
            // including when the host has temporarily stopped processing audio.
            if engine == 0 || engine == 2 {
                let seed_id = if engine == 0 { QPattern } else { TPattern };
                let definition = definition(seed_id).unwrap();
                let seed = definition.plain(self.value(seed_id)) as u32;
                let next = if engine == 0 {
                    seed.wrapping_add(0x9e3779b9)
                } else {
                    seed.wrapping_mul(1664525).wrapping_add(1013904223)
                };
                self.store_exact(seed_id, definition.normalized(next as f64));
            }
        } else if (ClearTail..=TestBurst).contains(&id) {
            self.commands
                .fetch_or(1 << (id - ClearTail), Ordering::Release);
        }
    }

    pub fn clear_instance_commands(&self) {
        self.commands.store(0, Ordering::Release);
    }

    pub fn load_preset(&self, values: Values, gui: &dyn GuiContext) -> bool {
        if !valid_values(&values) {
            return false;
        }
        self.edit_generation.fetch_add(1, Ordering::AcqRel);
        for definition in DEFINITIONS {
            let id = definition.id;
            match definition.scale {
                Scale::Action => (),
                Scale::Metadata => self.store_exact(id, values[id]),
                _ => self.set_once(id, values[id], gui),
            }
        }
        self.edit_generation.fetch_add(1, Ordering::Release);
        true
    }
}

// SAFETY: The fixed boxed registry owns stable parameter addresses for the
// entire time the host holds this Params object.
unsafe impl Params for StarriedControls {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        DEFINITIONS
            .iter()
            .filter_map(|definition| {
                let id = definition.id;
                let parameter = self.parameter(id)?;
                Some((format!("p{id}"), parameter.as_ptr(), String::new()))
            })
            .collect()
    }

    fn serialize_fields(&self) -> BTreeMap<String, String> {
        // Preserve the original 32-bit pattern seeds and factory preset precision
        // alongside the host's f32 automation values.
        let state = encode_state(&self.values())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        BTreeMap::from([(STATE_KEY.to_owned(), state)])
    }

    fn deserialize_fields(&self, serialized: &BTreeMap<String, String>) {
        if let Some(values) = serialized
            .get(STATE_KEY)
            .and_then(|state| decode_persisted_state(state))
        {
            for definition in DEFINITIONS {
                let id = definition.id;
                self.store_exact(id, values[id]);
            }
        }
    }
}

pub fn decode_persisted_state(encoded: &str) -> Option<Values> {
    let bytes: Option<Vec<_>> = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(encoded.get(i..i + 2)?, 16).ok())
        .collect();
    bytes.and_then(|bytes| decode_state(&bytes).ok())
}

const FRAME_VALUES: usize = 46;

struct EngineTelemetry {
    values: [AtomicU32; FRAME_VALUES],
    faults: AtomicU32,
}

impl Default for EngineTelemetry {
    fn default() -> Self {
        Self {
            values: [(); FRAME_VALUES].map(|()| AtomicU32::new(0)),
            faults: AtomicU32::new(0),
        }
    }
}

impl EngineTelemetry {
    fn publish(&self, telemetry: Telemetry) {
        let values = telemetry
            .activity
            .into_iter()
            .chain(telemetry.real)
            .chain(telemetry.imag)
            .chain(telemetry.energy)
            .chain(telemetry.position)
            .chain([telemetry.heat_in, telemetry.heat_out]);
        for (value, atom) in values.zip(&self.values) {
            atom.store(value.to_bits(), Ordering::Relaxed);
        }
        self.faults.store(telemetry.faults, Ordering::Relaxed);
    }

    fn read(&self) -> Telemetry {
        let values = self.values.each_ref().map(read_float);
        let mut telemetry = Telemetry::default();
        telemetry.activity.copy_from_slice(&values[..16]);
        telemetry.real.copy_from_slice(&values[16..24]);
        telemetry.imag.copy_from_slice(&values[24..32]);
        telemetry.energy.copy_from_slice(&values[32..38]);
        telemetry.position.copy_from_slice(&values[38..44]);
        telemetry.heat_in = values[44];
        telemetry.heat_out = values[45];
        telemetry.faults = self.faults.load(Ordering::Relaxed);
        telemetry
    }
}

pub struct StarriedDisplay {
    engines: [EngineTelemetry; ENGINE_COUNT],
    input: AtomicU32,
    peak: AtomicU32,
    limiter: AtomicU32,
    supported: AtomicBool,
    rack: [AtomicU32; SOURCE_COUNT],
}

impl Default for StarriedDisplay {
    fn default() -> Self {
        Self {
            engines: Default::default(),
            input: AtomicU32::new(0),
            peak: AtomicU32::new(0),
            limiter: AtomicU32::new(1_f32.to_bits()),
            supported: AtomicBool::new(true),
            rack: [(); SOURCE_COUNT].map(|()| AtomicU32::new(0)),
        }
    }
}

pub struct StarriedFrame {
    pub input: f32,
    pub peak: f32,
    pub limiter: f32,
    pub telemetry: Telemetry,
}

fn read_float(atom: &AtomicU32) -> f32 {
    f32::from_bits(atom.load(Ordering::Relaxed))
}

impl StarriedDisplay {
    pub fn rack_signals(&self) -> Signals {
        self.rack.each_ref().map(read_float)
    }
    pub fn supported(&self) -> bool {
        self.supported.load(Ordering::Relaxed)
    }

    pub fn frame(&self, engine: usize) -> StarriedFrame {
        StarriedFrame {
            input: read_float(&self.input),
            peak: read_float(&self.peak),
            limiter: read_float(&self.limiter),
            telemetry: self
                .engines
                .get(engine)
                .map_or_else(Telemetry::default, EngineTelemetry::read),
        }
    }
}

pub struct StarriedAudio {
    controls: Arc<StarriedControls>,
    display: Arc<StarriedDisplay>,
    processor: Processor,
    last: Values,
    input_peak: f32,
    output_peak: f32,
    modulated: [bool; ParamCapacity],
    rack: Signals,
    signal_clock: u32,
}

impl StarriedAudio {
    pub fn new(
        controls: Arc<StarriedControls>,
        display: Arc<StarriedDisplay>,
        sample_rate: f32,
    ) -> Option<Self> {
        let processor = Processor::new(sample_rate as f64);
        display
            .supported
            .store(processor.is_ok(), Ordering::Relaxed);
        let processor = processor.ok()?;
        let last = *processor.values();
        let mut audio = Self {
            controls,
            display,
            processor,
            last,
            input_peak: 0.,
            output_peak: 0.,
            modulated: [false; ParamCapacity],
            rack: [0.; SOURCE_COUNT],
            signal_clock: 0,
        };
        audio.reset();
        Some(audio)
    }

    pub fn latency(&self) -> usize {
        self.processor.latency_samples()
    }

    pub fn tail_samples(&self) -> u32 {
        self.processor.tail_samples() as u32
    }

    pub fn reset(&mut self) {
        for &id in RACK_CONTINUOUS_IDS {
            if self.modulated[id] {
                self.processor.set_parameter(id, self.last[id]);
            }
        }
        self.sync_parameters();
        self.processor.hard_reset();
        self.input_peak = 0.;
        self.output_peak = 0.;
        self.modulated.fill(false);
        self.rack.fill(0.);
        self.signal_clock = 0;
        self.end_block();
    }

    fn sync_parameters(&mut self) {
        if let Some(values) = self.controls.audio_values() {
            if values != self.last && self.processor.set_values(values).is_ok() {
                self.last = values;
            }
        }
    }

    pub fn begin_block(&mut self) {
        self.input_peak = 0.;
        self.output_peak = 0.;
        self.sync_parameters();
        let commands = self.controls.commands.swap(0, Ordering::Acquire);
        for id in ClearTail..=TestBurst {
            if commands & (1 << (id - ClearTail)) != 0 {
                self.processor.command(id);
            }
        }
    }

    pub fn frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.frame_with_modulation(input, &Offsets::default())
    }

    pub fn rack_signals(&self) -> Signals {
        self.rack
    }

    pub fn frame_with_modulation(&mut self, input: [f32; 2], offsets: &Offsets) -> [f32; 2] {
        // Read the base snapshot once per host block. Effective values stay in
        // this processor; the host's automation and stored preset are untouched.
        for &id in RACK_CONTINUOUS_IDS {
            let offset = f64::from(offsets.get(id as u32 + 1));
            let active = offset != 0.;
            if active || self.modulated[id] {
                self.processor
                    .set_parameter(id, (self.last[id] + offset).clamp(0., 1.));
            }
            self.modulated[id] = active;
        }
        self.input_peak = self.input_peak.max(input[0].abs()).max(input[1].abs());
        let sample = self.processor.tick(input[0] as f64, input[1] as f64);
        let output = [sample.l as f32, sample.r as f32];
        self.output_peak = self.output_peak.max(output[0].abs()).max(output[1].abs());
        self.rack[OUTPUT_AUDIO] = ((output[0] + output[1]) * 0.5).clamp(-1., 1.);
        self.rack[INPUT_AMPLITUDE] = input[0]
            .abs()
            .max(input[1].abs())
            .min(1.)
            .max(self.rack[INPUT_AMPLITUDE] * 0.999);
        if self.signal_clock & 63 == 0 {
            let scaled = |x: f32| ((x.max(0.) * 8000.).ln_1p() / 5.).clamp(0., 1.);
            for index in 0..4 {
                if let Some(t) = self.processor.telemetry(index) {
                    let count = [16, 4, 8, 4][index];
                    let activity = t.activity[..count].iter().sum::<f32>() / count as f32;
                    self.rack[if index == 3 {
                        ACTIVITY + 7
                    } else {
                        ACTIVITY + index
                    }] = scaled(activity);
                    if index == 2 {
                        self.rack[ACTIVITY + 3] = scaled(t.energy.iter().sum::<f32>() / 6.);
                        self.rack[ACTIVITY + 4] = t.heat_in.max(0.) / (1. + t.heat_in.max(0.));
                        self.rack[ACTIVITY + 5] = t.heat_out.max(0.) / (1. + t.heat_out.max(0.));
                    }
                }
            }
        }
        self.signal_clock = self.signal_clock.wrapping_add(1);
        self.rack[ACTIVITY + 6] = (1. - self.processor.limiting_gain() as f32).clamp(0., 1.);
        output
    }

    pub fn end_block(&self) {
        for (target, value) in self.display.rack.iter().zip(self.rack) {
            target.store(value.to_bits(), Ordering::Relaxed);
        }
        for (index, engine) in self.display.engines.iter().enumerate() {
            engine.publish(self.processor.telemetry(index).unwrap_or_default());
        }
        self.display
            .input
            .store(self.input_peak.to_bits(), Ordering::Relaxed);
        self.display
            .peak
            .store(self.output_peak.to_bits(), Ordering::Relaxed);
        self.display.limiter.store(
            (self.processor.limiting_gain() as f32).to_bits(),
            Ordering::Relaxed,
        );
    }
}

pub fn format_value(id: usize, v: f64) -> String {
    let Some(p) = definition(id) else {
        return "?".into();
    };
    let x = p.plain(v);
    if [Engine, LegacyEngine].contains(&id) {
        return ["Q", "R", "T"][x as usize].into();
    }
    if id == SevenEngine {
        return if x < 3. {
            ["Q", "R", "T"][x as usize]
        } else {
            "Removed"
        }
        .into();
    }
    if id == SMode {
        return ["Single", "Dual", "Ping-pong"][x as usize].into();
    }
    if id == TMode {
        return ["Prism", "Orbit", "Fold", "Braid"][x as usize].into();
    }
    if matches!(p.scale, Scale::Boolean | Scale::Action) {
        return if x > 0.5 { "On" } else { "Off" }.into();
    }
    if id == TSpeed {
        return format!("{:.2} x", 0.1 * 120_f64.powf(x));
    }
    match p.unit {
        "%" => format!("{:.0}%", x * 100.),
        "Hz" if x >= 1000. => format!("{:.1} kHz", x / 1000.),
        "Hz" => format!("{x:.2} Hz"),
        "s" => format!("{x:.2} s"),
        "" => format!("{x:.2}"),
        s => format!("{x:.0} {s}"),
    }
}
pub fn parse_value(id: usize, s: &str) -> Option<f64> {
    let p = definition(id)?;
    let s = s.trim();
    if [Engine, LegacyEngine, SevenEngine].contains(&id) {
        if let Some(i) = ["Q", "R", "T"]
            .iter()
            .position(|x| s.eq_ignore_ascii_case(x))
        {
            return Some(p.normalized(i as f64));
        }
    }
    if id == SMode {
        if let Some(i) = ["Single", "Dual", "Ping-pong"]
            .iter()
            .position(|v| s.eq_ignore_ascii_case(v))
        {
            return Some(i as f64 / 2.);
        }
    }
    if id == TMode {
        if let Some(i) = ["Prism", "Orbit", "Fold", "Braid"]
            .iter()
            .position(|x| s.eq_ignore_ascii_case(x))
        {
            return Some(i as f64 / 3.);
        }
    }
    if matches!(p.scale, Scale::Boolean | Scale::Action) {
        if s.eq_ignore_ascii_case("On") {
            return Some(1.);
        }
        if s.eq_ignore_ascii_case("Off") {
            return Some(0.);
        }
    }
    let end = s
        .char_indices()
        .find(|(_, c)| !c.is_ascii_digit() && !['+', '-', '.', 'e', 'E'].contains(c))
        .map(|x| x.0)
        .unwrap_or(s.len());
    let mut x = s[..end].parse::<f64>().ok()?;
    if !x.is_finite() {
        return None;
    }
    if p.unit == "%" {
        x /= 100.
    }
    if id == TSpeed {
        if x <= 0. {
            return None;
        }
        x = (x / 0.1).ln() / 120_f64.ln()
    }
    if p.unit == "Hz" && s[end..].to_lowercase().contains('k') {
        x *= 1000.
    }
    Some(p.normalized(x))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_modulation_changes_audio_preserves_base_and_removal_restores_processor() {
        let controls = Arc::new(StarriedControls::default());
        let mut audio = StarriedAudio::new(controls.clone(), Arc::default(), 48_000.).unwrap();
        let mut reference = StarriedAudio::new(Arc::default(), Arc::default(), 48_000.).unwrap();
        let base = controls.value(QLevel);
        let mut offsets = Offsets::default();
        offsets.add(QLevel as u32 + 1, -0.6);
        let mut difference = 0_f64;
        for sample in 0..8192 {
            if sample % 64 == 0 {
                audio.begin_block();
                reference.begin_block();
            }
            let input = [(sample as f32 * 0.08).sin() * 0.25, 0.1];
            let changed = audio.frame_with_modulation(input, &offsets);
            let original = reference.frame(input);
            difference += (changed[0] - original[0]).abs() as f64;
            assert!(changed.into_iter().all(f32::is_finite));
        }
        assert!(
            difference > 0.01,
            "Starried level route has no audio effect"
        );
        assert_eq!(controls.value(QLevel), base);
        assert!(
            (audio.processor.parameter(QLevel).unwrap() - (base - 0.6).clamp(0., 1.)).abs()
                < 0.000001
        );
        audio.frame([0.; 2]);
        assert_eq!(audio.processor.parameter(QLevel), Some(base));
        assert!(audio.rack_signals()[INPUT_AMPLITUDE] > 0.);
        assert!(!rack_target_supported(QSpace));
        assert!(!rack_target_supported(CSize));
        assert!(!rack_target_supported(TSize));
        assert!(!rack_target_supported(TMode));
    }

    #[test]
    fn s_resonator_modulation_changes_audio_without_editing_saved_values() {
        let make = || {
            let c = Arc::new(StarriedControls::default());
            unsafe {
                for e in 0..3 {
                    c.parameter(branch_id(e))
                        .unwrap()
                        .as_ptr()
                        .set_normalized_value(0.);
                }
                c.parameter(SEnabled)
                    .unwrap()
                    .as_ptr()
                    .set_normalized_value(1.);
                c.parameter(SSelected)
                    .unwrap()
                    .as_ptr()
                    .set_normalized_value(1.);
            }
            let a = StarriedAudio::new(c.clone(), Arc::default(), 48000.).unwrap();
            (c, a)
        };
        let (c, mut a) = make();
        let (_, mut b) = make();
        let base = c.value(SOutput);
        let mut offsets = Offsets::default();
        offsets.add(SOutput as u32 + 1, -0.2);
        let mut difference = 0.;
        for i in 0..4096 {
            let x = [(i as f32 * 0.05).sin() * 0.1, 0.];
            let y = a.frame_with_modulation(x, &offsets);
            let z = b.frame(x);
            difference += (y[0] - z[0]).abs();
        }
        assert!(difference > 0.1);
        assert_eq!(c.value(SOutput), base);
        a.frame([0.; 2]);
        assert_eq!(a.processor.parameter(SOutput), Some(base));
        assert!(rack_target_supported(SLength1));
        assert!(!rack_target_supported(SMode));
    }

    #[test]
    fn empty_cross_routes_are_sample_identical() {
        let make = || StarriedAudio::new(Arc::default(), Arc::default(), 48_000.).unwrap();
        let mut plain = make();
        let mut routed = make();
        for sample in 0..4096 {
            if sample % 64 == 0 {
                plain.begin_block();
                routed.begin_block();
            }
            let input = [(sample as f32 * 0.05).sin() * 0.3, 0.];
            assert_eq!(
                plain.frame(input),
                routed.frame_with_modulation(input, &Offsets::default())
            );
        }
    }

    #[test]
    fn embedded_stereo_render_matches_the_standalone_processor() {
        let controls = Arc::new(StarriedControls::default());
        let display = Arc::new(StarriedDisplay::default());
        let mut embedded = StarriedAudio::new(controls.clone(), display.clone(), 48_000.).unwrap();
        let mut reference = Processor::new(48_000.).unwrap();
        reference.hard_reset();
        assert_eq!(embedded.latency(), 144);
        assert_eq!(embedded.tail_samples(), 8_640_000);

        for block in 0..160 {
            if block == 40 {
                let parameter = controls.parameter(QWet).unwrap();
                // The pointer refers to the still-live parameter in this fixture.
                unsafe { parameter.as_ptr().set_normalized_value(0.8) };
                reference.set_parameter(QWet, 0.8_f32.into());
            }
            embedded.begin_block();
            for frame in 0..64 {
                let t = (block * 64 + frame) as f32;
                let input = if block < 60 {
                    [(t * 0.051).sin() * 0.3, (t * 0.089).cos() * 0.2]
                } else {
                    [0.; 2]
                };
                let expected = reference.tick(input[0].into(), input[1].into());
                assert_eq!(
                    embedded.frame(input),
                    [expected.l as f32, expected.r as f32]
                );
            }
            embedded.end_block();
        }
        let frame = display.frame(0);
        assert!(frame.peak > 0.);
        assert_eq!(frame.input, 0.);
        assert!(frame.limiter > 0. && frame.limiter <= 1.);
    }

    #[test]
    fn pattern_seed_round_trips_without_host_parameter_quantization() {
        let controls = StarriedControls::default();
        controls.command(NewPattern);
        let updated = controls.value(QPattern);
        assert_eq!(
            plain(&controls.values(), QPattern),
            731_f64 + 0x9e3779b9_u32 as f64
        );

        let fields = controls.serialize_fields();
        let restored = StarriedControls::default();
        restored.deserialize_fields(&fields);
        assert_eq!(restored.value(QPattern), updated);
    }

    #[test]
    fn unsupported_rate_can_leave_the_rack_processing_without_starried() {
        let display = Arc::new(StarriedDisplay::default());
        assert!(StarriedAudio::new(Arc::default(), display.clone(), 768_000.).is_none());
        assert!(!display.supported());
        assert!(StarriedAudio::new(Arc::default(), display.clone(), 48_000.).is_some());
        assert!(display.supported());
    }
}
