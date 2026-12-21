//! Connections belong to physical module identities, never chain positions.
use mirror_rack_modulation::{Offsets, Signals, SOURCE_COUNT};
use nih_plug::{prelude::*, wrapper::state::ParamValue};
use std::sync::{Arc, atomic::{AtomicU32, Ordering}};

pub fn supports_local(_slot: usize) -> bool { false }

// Physical slots stay reserved so a saved link never targets another module.
pub fn supported_ports(from: usize, _source: u32, to: usize, _target: u32) -> bool {
    use crate::rack::{retired, SLOT_COUNT};
    !retired(from % SLOT_COUNT) && !retired(to % SLOT_COUNT)
}

pub const ROUTES: usize = 32;
pub const MODULES: usize = 2*crate::rack::SLOT_COUNT;

#[derive(Params)]
pub struct Link {
    display_offset: AtomicU32,
    #[id = "link_enabled"]
    pub enabled: BoolParam,
    #[id = "link_source_module"]
    pub source_module: IntParam,
    #[id = "link_source"]
    pub source: IntParam,
    #[id = "link_target_module"]
    pub target_module: IntParam,
    #[id = "link_target"]
    pub target: IntParam,
    #[id = "link_depth"]
    pub depth: FloatParam,
    #[id = "link_source_generation"]
    pub source_generation: IntParam,
    #[id = "link_target_generation"]
    pub target_generation: IntParam,
}

impl Link {
    pub fn supported_ports(&self) -> bool {
        supported_ports(
            self.source_module.value() as usize, self.source.value() as u32,
            self.target_module.value() as usize, self.target.value() as u32,
        )
    }
}

