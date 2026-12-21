//! Host and patch controls for Original Hyacinth's three independent Hyacinth engines.
use crate::Controls;
use hyacinth_dsp::{
    engines::{Engine, ENGINE_COUNT, PARAMS},
    graph,
};
use nih_plug::{prelude::*, wrapper::state::ParamValue};
use std::sync::{Arc, RwLock};

pub const SOURCE_LABELS: [&str; 15] = [
    "Off",
    "Envelope 1",
    "Envelope 2",
    "Envelope 3",
    "Envelope 4",
    "LFO 1",
    "LFO 2",
    "LFO 3",
    "LFO 4",
    "Macro 1", "Macro 2", "Macro 3", "Macro 4", "Seq 1", "Seq 2",
];
pub const TARGET_LABELS: [&str; 100] = [
    "Off",
    "Oscillator A Level",
    "Oscillator A Pan",
    "Oscillator B Level",
    "Oscillator B Pan",
    "Oscillator C Level",
    "Oscillator C Pan",
    "Filter A Cutoff",
    "Filter A Resonance",
    "Filter B Cutoff",
    "Filter B Resonance",
    "Master",
    "FM A → B",
    "FM A → C",
    "FM B → A",
    "FM B → C",
    "FM C → A",
    "FM C → B",
    "Ring A → B",
    "Ring A → C",
    "Ring B → A",
    "Ring B → C",
    "Ring C → A",
    "Ring C → B",
    "LFO 1 Rate",
    "LFO 2 Rate",
    "LFO 3 Rate",
    "LFO 4 Rate",
    "Filter A / Surprise / Focus",
    "Filter A / Surprise / Expectation",
    "Filter A / Surprise / Strictness",
    "Filter A / Surprise / Learning",
    "Filter A / Surprise / Memory",
    "Filter A / Surprise / Forgetting",
    "Filter A / Surprise / Recurrence",
    "Filter A / Surprise / Mix",
    "Filter A / Surprise / Trim",
    "Filter A / Thermal / Temperature",
    "Filter A / Thermal / Pressure",
    "Filter A / Thermal / Viscosity",
    "Filter A / Thermal / Crystal",
    "Filter A / Thermal / Lattice",
    "Filter A / Thermal / Turbulence",
    "Filter A / Thermal / Ionization",
    "Filter A / Thermal / Mix",
    "Filter A / Thermal / Trim",
    "Filter A / Gravity / Center",
    "Filter A / Gravity / Gravity",
    "Filter A / Gravity / Horizon",
    "Filter A / Gravity / Inertia",
    "Filter A / Gravity / Mass",
    "Filter A / Gravity / Transients",
    "Filter A / Gravity / Mix",
    "Filter A / Gravity / Trim",
    "Filter A / Gravity / Reserved",
    "Filter A / Temporal / Density",
    "Filter A / Temporal / Dispersion",
    "Filter A / Temporal / Curvature",
    "Filter A / Temporal / Compression",
    "Filter A / Temporal / Recombine",
    "Filter A / Temporal / Tide",
    "Filter A / Temporal / Rate",
    "Filter A / Temporal / Mix",
    "Filter A / Temporal / Trim",
    "Filter B / Surprise / Focus",
    "Filter B / Surprise / Expectation",
    "Filter B / Surprise / Strictness",
    "Filter B / Surprise / Learning",
    "Filter B / Surprise / Memory",
    "Filter B / Surprise / Forgetting",
    "Filter B / Surprise / Recurrence",
    "Filter B / Surprise / Mix",
    "Filter B / Surprise / Trim",
    "Filter B / Thermal / Temperature",
    "Filter B / Thermal / Pressure",
    "Filter B / Thermal / Viscosity",
    "Filter B / Thermal / Crystal",
    "Filter B / Thermal / Lattice",
    "Filter B / Thermal / Turbulence",
    "Filter B / Thermal / Ionization",
    "Filter B / Thermal / Mix",
    "Filter B / Thermal / Trim",
    "Filter B / Gravity / Center",
    "Filter B / Gravity / Gravity",
    "Filter B / Gravity / Horizon",
    "Filter B / Gravity / Inertia",
    "Filter B / Gravity / Mass",
    "Filter B / Gravity / Transients",
    "Filter B / Gravity / Mix",
    "Filter B / Gravity / Trim",
    "Filter B / Gravity / Reserved",
    "Filter B / Temporal / Density",
    "Filter B / Temporal / Dispersion",
    "Filter B / Temporal / Curvature",
    "Filter B / Temporal / Compression",
    "Filter B / Temporal / Recombine",
    "Filter B / Temporal / Tide",
    "Filter B / Temporal / Rate",
    "Filter B / Temporal / Mix",
    "Filter B / Temporal / Trim",
];
pub const FILTER_LABELS: [&str; 4] = ["Low pass", "High pass", "Band pass", "Notch"];
pub const LFO_SHAPES: [&str; 5] = ["Sine", "Triangle", "Saw", "Square", "Sample and hold"];
pub const FM_PAIRS: [(usize, usize); 6] = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)];
pub const FM_LABELS: [&str; 6] = ["A → B", "A → C", "B → A", "B → C", "C → A", "C → B"];
pub const MODULATION_ROUTE_COUNT: usize = 16;
pub const SPECTRAL_TARGET_START:usize=28;
pub const FILTER_TARGET_START: usize = 7;
pub const MASTER_TARGET: usize = 11;
pub const FM_TARGET_START: usize = 12;
pub const RING_TARGET_START: usize = 18;
pub const LFO_RATE_TARGET_START: usize = 24;
const OSCILLATOR_COUNT: usize = 3;
// Leave room in each stride so adding engines or controls does not remap saved IDs.
const ENGINE_STRIDE: usize = 32;
const OSCILLATOR_STRIDE: usize = 64 * ENGINE_STRIDE;
const ENGINE_TARGET_MAX: i32 = (OSCILLATOR_COUNT * OSCILLATOR_STRIDE) as i32;

