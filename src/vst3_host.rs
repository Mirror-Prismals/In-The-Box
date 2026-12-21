//! External processors live in the rack, never in Mirror's plug-in graph.
//! Indexing a directory does not execute its plug-ins. Only an explicit selection
//! or a restored class in an installed VST3 module can create an instance.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use mirror_rack_modulation::{Offsets, Signals, INPUT_AMPLITUDE, OUTPUT_AUDIO};
use nih_plug::{params::persist::PersistentField, prelude::*};
use serde::{Deserialize, Serialize};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering::*},
        Arc, Mutex,
    },
};

pub const FIRST: usize = 15;
pub const COUNT: usize = 5;
pub const BLOCK: usize = 32;
pub const MAX_DELAY: usize = 65536;
const MAX_STATE: usize = 8 << 20;

#[repr(C)]
struct Message {
    status: i32,
    note: i32,
    velocity: i32,
    offset: i32,
}
#[repr(C)]
struct Point {
    id: u32,
    offset: i32,
    value: f64,
}
type Ptr = *mut c_void;
extern "C" {
    fn itb_vst_list(
        path: *const c_char,
        cb: unsafe extern "C" fn(Ptr, *const c_char, *const c_char),
        user: Ptr,
    ) -> bool;
    fn itb_vst_open(
        path: *const c_char,
        uid: *const c_char,
        rate: f64,
        bytes: *const u8,
        size: usize,
        cb: unsafe extern "C" fn(Ptr, u32, *const c_char, f64, i32),
        user: Ptr,
        meta: *mut u32,
    ) -> Ptr;
    fn itb_vst_close(p: Ptr);
    fn itb_vst_reset(p: Ptr);
    fn itb_vst_run(
        p: Ptr,
        input: *const f32,
        output: *mut f32,
        points: *const Point,
        n: usize,
        midi: *const Message,
        m: usize,
        tempo: f64,
        position: i64,
        playing: bool,
        frames: i32,
    ) -> bool;
    fn itb_vst_save(p: Ptr, cb: unsafe extern "C" fn(Ptr, *const u8, usize), user: Ptr);
}
type Listing = Vec<(String, String)>;
unsafe extern "C" fn item(user: Ptr, k: *const c_char, v: *const c_char) {
    let text = |p| CStr::from_ptr(p).to_string_lossy().into_owned();
    (*user.cast::<Listing>()).push((text(k), text(v)));
}
fn list(file: Option<&str>) -> Listing {
    let mut rows = Listing::new();
    let path = file.map(CString::new).transpose().ok().flatten();
    unsafe {
        itb_vst_list(
            path.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            item,
            (&mut rows as *mut Listing).cast(),
        );
    }
    rows
}
pub fn installed() -> Listing {
    let mut files = list(None);
    files.retain_mut(|(path, name)| {
        let Some(stem) = Path::new(path).file_stem().and_then(|s| s.to_str()) else {
            return false;
        };
        if stem.eq_ignore_ascii_case("In the Box") {
            return false;
        }
        *name = stem.to_owned();
        true
    });
    files.sort_by_cached_key(|(_, n)| n.to_lowercase());
    files.dedup();
    files
}
pub fn classes(path: &str) -> Listing {
    list(Some(path))
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Patch {
    pub file: String,
    pub uid: String,
    pub name: String,
    // Position in this list is the permanent rack destination. Do not truncate
    // native VST ParamIDs to the rack's smaller destination field.
    params: Vec<(u32, f64)>,
    state: String,
}
impl Patch {
    pub fn new(path: &str, uid: String, name: String) -> Self {
        Self {
            file: Path::new(path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            uid,
            name,
            ..Default::default()
        }
    }
}
type Document = [Option<Patch>; COUNT];
pub fn valid_doc(s: &str) -> bool {
    serde_json::from_str::<Document>(s).is_ok_and(|doc| {
        doc.iter().flatten().all(|p| {
            p.params.len() <= 32768
                && p.params.iter().all(|(_, v)| (0.0..=1.0).contains(v))
                && p.state.len() <= MAX_STATE * 2
                && STANDARD
                    .decode(&p.state)
                    .is_ok_and(|b| b.len() <= MAX_STATE)
        })
    })
}
pub struct Parameter {
    pub id: u32,
    pub label: String,
    pub steps: i32,
    base: AtomicU32,
    dirty: AtomicBool,
    edits: Arc<AtomicBool>,
}
impl Parameter {
    pub fn value(&self) -> f32 {
        f32::from_bits(self.base.load(Relaxed))
    }
    pub fn set(&self, v: f32) {
        self.base.store(v.clamp(0., 1.).to_bits(), Relaxed);
        self.dirty.store(true, Release);
        self.edits.store(true, Release);
    }
}
type ParamsList = Vec<Option<Parameter>>;
unsafe extern "C" fn parameter(user: Ptr, id: u32, label: *const c_char, v: f64, steps: i32) {
    let label = CStr::from_ptr(label).to_string_lossy().into_owned();
    let (found, edits) = &mut *user.cast::<(Vec<Parameter>, Arc<AtomicBool>)>();
    found.push(Parameter {
        edits: edits.clone(),
        id,
        label: if label.is_empty() {
            format!("Parameter {id}")
        } else {
            label
        },
        steps,
        base: AtomicU32::new((v as f32).to_bits()),
        dirty: AtomicBool::new(false),
    });
}
unsafe extern "C" fn capture(user: Ptr, data: *const u8, len: usize) {
    *user.cast::<String>() = STANDARD.encode(std::slice::from_raw_parts(data, len));
}
// Hold the module through IPlugView::removed even when a preset or host
// replaces its processor while the native window is open.
struct Native(Ptr);
unsafe impl Send for Native {}
unsafe impl Sync for Native {}
impl Drop for Native {
    fn drop(&mut self) {
        unsafe { itb_vst_close(self.0) }
    }
}
struct Instance {
    native: Arc<Native>,
    params: Arc<ParamsList>,
    points: Vec<Point>,
    edits: Arc<AtomicBool>,
    through: crate::real_summer::StereoDelay,
}
// The instance is owned by one slot. The UI/host can replace it only while
// holding the slot mutex. Audio takes a nonblocking lease once per 32 frames.
#[derive(Default)]
struct Contents {
    patch: Option<Patch>,
    instance: Option<Instance>,
    error: String,
}
#[derive(Default)]
pub struct Slot {
    content: Mutex<Contents>,
    // Drawing a meter, route or label must never contend with the audio lease.
    display: Mutex<(String, Arc<ParamsList>, String)>,
    occupied: AtomicBool,
    latency: AtomicU32,
    tail: AtomicU32,
    instrument: AtomicBool,
    failed: AtomicBool,
    revision: AtomicU32,
}
impl Slot {
    pub fn occupied(&self) -> bool {
        self.occupied.load(Acquire)
    }
    pub fn latency(&self) -> usize {
        self.latency.load(Acquire) as usize
    }
    pub fn name(&self) -> String {
        self.display.lock().unwrap().0.clone()
    }
    pub fn view(&self) -> (Arc<ParamsList>, String) {
        let (_, params, error) = &*self.display.lock().unwrap();
        let msg = if self.failed.load(Acquire) {
            "Processing failed. Remove the plug-in or reload the rack.".into()
        } else {
            error.clone()
        };
        (params.clone(), msg)
    }
    pub fn targets(&self) -> ListingTargets {
        let (params, _) = self.view();
        params
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.as_ref().map(|p| ((i + 1) as u32, p.label.clone())))
            .collect()
    }
    fn snapshot(&self) -> Option<Patch> {
        let c = self.content.lock().unwrap();
        let mut patch = c.patch.clone()?;
        if let Some(g) = &c.instance {
            for (saved, p) in patch.params.iter_mut().zip(g.params.iter()) {
                if let Some(p) = p {
                    saved.1 = p.value() as f64;
                }
            }
            unsafe {
                itb_vst_save(
                    g.native.0,
                    capture,
                    (&mut patch.state as *mut String).cast(),
                );
            }
        }
        Some(patch)
    }
    fn publish(&self, content: Contents, meta: [u32; 3]) {
        let view = (
            content
                .patch
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            content
                .instance
                .as_ref()
                .map(|g| g.params.clone())
                .unwrap_or_default(),
            content.error.clone(),
        );
        let mut old = self.content.lock().unwrap();
        *self.display.lock().unwrap() = view;
        self.latency.store(
            if content.instance.is_some() {
                meta[0]
            } else {
                0
            },
            Release,
        );
        self.tail.store(meta[1], Release);
        self.instrument.store(meta[2] != 0, Release);
        self.failed.store(false, Release);
        self.occupied.store(content.patch.is_some(), Release);
        let retired = std::mem::replace(&mut *old, content);
        self.revision.fetch_add(1, Release);
        drop(old);
        drop(retired);
    }
    pub fn clear(&self) {
        self.publish(Default::default(), [0; 3]);
    }
    fn open(&self, mut patch: Patch, path: &str, rate: f32) -> Result<(), String> {
        if rate == 0. {
            return Err("Waiting for audio setup".into());
        }
        if patch.params.len() > 32768 || patch.state.len() > MAX_STATE * 2 {
            return Err("Plug-in state too large".into());
        }
        let bytes = STANDARD
            .decode(&patch.state)
            .map_err(|_| "Invalid plug-in state")?;
        let path = CString::new(path).map_err(|_| "Invalid path")?;
        let uid = CString::new(patch.uid.as_str()).map_err(|_| "Invalid class")?;
        let mut collected = (Vec::<Parameter>::new(), Arc::new(AtomicBool::new(false)));
        let mut meta = [0; 3];
        let ptr = unsafe {
            itb_vst_open(
                path.as_ptr(),
                uid.as_ptr(),
                rate as f64,
                bytes.as_ptr(),
                bytes.len(),
                parameter,
                std::ptr::from_mut(&mut collected).cast(),
                meta.as_mut_ptr(),
            )
        };
        if ptr.is_null() {
            return Err(format!(
                "Could not activate {}. Check the version, channel layout and license.",
                patch.name
            ));
        }
        let mut params: ParamsList = (0..patch.params.len()).map(|_| None).collect();
        let mut by_id: std::collections::HashMap<_, _> = patch
            .params
            .iter()
            .enumerate()
            .map(|(i, (id, _))| (*id, i))
            .collect();
        let (found, edits) = collected;
        for p in found {
            if let Some(&i) = by_id.get(&p.id) {
                p.set(patch.params[i].1 as f32);
                params[i] = Some(p);
            } else if params.len() < 32768 {
                by_id.insert(p.id, params.len());
                patch.params.push((p.id, p.value() as f64));
                params.push(Some(p));
            }
        }
        let points =
            Vec::with_capacity(params.len() + 2 * BLOCK * mirror_rack_modulation::MAX_OFFSETS);
        let instance = Instance {
            native: Arc::new(Native(ptr)),
            params: Arc::new(params),
            points,
            edits,
            through: crate::real_summer::StereoDelay::new(meta[0] as usize),
        };
        self.publish(
            Contents {
                patch: Some(patch),
                instance: Some(instance),
                error: String::new(),
            },
            meta,
        );
        Ok(())
    }
    fn restore(&self, patch: Option<Patch>, rate: f32, installed: &Listing) {
        let Some(doc) = patch else {
            self.clear();
            return;
        };
        // Presets carry only a filename and class UID. Never load a binary path
        // from an untrusted rack JSON file.
        let mut error = format!(
            "{} is missing. Install the VST3 and reopen the rack.",
            doc.file
        );
        for (path, _) in installed.iter().filter(|(p, _)| {
            Path::new(p).file_name().and_then(|v| v.to_str()) == Some(doc.file.as_str())
        }) {
            match self.open(doc.clone(), path, rate) {
                Ok(()) => return,
                Err(e) => error = e,
            }
        }
        self.publish(
            Contents {
                patch: Some(doc),
                error,
                ..Default::default()
            },
            [0; 3],
        );
    }
}
type ListingTargets = Vec<(u32, String)>;
#[derive(Default)]
pub struct Bank {
    pub slots: [Arc<Slot>; COUNT],
    rate: AtomicU32,
}
impl Bank {
    pub fn prepare(&self, rate: f32) {
        if self.rate.swap(rate.to_bits(), AcqRel) != rate.to_bits()
            && self.slots.iter().any(|s| s.occupied())
        {
            self.restore(std::array::from_fn(|i| self.slots[i].snapshot()));
        }
    }
    pub fn load(&self, i: usize, patch: Patch, path: &str) -> Result<(), String> {
        self.slots[i].open(patch, path, f32::from_bits(self.rate.load(Acquire)))
    }
    fn restore(&self, doc: Document) {
        let rate = f32::from_bits(self.rate.load(Acquire));
        let paths = if rate > 0. && doc.iter().any(Option::is_some) {
            installed()
        } else {
            Vec::new()
        };
        for (slot, patch) in self.slots.iter().zip(doc) {
            slot.restore(patch, rate, &paths);
        }
    }
}
impl<'a> PersistentField<'a, Document> for Bank {
    fn set(&self, doc: Document) {
        self.restore(doc)
    }
    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Document) -> R,
    {
        f(&std::array::from_fn(|i| self.slots[i].snapshot()))
    }
}

