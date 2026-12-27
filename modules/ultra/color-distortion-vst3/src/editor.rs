use crate::ultra_editor_size::{EditorSize, ViewportSize};
use crate::{ui, Controls, DisplayState};
use baseview::{Size, WindowHandle, WindowOpenOptions, WindowScalePolicy};
use egui_baseview::EguiWindow;
use nih_plug::prelude::*;
use std::{
    any::Any,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
};

pub struct TrackEditor {
    controls: Arc<Controls>,
    display: Arc<DisplayState>,
    scale: AtomicU32,
    instrument: bool,
}

impl TrackEditor {
    pub fn new(controls: Arc<Controls>, display: Arc<DisplayState>, instrument: bool) -> Self {
        Self {
            controls,
            display,
            scale: AtomicU32::new(0),
            instrument,
        }
    }
}

impl Editor for TrackEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        let instrument = self.instrument;
        let controls = self.controls.clone();
        let display = self.display.clone();
        let scale = f32::from_bits(self.scale.load(Ordering::Relaxed));
        let window = EguiWindow::open_parented(
            &parent,
            WindowOpenOptions {
                title: if instrument {
                    "Color Distortion (midi)"
                } else {
                    "Color Distortion (audio)"
                }
                .into(),
                size: Size::new(1000.0, 740.0),
                scale: if scale > 0.0 {
                    WindowScalePolicy::ScaleFactor(scale as f64)
                } else {
                    WindowScalePolicy::SystemScaleFactor
                },
            },
            Default::default(),
            ui::UiState::default(),
            |_, _, _| {},
            move |ctx, _, state| {
                ui::draw(
                    ctx,
                    state,
                    &controls,
                    &display,
                    &ParamSetter::new(context.as_ref()),
                    instrument,
                );
            },
        );
        self.display.open.store(true, Ordering::Release);
        Box::new(EditorHandle {
            window,
            display: self.display.clone(),
        })
    }
    fn size(&self) -> (u32, u32) {
        (1000, 740)
    }
    fn set_scale_factor(&self, factor: f32) -> bool {
        if self.display.open.load(Ordering::Acquire) || !factor.is_finite() || factor <= 0.0 {
            return false;
        }
        self.scale.store(factor.to_bits(), Ordering::Relaxed);
        true
    }
    fn param_value_changed(&self, _: &str, _: f32) {}
    fn param_modulation_changed(&self, _: &str, _: f32) {}
    fn param_values_changed(&self) {}
}

struct EditorHandle {
    window: WindowHandle,
    display: Arc<DisplayState>,
}
// NIH-plug requires a Send-erased handle. Window operations and destruction are
// performed by the host's GUI lifecycle on the main thread (as in its baseview adapter).
unsafe impl Send for EditorHandle {}
impl Drop for EditorHandle {
    fn drop(&mut self) {
        self.display.open.store(false, Ordering::Release);
        self.window.close();
    }
}

pub(crate) struct UltraEditor {
    controls: Arc<crate::UltraControls>,
    display: Arc<crate::ultra::UltraDisplay>,
    scale: AtomicU32,
    size: Arc<EditorSize>,
}
impl UltraEditor {
    pub fn new(
        controls: Arc<crate::UltraControls>,
        display: Arc<crate::ultra::UltraDisplay>,
    ) -> Self {
        Self {
            controls,
            display,
            scale: AtomicU32::new(0),
            size: Arc::default(),
        }
    }
}
pub(crate) struct UltraUiState {
    pub selected: usize,
    pub states: [ui::UiState; 3],
    pub(crate) browser: crate::ultra_preset_ui::Browser,
    pub(crate) gui: Option<Arc<dyn GuiContext>>,
}
impl Default for UltraUiState {
    fn default() -> Self {
        Self {
            selected: 0,
            states: std::array::from_fn(|_| {
                let mut state = ui::UiState::default();
                state.ultra = true;
                state
            }),
            browser: Default::default(),
            gui: None,
        }
    }
}
pub(crate) fn prepare_ultra_oscillator(
    state: &mut UltraUiState,
    c: &crate::UltraControls,
    d: &crate::ultra::UltraDisplay,
) -> usize {
    let i = state.selected;
    for (n, display) in d.engines.iter().enumerate() {
        display.open.store(n == i, Ordering::Relaxed);
    }
    state.states[i].trigger_mode = c.oscillators[i].trigger.value();
    if state.states[i].texture.is_none() {
        // All three editors draw the same Retina faceplate.
        state.states[i].texture = state.states.iter().find_map(|bank| bank.texture.clone());
    }
    {
        let view = &mut state.states[i];
        d.engines[i].read(&mut view.snapshot, &mut view.mode, &mut view.encoding);
    }
    i
}