const STATE_VERSION_KEY: &str = "hu_state_version";
const STATE_VERSION: u32 = 7;
const PRESET_NAME_KEY: &str = "hyacinth_ultra_preset";

pub(crate) fn engine_target(lane: usize, engine: Engine, param: usize) -> Option<usize> {
    if lane >= OSCILLATOR_COUNT || param >= PARAMS || param >= graph::specs(engine as usize).len() {
        return None;
    }
    Some(1 + lane * OSCILLATOR_STRIDE + (engine as usize) * ENGINE_STRIDE + param)
}

pub(crate) fn decode_engine_target(id: usize) -> Option<(usize, Engine, usize)> {
    let index = id.checked_sub(1)?;
    let lane = index / OSCILLATOR_STRIDE;
    let engine = index % OSCILLATOR_STRIDE / ENGINE_STRIDE;
    let param = index % ENGINE_STRIDE;
    if engine >= ENGINE_COUNT {
        return None;
    }
    let engine = Engine::from_index(engine);
    engine_target(lane, engine, param)?;
    Some((lane, engine, param))
}

pub(crate) fn engine_target_is_db_output(engine: Engine, parameter: usize) -> bool {
    graph::specs(engine as usize)
        .get(parameter)
        .is_some_and(|spec| spec.key == "level" && spec.lo < 0.0 && spec.hi <= 0.0)
}

pub(crate) fn engine_target_is_output(engine: Engine, parameter: usize) -> bool {
    graph::specs(engine as usize)
        .get(parameter)
        .is_some_and(|spec| {
            matches!(spec.key, "level" | "volume")
                && (engine_target_is_db_output(engine, parameter) || spec.lo >= 0.0)
        })
}

pub(crate) fn engine_has_internal_voices(engine: Engine) -> bool {
    matches!(engine, Engine::Percolation | Engine::Ubiquitin | Engine::Quadrature)
}

/// These are the models' manual tuning controls. In MIDI mode their pitch is
/// set by the notes, so routing them is only meaningful in Free mode.
pub(crate) fn engine_target_needs_free_mode(engine: Engine, parameter: usize) -> bool {
    matches!(
        (engine, parameter),
        (Engine::Memory, 1)
            | (Engine::Kick, 3)
            | (Engine::Airtrace, 2)
            | (Engine::Egress, 4)
            | (Engine::Tube, 8)
            | (Engine::Excitable, 6)
            | (Engine::Soliton, 5)
            | (Engine::Learning, 0)
            | (Engine::Katana, 2)
            | (Engine::Soda, 0)
            | (Engine::Glasswork, 1)
            | (Engine::Elasticized, 7)
    )
}

fn engine_target_param() -> IntParam {
    IntParam::new(
        "Engine destination",
        0,
        IntRange::Linear {
            min: 0,
            max: ENGINE_TARGET_MAX,
        },
    )
    .with_value_to_string(Arc::new(|id| match decode_engine_target(id as usize) {
        Some((lane, engine, param)) => format!(
            "{} / {} / {}",
            ["A", "B", "C"][lane],
            engine.name(),
            graph::specs(engine as usize)[param].label
        ),
        None if id == 0 => "Off".into(),
        None => "Unavailable".into(),
    }))
}

fn linear(name: &str, value: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, value, FloatRange::Linear { min, max })
}

fn skewed(name: &str, value: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        value,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.0),
        },
    )
    .with_value_to_string(formatters::v2s_f32_rounded(3))
}

fn percent(parameter: FloatParam) -> FloatParam {
    parameter
        .with_value_to_string(formatters::v2s_f32_percentage(1))
        .with_string_to_value(formatters::s2v_f32_percentage())
        .with_unit("%")
}