pub struct Stage {
    slot: Arc<Slot>,
    rev: u32,
    at: usize,
    input: [[f32; 2]; BLOCK],
    out: [[f32; 2]; BLOCK],
    offsets: [Offsets; BLOCK],
    previous: Offsets,
    midi: Vec<Message>,
    tempo: f64,
    position: i64,
    playing: bool,
    reset: bool,
}
impl Stage {
    pub fn new(slot: Arc<Slot>) -> Self {
        Self {
            slot,
            rev: 0,
            at: 0,
            input: [[0.; 2]; BLOCK],
            out: [[0.; 2]; BLOCK],
            offsets: [Offsets::default(); BLOCK],
            previous: Default::default(),
            midi: Vec::with_capacity(256),
            tempo: 120.,
            position: 0,
            playing: true,
            reset: false,
        }
    }
    pub fn latency(&self) -> usize {
        self.slot.latency()
    }
    pub fn instrument(&self) -> bool {
        self.slot.instrument.load(Acquire)
    }
    pub fn begin(&mut self, tempo: f32) -> u32 {
        let revision = self.slot.revision.load(Acquire);
        if self.rev != revision {
            self.rev = revision;
            self.previous = Default::default();
            self.clear();
            self.reset = false;
        }
        self.tempo = tempo as f64;
        self.slot
            .tail
            .load(Acquire)
            .saturating_add(self.latency() as u32)
    }
    pub fn transport(&mut self, playing: bool, pos: Option<i64>) {
        self.playing = playing;
        if let Some(t) = pos {
            self.position = t - self.at as i64;
        }
    }
    fn clear(&mut self) {
        self.midi.clear();
        self.at = 0;
        self.out.fill([0.; 2]);
    }
    pub fn reset(&mut self) {
        self.clear();
        self.reset = true;
    }
    pub fn event(&mut self, e: NoteEvent<()>) {
        if self.midi.len() >= 256 {
            self.reset = true;
            self.midi.clear();
            return;
        }
        let channel = e.channel().unwrap_or(0) as i32;
        let scaled = |v: f32| (v.clamp(0., 1.) * 127.).round() as i32;
        let (s, n, v) = match e {
            NoteEvent::NoteOn { note, velocity, .. } => (144, note, scaled(velocity)),
            NoteEvent::NoteOff { note, velocity, .. } => (128, note, scaled(velocity)),
            NoteEvent::Choke { note, .. } => (128, note, 0),
            NoteEvent::MidiCC { cc, value, .. } => (176, cc, scaled(value)),
            NoteEvent::MidiPitchBend { value, .. } => {
                (224, 0, (value.clamp(0., 1.) * 16383.).round() as i32)
            }
            _ => return,
        };
        self.midi.push(Message {
            status: s | channel,
            note: n as i32,
            velocity: v,
            offset: self.at as i32,
        });
    }
    fn process(&mut self) {
        let Ok(mut slot) = self.slot.content.try_lock() else {
            self.reset = true;
            self.out = self.input;
            return;
        };
        if self.rev != self.slot.revision.load(Acquire) {
            self.out.fill([0.; 2]);
            return;
        }
        let Some(g) = slot.instance.as_mut() else {
            self.out = self.input;
            return;
        };
        if self.reset {
            unsafe { itb_vst_reset(g.native.0) };
            g.through.reset();
            self.reset = false;
        }
        g.points.clear();
        // A typical synth can expose thousands of parameters, most of them
        // idle. Modulation points below never require scanning that list.
        if g.edits.swap(false, Acquire) {
            for p in g.params.iter().flatten() {
                if p.dirty.swap(false, Acquire) {
                    g.points.push(Point {
                        id: p.id,
                        offset: 0,
                        value: p.value() as f64,
                    });
                }
            }
        }
        for (i, offsets) in self.offsets[..self.at].iter().enumerate() {
            // Send explicit returns to the authored value when an envelope reaches
            // zero or a route is removed mid-block. Never write modulation into it.
            let mut point = |key: u32, amount: f32| {
                if let Some(Some(p)) = g.params.get(key.wrapping_sub(1) as usize) {
                    let mut value = (p.value() + amount).clamp(0., 1.) as f64;
                    if p.steps > 0 {
                        let steps = p.steps as f64;
                        value = (value * steps).round() / steps;
                    }
                    g.points.push(Point {
                        id: p.id,
                        offset: i as i32,
                        value,
                    });
                }
            };
            for o in self.previous.iter() {
                if offsets.get(o.target) == 0. {
                    point(o.target, 0.);
                }
            }
            for o in offsets.iter() {
                point(o.target, o.amount);
            }
            self.previous = *offsets;
        }
        let ok = unsafe {
            itb_vst_run(
                g.native.0,
                self.input.as_ptr().cast(),
                self.out.as_mut_ptr().cast(),
                g.points.as_ptr(),
                g.points.len(),
                self.midi.as_ptr(),
                self.midi.len(),
                self.tempo,
                self.position,
                self.playing,
                self.at as i32,
            )
        };
        if !ok {
            self.out = self.input;
            self.slot.failed.store(true, Release);
            return;
        }
        if self.instrument() {
            for (out, input) in self.out[..self.at]
                .iter_mut()
                .zip(self.input.iter().copied())
            {
                let dry = g.through.frame(input);
                out[0] += dry[0];
                out[1] += dry[1];
            }
        }
    }
    // BLOCK is a maximum call size, never a FIFO. Every submitted frame
    // belongs to this callback, including its partial final span.
    pub fn push(&mut self, x: [f32; 2], offsets: &Offsets) {
        self.input[self.at] = x;
        self.offsets[self.at] = *offsets;
        self.at += 1;
    }
    pub fn render(&mut self) {
        self.process();
        self.position = self.position.saturating_add(self.at as i64);
        self.at = 0;
        self.midi.clear();
    }
    pub fn result(&self, i: usize) -> ([f32; 2], Signals) {
        let x = self.input[i];
        let y = self.out[i];
        let mut signals = [0.; 64];
        signals[OUTPUT_AUDIO] = (y[0] + y[1]) * 0.5;
        signals[INPUT_AMPLITUDE] = x[0].abs().max(x[1].abs()).min(1.);
        (y, signals)
    }
    pub fn frame(&mut self, x: [f32; 2], offsets: &Offsets) -> ([f32; 2], Signals) {
        self.push(x, offsets);
        self.render();
        self.result(0)
    }
}

