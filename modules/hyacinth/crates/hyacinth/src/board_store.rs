use crate::{worker::Settings, Controls};
use hyacinth_dsp::{
    engines::{Engine, PARAMS},
    graph::{self, GraphPatch, Slot},
};
use nih_plug::{params::persist::PersistentField, prelude::ParamSetter};
use std::sync::{
    atomic::{AtomicU64, AtomicUsize, Ordering},
    Arc, RwLock,
};

#[derive(Clone, Default)]
pub struct BoardStore(Arc<BoardInner>);
#[derive(Default)]
struct BoardInner {
    patch: RwLock<Option<GraphPatch>>,
    revision: AtomicU64,
    front_plus_one: AtomicUsize,
}
impl BoardStore {
    pub fn revision(&self) -> u64 {
        self.0.revision.load(Ordering::Acquire)
    }
    pub fn active(&self, engine: Engine) -> bool {
        self.0.front_plus_one.load(Ordering::Acquire) == engine as usize + 1
    }
    pub fn snapshot(&self) -> Option<GraphPatch> {
        self.0.patch.read().unwrap().clone()
    }
    pub fn replace(&self, mut patch: Option<GraphPatch>) -> Result<(), String> {
        if let Some(g) = &mut patch {
            complete_params(g)?;
        }
        let front = patch
            .as_ref()
            .and_then(|g| g.slots.iter().find(|s| s.id == 0))
            .map_or(0, |s| s.engine + 1);
        let mut lock = self.0.patch.write().unwrap();
        *lock = patch;
        self.0.front_plus_one.store(front, Ordering::Release);
        self.0.revision.fetch_add(1, Ordering::Release);
        Ok(())
    }
}
impl<'a> PersistentField<'a, Option<GraphPatch>> for BoardStore {
    fn set(&self, patch: Option<GraphPatch>) {
        if self.replace(patch).is_err() {
            let _ = self.replace(None);
        }
    }
    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Option<GraphPatch>) -> R,
    {
        f(&self.0.patch.read().unwrap())
    }
}

/// A version-one patch may omit trailing controls. Materialize their declared
/// defaults before indexing editor widgets or restoring DAW parameters.
pub fn complete_params(g: &mut GraphPatch) -> Result<(), String> {
    g.validate()?;
    for s in &mut g.slots {
        s.params.extend(
            graph::specs(s.engine)[s.params.len()..]
                .iter()
                .map(|p| p.default),
        );
    }
    Ok(())
}

pub fn plain_values(s: Settings) -> [f64; PARAMS] {
    if s.engine != Engine::Memory {
        return s.patch.values;
    }
    let p = s.material;
    let mut values = [0.; PARAMS];
    values[..8].copy_from_slice(&[
        p.sustain as u8 as f64,
        p.rate,
        p.drive,
        p.yield_resistance,
        p.coupling,
        p.recovery,
        p.loss,
        p.level,
    ]);
    values
}

pub fn from_current(c: &Controls, e: Engine, preview: Option<&[Option<f32>; 24]>) -> GraphPatch {
    let mut g = GraphPatch::default();
    let mut s = Slot::new(0, e as usize);
    let seed = c
        .seeds
        .read()
        .unwrap()
        .get(e as usize)
        .copied()
        .unwrap_or(s.seed);
    let params = plain_values(Settings {
                    rate_lock: c.rate_lock.value(),
        voices: 0,
        voice_amp: None,
        free_note: None,
        engine: e,
        patch: c.engines.patch(e, seed),
        material: c.dsp(),
        running: false,
        epoch: 0,
        rhythm: *c.rhythm.read().unwrap(),
    });
    s.params = params[..graph::specs(e as usize).len()].to_vec();
    if let Some(v) = preview.filter(|_| e != Engine::Memory) {
        for (p, val) in s.params.iter_mut().zip(v) {
            if let Some(val) = val {
                *p = *val as f64;
            }
        }
    }
    for (v, spec) in s.params.iter_mut().zip(graph::specs(e as usize)) {
        *v = v.clamp(spec.lo, spec.hi);
        if !spec.choices.is_empty() {
            *v = v.round();
        }
    }
    s.seed = seed;
    s.rhythm = *c.rhythm.read().unwrap();
    g.layers = 1;
    g.name = e.name().to_string();
    g.slots = vec![s];
    g.routes.clear();
    g.faces.clear();
    g
}
pub fn host_face(c: &Controls, e: Engine, index: usize) -> f64 {
    let value = if e == Engine::Memory {
        if index == 0 {
            c.sustain.value() as u8 as f64
        } else {
            c.floats()[index - 1].value() as f64
        }
    } else {
        c.engines.floats(e)[index].value() as f64
    };
    graph::normalize(e as usize, index, value)
}
pub fn host_face_gesture(c: &Controls, e: Engine, index: usize, setter: &ParamSetter, begin: bool) {
    if e == Engine::Memory && index == 0 {
        if begin {setter.begin_set_parameter(&c.sustain);} else {setter.end_set_parameter(&c.sustain);}
    } else {
        let p=if e==Engine::Memory {c.floats()[index-1]} else {c.engines.floats(e)[index]};
        if begin {setter.begin_set_parameter(p);} else {setter.end_set_parameter(p);}
    }
}
pub fn set_host_face(c: &Controls, e: Engine, index: usize, norm: f64, setter: &ParamSetter) {
    set_host_face_during_gesture(c,e,index,norm,setter,false);
}
pub fn set_host_face_during_gesture(c: &Controls, e: Engine, index: usize, norm: f64, setter: &ParamSetter, gesturing: bool) {
    let value = graph::denormalize(e as usize, index, norm);
    if !gesturing {host_face_gesture(c,e,index,setter,true);}
    if e == Engine::Memory && index == 0 {setter.set_parameter(&c.sustain,value>=0.5);}
    else {
        let p=if e==Engine::Memory {c.floats()[index-1]} else {c.engines.floats(e)[index]};
        setter.set_parameter(p,value as f32);
    }
    if !gesturing {host_face_gesture(c,e,index,setter,false);}
}
pub fn captured_value(g: &GraphPatch, s: &Slot, index: usize) -> f64 {
    g.faces.iter().find(|face| face.index == index).map_or_else(
        || graph::normalize(s.engine, index, s.params[index]),
        |face| face.value,
    )
}