fn choices(name: &str, default: i32, labels: &'static [&'static str]) -> IntParam {
    IntParam::new(
        name,
        default,
        IntRange::Linear {
            min: 0,
            max: labels.len() as i32 - 1,
        },
    )
    .with_value_to_string(Arc::new(|value| {
        labels[value.clamp(0, labels.len() as i32 - 1) as usize].to_owned()
    }))
}

#[derive(Params)]
pub struct OscillatorControls {
    #[id = "hu_osc_enabled"]
    pub enabled: BoolParam,
    #[id = "hu_osc_level"]
    pub level: FloatParam,
    #[id = "hu_osc_pan"]
    pub pan: FloatParam,
    #[id = "hu_osc_route"]
    pub route: IntParam,
}

impl OscillatorControls {
    fn new(index: usize) -> Self {
        Self {
            enabled: BoolParam::new("Engine enabled", index == 0),
            level: percent(linear("Engine level", 1.0, 0.0, 1.0)),
            pan: percent(linear("Engine pan", 0.0, -1.0, 1.0)),
            route: choices("Engine routing", 0, &["Direct", "Filter A", "Filter B"]),
        }
    }
}

#[derive(Params)]
pub struct EnvelopeControls {
    #[id = "hu_env_attack"]
    pub attack: FloatParam,
    #[id = "hu_env_decay"]
    pub decay: FloatParam,
    #[id = "hu_env_sustain"]
    pub sustain: FloatParam,
    #[id = "hu_env_release"]
    pub release: FloatParam,
}

impl Default for EnvelopeControls {
    fn default() -> Self {
        Self {
            attack: skewed("Attack", 0.01, 0.0, 20.0).with_unit(" s"),
            decay: skewed("Decay", 0.2, 0.0, 20.0).with_unit(" s"),
            sustain: percent(linear("Sustain", 0.7, 0.0, 1.0)),
            release: skewed("Release", 0.3, 0.0, 30.0).with_unit(" s"),
        }
    }
}

#[derive(Params)]
pub struct LfoControls {
    #[id = "hu_lfo_hz"]
    pub hz: FloatParam,
    #[id = "hu_lfo_shape"]
    pub shape: IntParam,
    #[id = "hu_lfo_retrigger"]
    pub retrigger: BoolParam,
    #[id = "hu_lfo_phase"]
    pub start_phase: FloatParam,
    #[id = "hu_lfo_sync"]
    pub sync: BoolParam,
    #[id = "hu_lfo_beats"]
    pub beats: FloatParam,
}

impl Default for LfoControls {
    fn default() -> Self {
        Self {
            hz: skewed("Rate", 1.0, 0.01, 40.0).with_unit(" Hz"),
            shape: choices("Shape", 0, &LFO_SHAPES),
            start_phase: linear("Start phase", 0., 0., 360.).with_unit("°"),
            retrigger: BoolParam::new("MIDI retrigger", false),
            sync: BoolParam::new("Tempo sync", false),
            beats: skewed("Beats per cycle", 1.0, 0.0625, 32.0).with_value_to_string(Arc::new(surprise_controls::motion::beat_label)),
        }
    }
}

#[derive(Params)]
pub struct FilterControls {
    #[id = "hu_filter_enabled"]
    pub enabled: BoolParam,
    #[id = "hu_filter_kind"]
    pub kind: IntParam,
    #[id = "hu_filter_cutoff"]
    pub cutoff: FloatParam,
    #[id = "hu_filter_resonance"]
    pub resonance: FloatParam,
    #[id="hu_filter_temporal"] pub temporal_mode: BoolParam,
    #[nested(group="Temporal")] pub temporal: surprise_controls::TemporalControls,
    #[id="hu_filter_gravity"] pub gravity_mode: BoolParam,
    #[nested(group="Gravity")] pub gravity: surprise_controls::GravityControls,
    #[id="hu_filter_thermal"] pub thermal_mode: BoolParam,
    #[nested(group="Thermal")] pub thermal: surprise_controls::ThermalControls,
    #[id="hu_filter_surprise"] pub surprise_mode: BoolParam,
    #[nested(group="Surprise")] pub surprise: surprise_controls::SurpriseControls,
}

impl Default for FilterControls {
    fn default() -> Self {
        Self {
            temporal_mode: BoolParam::new("Temporal",false),
            temporal: Default::default(),
            gravity_mode: BoolParam::new("Gravity",false),
            gravity: Default::default(),
            thermal_mode: BoolParam::new("Thermal",false),
            thermal: Default::default(),
            surprise_mode: BoolParam::new("Surprise",false),
            surprise: Default::default(),
            enabled: BoolParam::new("Filter enabled", false),
            kind: choices("Filter mode", 0, &FILTER_LABELS),
            cutoff: skewed("Cutoff", 12_000.0, 20.0, 20_000.0).with_unit(" Hz"),
            resonance: percent(linear("Resonance", 0.0, 0.0, 1.0)),
        }
    }
}

