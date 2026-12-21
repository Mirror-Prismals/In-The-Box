//! Whole-instrument patches. File access is explicit and stays on the editor thread.
use crate::{
    patch_library,
    ultra_controls::{
        engine_target, engine_target_is_output, HyacinthUltraControls, SOURCE_LABELS, TARGET_LABELS,
    },
};
use hyacinth_dsp::engines::Engine;
use nih_plug::{prelude::*, wrapper::state::ParamValue};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[path = "ultra_factory_sounds.rs"]
mod ultra_factory_sounds;

// The product name changed. Keep the on-disk library and host state keys stable.
const PRESET_FOLDER: &str = "Hyacinth Ultra";
const FORMAT: &str = "hyacinth-ultra";
const FORMAT_VERSION: u32 = 1;
const PRESET_NAME: &str = "hyacinth_ultra_preset";

pub(crate) const FACTORY: [(&str, &str); 12] = [
    (
        "Initialize",
        "A pure sine from the Learning Oscillator on oscillator A.",
    ),
    (
        "Felt and Air",
        "Soft mallets, a swelling Learning Oscillator and a breath layer; the strike opens the filter while the sustain drifts.",
    ),
    (
        "Forest Chimes",
        "Garden chimes excite a whispering Airtrace overtone and Prism reflection with stepped selection and resonant movement.",
    ),
    (
        "Magnetic Glass",
        "Prism glass struck by a brief Learning modulator; Soliton adds a metallic edge as the ring depth swells.",
    ),
    (
        "Winter Canopy",
        "Snowflake, Color Loom and distant Garden bells drift through a slow, moving canopy of filters and stereo motion.",
    ),
    (
        "After the Ember",
        "Pitched EMBER, resonating contacts and a smoky Learning voice pulse through separate filters.",
    ),
    (
        "Memory Material Init",
        "The first Original Hyacinth patch, built around Memory Material.",
    ),
    (
        "Velvet Bass",
        "A mono Learning bass with a palm-strike transient and a resonant Garden edge; the filter snaps then breathes.",
    ),
    (
        "Prism Pluck",
        "A bright Prism pluck with a delayed high-passed Learning answer and a short glass-body pick that phase-modulates the attack.",
    ),
    (
        "Glass Keys",
        "Material Piano and Garden glass keys, struck by a short Color Loom modulator with a moving band-pass shimmer.",
    ),
    (
        "Neon Drift",
        "Three swelling layers: Loom, Learning and Garden, with opposing filter movement, stereo drift and rising cross-modulation.",
    ),
    (
        "Feral Circuit",
        "A mono Learning lead snarls through Prism and Soliton cross-modulation, with an envelope-driven flutter and stepped ring depth.",
    ),
];

const FACTORY_METADATA: [(&str, &str); FACTORY.len()] = [
    ("Init", "Learning Oscillator"),
    ("Keys", "Material Piano · Learning Oscillator · Airtrace"),
    ("Plucks", "State Garden · Airtrace · Prism Attention"),
    (
        "Textures",
        "Prism Attention · Soliton Racetrack · Learning Oscillator",
    ),
    ("Pads", "Snowflake · Color Loom · State Garden"),
    ("Textures", "EMBER · CONTACT · Learning Oscillator"),
    ("Init", "Memory Material"),
    ("Bass", "Learning Oscillator · Kick Foundry · State Garden"),
    (
        "Plucks",
        "Prism Attention · Learning Oscillator · Kick Foundry",
    ),
    ("Keys", "Material Piano · State Garden · Color Loom"),
    ("Pads", "Color Loom · Learning Oscillator · State Garden"),
    (
        "Leads",
        "Learning Oscillator · Prism Attention · Soliton Racetrack",
    ),
];

pub(crate) fn factory_category(index: usize) -> &'static str {
    FACTORY_METADATA.get(index).map_or("", |info| info.0)
}

pub(crate) fn factory_engines(index: usize) -> &'static str {
    FACTORY_METADATA.get(index).map_or("", |info| info.1)
}

#[derive(Serialize, Deserialize)]
struct PresetFile {
    format: String,
    version: u32,
    state: PluginState,
}

pub(crate) fn list() -> io::Result<Vec<String>> {
    patch_library::list_at(&patch_library::application_patch_dir(PRESET_FOLDER)?)
}