// In v5 the second chain started at 15. Audiopint also stores global
// destinations, independently of the modulation connection table.
pub fn migrate_fields(fields: &mut std::collections::BTreeMap<String, String>) {
    for prefix in ["", "b_"] {
        fields.insert(
            format!("{prefix}vst3_bank"),
            serde_json::to_string(&Document::default()).unwrap(),
        );
        if let Some(raw) = fields.get_mut(&format!("{prefix}audiopint_score")) {
            if let Ok(mut score) = serde_json::from_str::<serde_json::Value>(raw) {
                if let Some(tracks) = score["tracks"].as_array_mut() {
                    for track in tracks {
                        if let Some(old @ 15..=29) = track["target"].as_u64() {
                            track["target"] = (old + 5).into();
                        }
                    }
                    *raw = score.to_string();
                }
            }
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod editor {
    use super::*;
    extern "C" {
        fn itb_vst_editor(
            guest: Ptr,
            parent: Ptr,
            name: *const c_char,
            edit: unsafe extern "C" fn(Ptr, u32, f64),
            user: Ptr,
            bases: *const Point,
            count: usize,
        ) -> Ptr;
        fn itb_vst_editor_visible(editor: Ptr) -> bool;
        fn itb_vst_editor_set(editor: Ptr, id: u32, value: f64);
        fn itb_vst_editor_close(editor: Ptr);
    }
    // baseview owns Editor on its GUI thread. Parameters are shared, immutable
    // apart from atomics. No native window operation runs inside process().
    pub struct Editor {
        view: Ptr,
        _module: Arc<Native>,
        _params: Arc<ParamsList>,
        revision: u32,
    }
    unsafe impl Send for Editor {}
    unsafe extern "C" fn edit(user: Ptr, id: u32, value: f64) {
        let params = &*user.cast::<ParamsList>();
        if let Some(p) = params.iter().flatten().find(|p| p.id == id) {
            p.set(value as f32);
        }
    }
    impl Editor {
        pub fn open(slot: &Slot, parent: usize) -> Option<Self> {
            let name = CString::new(slot.name()).ok()?;
            let (native, params, revision) = {
                let content = slot.content.lock().ok()?;
                let g = content.instance.as_ref()?;
                (
                    g.native.clone(),
                    g.params.clone(),
                    slot.revision.load(Acquire),
                )
            };
            let bases: Vec<_> = params
                .iter()
                .flatten()
                .map(|p| Point {
                    id: p.id,
                    offset: 0,
                    value: p.value() as f64,
                })
                .collect();
            let view = unsafe {
                itb_vst_editor(
                    native.0,
                    parent as Ptr,
                    name.as_ptr(),
                    edit,
                    Arc::as_ptr(&params) as Ptr,
                    bases.as_ptr(),
                    bases.len(),
                )
            };
            if view.is_null() {
                return None;
            }
            Some(Self {
                view,
                _module: native,
                _params: params,
                revision,
            })
        }
        pub fn visible(&self, slot: &Slot) -> bool {
            self.revision == slot.revision.load(Acquire)
                && unsafe { itb_vst_editor_visible(self.view) }
        }
        pub fn update(&self, p: &Parameter) {
            unsafe { itb_vst_editor_set(self.view, p.id, p.value() as f64) }
        }
    }
    impl Drop for Editor {
        fn drop(&mut self) {
            // Detach callbacks before releasing the Arc behind their context.
            unsafe { itb_vst_editor_close(self.view) }
        }
    }
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use editor::Editor;