#[derive(Params)]
pub struct ModRoute {
    #[id="hu_mod_spectral_target"]
    pub spectral_target:IntParam,
    #[id="motion_source"] pub motion_source: IntParam,
    #[id = "hu_mod_source"]
    pub source: IntParam,
    #[id = "hu_mod_target"]
    pub target: IntParam,
    #[id = "hu_mod_engine_target"]
    pub engine_target: IntParam,
    #[id = "hu_mod_amount"]
    pub amount: FloatParam,
}

impl Default for ModRoute {
    fn default() -> Self {
        Self {
            spectral_target:IntParam::new("Spectral destination",0,IntRange::Linear{min:0,max:72}),
            motion_source: IntParam::new("Macro / Seq source",0,IntRange::Linear{min:0,max:6}).with_value_to_string(crate_motion_labels()),
            source: choices("Source", 0, &SOURCE_LABELS[..9]),
            target: choices("Destination", 0, &TARGET_LABELS[..SPECTRAL_TARGET_START]),
            engine_target: engine_target_param(),
            amount: percent(linear("Depth", 1.0, -1.0, 1.0)),
        }
    }
}

impl ModRoute {
    pub(crate) fn target_index(&self)->usize {if self.spectral_target.value()>0{SPECTRAL_TARGET_START+self.spectral_target.value()as usize-1}else{self.target.value()as usize}}
    pub(crate) fn source_index(&self)->usize {if self.motion_source.value()>0 {8+self.motion_source.value()as usize}else{self.source.value()as usize}}
    pub(crate) fn is_empty(&self) -> bool {
        self.spectral_target.value()==0 && self.motion_source.value() == 0 && self.source.value() == 0
            && self.target.value() == 0
            && self.engine_target.value() == 0
            && matches!(self.amount.value(), 0.0 | 1.0)
    }
}

#[derive(Params)]
pub struct FmControls {
    #[id = "hu_fm_depth"]
    pub depth: FloatParam,
}

impl Default for FmControls {
    fn default() -> Self {
        Self {
            depth: percent(linear("FM depth", 0.0, -1.0, 1.0)),
        }
    }
}

#[derive(Params)]
pub struct RingControls {
    #[id = "hu_ring_depth"]
    pub depth: FloatParam,
}

impl Default for RingControls {
    fn default() -> Self {
        Self {
            depth: percent(linear("Ring modulation depth", 0.0, 0.0, 1.0)),
        }
    }
}

#[derive(Params)]
pub struct UltraControls {
    #[nested(group="Macros and Seq")] pub motion: surprise_controls::motion::Controls,
    // The original parameters, including the board and engine seeds, keep
    // exactly the same IDs in lane A so old rack and patch automation survives.
    #[nested(group = "Engine A")]
    engine_a: Arc<Controls>,
    #[nested(id_prefix = "osc_b", group = "Engine B")]
    engine_b: Arc<Controls>,
    #[nested(id_prefix = "osc_c", group = "Engine C")]
    engine_c: Arc<Controls>,
    #[nested(array, group = "Oscillator")]
    pub oscillators: [OscillatorControls; 3],
    #[nested(array, group = "Envelope")]
    pub envelopes: [EnvelopeControls; 4],
    #[nested(array, group = "LFO")]
    pub lfos: [LfoControls; 4],
    #[nested(array, group = "Filter")]
    pub filters: [FilterControls; 2],
    #[nested(array, group = "Modulation")]
    pub routes: [ModRoute; MODULATION_ROUTE_COUNT],
    #[nested(array, group = "Cross FM")]
    pub fm: [FmControls; 6],
    #[nested(array, group = "Ring")]
    pub ring: [RingControls; 6],
    #[id = "hu_filter_order"]
    pub filter_order: IntParam,
    #[id = "hu_master"]
    pub master: FloatParam,
    #[id = "hu_bypass"]
    pub bypass: BoolParam,
    #[persist = "hyacinth_ultra_preset"]
    pub preset_name: RwLock<String>,
    #[persist = "hu_state_version"]
    state_version: RwLock<u32>,
}

impl Default for UltraControls {
    fn default() -> Self {
        Self {
            engine_a: Arc::new(Controls::with_engine(Engine::Learning)),
            engine_b: Arc::default(),
            engine_c: Arc::default(),
            oscillators: std::array::from_fn(OscillatorControls::new),
            envelopes: std::array::from_fn(|_| Default::default()),
            motion: Default::default(),
            lfos: std::array::from_fn(|_| Default::default()),
            filters: std::array::from_fn(|_| Default::default()),
            routes: std::array::from_fn(|_| Default::default()),
            fm: std::array::from_fn(|_| Default::default()),
            ring: std::array::from_fn(|_| Default::default()),
            filter_order: choices("Filter connection", 0, &["Parallel", "A → B", "B → A"]),
            master: percent(linear("Master level", 1.0, 0.0, 1.0)),
            bypass: BoolParam::new("Bypass Original Hyacinth", false),
            preset_name: RwLock::default(),
            state_version: RwLock::new(STATE_VERSION),
        }
    }
}

