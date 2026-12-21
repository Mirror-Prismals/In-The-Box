//! Native stock DSP export. The plug-in owns the implementation and its state.
use super::*;
use crate::real_summer::{RealSummerAudio, RealSummerControls};
use mirror_stock_api as abi;
use std::{collections::BTreeMap, ffi::c_void};
enum Engine {
    Summer(RealSummerAudio),
    Rack(Arc<Rack>, RackAudio, [bool; 128]),
}
struct Stock {
    editor: Option<Box<dyn Any + Send>>,
    params: Arc<dyn Params>,
    map: Vec<(String, ParamPtr, String)>,
    ids: Vec<u32>,
    engine: Engine,
}
// Stock automation uses ordinal IDs. Leave holes for both retired Vinyl
// banks (one loader and 21 controls each) and both Chorima banks (1 + 168).
// VST3 parameter keys and the physical slot numbers also stay stable.
fn stock_ids(map: &[(String, ParamPtr, String)]) -> Vec<u32> {
    let mut next = 0;
    map.iter().map(|(id, _, _)| {
        if id == "b_loadaudiopint" { next += 21; }
        let key = id.strip_prefix("b_").unwrap_or(id);
        if key == "loadh2" { next += 2 * (1 + 168); }
        let current = next;
        next += 1 + match key {
            "module_order" => 22,
            "loadstar2" => 1,
            _ => 0,
        };
        current
    }).collect()
}

impl Stock {
    fn parameter(&self, id: u32) -> Option<ParamPtr> {
        let i = self.ids.binary_search(&id).ok()?;
        Some(self.map[i].1)
    }