pub(crate) fn save(
    host: &dyn GuiContext,
    prefix: &str,
    name: &str,
    replace: bool,
) -> io::Result<()> {
    let mut state = scoped_state(&host.get_state(), prefix);
    if state.params.is_empty() {
        return Err(invalid("The host has no Original Hyacinth state to save."));
    }
    set_name(&mut state, name.trim());
    let file = PresetFile {
        format: FORMAT.into(),
        version: FORMAT_VERSION,
        state,
    };
    patch_library::save_at(
        &patch_library::application_patch_dir(PRESET_FOLDER)?,
        name,
        &file,
        replace,
    )
}

pub(crate) fn load(host: &dyn GuiContext, prefix: &str, name: &str) -> io::Result<()> {
    let patch: PresetFile = patch_library::load_at(
        &patch_library::application_patch_dir(PRESET_FOLDER)?,
        name,
    )?;
    let state = validate_patch(patch)?;
    apply(host, prefix, state, name)
}

pub(crate) fn load_factory(host: &dyn GuiContext, prefix: &str, index: usize) -> io::Result<()> {
    let (name, _) = FACTORY
        .get(index)
        .ok_or_else(|| invalid("Unknown factory preset."))?;
    let controls = configured_factory(index);
    apply(host, prefix, read_controls(&controls), name)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn read_controls(controls: &HyacinthUltraControls) -> PluginState {
    let params = controls
        .param_map()
        .into_iter()
        .map(|(id, pointer, _)| {
            // The parameter map borrows live, stationary fields on `controls`.
            let value = unsafe {
                match pointer {
                    ParamPtr::FloatParam(ptr) => ParamValue::F32((*ptr).unmodulated_plain_value()),
                    ParamPtr::IntParam(ptr) => ParamValue::I32((*ptr).unmodulated_plain_value()),
                    ParamPtr::BoolParam(ptr) => ParamValue::Bool((*ptr).unmodulated_plain_value()),
                    ParamPtr::EnumParam(ptr) => (*ptr)
                        .unmodulated_plain_id()
                        .map(|id| ParamValue::String(id.to_owned()))
                        .unwrap_or_else(|| ParamValue::I32((*ptr).unmodulated_plain_value())),
                }
            };
            (id, value)
        })
        .collect();
    PluginState {
        version: env!("CARGO_PKG_VERSION").into(),
        params,
        fields: controls.serialize_fields(),
    }
}

fn scoped_state(state: &PluginState, prefix: &str) -> PluginState {
    fn scope<T: Clone>(map: &BTreeMap<String, T>, prefix: &str) -> BTreeMap<String, T> {
        map.iter()
            .filter_map(|(key, value)| Some((key.strip_prefix(prefix)?.into(), value.clone())))
            .collect()
    }
    PluginState {
        version: env!("CARGO_PKG_VERSION").into(),
        params: scope(&state.params, prefix),
        fields: scope(&state.fields, prefix),
    }
}

fn merge<T>(target: &mut BTreeMap<String, T>, source: BTreeMap<String, T>, prefix: &str) {
    for (key, value) in source {
        if let Some(destination) = target.get_mut(&format!("{prefix}{key}")) {
            *destination = value;
        }
    }
}

fn set_name(state: &mut PluginState, name: &str) {
    if let Ok(value) = serde_json::to_string(name) {
        state.fields.insert(PRESET_NAME.into(), value);
    }
}

fn apply(
    host: &dyn GuiContext,
    prefix: &str,
    mut preset: PluginState,
    name: &str,
) -> io::Result<()> {
    let mut parent = host.get_state();
    if !parent.params.keys().any(|key| key.starts_with(prefix)) {
        return Err(invalid("The host has no Original Hyacinth state to restore."));
    }
    set_name(&mut preset, name);
    merge(&mut parent.params, preset.params, prefix);
    merge(&mut parent.fields, preset.fields, prefix);
    host.set_state(parent);
    Ok(())
}

fn validate_patch(patch: PresetFile) -> io::Result<PluginState> {
    if patch.format != FORMAT || patch.version != FORMAT_VERSION || patch.state.params.is_empty() {
        return Err(invalid(
            "This file is not a supported Original Hyacinth preset.",
        ));
    }
    let controls = HyacinthUltraControls::default();
    // A partial version 1 patch without an engine field used Memory Material.
    configure(&controls.engine(0).engine, Engine::Memory as i32);
    let mut state = read_controls(&controls);
    let bounds = controls
        .param_map()
        .into_iter()
        .map(|(id, ptr, _)| {
            // These read-only conversions point into the defaults held above.
            (id, unsafe {
                (ptr.preview_plain(0.), ptr.preview_plain(1.))
            })
        })
        .collect::<BTreeMap<_, _>>();
    for (key, value) in patch.state.params {
        let Some(target) = state.params.get_mut(&key) else {
            continue;
        };
        let (min, max) = bounds[&key];
        let accepted = match (&*target, &value) {
            (ParamValue::F32(_), ParamValue::F32(v)) => v.is_finite() && (min..=max).contains(v),
            (ParamValue::I32(_), ParamValue::I32(v)) => (min..=max).contains(&(*v as f32)),
            (ParamValue::Bool(_), ParamValue::Bool(_)) => true,
            (ParamValue::String(_), ParamValue::String(_)) => true,
            _ => false,
        };
        if !accepted {
            return Err(invalid(&format!("Invalid value for {key}.")));
        }
        *target = value;
    }
    for (key, value) in patch.state.fields {
        if let Some(target) = state.fields.get_mut(&key) {
            if serde_json::from_str::<serde_json::Value>(&value).is_err() {
                return Err(invalid(&format!("Invalid saved field {key}.")));
            }
            *target = value;
        }
    }
    Ok(state)
}

fn configure<P: Param>(parameter: &P, value: P::Plain) {
    // Factory controls are private to this call and have not been given to a host.
    unsafe {
        parameter
            .as_ptr()
            .set_normalized_value(parameter.preview_normalized(value))
    };
}

fn lane(
    controls: &HyacinthUltraControls,
    index: usize,
    engine: Engine,
    level: f32,
    pan: f32,
    route: i32,
) {
    configure(&controls.engine(index).engine, engine as i32);
    configure(&controls.oscillators[index].enabled, true);
    configure(&controls.oscillators[index].level, level);
    configure(&controls.oscillators[index].pan, pan);
    configure(&controls.oscillators[index].route, route);
}

fn filter(controls: &HyacinthUltraControls, index: usize, cutoff: f32, resonance: f32) {
    let f = &controls.filters[index];
    configure(&f.enabled, true);
    configure(&f.cutoff, cutoff);
    configure(&f.resonance, resonance);
}

fn route(
    controls: &HyacinthUltraControls,
    index: usize,
    source: usize,
    target: usize,
    amount: f32,
) {
    debug_assert!(source < SOURCE_LABELS.len() && target < TARGET_LABELS.len());
    let r = &controls.routes[index];
    configure(&r.source, source as i32);
    configure(&r.target, target as i32);
    configure(&r.amount, amount);
}

fn envelope(
    controls: &HyacinthUltraControls,
    index: usize,
    [attack, decay, sustain, release]: [f32; 4],
) {
    let env = &controls.envelopes[index];
    configure(&env.attack, attack);
    configure(&env.decay, decay);
    configure(&env.sustain, sustain);
    configure(&env.release, release);
}

fn voice_envelope(
    controls: &HyacinthUltraControls,
    row: usize,
    envelope: usize,
    lane: usize,
    amount: f32,
) {
    let route = &controls.routes[row];
    configure(&route.source, (envelope + 1) as i32);
    // Each engine's output control shapes its MIDI voices independently.
    let engine = Engine::from_index(controls.engine(lane).engine.value() as usize);
    let target = (0..hyacinth_dsp::graph::specs(engine as usize).len())
        .find(|parameter| engine_target_is_output(engine, *parameter))
        .and_then(|parameter| engine_target(lane, engine, parameter))
        .expect("preset voice envelope needs an output destination");
    configure(&route.engine_target, target as i32);
    configure(&route.amount, amount);
}

fn configured_factory(index: usize) -> HyacinthUltraControls {
    let c = HyacinthUltraControls::default();
    match index {
        1 => ultra_factory_sounds::felt_and_air(&c),
        2 => ultra_factory_sounds::forest_chimes(&c),
        3 => ultra_factory_sounds::magnetic_glass(&c),
        4 => ultra_factory_sounds::winter_canopy(&c),
        5 => ultra_factory_sounds::after_the_ember(&c),
        6 => configure(&c.engine(0).engine, Engine::Memory as i32),
        7 => ultra_factory_sounds::velvet_bass(&c),
        8 => ultra_factory_sounds::prism_pluck(&c),
        9 => ultra_factory_sounds::glass_keys(&c),
        10 => ultra_factory_sounds::neon_drift(&c),
        11 => ultra_factory_sounds::feral_circuit(&c),
        _ => {}
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DisplayState, EmbeddedHyacinthUltra};
    use std::sync::Arc;

    #[test]
    fn factory_library_is_serializable_and_only_restores_its_scope() {
        for index in 0..FACTORY.len() {
            let controls = configured_factory(index);
            let state = read_controls(&controls);
            let encoded = serde_json::to_vec(&PresetFile {
                format: FORMAT.into(),
                version: 1,
                state: state.clone(),
            })
            .unwrap();
            let validated = validate_patch(serde_json::from_slice(&encoded).unwrap()).unwrap();
            assert_eq!(state.params.len(), validated.params.len());
            let mut target = BTreeMap::from([
                ("h1_hu_master".into(), ParamValue::F32(0.3)),
                ("u1_hu_master".into(), ParamValue::F32(0.7)),
            ]);
            merge(&mut target, validated.params, "h1_");
            assert!(
                matches!(target["h1_hu_master"], ParamValue::F32(x) if x == controls.master.value())
            );
            assert!(matches!(target["u1_hu_master"], ParamValue::F32(x) if x == 0.7));
        }
    }

    #[test]
    fn initialize_and_legacy_patch_defaults_use_the_intended_engines() {
        let default_state = read_controls(&HyacinthUltraControls::default());
        let initialize = read_controls(&configured_factory(0));
        assert!(
            matches!(initialize.params["engine"], ParamValue::I32(engine) if engine == Engine::Learning as i32)
        );
        assert_eq!(
            serde_json::to_value(&initialize).unwrap(),
            serde_json::to_value(&default_state).unwrap(),
        );

        let mut memory = default_state;
        memory
            .params
            .insert("engine".into(), ParamValue::I32(Engine::Memory as i32));
        assert_eq!(
            serde_json::to_value(read_controls(&configured_factory(6))).unwrap(),
            serde_json::to_value(&memory).unwrap(),
        );

        let mut legacy = initialize;
        legacy.params.remove("engine");
        let restored = validate_patch(PresetFile {
            format: FORMAT.into(),
            version: FORMAT_VERSION,
            state: legacy,
        })
        .unwrap();
        assert!(
            matches!(restored.params["engine"], ParamValue::I32(engine) if engine == Engine::Memory as i32)
        );
    }

    #[test]
    fn factory_presets_produce_finite_audio_from_midi() {
        let mut learning_renders = Vec::<(&str, Vec<[f32; 2]>)>::new();
        for (index, (name, _)) in FACTORY.iter().enumerate() {
            let controls = Arc::new(configured_factory(index));
            let mut audio = EmbeddedHyacinthUltra::new(
                controls,
                std::array::from_fn(|_| Arc::new(DisplayState::default())),
                48_000.,
                true,
                256,
            )
            .unwrap();
            audio.begin_block(120.);
            audio.event(NoteEvent::NoteOn {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 60,
                velocity: 0.82,
            });
            let latency = audio.latency_samples() as usize;
            let mut peak = 0.0_f32;
            let mut rendered = Vec::new();
            for frame in 0..latency + 12_288 {
                if frame > 0 && frame % 256 == 0 {
                    audio.begin_block(120.);
                }
                let stereo = audio.frame();
                for sample in stereo {
                    assert!(sample.is_finite(), "{name} produced nonfinite audio");
                    peak = peak.max(sample.abs());
                }
                if frame >= latency {
                    rendered.push(stereo);
                }
            }
            assert!(peak > 1e-7, "{name} was silent");

            if factory_engines(index).starts_with("Learning Oscillator") {
                assert!((0.001..1.0).contains(&peak), "{name} peaked at {peak}");
                for (other, samples) in &learning_renders {
                    let distance = rendered
                        .iter()
                        .zip(samples)
                        .map(|(a, b)| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2))
                        .sum::<f32>()
                        / (2 * rendered.len()) as f32;
                    assert!(distance > 1e-6, "{name} rendered like {other}");
                }
                learning_renders.push((name, rendered));
            }
        }
    }
}

#[cfg(test)]
#[path = "ultra_factory_sound_tests.rs"]
mod sound_tests;