pub(crate) fn commit_ultra_trigger(
    state: &mut UltraUiState,
    c: &crate::UltraControls,
    setter: Option<&ParamSetter>,
    i: usize,
) {
    if state.states[i].trigger_changed {
        state.states[i].trigger_changed = false;
        if let Some(setter) = setter {
            let p = &c.oscillators[i].trigger;
            setter.begin_set_parameter(p);
            setter.set_parameter(p, state.states[i].trigger_mode);
            setter.end_set_parameter(p);
        }
    }
}

pub(crate) fn draw_ultra(
    ctx: &egui_baseview::egui::Context,
    state: &mut UltraUiState,
    c: &crate::UltraControls,
    d: &crate::ultra::UltraDisplay,
    setter: Option<&ParamSetter>,
) {
    let i = prepare_ultra_oscillator(state, c, d);
    let routing = crate::mod_drag::Routing::new(c, d, setter);
    ui::draw_panel(
        ctx,
        &mut state.states[i],
        &c.oscillators[i].engine,
        &d.engines[i],
        setter,
        Some((&routing, i)),
    );
    commit_ultra_trigger(state, c, setter, i);
    if state.states[i].firmware_ui.open {
        return;
    }
    crate::ultra_ui::draw(ctx, c, d, setter, &mut state.selected);
    state.browser.draw(ctx, c, state.gui.as_deref());
}

impl Editor for UltraEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        let controls = self.controls.clone();
        let display = self.display.clone();
        let scale = f32::from_bits(self.scale.load(Ordering::Relaxed));
        let initial_size = self.size.size();
        self.size.accept(initial_size.0, initial_size.1);
        let editor_size = self.size.clone();
        let mut viewport = ViewportSize::new(initial_size);
        let initial_zoom = viewport.scale();
        let handle = EguiWindow::open_parented(
            &parent,
            WindowOpenOptions {
                title: crate::ultra::ColorDistortionUltra::NAME.into(),
                size: Size::new(initial_size.0 as f64, initial_size.1 as f64),
                scale: if scale > 0. {
                    WindowScalePolicy::ScaleFactor(scale as f64)
                } else {
                    WindowScalePolicy::SystemScaleFactor
                },
            },
            Default::default(),
            UltraUiState {
                gui: Some(context.clone()),
                ..UltraUiState::default()
            },
            move |ctx, _, _| {
                ctx.options_mut(|options| {
                    options.zoom_factor = initial_zoom;
                    options.zoom_with_keyboard = false;
                });
            },
            move |ctx, _, state| {
                draw_ultra(
                    ctx,
                    state,
                    &controls,
                    &display,
                    Some(&ParamSetter::new(context.as_ref())),
                );
                viewport.update(ctx, &editor_size, context.as_ref());
            },
        );
        Box::new(UltraHandle {
            handle,
            display: self.display.clone(),
            size: self.size.clone(),
        })
    }
    fn size(&self) -> (u32, u32) {
        self.size.size()
    }
    fn can_resize(&self) -> bool {
        true
    }
    fn constrain_size(&self, width: u32, height: u32) -> (u32, u32) {
        EditorSize::constrain(width, height)
    }
    fn resize(&self, width: u32, height: u32) -> bool {
        self.size.accept(width, height)
    }
    fn requested_size(&self) -> (u32, u32) {
        self.size.requested()
    }
    fn set_scale_factor(&self, f: f32) -> bool {
        if !f.is_finite() || f <= 0. {
            return false;
        }
        self.scale.store(f.to_bits(), Ordering::Relaxed);
        true
    }
    fn param_value_changed(&self, _: &str, _: f32) {}
    fn param_modulation_changed(&self, _: &str, _: f32) {}
    fn param_values_changed(&self) {}
}
struct UltraHandle {
    handle: WindowHandle,
    display: Arc<crate::ultra::UltraDisplay>,
    size: Arc<EditorSize>,
}
unsafe impl Send for UltraHandle {}
impl Drop for UltraHandle {
    fn drop(&mut self) {
        for d in &self.display.engines {
            d.open.store(false, Ordering::Relaxed);
        }
        self.handle.close();
        self.size.close();
    }
}