    fn new(id: &str, rate: u32) -> Option<Self> {
        if !(8000..=192000).contains(&rate) {
            return None;
        }
        let (params, engine): (Arc<dyn Params>, Engine) = match id {
            "real-summer" => {
                let controls = Arc::new(RealSummerControls::default());
                let engine = RealSummerAudio::new_lane(controls.clone(), Arc::default(), rate as f32);
                (controls, Engine::Summer(engine))
            }
            "in-the-box" | "in-the-box-midi" => {
                let rack = Arc::new(Rack::new(if id == "in-the-box-midi" { EmbeddedMode::Instrument } else { EmbeddedMode::Effect }));
                let config = BufferConfig {
                    sample_rate: rate as f32,
                    min_buffer_size: None,
                    max_buffer_size: 4096,
                    process_mode: ProcessMode::Realtime,
                };
                let audio = RackAudio::new(&rack, &config)?;
                (rack.clone(), Engine::Rack(rack, audio, [false; 128]))
            }
            _ => return None,
        };
        let mut map = params.param_map();
        // Append the new identities so existing Mirror automation keeps its IDs.
        map.sort_by_key(|(id,_,_)| matches!(
            id.strip_prefix("link_generation_").and_then(|s|s.parse::<usize>().ok()),
            Some(16..=20 | 36..=40)));
        Some(Self {
            editor: None,
            params,
            ids: stock_ids(&map),
            map,
            engine,
        })
    }
}
unsafe extern "C" fn create(id: abi::Slice, rate: u32) -> *mut c_void {
    std::panic::catch_unwind(|| Stock::new(std::str::from_utf8(id.bytes()).ok()?, rate))
        .ok()
        .flatten()
        .map_or(std::ptr::null_mut(), |s| Box::into_raw(Box::new(s)).cast())
}
unsafe extern "C" fn destroy(p: *mut c_void) {
    drop(Box::from_raw(p.cast::<Stock>()));
}
unsafe extern "C" fn reset(p: *mut c_void) {
    match &mut (*p.cast::<Stock>()).engine {
        Engine::Summer(s) => s.reset(),
        Engine::Rack(_, a, held) => {
            a.reset();
            held.fill(false);
        }
    }
}
unsafe extern "C" fn latency(p: *mut c_void) -> usize {
    match &mut (*p.cast::<Stock>()).engine {
        Engine::Summer(s) => {
            s.configure_limiter_timing();
            s.latency()
        }
        Engine::Rack(r, a, _) => a.latency_samples(r) as usize,
    }
}
unsafe extern "C" fn set(p: *mut c_void, id: u32, v: f64) -> bool {
    let s = &mut *p.cast::<Stock>();
    if !v.is_finite() {
        return false;
    }
    let Some(param) = s.parameter(id) else {
        return false;
    };
    param.set_normalized_value(v.clamp(0., 1.) as f32);
    true
}
unsafe extern "C" fn process(
    p: *mut c_void,
    pcm: *mut [f32; 2],
    n: usize,
    notes: *const [f32; 128],
) -> bool {
    if n == 0 {
        return true;
    }
    if pcm.is_null() {
        return false;
    }
    let frames = std::slice::from_raw_parts_mut(pcm, n);
    match &mut (*p.cast::<Stock>()).engine {
        Engine::Summer(s) => {
            s.begin_block();
            for f in frames {
                *f = s.frame(*f);
            }
            s.end_block();
        }
        Engine::Rack(r, a, held) => {
            a.begin_block(r, 120.);
            if let Some(notes) = notes.as_ref() {
                for (i, &velocity) in notes.iter().enumerate() {
                    let down = velocity > 0.;
                    if down != held[i] {
                        held[i] = down;
                        let event = if down {
                            NoteEvent::NoteOn {
                                timing: 0,
                                voice_id: None,
                                channel: 0,
                                note: i as u8,
                                velocity,
                            }
                        } else {
                            NoteEvent::NoteOff {
                                timing: 0,
                                voice_id: None,
                                channel: 0,
                                note: i as u8,
                                velocity: 0.,
                            }
                        };
                        a.event(event);
                    }
                }
            }
            a.render(frames,r.bypass.value());
            a.end_block();
        }
    };
    true
}
unsafe extern "C" fn control(
    p: *mut c_void,
    op: u32,
    data: abi::Slice,
    out: *mut abi::Buffer,
) -> bool {
    let s = &mut *p.cast::<Stock>();
    let result: Result<Vec<u8>, String> = (|| {
        match op{
 #[cfg(target_os="macos")]
 abi::EDITOR_SIZE | abi::EDITOR_ATTACH | abi::EDITOR_DETACH => {
     let Engine::Rack(rack, _, _) = &s.engine else {return Err("No native editor".into())};
     let dimensions = (faceplate_layout::WIDTH as u32, ui::initial_height(rack));
     if op == abi::EDITOR_SIZE {
         return Ok([dimensions.0.to_le_bytes(), dimensions.1.to_le_bytes()].concat());
     }
     if op == abi::EDITOR_DETACH { s.editor.take(); return Ok(vec![]) }
     let parent = usize::from_ne_bytes(data.bytes().try_into().map_err(|_| "Invalid parent")?);
     if parent == 0 || s.editor.is_some() {return Err("Invalid editor attachment".into())}
     let size = Arc::new(EditorSize::new(dimensions));
     let editor = BoxEditor { stock:true, rack:rack.clone(), open:Arc::default(), scale:AtomicU32::new(0), size:size.clone() };
     let context = Arc::new(StockEditorContext {rack:rack.clone(), size, parent});
     s.editor = Some(editor.spawn(ParentWindowHandle::AppKitNsView(parent as *mut _), context));
     Ok(vec![])
 }
 abi::READ_PARAMETER => {
     // Mirror records the actual editor control without rebuilding every
     // engine's labels or capturing the output of rack modulation.
     let id = u32::from_le_bytes(data.bytes().try_into().map_err(|_| "Invalid parameter ID")?);
     let param = s.parameter(id).ok_or("Unknown parameter")?;
     Ok(f64::from(param.unmodulated_normalized_value()).to_le_bytes().to_vec())
 }
 abi::PARAMETERS=>serde_json::to_vec(&s.ids.iter().zip(&s.map).map(|(i,(_,p,_))|serde_json::json!({"id":i,"name":p.name(),"value":p.unmodulated_normalized_value()})).collect::<Vec<_>>()).map_err(|e|e.to_string()),
 abi::SAVE=>{let values:BTreeMap<_,_>=s.map.iter().map(|(id,p,_)|(id,p.unmodulated_normalized_value())).collect();serde_json::to_vec(&(values,s.params.serialize_fields())).map_err(|e|e.to_string())}
 abi::RESTORE => {
     let (mut values, mut fields): (BTreeMap<String,f32>, BTreeMap<String,String>) =
         serde_json::from_slice(data.bytes()).map_err(|e|e.to_string())?;
     if values.values().any(|v| !(0.0..=1.0).contains(v)) {
         return Err("Invalid stock parameter value".into());
     }
     if matches!(&s.engine,Engine::Rack(..)) && !fields.contains_key("vst3_bank") {
         // The stock ABI stores normalized parameters. Decode with the old
         // ranges before applying the new ones, even for an empty B chain.
         for key in ["module_order","b_module_order"] {
             if let Some(v)=values.get_mut(key){
                 *v=crate::chain_order::migrate_fifteen((*v*759374.).round() as i32) as f32
                    /crate::chain_order::LAST_ORDER as f32;
             }
         }
         for key in ["link_source_module","link_target_module"] {
             for row in 1..=crate::rack_modulation::ROUTES {
                 if let Some(v)=values.get_mut(&format!("{key}_{row}")){
                     let old=(*v*29.).round();
                     *v=(if old>=15. {old+5.} else {old})/39.;
                 }
             }
         }
         for n in (16..=30).rev() {
             let old=values.remove(&format!("link_generation_{n}")).unwrap_or(0.);
             values.insert(format!("link_generation_{}",n+5),old);
         }
         for n in (16..=20).chain(36..=40){values.insert(format!("link_generation_{n}"),0.);}
         crate::vst3_host::migrate_fields(&mut fields);
     }
     for key in ["vst3_bank","b_vst3_bank"] {
         if fields.get(key).is_some_and(|s|!crate::vst3_host::valid_doc(s)){
             return Err("Invalid VST3 slot data".into());
         }
     }
     for (id,p,_) in &s.map {
         if let Some(v) = values.get(id) { p.set_normalized_value(*v); }
     }
     // Stock state is normalized, so check the decoded module and port IDs.
     if let Engine::Rack(rack, _, _) = &s.engine {
         for row in &rack.links.routes {
             if row.enabled.value() && !row.supported_ports() {
                 row.enabled.as_ptr().set_normalized_value(0.);
             }
         }
     }
     s.params.deserialize_fields(&fields);
     Ok(vec![])
 }
 _=>Err("Unsupported stock command".into())}
    })();
    let ok = result.is_ok();
    *out = abi::Buffer::new(result.unwrap_or_else(String::into_bytes));
    ok
}
static API: abi::Api = abi::Api {
    version: abi::VERSION,
    create,
    destroy,
    reset,
    latency,
    set,
    process,
    control,
    free: abi::free_buffer,
};
#[no_mangle]
pub extern "C" fn mirror_stock_v1() -> *const abi::Api {
    &API
}