impl UltraControls {
    pub fn engine(&self, index: usize) -> &Arc<Controls> {
        [&self.engine_a, &self.engine_b, &self.engine_c][index]
    }

    /// Available cross-module destinations. Engine identity is encoded in
    /// each target so replacing an oscillator never retargets an old cable.

    pub fn modulation_target_available(&self,target:usize)->bool{
        if (FILTER_TARGET_START..FILTER_TARGET_START+4).contains(&target){return self.filters[(target-FILTER_TARGET_START)/2].spectral_kind().is_none();}
        if target<SPECTRAL_TARGET_START{return true;}
        let id=target-SPECTRAL_TARGET_START;if id>=72{return false;}
        let bank=id/36;let kind=id%36/9;let parameter=id%9;
        let actual=self.filters[bank].spectral_kind().map(|kind|match kind{surprise_dsp::Kind::Surprise=>0,surprise_dsp::Kind::Thermal=>1,surprise_dsp::Kind::Gravity=>2,surprise_dsp::Kind::Temporal=>3});
        actual==Some(kind)&&!(kind==2&&parameter==8)
    }
    pub fn rack_targets(&self) -> Vec<(u32, String)> {
        use mirror_rack_modulation::{ENGINE_TARGET_BASE, FM_INPUT_BASE};
        let mut targets: Vec<_> = TARGET_LABELS
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(id,_)|self.modulation_target_available(*id))
            .map(|(index, label)| (index as u32, (*label).to_owned()))
            .collect();
        for lane in 0..3 {
            let engine = Engine::from_index(self.engine(lane).engine.value() as usize);
            for (parameter, spec) in graph::specs(engine as usize).iter().enumerate() {
                if let Some(target) = engine_target(lane, engine, parameter) {
                    targets.push((
                        ENGINE_TARGET_BASE + target as u32,
                        format!(
                            "Oscillator {} / {} / {}",
                            ["A", "B", "C"][lane],
                            engine.name(),
                            spec.label
                        ),
                    ));
                }
            }
            targets.push((
                FM_INPUT_BASE + lane as u32,
                format!("Oscillator {} / Audio phase input", ["A", "B", "C"][lane]),
            ));
        }
        targets
    }
}

pub type HyacinthUltraControls = UltraControls;