fn integer(name: &str, max: i32) -> IntParam {
    IntParam::new(name, 0, IntRange::Linear { min: 0, max })
        .hide()
        .non_automatable()
}
impl Default for Link {
    fn default() -> Self {
        Self {
            display_offset: AtomicU32::default(),
            enabled: BoolParam::new("Enable rack connection", false).hide(),
            source_module: integer("Source module", (MODULES-1) as i32),
            source: integer("Source signal", 63),
            target_module: integer("Destination module", (MODULES-1) as i32),
            target: integer("Destination", 131071),
            depth: FloatParam::new(
                "Connection depth",
                1.,
                FloatRange::Linear { min: -1., max: 1. },
            ),
            source_generation: integer("Source identity", i32::MAX),
            target_generation: integer("Destination identity", i32::MAX),
        }
    }
}
#[derive(Params)]
pub struct Generation {
    #[id = "link_generation"]
    pub value: IntParam,
}
impl Default for Generation {
    fn default() -> Self {
        Self {
            value: integer("Module identity", i32::MAX),
        }
    }
}
#[derive(Params)]
pub struct Connections {
    #[nested(array, group = "Rack connections")]
    pub routes: [Link; ROUTES],
    #[nested(array)]
    pub generations: [Generation; MODULES],
}
impl Default for Connections {
    fn default() -> Self {
        Self {
            routes: std::array::from_fn(|_| Link::default()),
            generations: std::array::from_fn(|_| Generation::default()),
        }
    }
}
pub fn set<P: Param>(setter: &ParamSetter<'_>, parameter: &P, value: P::Plain) {
    setter.begin_set_parameter(parameter);
    setter.set_parameter(parameter, value);
    setter.end_set_parameter(parameter);
}
impl Connections {
    pub fn generations(&self) -> [u32; MODULES] {
        std::array::from_fn(|slot| self.generations[slot].value.value() as u32)
    }
    pub fn display_routes(&self) -> Vec<(usize, u32, f32)> {
        let generations = self.generations();
        self.routes.iter().filter_map(|row| {
            let source = row.source_module.value() as usize;
            let target = row.target_module.value() as usize;
            (row.enabled.value() && row.supported_ports()
                && generations[source] == row.source_generation.value() as u32
                && generations[target] == row.target_generation.value() as u32)
                .then(|| (target, row.target.value() as u32, f32::from_bits(row.display_offset.load(Ordering::Relaxed))))
        }).collect()
    }
    pub fn connected(&self, slot: usize) -> (usize, usize) {
        let generations = self.generations();
        let valid = |row: &&Link| {
            row.enabled.value() && row.supported_ports()
                && (row.source_module.value() != row.target_module.value() || supports_local(row.source_module.value() as usize))
                && row.source_generation.value() as u32
                    == generations[row.source_module.value() as usize]
                && row.target_generation.value() as u32
                    == generations[row.target_module.value() as usize]
        };
        (
            self.routes
                .iter()
                .filter(valid)
                .filter(|row| row.source_module.value() as usize == slot)
                .count(),
            self.routes
                .iter()
                .filter(valid)
                .filter(|row| row.target_module.value() as usize == slot)
                .count(),
        )
    }
    pub fn connect(
        &self,
        request: &mirror_rack_modulation::ui::ConnectionRequest,
        context: &dyn GuiContext,
    ) -> bool {
        if request.source_slot >= MODULES
            || request.target_slot >= MODULES
            || (request.source_slot == request.target_slot && !supports_local(request.source_slot))
            || request.source >= SOURCE_COUNT as u32
            || !supported_ports(request.source_slot, request.source, request.target_slot, request.target)
        {
            return false;
        }
        let generations = self.generations();
        if generations[request.source_slot] != request.source_generation
            || generations[request.target_slot] != request.target_generation
        {
            return false;
        }
        if self.routes.iter().any(|r| {
            r.enabled.value()
                && r.source_generation.value() as u32 == request.source_generation
                && r.target_generation.value() as u32 == request.target_generation
                && r.source_module.value() == request.source_slot as i32
                && r.source.value() == request.source as i32
                && r.target_module.value() == request.target_slot as i32
                && r.target.value() == request.target as i32
        }) {
            return true;
        }
        let Some(row) = self.routes.iter().find(|row| !row.enabled.value()) else {
            return false;
        };
        let setter = ParamSetter::new(context);
        set(&setter, &row.enabled, false);
        row.display_offset.store(0, Ordering::Relaxed);
        set(&setter, &row.source_module, request.source_slot as i32);
        set(&setter, &row.target_module, request.target_slot as i32);
        set(&setter, &row.source, request.source as i32);
        set(&setter, &row.target, request.target as i32);
        set(
            &setter,
            &row.source_generation,
            request.source_generation as i32,
        );
        set(
            &setter,
            &row.target_generation,
            request.target_generation as i32,
        );
        set(&setter, &row.depth, 1.);
        set(&setter, &row.enabled, true);
        true
    }
    pub fn invalidate(&self, slot: usize, context: &dyn GuiContext) {
        let setter = ParamSetter::new(context);
        for row in &self.routes {
            if row.source_module.value() as usize == slot
                || row.target_module.value() as usize == slot
            {
                set(&setter, &row.enabled, false);
            }
        }
        set(
            &setter,
            &self.generations[slot].value,
            self.generations[slot]
                .value
                .value()
                .checked_add(1)
                .unwrap_or(0),
        );
    }
    pub fn invalidate_state(state: &mut PluginState, slot: usize) {
        let generation = format!("link_generation_{}", slot + 1);
        let previous = match state.params.get(&generation) {
            Some(ParamValue::I32(value)) => *value,
            _ => 0,
        };
        state.params.insert(
            generation,
            ParamValue::I32(previous.checked_add(1).unwrap_or(0)),
        );
        for row in 1..=ROUTES {
            let touched = ["link_source_module", "link_target_module"].iter().any(|prefix|
                matches!(state.params.get(&format!("{prefix}_{row}")), Some(ParamValue::I32(value)) if *value == slot as i32));
            if touched {
                state
                    .params
                    .insert(format!("link_enabled_{row}"), ParamValue::Bool(false));
            }
        }
    }
    pub fn clear_legacy_state(state: &mut PluginState) {
        for row in 1..=ROUTES {
            state
                .params
                .entry(format!("link_enabled_{row}"))
                .or_insert(ParamValue::Bool(false));
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Active {
    source_slot: usize,
    source: usize,
    target_slot: usize,
    target: u32,
    depth: f32,
}
pub struct Runtime {
    active: [Active; ROUTES],
    count: usize,
    previous: [Signals; MODULES],
    generations: [u32; MODULES],
}
impl Default for Runtime {
    fn default() -> Self {
        Self {
            active: [Active::default(); ROUTES],
            count: 0,
            previous: [[0.; SOURCE_COUNT]; MODULES],
            generations: [0; MODULES],
        }
    }
}
impl Runtime {
    pub fn reset(&mut self) {
        self.previous = [[0.; SOURCE_COUNT]; MODULES];
    }
    pub fn prepare(&mut self, controls: &Connections, enabled: [bool; MODULES]) {
        self.count = 0;
        let generations = controls.generations();
        for slot in 0..MODULES {
            if generations[slot] != self.generations[slot] {
                self.previous[slot].fill(0.);
            }
        }
        self.generations = generations;
        for row in &controls.routes {
            if !row.enabled.value() {
                continue;
            }
            let source_slot = row.source_module.value() as usize;
            let target_slot = row.target_module.value() as usize;
            let source = row.source.value() as usize;
            let depth = row.depth.value();
            if source_slot >= MODULES
                || target_slot >= MODULES
                || source >= SOURCE_COUNT
                || !row.supported_ports()
                || !depth.is_finite()
                || !enabled[source_slot]
                || !enabled[target_slot]
                || row.source_generation.value() as u32 != generations[source_slot]
                || row.target_generation.value() as u32 != generations[target_slot]
            {
                row.display_offset.store(0, Ordering::Relaxed);
                continue;
            }
            row.display_offset.store((self.previous[source_slot][source] * depth).to_bits(), Ordering::Relaxed);
            self.active[self.count] = Active {
                source_slot,
                source,
                target_slot,
                target: row.target.value() as u32,
                depth,
            };
            self.count += 1;
        }
        for (slot, on) in enabled.into_iter().enumerate() {
            if !on {
                self.previous[slot].fill(0.);
            }
        }
    }
    pub fn edges(&self) -> impl Iterator<Item=(usize,usize)> + '_ {
        self.active[..self.count].iter().map(|r|(r.source_slot,r.target_slot))
    }
    pub fn for_slot(&self, slot: usize, previous: Option<&[Signals;MODULES]>) -> Offsets {
        let history=previous.unwrap_or(&self.previous);
        let mut offsets=Offsets::default();
        for link in &self.active[..self.count] {
            if link.target_slot==slot {
                offsets.add(link.target,history[link.source_slot][link.source]*link.depth);
            }
        }
        offsets
    }
    pub fn offsets(&self) -> [Offsets; MODULES] {
        let mut offsets = [Offsets::default(); MODULES];
        for link in &self.active[..self.count] {
            offsets[link.target_slot].add(
                link.target,
                self.previous[link.source_slot][link.source] * link.depth,
            );
        }
        offsets
    }
    pub fn publish(&mut self, signals: [Signals; MODULES]) {
        self.previous = signals.map(|s| s.map(mirror_rack_modulation::finite));
    }
}

pub struct ModuleContext {
    pub parent: Arc<dyn GuiContext>,
    pub slot: usize,
}
impl GuiContext for ModuleContext {
    fn plugin_api(&self) -> PluginApi {
        self.parent.plugin_api()
    }
    fn request_resize(&self) -> bool {
        self.parent.request_resize()
    }
    unsafe fn raw_begin_set_parameter(&self, p: ParamPtr) {
        unsafe { self.parent.raw_begin_set_parameter(p) }
    }
    unsafe fn raw_set_parameter_normalized(&self, p: ParamPtr, v: f32) {
        unsafe { self.parent.raw_set_parameter_normalized(p, v) }
    }
    unsafe fn raw_end_set_parameter(&self, p: ParamPtr) {
        unsafe { self.parent.raw_end_set_parameter(p) }
    }
    fn get_state(&self) -> PluginState {
        self.parent.get_state()
    }
    fn set_state(&self, mut state: PluginState) {
        Connections::invalidate_state(&mut state, self.slot);
        self.parent.set_state(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn value<P: Param>(param: &P, v: P::Plain) {
        unsafe {
            param
                .as_ptr()
                .set_normalized_value(param.preview_normalized(v));
        }
    }
    fn linked() -> Connections {
        let c = Connections::default();
        let row = &c.routes[0];
        value(&row.source_module, 2);
        value(&row.source, 4);
        value(&row.target_module, 3);
        value(&row.target, 4);
        value(&row.depth, 0.5);
        value(&row.enabled, true);
        c
    }
    #[test]
    fn feedback_reads_previous_frame_independently_of_chain_order() {
        let c = linked();
        let mut r = Runtime::default();
        r.prepare(&c, [true; MODULES]);
        assert!(r.offsets().iter().all(Offsets::is_empty));
        let mut signals = [[0.; SOURCE_COUNT]; MODULES];
        signals[2][4] = -0.8;
        r.publish(signals);
        assert_eq!(r.offsets()[3].get(4), -0.4);
        r.prepare(&c, [true; MODULES]);
        assert_eq!(c.display_routes(), vec![(3, 4, -0.4)]);
        assert_eq!(c.routes[0].depth.value(), 0.5);
        value(&c.generations[2].value, 1);
        r.prepare(&c, [true; MODULES]);
        assert!(
            r.offsets()[3].is_empty(),
            "stale source generations must stop immediately"
        );
        assert!(c.display_routes().is_empty());
    }
    #[test]
    fn disabled_slots_and_removed_routes_leave_no_modulation() {
        let c = linked();
        let mut r = Runtime::default();
        r.prepare(&c, [true; MODULES]);
        let mut signals = [[0.; SOURCE_COUNT]; MODULES];
        signals[2][4] = 1.;
        r.publish(signals);
        r.prepare(&c, std::array::from_fn(|slot|slot!=2));
        assert!(r.offsets()[3].is_empty());
        value(&c.routes[0].enabled, false);
        r.prepare(&c, [true; MODULES]);
        assert!(r.offsets()[3].is_empty());
    }
    #[test]
    fn stable_parameter_ids_and_module_invalidation_roundtrip() {
        let c = linked();
        let mut state = PluginState {
            version: "test".into(),
            params: Default::default(),
            fields: Default::default(),
        };
        for (id, p, _) in c.param_map() {
            let v = unsafe {
                match p {
                    ParamPtr::IntParam(p) => ParamValue::I32((*p).value()),
                    ParamPtr::FloatParam(p) => ParamValue::F32((*p).value()),
                    ParamPtr::BoolParam(p) => ParamValue::Bool((*p).value()),
                    _ => unreachable!(),
                }
            };
            assert!(state.params.insert(id, v).is_none());
        }
        assert!(matches!(
            state.params["link_source_module_1"],
            ParamValue::I32(2)
        ));
        assert!(matches!(
            state.params["link_target_module_1"],
            ParamValue::I32(3)
        ));
        Connections::invalidate_state(&mut state, 2);
        assert!(matches!(
            state.params["link_enabled_1"],
            ParamValue::Bool(false)
        ));
        assert!(matches!(
            state.params["link_generation_3"],
            ParamValue::I32(1)
        ));
        let encoded = serde_json::to_vec(&state).unwrap();
        let restored: PluginState = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(restored.params.len(), state.params.len());
    }
    #[test]
    fn old_rack_presets_explicitly_clear_new_connections() {
        let mut old = PluginState {
            version: "old".into(),
            params: Default::default(),
            fields: Default::default(),
        };
        Connections::clear_legacy_state(&mut old);
        assert!((1..=ROUTES).all(|row| matches!(
            old.params[&format!("link_enabled_{row}")],
            ParamValue::Bool(false)
        )));
    }
    struct Host(Mutex<PluginState>);
    impl GuiContext for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            true
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, p: ParamPtr, v: f32) {
            unsafe {
                p.set_normalized_value(v);
            }
        }
        unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
        fn get_state(&self) -> PluginState {
            self.0.lock().unwrap().clone()
        }
        fn set_state(&self, s: PluginState) {
            *self.0.lock().unwrap() = s;
        }
    }
    #[test]
    fn identical_module_preset_reload_invalidates_cross_connections() {
        let mut state = PluginState {
            version: "x".into(),
            params: Default::default(),
            fields: Default::default(),
        };
        state
            .params
            .insert("link_enabled_1".into(), ParamValue::Bool(true));
        state
            .params
            .insert("link_source_module_1".into(), ParamValue::I32(2));
        state
            .params
            .insert("link_target_module_1".into(), ParamValue::I32(3));
        let host = Arc::new(Host(Mutex::new(state)));
        let module = ModuleContext {
            parent: host.clone(),
            slot: 2,
        };
        module.set_state(module.get_state());
        assert!(matches!(
            host.get_state().params["link_enabled_1"],
            ParamValue::Bool(false)
        ));
        let stale = mirror_rack_modulation::ui::ConnectionRequest {
            source_slot: 2,
            source: 4,
            target_slot: 3,
            target: 4,
            source_generation: 0,
            target_generation: 0,
        };
        let c = linked();
        value(&c.generations[2].value, 1);
        assert!(!c.connect(&stale, host.as_ref()));
    }
}
