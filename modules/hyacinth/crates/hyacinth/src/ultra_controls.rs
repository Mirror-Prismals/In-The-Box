//! Host and patch controls for Hyacinth Ultra's three independent Hyacinth engines.
use crate::Controls;
use hyacinth_dsp::{
    engines::{Engine, ENGINE_COUNT, PARAMS},
    graph,
};
use nih_plug::{prelude::*, wrapper::state::ParamValue};
use std::sync::{Arc, RwLock};

pub const SOURCE_LABELS: [&str; 9] = [
    "Off",
    "Envelope 1",
    "Envelope 2",
    "Envelope 3",
    "Envelope 4",
    "LFO 1",
    "LFO 2",
    "LFO 3",
    "LFO 4",
];
pub const TARGET_LABELS: [&str; 28] = [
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
];
pub const FILTER_LABELS: [&str; 4] = ["Low pass", "High pass", "Band pass", "Notch"];
pub const LFO_SHAPES: [&str; 5] = ["Sine", "Triangle", "Saw", "Square", "Sample and hold"];
pub const FM_PAIRS: [(usize, usize); 6] = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)];
pub const FM_LABELS: [&str; 6] = ["A → B", "A → C", "B → A", "B → C", "C → A", "C → B"];
pub const MODULATION_ROUTE_COUNT: usize = 16;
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
const STATE_VERSION: u32 = 2;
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
    matches!(engine, Engine::Percolation | Engine::Ubiquitin)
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
            retrigger: BoolParam::new("MIDI retrigger", false),
            sync: BoolParam::new("Tempo sync", false),
            beats: skewed("Beats per cycle", 1.0, 0.0625, 32.0),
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
}

impl Default for FilterControls {
    fn default() -> Self {
        Self {
            enabled: BoolParam::new("Filter enabled", false),
            kind: choices("Filter mode", 0, &FILTER_LABELS),
            cutoff: skewed("Cutoff", 12_000.0, 20.0, 20_000.0).with_unit(" Hz"),
            resonance: percent(linear("Resonance", 0.0, 0.0, 1.0)),
        }
    }
}

#[derive(Params)]
pub struct ModRoute {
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
            source: choices("Source", 0, &SOURCE_LABELS),
            target: choices("Destination", 0, &TARGET_LABELS),
            engine_target: engine_target_param(),
            amount: percent(linear("Depth", 0.0, -1.0, 1.0)),
        }
    }
}

impl ModRoute {
    pub(crate) fn is_empty(&self) -> bool {
        self.source.value() == 0
            && self.target.value() == 0
            && self.engine_target.value() == 0
            && self.amount.value() == 0.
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
            lfos: std::array::from_fn(|_| Default::default()),
            filters: std::array::from_fn(|_| Default::default()),
            routes: std::array::from_fn(|_| Default::default()),
            fm: std::array::from_fn(|_| Default::default()),
            ring: std::array::from_fn(|_| Default::default()),
            filter_order: choices("Filter connection", 0, &["Parallel", "A → B", "B → A"]),
            master: percent(linear("Master level", 1.0, 0.0, 1.0)),
            bypass: BoolParam::new("Bypass Hyacinth Ultra", false),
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
    pub fn rack_targets(&self) -> Vec<(u32, String)> {
        use mirror_rack_modulation::{ENGINE_TARGET_BASE, FM_INPUT_BASE};
        let mut targets: Vec<_> = TARGET_LABELS
            .iter()
            .enumerate()
            .skip(1)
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
    let version_key = format!("{prefix}{STATE_VERSION_KEY}");
    let version = state.fields.get(&version_key);
    if version
        .and_then(|version| version.parse::<u32>().ok())
        .is_some_and(|version| version >= STATE_VERSION)
    {
        return;
    }
    // Older Hyacinth state used Memory when the engine key was omitted.
    // A rack with no Hyacinth state can still initialize a fresh Learning lane.
    if state.params.keys().any(|key| key.starts_with(prefix))
        || state.fields.keys().any(|key| key.starts_with(prefix))
    {
        state
            .params
            .entry(format!("{prefix}engine"))
            .or_insert(ParamValue::I32(Engine::Memory as i32));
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
        assert_eq!(state.fields["h1_hu_state_version"], "2");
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
        assert_eq!(state.fields["h1_hu_state_version"], "2");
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