// Only an active editable field needs keystrokes. Generic egui focus also
// includes knobs and buttons, so wants_keyboard_input() is too broad here.
#[cfg(target_os = "macos")]
#[derive(Default)]
pub(super) struct TextInput(Option<bool>);

#[cfg(target_os = "macos")]
impl TextInput {
    pub(super) fn update(&mut self, ctx: &egui_baseview::egui::Context, view: usize) {
        let typing = ctx.output(|out| out.ime.is_some());
        // A field can remain selected internally while another window is
        // active. Re-enter it on a new click, never on an idle redraw.
        if view == 0 || (self.0 == Some(typing) && !(typing && ctx.input(|i| i.pointer.any_pressed()))) {
            return;
        }
        self.0 = Some(typing);
        extern "C" { fn itb_stock_text_input(view: usize, typing: bool); }
        unsafe { itb_stock_text_input(view, typing) };
    }
}

#[cfg(target_os="macos")]
struct StockEditorContext {
    size: Arc<EditorSize>,
    parent: usize,
    rack: Arc<Rack>,
}
#[cfg(target_os="macos")]
impl GuiContext for StockEditorContext {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Standalone
    }
    fn request_resize(&self) -> bool {
        extern "C" { fn itb_stock_resize(view: usize, width:u32, height:u32) -> bool; }
        let dimensions = self.size.requested();
        let resized = unsafe { itb_stock_resize(self.parent, dimensions.0, dimensions.1) };
        if resized { self.size.commit(dimensions); }
        resized
    }
    unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
    unsafe fn raw_set_parameter_normalized(&self, p: ParamPtr, v: f32) {
        unsafe {
            p.set_normalized_value(v);
        }
    }
    unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
    fn get_state(&self) -> PluginState {
        PluginState {
            version: env!("CARGO_PKG_VERSION").into(),
            params: self
                .rack
                .param_map()
                .into_iter()
                .map(|(id, p, _)| {
                    let value = unsafe {
                        match p {
                            ParamPtr::FloatParam(p) => {
                                ParamValue::F32((*p).unmodulated_plain_value())
                            }
                            ParamPtr::IntParam(p) => {
                                ParamValue::I32((*p).unmodulated_plain_value())
                            }
                            ParamPtr::BoolParam(p) => {
                                ParamValue::Bool((*p).unmodulated_plain_value())
                            }
                            ParamPtr::EnumParam(p) => {
                                ParamValue::I32((*p).unmodulated_plain_value())
                            }
                        }
                    };
                    (id, value)
                })
                .collect(),
            fields: self.rack.serialize_fields(),
        }
    }
    fn set_state(&self, state: PluginState) {
        for (id, p, _) in self.rack.param_map() {
            let Some(v) = state.params.get(&id) else {
                continue;
            };
            unsafe {
                match (p, v) {
                    (ParamPtr::FloatParam(p), ParamValue::F32(v)) => {
                        (*p).as_ptr()
                            .set_normalized_value((*p).preview_normalized(*v));
                    }
                    (ParamPtr::IntParam(p), ParamValue::I32(v)) => {
                        (*p).as_ptr()
                            .set_normalized_value((*p).preview_normalized(*v));
                    }
                    (ParamPtr::BoolParam(p), ParamValue::Bool(v)) => {
                        (*p).as_ptr()
                            .set_normalized_value((*p).preview_normalized(*v));
                    }
                    (ParamPtr::EnumParam(p), ParamValue::I32(v)) => {
                        (*p).as_ptr()
                            .set_normalized_value((*p).preview_normalized(*v));
                    }
                    _ => continue,
                }
            }
        }
        self.rack.deserialize_fields(&state.fields);
    }
}

#[cfg(test)]
#[test]
fn removed_banks_leave_holes_in_stock_automation() {
    let map = Rack::new(EmbeddedMode::Effect).param_map();
    let ids = stock_ids(&map);
    assert!(ids.windows(2).all(|p| p[0] < p[1]));
    let index = |key: &str| map.iter().position(|p| p.0 == key).unwrap();
    for prefix in ["", "b_"] {
        for (key, skip) in [("module_order",22), ("loadstar2",1)] {
            let i = index(&format!("{prefix}{key}"));
            assert_eq!(ids[i+1] - ids[i], skip + 1);
        }
        let i = index(&format!("{prefix}loadh2"));
        assert_eq!(ids[i] - ids[i-1], 339);
    }
    let i = index("b_loadaudiopint");
    assert_eq!(ids[i] - ids[i-1], 22);
}