#[cfg(test)]
mod ultra_preview_tests {
    use super::*;
    use egui_baseview::egui::{
        self,
        epaint::{ImageData, Primitive},
        TextureId,
    };
    #[test]
    fn export_actual_ultra_editor_meshes() {
        let Ok(folder) = std::env::var("ULTRA_RENDER_DIR") else {
            return;
        };
        let folder = std::path::PathBuf::from(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let c = crate::UltraControls::default();
        let d = crate::ultra::UltraDisplay::default();
        let mut engine = crate::ColorEngine::new(48000., &c.oscillators[0].engine);
        for _ in 0..12000 {
            engine.frame(0.1, -0.05, &c.oscillators[0].engine);
        }
        d.engines[0].publish_encoded(
            engine.snapshot(),
            crate::SynthesisMode::Original,
            ifs_dsp::ColorEncoding::Rgb,
        );
        for (name, right, bottom) in [
            ("envelopes", 0, 0),
            ("lfos", 1, 1),
            ("filters", 2, 0),
            ("ring", 0, 2),
            ("matrix", 0, 3),
            ("presets", 0, 0),
        ] {
            let ctx = egui::Context::default();
            let mut state = UltraUiState::default();
            if name == "presets" {
                state.browser.show_preview();
            }
            ctx.data_mut(|data| {
                data.insert_temp(egui::Id::new("ultra_modulator_tab"), right as usize);
                data.insert_temp(egui::Id::new("ultra_bottom_tab"), bottom as usize);
            });
            let mut textures = std::collections::BTreeMap::<u64, egui::ColorImage>::new();
            let mut last = None;
            for frame in 0..3 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1440., 980.),
                        )),
                        time: Some(frame as f64 * 0.25),
                        max_texture_side: Some(8192),
                        ..Default::default()
                    },
                    |ctx| draw_ultra(ctx, &mut state, &c, &d, None),
                );
                for (id, delta) in out.textures_delta.set.iter() {
                    let TextureId::Managed(id) = id else {
                        continue;
                    };
                    let ImageData::Color(image) = &delta.image;
                    if let Some([x, y]) = delta.pos {
                        let target = textures.get_mut(id).unwrap();
                        for row in 0..image.size[1] {
                            let start = (y + row) * target.size[0] + x;
                            target.pixels[start..start + image.size[0]].copy_from_slice(
                                &image.pixels[row * image.size[0]..(row + 1) * image.size[0]],
                            );
                        }
                    } else {
                        textures.insert(*id, (**image).clone());
                    }
                }
                last = Some(out);
            }
            let out = last.unwrap();
            let mut meshes = Vec::new();
            for primitive in ctx.tessellate(out.shapes, out.pixels_per_point) {
                let Primitive::Mesh(mesh) = primitive.primitive else {
                    continue;
                };
                let TextureId::Managed(id) = mesh.texture_id else {
                    continue;
                };
                meshes.push(serde_json::json!({"texture":id,"clip":[primitive.clip_rect.min.x,primitive.clip_rect.min.y,primitive.clip_rect.max.x,primitive.clip_rect.max.y],"indices":mesh.indices,"vertices":mesh.vertices.iter().map(|v|{let c=v.color.to_array();[v.pos.x,v.pos.y,v.uv.x,v.uv.y,c[0] as f32,c[1] as f32,c[2] as f32,c[3] as f32]}).collect::<Vec<_>>()}));
            }
            let dir = folder.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            for (id, texture) in textures {
                let raw: Vec<u8> = texture.pixels.iter().flat_map(|c| c.to_array()).collect();
                image::RgbaImage::from_raw(texture.size[0] as u32, texture.size[1] as u32, raw)
                    .unwrap()
                    .save(dir.join(format!("texture-{id}.png")))
                    .unwrap();
            }
            std::fs::write(
                dir.join("meshes.json"),
                serde_json::to_vec(&meshes).unwrap(),
            )
            .unwrap();
        }
    }
}