/// Start old session restores with default Ultra additions, including the
/// two new engines' board state. This also clears any previous Ultra patch
/// when a host recalls an older session into the same existing instance.
pub fn restore_legacy_defaults(state: &mut PluginState, prefix: &str) {
    for index in 1..=4 {
        if state.params.contains_key(&format!("{prefix}hu_lfo_retrigger_{index}")) {
            state.params.entry(format!("{prefix}hu_lfo_phase_{index}")).or_insert(ParamValue::F32(0.));
        }
    }

    let version_key = format!("{prefix}{STATE_VERSION_KEY}");
    let version_value = state.fields.get(&version_key).cloned();
    let version = version_value.as_ref();
    if version
        .and_then(|version| version.parse::<u32>().ok())
        .is_some_and(|version| version >= STATE_VERSION)
    {
        return;
    }
    let had_state=state.params.keys().any(|key|key.starts_with(prefix));
    surprise_controls::restore_window_defaults(state,prefix);
    // Recent Ultra patches already have the current engine defaults. Only
    // initialize the newly added filter overrides when migrating their schema.
    if version.and_then(|v|v.parse::<u32>().ok()).is_some_and(|v|v>=2) {
        for filter in 1..=2 {
            state.params.entry(format!("{prefix}hu_filter_temporal_{filter}")).or_insert(ParamValue::Bool(false));
        state.params.entry(format!("{prefix}hu_filter_gravity_{filter}")).or_insert(ParamValue::Bool(false));
        state.params.entry(format!("{prefix}hu_filter_thermal_{filter}")).or_insert(ParamValue::Bool(false));
            state.params.entry(format!("{prefix}hu_filter_surprise_{filter}")).or_insert(ParamValue::Bool(false));
        }
        state.fields.insert(version_key,STATE_VERSION.to_string());
        return;
    }
    // Older Hyacinth state used Memory when the engine key was omitted.
    // A rack with no Hyacinth state can still initialize a fresh Learning lane.
    if had_state
        || state.fields.keys().any(|key| key.starts_with(prefix))
    {
        state
            .params
            .entry(format!("{prefix}engine"))
            .or_insert(ParamValue::I32(Engine::Memory as i32));
    }
    for filter in 1..=2 {
        state.params.entry(format!("{prefix}hu_filter_temporal_{filter}")).or_insert(ParamValue::Bool(false));
        state.params.entry(format!("{prefix}hu_filter_gravity_{filter}")).or_insert(ParamValue::Bool(false));
        state.params.entry(format!("{prefix}hu_filter_thermal_{filter}")).or_insert(ParamValue::Bool(false));
        state.params.entry(format!("{prefix}hu_filter_surprise_{filter}")).or_insert(ParamValue::Bool(false));
    }
    if version.is_some() {
        // V1 destination automation keeps its original range and parameter ID.
        for route in 1..=MODULATION_ROUTE_COUNT {
            state
                .params
                .entry(format!("{prefix}hu_mod_engine_target_{route}"))
                .or_insert(ParamValue::I32(0));
        }
        state.fields.insert(version_key, STATE_VERSION.to_string());
        return;
    }
    let defaults = UltraControls::default();
    let added_id =
        |id: &str| id.starts_with("hu_") || id.starts_with("osc_b_") || id.starts_with("osc_c_");
    for (id, pointer, _) in defaults.param_map() {
        if !added_id(&id) {
            continue;
        }
        // `pointer` addresses a parameter retained by `defaults`.
        let value = unsafe {
            match pointer {
                ParamPtr::FloatParam(p) => ParamValue::F32((*p).unmodulated_plain_value()),
                ParamPtr::IntParam(p) => ParamValue::I32((*p).unmodulated_plain_value()),
                ParamPtr::BoolParam(p) => ParamValue::Bool((*p).unmodulated_plain_value()),
                ParamPtr::EnumParam(_) => ParamValue::I32(pointer.unmodulated_plain_value() as i32),
            }
        };
        state.params.entry(format!("{prefix}{id}")).or_insert(value);
    }
    for (id, value) in defaults.serialize_fields() {
        if added_id(&id) || id == PRESET_NAME_KEY {
            state.fields.entry(format!("{prefix}{id}")).or_insert(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn only_the_primary_ultra_lane_defaults_to_learning() {
        let ultra = UltraControls::default();
        assert_eq!(ultra.engine(0).engine.value(), Engine::Learning as i32);
        assert_eq!(
            ultra.engine(0).engine.default_plain_value(),
            Engine::Learning as i32
        );
        assert!(ultra.oscillators[0].enabled.value());
        for lane in [1, 2] {
            assert_eq!(ultra.engine(lane).engine.value(), Engine::Memory as i32);
            assert!(!ultra.oscillators[lane].enabled.value());
        }
        assert_eq!(Controls::default().engine.value(), Engine::Memory as i32);
    }

    #[test]
    fn engine_destinations_round_trip_without_changing_legacy_automation() {
        let mut seen = BTreeSet::new();
        for lane in 0..3 {
            for index in 0..ENGINE_COUNT {
                let engine = Engine::from_index(index);
                for parameter in 0..graph::specs(index).len() {
                    let id = engine_target(lane, engine, parameter).unwrap();
                    assert!(seen.insert(id));
                    assert_eq!(decode_engine_target(id), Some((lane, engine, parameter)));
                }
            }
        }
        let controls = UltraControls::default();
        assert_eq!(controls.routes[0].target.preview_normalized(1), 1.0 / 27.0);
        assert_eq!(controls.routes[0].target.preview_normalized(27), 1.0);
        assert_eq!(decode_engine_target(0), None);
        assert_eq!(decode_engine_target(ENGINE_TARGET_MAX as usize), None);
    }

    #[test]
    fn version_one_routes_keep_their_rack_target_and_clear_unset_engine_targets() {
        let mut state = PluginState {
            version: "0.5.1".into(),
            params: BTreeMap::from([("h1_hu_mod_target_1".into(), ParamValue::I32(1))]),
            fields: BTreeMap::from([("h1_hu_state_version".into(), "1".into())]),
        };
        restore_legacy_defaults(&mut state, "h1_");
        assert!(matches!(
            state.params["h1_hu_mod_target_1"],
            ParamValue::I32(1)
        ));
        for route in 1..=MODULATION_ROUTE_COUNT {
            assert!(matches!(
                state.params[&format!("h1_hu_mod_engine_target_{route}")],
                ParamValue::I32(0)
            ));
        }
        assert_eq!(state.fields["h1_hu_state_version"], "7");
    }

    #[test]
    fn first_engine_preserves_every_legacy_address() {
        let controls = UltraControls::default();
        let ids = controls.param_map();
        let distinct: BTreeSet<_> = ids.iter().map(|(id, _, _)| id.as_str()).collect();
        assert_eq!(ids.len(), distinct.len());
        for (id, ptr, _) in controls.engine(0).param_map() {
            let a = ids.iter().find(|(new, _, _)| *new == id).unwrap();
            let b = ids
                .iter()
                .find(|(new, _, _)| *new == format!("osc_b_{id}"))
                .unwrap();
            let c = ids
                .iter()
                .find(|(new, _, _)| *new == format!("osc_c_{id}"))
                .unwrap();
            assert_eq!(a.1, ptr);
            assert_ne!(a.1, b.1);
            assert_ne!(b.1, c.1);
        }
    }

    #[test]
    fn legacy_state_gets_only_missing_ultra_defaults() {
        let mut state = PluginState {
            version: "0.3.0".into(),
            params: BTreeMap::from([("h1_level".into(), ParamValue::F32(0.33))]),
            fields: BTreeMap::from([("h1_kick_pattern".into(), "old pattern data".into())]),
        };
        restore_legacy_defaults(&mut state, "h1_");
        assert!(matches!(state.params["h1_level"], ParamValue::F32(level) if level == 0.33));
        assert_eq!(state.fields["h1_kick_pattern"], "old pattern data");
        assert!(matches!(
            state.params["h1_hu_osc_enabled_1"],
            ParamValue::Bool(true)
        ));
        assert!(matches!(
            state.params["h1_hu_osc_enabled_2"],
            ParamValue::Bool(false)
        ));
        assert!(state.fields.contains_key("h1_osc_b_modular_patch_v1"));
        assert!(state.fields.contains_key("h1_osc_c_engine_seeds"));
        assert_eq!(state.fields["h1_hu_state_version"], "7");
        assert!(matches!(
            state.params["h1_engine"],
            ParamValue::I32(engine) if engine == Engine::Memory as i32
        ));

        // Current partial edits and preset restores do not write Ultra defaults.
        state.params.clear();
        restore_legacy_defaults(&mut state, "h1_");
        assert!(state.params.is_empty());
    }

    #[test]
    fn gravity_sessions_keep_their_selection_when_temporal_is_added(){
        let mut state=PluginState{version:"0.8.0".into(),params:BTreeMap::from([("h1_hu_filter_gravity_1".into(),ParamValue::Bool(true))]),fields:BTreeMap::from([("h1_hu_state_version".into(),"5".into())])};restore_legacy_defaults(&mut state,"h1_");assert!(matches!(state.params["h1_hu_filter_gravity_1"],ParamValue::Bool(true)));assert!(matches!(state.params["h1_hu_filter_temporal_1"],ParamValue::Bool(false)));assert!(!state.params.contains_key("h1_engine"));assert_eq!(state.fields["h1_hu_state_version"],"7");
    }

    #[test]
    fn thermal_sessions_keep_their_selection_when_gravity_is_added(){
        let mut state=PluginState{version:"0.8.0".into(),params:BTreeMap::from([("h1_hu_filter_thermal_1".into(),ParamValue::Bool(true))]),fields:BTreeMap::from([("h1_hu_state_version".into(),"4".into())])};restore_legacy_defaults(&mut state,"h1_");assert!(matches!(state.params["h1_hu_filter_thermal_1"],ParamValue::Bool(true)));assert!(matches!(state.params["h1_hu_filter_gravity_1"],ParamValue::Bool(false)));assert!(!state.params.contains_key("h1_engine"));assert_eq!(state.fields["h1_hu_state_version"],"7");
    }

    #[test]
    fn surprise_sessions_keep_their_selection_when_thermal_is_added() {
        let mut state=PluginState{version:"0.8.0".into(),params:BTreeMap::from([("h1_hu_filter_surprise_1".into(),ParamValue::Bool(true))]),fields:BTreeMap::from([("h1_hu_state_version".into(),"3".into())])};
        restore_legacy_defaults(&mut state,"h1_");
        assert!(matches!(state.params["h1_hu_filter_surprise_1"],ParamValue::Bool(true)));
        assert!(matches!(state.params["h1_hu_filter_thermal_1"],ParamValue::Bool(false)));
        assert!(!state.params.contains_key("h1_engine"));
        assert_eq!(state.fields["h1_hu_state_version"],"7");
    }

    #[test]
    fn an_explicit_legacy_engine_survives_and_unrelated_state_keeps_the_new_default() {
        let mut state = PluginState {
            version: "0.3.0".into(),
            params: BTreeMap::from([("h1_engine".into(), ParamValue::I32(Engine::Piano as i32))]),
            fields: BTreeMap::new(),
        };
        restore_legacy_defaults(&mut state, "h1_");
        assert!(matches!(
            state.params["h1_engine"],
            ParamValue::I32(engine) if engine == Engine::Piano as i32
        ));

        state.params = BTreeMap::from([("another_module".into(), ParamValue::Bool(true))]);
        state.fields.clear();
        restore_legacy_defaults(&mut state, "h1_");
        assert!(!state.params.contains_key("h1_engine"));
    }

    #[test]
    fn recalling_an_old_board_clears_later_engine_boards_in_the_same_instance() {
        use crate::board_store::from_current;
        use hyacinth_dsp::engines::Engine;

        let original = Controls::default();
        let mut patch = from_current(&original, Engine::Memory, None);
        patch.name = "Saved in the original Hyacinth".into();
        original.board.replace(Some(patch)).unwrap();

        let ultra = UltraControls::default();
        let later_patch = from_current(ultra.engine(1), Engine::Piano, None);
        ultra.engine(1).board.replace(Some(later_patch)).unwrap();
        assert!(ultra.engine(1).board.snapshot().is_some());

        let mut state = PluginState {
            version: "0.3.0".into(),
            params: BTreeMap::new(),
            fields: original
                .serialize_fields()
                .into_iter()
                .map(|(id, value)| (format!("h1_{id}"), value))
                .collect(),
        };
        restore_legacy_defaults(&mut state, "h1_");
        let scoped = state
            .fields
            .into_iter()
            .map(|(id, value)| (id.strip_prefix("h1_").unwrap().to_owned(), value))
            .collect();
        ultra.deserialize_fields(&scoped);

        let restored = ultra.engine(0).board.snapshot().unwrap();
        assert_eq!(restored.name, "Saved in the original Hyacinth");
        assert_eq!(restored.slots[0].engine, Engine::Memory as usize);
        assert!(ultra.engine(1).board.snapshot().is_none());
    }
}

impl FilterControls{
    pub fn prediction_modulated(&self,offsets:&[f32])->surprise_dsp::Settings {
        if self.temporal_mode.value(){surprise_controls::modulated_settings(self.temporal.settings(),&self.temporal.floats(),&offsets[27..36])}
        else if self.gravity_mode.value(){surprise_controls::modulated_settings(self.gravity.settings(),&self.gravity.floats(),&offsets[18..27])}
        else if self.thermal_mode.value(){surprise_controls::modulated_settings(self.thermal.settings(),&self.thermal.floats(),&offsets[9..18])}
        else{surprise_controls::modulated_settings(self.surprise.settings(),&self.surprise.floats(),&offsets[..9])}
    }

    pub fn spectral_window(&self)->surprise_dsp::Window {
        let index=if self.temporal_mode.value(){self.temporal.window.value()}else if self.gravity_mode.value(){self.gravity.window.value()}else if self.thermal_mode.value(){self.thermal.window.value()}else{self.surprise.window.value()};
        surprise_dsp::Window::from_index(index)
    }
    pub fn spectral_kind(&self)->Option<surprise_dsp::Kind>{surprise_dsp::Kind::from_flags(self.surprise_mode.value(),self.thermal_mode.value(),self.gravity_mode.value(),self.temporal_mode.value())}
}

fn crate_motion_labels()->Arc<dyn Fn(i32)->String + Send + Sync>{Arc::new(|i|surprise_controls::motion::LABELS[i.clamp(0,6)as usize].into())}

#[cfg(test)]
mod spectral_modulation_tests {
 use super::*;
 #[test] fn every_spectral_control_accepts_offsets_without_changing_host_values(){
  let controls=FilterControls::default();
  for (kind,mode) in [(0,&controls.surprise_mode),(1,&controls.thermal_mode),(2,&controls.gravity_mode),(3,&controls.temporal_mode)] {
   unsafe{mode.as_ptr().set_normalized_value(1.);}
   let params:Vec<_>=match kind {0=>controls.surprise.floats().to_vec(),1=>controls.thermal.floats().to_vec(),2=>controls.gravity.floats().to_vec(),_=>controls.temporal.floats().to_vec()};
   for (i,p) in params.iter().enumerate(){
    unsafe{p.as_ptr().set_normalized_value(0.25);}
    let mut offsets=[0.;36];offsets[kind*9+i]=0.5;
    let settings=controls.prediction_modulated(&offsets);
    let actual=match kind{0=>settings.params.0[i],1=>settings.thermal.unwrap().0[i],2=>settings.gravity.unwrap().0[i],_=>settings.temporal.unwrap().0[i]};
    assert!((actual-p.preview_plain(0.75)as f64).abs()<1e-5,"kind {kind}, parameter {i}");
    assert!((p.unmodulated_normalized_value()-0.25).abs()<1e-6);
   }
   unsafe{mode.as_ptr().set_normalized_value(0.);}
  }
 }
 #[test]fn spectral_routes_keep_legacy_destination_ranges(){
  let route=ModRoute::default();
  assert_eq!(route.target.preview_plain(1.),27);
  unsafe{route.spectral_target.as_ptr().set_normalized_value(route.spectral_target.preview_normalized(72));}
  assert_eq!(route.target_index(),SPECTRAL_TARGET_START+71);
 }
}
