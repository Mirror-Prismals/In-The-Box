//! Mirror owns the individual input buffers. This package owns all DSP and artwork.
use super::*;
use crate::real_summer::{RealSummerAudio, RealSummerControls, RealSummerMeters, StereoDelay};
use mirror_stock_api as abi;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, ffi::c_void, sync::Mutex};
#[derive(Default, Clone, Serialize, Deserialize)]
struct Routing {
    enabled: bool,
    serial: bool,
    tracks: BTreeMap<String, usize>,
    matrix: [Option<usize>; 4],
}
#[derive(Default)]
struct Settings {
    close: AtomicBool,
    routing: Mutex<Routing>,
    sources: Mutex<Vec<(String, String)>>,
    groups: [Arc<RealSummerControls>; 2],
    meters: [Arc<RealSummerMeters>; 2],
}
struct Lane {
    group: usize,
    dsp: RealSummerAudio,
    delay: StereoDelay,
}
#[derive(Default)]
struct Timeline {
    settings: Arc<Settings>,
    lanes: BTreeMap<(bool, String), Lane>,
    rate: u32,
    editor: Option<Overlay>,
}
struct Overlay {
    entered: std::time::Instant,
    leaving: Option<std::time::Instant>,
    window: baseview::WindowHandle,
    parent: *mut c_void,
}
#[cfg(target_os = "macos")]
extern "C" {
    fn itb_summer_position(p:*mut c_void,progress:f64);
    fn itb_summer_overlay(width:*mut f64,height:*mut f64) -> *mut c_void;
    fn itb_remove_summer_overlay(p: *mut c_void);
}
impl Drop for Overlay {
    fn drop(&mut self) {
        self.window.close();
        #[cfg(target_os = "macos")]
        unsafe {
            itb_remove_summer_overlay(self.parent);
        }
    }
}
struct LocalHost;
impl GuiContext for LocalHost {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Standalone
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
        PluginState {
            version: String::new(),
            params: Default::default(),
            fields: Default::default(),
        }
    }
    fn set_state(&self, _: PluginState) {}
}
impl Timeline {
    fn lane(&mut self, matrix: bool, id: &str, g: usize) -> &mut Lane {
        let group = g.min(1);
        let entry = self.lanes.entry((matrix, id.into())).or_insert_with(|| {
            let dsp = RealSummerAudio::new_lane(
                self.settings.groups[group].clone(),
                self.settings.meters[group].clone(),
                self.rate as f32,
            );
            Lane {
                group,
                delay: StereoDelay::new(dsp.maximum_latency()),
                dsp,
            }
        });
        if group != entry.group {
            entry.group = group;
            entry.dsp.rebind(
                self.settings.groups[group].clone(),
                self.settings.meters[group].clone(),
            );
            entry.delay.reset();
        }
        entry
    }
    fn settings_state(&self) -> Vec<u8> {
        let groups: Vec<BTreeMap<_, _>> = self
            .settings
            .groups
            .iter()
            .map(|g| {
                g.param_map()
                    .into_iter()
                    .map(|(id, p, _)| (id, unsafe { p.unmodulated_normalized_value() }))
                    .collect()
            })
            .collect();
        serde_json::to_vec(&(&*self.settings.routing.lock().unwrap(), groups)).unwrap_or_default()
    }
    fn render(
        &mut self,
        inputs: &[abi::SummerInput],
        stems: &[[f32; 4]],
        out: &mut [[f32; 2]],
        rate: u32,
        reset: bool,
    ) {
        if self.rate != rate || reset {
            self.lanes.clear();
            self.rate = rate;
        }
        let route = self.settings.routing.lock().unwrap().clone();
        if !route.enabled {
            return;
        }
        self.lanes.retain(|(matrix, id), _| {
            if *matrix {
                id.parse::<usize>()
                    .ok()
                    .and_then(|i| route.matrix.get(i).copied().flatten())
                    .is_some()
            } else {
                route.tracks.contains_key(id)
            }
        });
        let mut stage = if route.serial {
            vec![[0.; 4]; out.len()]
        } else {
            Vec::new()
        };
        let mut tracks = Vec::new();
        let mut matrices = Vec::new();
        let mut track_delay = 0;
        let mut matrix_delay = 0;
        for f in inputs {
            let Ok(id) = std::str::from_utf8(unsafe { f.id.bytes() }) else {
                continue;
            };
            if let Some(&g) = route.tracks.get(id) {
                let l = self.lane(false, id, g);
                l.dsp.begin_block();
                track_delay = track_delay.max(l.dsp.latency());
                tracks.push((id, g, f));
            }
        }
        for (i, g) in route.matrix.iter().enumerate() {
            if let Some(g) = *g {
                let id = i.to_string();
                let l = self.lane(true, &id, g);
                l.dsp.begin_block();
                matrix_delay = matrix_delay.max(l.dsp.latency());
                matrices.push((i, id, g));
            }
        }
        out.fill([0.; 2]);
        for (id, g, f) in tracks {
            let l = self.lane(false, id, g);
            let delay = if route.serial {
                track_delay
            } else {
                track_delay.max(matrix_delay)
            } - l.dsp.latency();
            let pcm = unsafe { std::slice::from_raw_parts(f.stereo, out.len()) };
            for (i, x) in pcm.iter().enumerate() {
                let y = l.delay.frame_at(l.dsp.frame(*x), delay);
                if route.serial {
                    for (j, bus) in [f.left, f.right].into_iter().enumerate() {
                        if (0..4).contains(&bus) {
                            stage[i][bus as usize] += y[j];
                        }
                    }
                } else {
                    for c in 0..2 {
                        out[i][c] += y[c];
                    }
                }
            }
            l.dsp.end_block();
        }
        let source = if route.serial { &stage[..] } else { stems };
        for (i, id, g) in matrices {
            let l = self.lane(true, &id, g);
            let delay = if route.serial {
                matrix_delay
            } else {
                matrix_delay.max(track_delay)
            } - l.dsp.latency();
            for (j, x) in source.iter().enumerate() {
                let y = l.delay.frame_at(l.dsp.frame([x[i]; 2]), delay);
                match i {
                    0 => out[j][0] += y[0],
                    3 => out[j][1] += y[1],
                    _ => {
                        out[j][0] += 0.5 * y[0];
                        out[j][1] += 0.5 * y[1];
                    }
                }
            }
            l.dsp.end_block();
        }
    }
    #[cfg(target_os = "macos")]
    fn toggle(&mut self) -> bool {
        if let Some(editor)=self.editor.as_mut() {
            editor.leaving.get_or_insert_with(std::time::Instant::now);
            return true;
        }
        let (mut width,mut height)=(0.,0.);
        let parent = unsafe { itb_summer_overlay(&mut width,&mut height) };
        if parent.is_null() {
            return false;
        }
        let settings = self.settings.clone();
        let host: Arc<dyn GuiContext> = Arc::new(LocalHost);
        let panels: [_; 2] = std::array::from_fn(|i| {
            crate::ui::real_summer_ui::RealSummerPanel::new(
                settings.groups[i].clone(),
                settings.meters[i].clone(),
            )
        });
        let mut group = 0;
        let mut sources = true;
        let window = egui_baseview::EguiWindow::open_parented(
            &ParentWindowHandle::AppKitNsView(parent),
            baseview::WindowOpenOptions {
                title: "Mirror · Real Summer".into(),
                size: baseview::Size::new(width,height),
                scale: baseview::WindowScalePolicy::SystemScaleFactor,
            },
            Default::default(),
            (),
            |_, _, _| {},
            move |ctx, _, _| {
                use egui_baseview::egui;
                if ctx.input(|i|i.modifiers.shift && i.key_pressed(egui::Key::ArrowUp)){
                    settings.close.store(true,Ordering::Release);
                }
                egui::CentralPanel::default().frame(egui::Frame::NONE.fill(egui::Color32::BLACK)).show(ctx, |ui| {
                    let size=egui::vec2(1200.,820.);
                    let outer=ui.max_rect();
                    let scale=(outer.width()/size.x).min(outer.height()/size.y);
                    let origin=outer.center()-size*scale*0.5;
                    let transform=egui::emath::TSTransform::new(origin.to_vec2(),scale);
                    let layer=egui::LayerId::new(ui.layer_id().order,ui.id().with("summer-section"));
                    ctx.set_sublayer(ui.layer_id(),layer);
                    ctx.set_transform_layer(layer,transform);
                    let bounds=egui::Rect::from_min_size(egui::Pos2::ZERO,size);
                    let mut panel=ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(bounds));
                    panel.set_clip_rect(bounds);
                    let color=egui::Color32::from_rgb(255,83,54);
                    let mut next=group;
                    if sources {
                        panels[group].draw_screens(&mut panel,Some(&host),Some(&mut |lcd,right|{
                            lcd.visuals_mut().override_text_color=Some(color);
                            lcd.style_mut().override_font_id=Some(egui::FontId::monospace(13.));
                            let mut route=settings.routing.lock().unwrap();
                            if right {
                                lcd.label("MATRIX INPUTS");
                                if lcd.selectable_label(route.enabled,if route.enabled {"SUMMER  ON"}else{"SUMMER  OFF"}).clicked(){route.enabled=!route.enabled;}
                                if lcd.selectable_label(route.serial,"TRACKS → MATRIX").clicked(){route.serial=!route.serial;}
                                for (i,name) in ["L","S","FF","R"].iter().enumerate(){choose(lcd,name,&mut route.matrix[i]);}
                            } else {
                                lcd.label("TRACK INPUTS");
                                egui::ScrollArea::vertical().show(lcd,|lcd|{
                                    for(id,name)in settings.sources.lock().unwrap().iter(){
                                        lcd.push_id(id,|lcd|{
                                            let mut g=route.tracks.get(id).copied();
                                            choose(lcd,name,&mut g);
                                            if let Some(g)=g {route.tracks.insert(id.clone(),g);} else {route.tracks.remove(id);}
                                        });
                                    }
                                });
                            }
                        }));
                    }else{panels[group].draw(&mut panel,Some(&host));}
                    // Soft keys along the lower inside rim of the digital displays.
                    for (x,label,page) in [(350.,"INPUTS",0),(812.,"MIX 1",1),(888.,"MIX 2",2)] {
                        let rect=egui::Rect::from_center_size(egui::pos2(x,321.),egui::vec2(72.,22.));
                        let key=panel.interact(rect,panel.id().with(("soft-key",page)),egui::Sense::click());
                        let selected=if page==0 {sources}else{!sources && group==page-1};
                        panel.painter().text(rect.center(),egui::Align2::CENTER_CENTER,label,egui::FontId::monospace(13.),if selected||key.hovered(){color}else{egui::Color32::from_rgb(170,78,60)});
                        if key.clicked(){sources=page==0;if page>0{next=page-1;}}
                    }
                    group=next;
                });
            },
        );
        unsafe {itb_summer_position(parent,0.);}
        self.editor = Some(Overlay { window, parent,entered:std::time::Instant::now(),leaving:None });
        true
    }
}
fn choose(ui: &mut egui_baseview::egui::Ui, name: &str, g: &mut Option<usize>) {
    ui.horizontal(|ui| {
        let mut included = g.is_some();
        if ui.selectable_label(included,name).clicked() {
            included=!included;
            *g = included.then_some(0);
        }
        if included {
            for i in 0..2 {
                if ui
                    .selectable_label(*g == Some(i), format!("G{}", i + 1))
                    .clicked()
                {
                    *g = Some(i);
                }
            }
        }
    });
}
extern "C" fn create() -> *mut c_void {
    Box::into_raw(Box::new(Timeline::default())).cast()
}
unsafe extern "C" fn destroy(p: *mut c_void) {
    drop(Box::from_raw(p.cast::<Timeline>()));
}
unsafe extern "C" fn sources(p: *mut c_void, data: abi::Slice) -> bool {
    let t = &mut *p.cast::<Timeline>();
    if t.settings.close.swap(false, Ordering::AcqRel) {
        if let Some(e)=t.editor.as_mut(){e.leaving.get_or_insert_with(std::time::Instant::now);}
    }
    #[cfg(target_os="macos")]
    if let Some(e)=t.editor.as_ref(){
        let phase=if let Some(start)=e.leaving {1.-start.elapsed().as_secs_f64()/0.38} else {e.entered.elapsed().as_secs_f64()/0.38};
        let p=phase.clamp(0.,1.);
        itb_summer_position(e.parent,p*p*(3.-2.*p));
        if e.leaving.is_some() && phase<=0. {t.editor.take();}
    }
    if data.len == 0 {
        return t.editor.is_some();
    }
    if let Ok(s) = serde_json::from_slice(data.bytes()) {
        *t.settings.sources.lock().unwrap() = s;
        t.editor.is_some()
    } else {
        false
    }
}
unsafe extern "C" fn toggle(p: *mut c_void) -> bool {
    #[cfg(target_os = "macos")]
    {
        (&mut *p.cast::<Timeline>()).toggle()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}
unsafe extern "C" fn enabled(p: *mut c_void) -> bool {
    (&*p.cast::<Timeline>())
        .settings
        .routing
        .lock()
        .unwrap()
        .enabled
}
unsafe extern "C" fn save(p: *mut c_void) -> abi::Buffer {
    abi::Buffer::new((&*p.cast::<Timeline>()).settings_state())
}
unsafe extern "C" fn restore(p: *mut c_void, data: abi::Slice) -> bool {
    let t = &mut *p.cast::<Timeline>();
    let Ok((routing, groups)) =
        serde_json::from_slice::<(Routing, [BTreeMap<String, f32>; 2])>(data.bytes())
    else {
        return false;
    };
    if routing
        .tracks
        .values()
        .chain(routing.matrix.iter().flatten())
        .any(|g| *g > 1)
        || groups
            .iter()
            .flat_map(|g| g.values())
            .any(|v| !(0.0..=1.0).contains(v))
    {
        return false;
    }
    for (g, values) in t.settings.groups.iter().zip(groups) {
        for (id, p, _) in g.param_map() {
            if let Some(v) = values.get(&id) {
                p.set_normalized_value(*v);
            }
        }
    }
    *t.settings.routing.lock().unwrap() = routing;
    t.lanes.clear();
    true
}
unsafe extern "C" fn render(
    p: *mut c_void,
    inputs: *const abi::SummerInput,
    count: usize,
    stems: *const [f32; 4],
    output: *mut [f32; 2],
    frames: usize,
    rate: u32,
    reset: bool,
) -> bool {
    (&mut *p.cast::<Timeline>()).render(
        std::slice::from_raw_parts(inputs, count),
        std::slice::from_raw_parts(stems, frames),
        std::slice::from_raw_parts_mut(output, frames),
        rate,
        reset,
    );
    true
}
static API: abi::SummerApi = abi::SummerApi {
    version: 1,
    create,
    destroy,
    sources,
    toggle,
    enabled,
    save,
    restore,
    render,
    free: abi::free_buffer,
};
#[no_mangle]
pub extern "C" fn mirror_timeline_summer_v1() -> *const abi::SummerApi {
    &API
}
