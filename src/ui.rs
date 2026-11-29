#[path = "real_summer_ui.rs"]
mod real_summer_ui;
#[path = "starried_ui.rs"]
mod starried_ui;
#[path = "rack_connections_ui.rs"]
mod rack_connections_ui;

use crate::{
    editor_size::{Dimensions, EditorSize, ResizeIntent},
    faceplate_layout as layout,
    rack::{Rack, HYACINTH_SLOT, SLOT_COUNT as SLOTS, STARRIED_SLOT, SUMMER_SLOT, ULTRA_COUNT},
    rack_presets,
};
use color_distortion_ultra::EmbeddedUltraPanel;
use egui_baseview::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use hyacinth::EmbeddedHyacinthUltraPanel;
use nih_plug::prelude::{FloatRange, GuiContext, ParamPtr, Params, PluginState};
use nih_plug::wrapper::state::ParamValue;
use real_summer_ui::RealSummerPanel;
use starried_ui::StarriedPanel;
use std::sync::Arc;

const CYAN: Color32 = Color32::from_rgb(36, 242, 244);
const DIM: Color32 = Color32::from_rgb(33, 148, 153);
const PREFIXES: [&str; ULTRA_COUNT] = ["u1_", "u2_"];
const MODULE_NAMES: [&str; SLOTS] = [
    "Color Distortion Ultra",
    "Color Distortion Ultra",
    "Hyacinth Ultra",
    "Real Summer",
    "Starried",
];
const SLOT_NAMES: [&str; SLOTS] = ["ULTRA 1", "ULTRA 2", "HYACINTH", "REAL SUMMER", "STARRIED"];

enum Panel {
    Ultra(Box<EmbeddedUltraPanel>),
    Hyacinth(Box<EmbeddedHyacinthUltraPanel>),
    RealSummer(RealSummerPanel),
    Starried(Box<StarriedPanel>),
}

impl Panel {
    fn preferred_size(&self) -> [f32; 2] {
        match self {
            Self::Ultra(panel) => panel.preferred_size(),
            Self::Hyacinth(panel) => panel.preferred_size(),
            Self::RealSummer(panel) => panel.preferred_size(),
            Self::Starried(panel) => panel.preferred_size(),
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui, host: Option<&Arc<dyn GuiContext>>, index: usize) {
        match self {
            Self::Ultra(panel) => panel.draw(ui, host, PREFIXES[index]),
            Self::Hyacinth(panel) => {
                panel.set_visible(true);
                panel.draw(ui, host, "h1_");
            }
            Self::RealSummer(panel) => panel.draw(ui, host),
            Self::Starried(panel) => panel.draw(ui, host),
        }
    }

    fn hide(&mut self) {
        match self {
            Self::Ultra(panel) => panel.hide(),
            Self::Hyacinth(panel) => panel.set_visible(false),
            Self::RealSummer(_) => {}
            Self::Starried(panel) => panel.hide(),
        }
    }
}

pub struct UiState {
    faceplate: Option<egui::TextureHandle>,
    browser: bool,
    presets: RackPresetPanel,
    rack: Arc<Rack>,
    panels: [Panel; SLOTS],
    active: usize,
    dragged_slot: Option<usize>,
    overview: bool,
    connections_open: bool,
    connection_message: String,
    overview_zoom: f32,
    resize: Option<ResizeUi>,
}

struct ResizeUi {
    size: Arc<EditorSize>,
    host: Arc<dyn GuiContext>,
    child_size: Dimensions,
    fit_height: Option<u32>,
    drag: Option<ResizeDrag>,
}

struct ResizeDrag {
    origin: Pos2,
    initial: Dimensions,
    last_proposed: Dimensions,
}

impl ResizeUi {
    fn request(&self, size: Dimensions, intent: ResizeIntent) {
        if self.size.propose(size, intent) && !self.host.request_resize() {
            self.size.cancel(size);
        }
    }

    fn grip(&mut self, ui: &mut egui::Ui, bounds: Rect) {
        let corner = bounds.right_bottom();
        let hit = Rect::from_min_max(corner - Vec2::splat(24.), corner);
        let response = ui
            .interact(hit, ui.id().with("rack-resize-grip"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
        #[cfg(test)]
        tests::remember_control(ui, "Resize", &response);
        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(origin) = ui.input(|input| input.pointer.press_origin()) {
                let initial = self.size.current();
                self.drag = Some(ResizeDrag {
                    origin,
                    initial,
                    last_proposed: initial,
                });
            }
        }
        let primary_down = ui.input(|input| input.pointer.primary_down());
        if response.dragged_by(egui::PointerButton::Primary) || response.drag_stopped() {
            if let Some((drag, pointer)) = self.drag.as_mut().zip(response.interact_pointer_pos()) {
                let delta = (pointer - drag.origin) * ui.ctx().zoom_factor();
                let size = EditorSize::constrain((
                    (drag.initial.0 as f32 + delta.x).round() as u32,
                    (drag.initial.1 as f32 + delta.y).round() as u32,
                ));
                if size != drag.last_proposed {
                    drag.last_proposed = size;
                    self.request(size, ResizeIntent::Manual);
                }
            }
        }
        if !primary_down {
            self.drag = None;
        }
        let color = if response.hovered() || self.drag.is_some() {
            CYAN
        } else {
            DIM
        };
        for offset in [10., 16., 22.] {
            ui.painter().line_segment(
                [
                    corner - egui::vec2(offset, 5.),
                    corner - egui::vec2(5., offset),
                ],
                Stroke::new(1., color),
            );
        }
    }

    fn sync(&mut self, ctx: &egui::Context, fit_height: u32) {
        if self.fit_height != Some(fit_height) {
            self.fit_height = Some(fit_height);
            let size = EditorSize::constrain((layout::WIDTH as u32, fit_height));
            self.request(size, ResizeIntent::FitRack);
        }

        let size = self.size.current();
        if self.child_size != size {
            self.child_size = size;
            let logical_size = Vec2::new(size.0 as f32, size.1 as f32);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(
                logical_size / ctx.zoom_factor(),
            ));
            ctx.request_repaint();
        }
    }
}

impl UiState {
    pub fn new(rack: Arc<Rack>) -> Self {
        let ultra = |index| {
            Panel::Ultra(Box::new(EmbeddedUltraPanel::new(
                rack.slot_controls(index),
                rack.slot_display(index),
            )))
        };
        let panels = [
            ultra(0),
            ultra(1),
            Panel::Hyacinth(Box::new(EmbeddedHyacinthUltraPanel::new(
                rack.hyacinth_controls(),
                rack.hyacinth_display(),
            ))),
            Panel::RealSummer(RealSummerPanel::new(
                rack.real_summer_controls(),
                rack.real_summer_meters(),
            )),
            Panel::Starried(Box::new(StarriedPanel::new(
                rack.starried_controls(),
                rack.starried_display(),
            ))),
        ];
        let active = rack
            .order()
            .iter()
            .position(|&index| rack.enabled(index))
            .unwrap_or(0);
        Self {
            faceplate: None,
            browser: false,
            presets: RackPresetPanel::default(),
            rack,
            panels,
            active,
            dragged_slot: None,
            overview: false,
            connections_open: false,
            connection_message: String::new(),
            overview_zoom: 0.32,
            resize: None,
        }
    }

    fn select(&mut self, position: usize) {
        self.active = position;
        self.browser = false;
    }

    pub fn attach_editor(&mut self, size: Arc<EditorSize>, host: Arc<dyn GuiContext>) {
        self.resize = Some(ResizeUi {
            child_size: size.current(),
            size,
            host,
            fit_height: None,
            drag: None,
        });
    }
}

pub fn initial_height(rack: &Rack) -> u32 {
    let content_height = if rack.order().iter().any(|&index| rack.enabled(index)) {
        fitted_height(EmbeddedUltraPanel::CANVAS_SIZE)
    } else {
        layout::EMPTY_CONTENT_HEIGHT
    };
    rack_height(content_height) as u32
}

fn fitted_height([width, height]: [f32; 2]) -> f32 {
    layout::CONTENT_WIDTH * height / width
}

fn rack_height(content_height: f32) -> f32 {
    (layout::CONTENT_Y + content_height + layout::FOOTER_HEIGHT).ceil()
}

fn module_panel(
    ui: &mut egui::Ui,
    panel: &mut Panel,
    host: Option<&Arc<dyn GuiContext>>,
    index: usize,
) {
    let module_host: Option<Arc<dyn GuiContext>> = host.map(|parent|
        Arc::new(crate::rack_modulation::ModuleContext { parent: parent.clone(), slot: index }) as Arc<dyn GuiContext>);
    let preferred = panel.preferred_size();
    let size = Vec2::new(preferred[0], preferred[1]);
    let scale = (ui.available_width() / size.x)
        .min(ui.available_height() / size.y)
        .max(0.01);
    let mut scene_rect = Rect::from_min_size(Pos2::ZERO, size);
    ui.push_id(("rack-module-scene", index), |ui| egui::Scene::new()
        .max_inner_size(size)
        .zoom_range(scale..=scale)
        .sense(Sense::hover())
        .drag_pan_buttons(egui::DragPanButtons::empty())
        .show(ui, &mut scene_rect, |ui| {
            let mut original_style = egui::Style::default();
            original_style.visuals = egui::Visuals::dark();
            ui.set_style(original_style);
            mirror_rack_modulation::ui::set_module(ui.ctx(), Some(index));
            panel.draw(ui, module_host.as_ref(), index);
            mirror_rack_modulation::ui::set_module(ui.ctx(), None);
        }));
}
fn text(p: &egui::Painter, at: Pos2, size: f32, value: &str, color: Color32) {
    p.text(
        at,
        Align2::CENTER_CENTER,
        value,
        FontId::new(size, egui::FontFamily::Name("Cardinal".into())),
        color,
    );
}

fn draw_wordmark(painter: &egui::Painter, center: Pos2, scale: f32) {
    let mut wordmark = painter.layout_no_wrap(
        "I N   T H E   B O X".into(),
        FontId::new(20. * scale, egui::FontFamily::Name("Cardinal".into())),
        CYAN,
    );
    let galley = Arc::make_mut(&mut wordmark);
    // Compress the glyph geometry while retaining the original advances and atlas coordinates.
    let squash = |rect: &mut Rect| {
        rect.min.y *= 0.5;
        rect.max.y *= 0.5;
    };
    squash(&mut galley.mesh_bounds);
    for placed in &mut galley.rows {
        placed.pos.y *= 0.5;
        let visuals = &mut Arc::make_mut(&mut placed.row).visuals;
        squash(&mut visuals.mesh_bounds);
        for vertex in &mut visuals.mesh.vertices {
            vertex.pos.y *= 0.5;
        }
    }
    let origin = center - Vec2::new(galley.rect.center().x, galley.mesh_bounds.center().y);
    painter.galley(origin, wordmark, CYAN);
}

pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Cardinal".into(),
        egui::FontData::from_static(include_bytes!("../assets/AlegreyaSans-Regular.ttf")).into(),
    );
    let mut cardinal = fonts.families[&egui::FontFamily::Proportional].clone();
    cardinal.insert(0, "Cardinal".into());
    fonts
        .families
        .insert(egui::FontFamily::Name("Cardinal".into()), cardinal);
    ctx.set_fonts(fonts);
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.override_text_color = Some(CYAN);
    style.visuals.window_fill = Color32::from_rgb(9, 11, 12);
    style.visuals.panel_fill = Color32::from_rgb(7, 8, 9);
    style.visuals.window_corner_radius = egui::CornerRadius::ZERO;
    style.visuals.selection.bg_fill = Color32::from_rgb(15, 49, 50);
    for font in style.text_styles.values_mut() {
        font.family = egui::FontFamily::Name("Cardinal".into());
    }
    ctx.set_style(style);
}
fn load_artwork(ctx: &egui::Context, label: &str, bytes: &[u8]) -> egui::TextureHandle {
    let image = image::load_from_memory(bytes).unwrap().into_rgba8();
    ctx.load_texture(
        label,
        egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    )
}

fn module_title(index: usize) -> String {
    if index < ULTRA_COUNT {
        format!("{} {}", MODULE_NAMES[index], index + 1)
    } else {
        MODULE_NAMES[index].to_owned()
    }
}

fn shell_button(ui: &mut egui::Ui, rect: Rect, label: &str, font_size: f32, enabled: bool) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.id().with(("chain-control", label)), sense);
    let color = if response.hovered() && enabled {
        CYAN
    } else if enabled {
        DIM
    } else {
        Color32::from_rgb(48, 75, 76)
    };
    text(ui.painter(), rect.center(), font_size, label, color);
    #[cfg(test)]
    tests::remember_control(ui, label, &response);
    response.clicked()
}

pub fn draw(ctx: &egui::Context, state: &mut UiState) {
    mirror_rack_modulation::ui::set_generations(ctx, state.rack.links.generations());
    let order = state.rack.order();
    let position = state.active;
    let index = order[position];
    let loaded = state.rack.enabled(index);
    let texture_id = state
        .faceplate
        .get_or_insert_with(|| {
            load_artwork(
                ctx,
                "Rack faceplate",
                include_bytes!("../assets/faceplate-loaded.png"),
            )
        })
        .id();
    let host = state.resize.as_ref().map(|resize| resize.host.clone());
    // Keep the arrows in the same place while stepping between modules and gaps.
    let panel_height = |slot: usize| fitted_height(state.panels[slot].preferred_size());
    let active_height = panel_height(index);
    let content_height = (0..SLOTS)
        .filter(|&slot| state.rack.enabled(slot))
        .map(panel_height)
        .fold(layout::EMPTY_CONTENT_HEIGHT, f32::max);
    let content_end = layout::CONTENT_Y + content_height;
    let design_height = rack_height(content_height);
    let mut workspace = Rect::NOTHING;
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::from_rgb(5, 5, 5)))
        .show(ctx, |ui| {
            let bounds = ui.max_rect();
            let scale = (bounds.width() / layout::WIDTH).min(bounds.height() / design_height);
            let origin = Pos2::new(bounds.center().x - layout::WIDTH * scale / 2., bounds.top());
            let at = |x, y| origin + Vec2::new(x, y) * scale;
            let p = ui.painter().clone();
            // Stretch only the backdrop behind the loaded module.
            let source_end = layout::BAKED_LOADED_HEIGHT - layout::FOOTER_HEIGHT;
            for (src_a, src_b, dst_a, dst_b) in [
                (0., layout::CONTENT_Y, 0., layout::CONTENT_Y),
                (
                    layout::CONTENT_Y,
                    source_end,
                    layout::CONTENT_Y,
                    content_end,
                ),
                (
                    source_end,
                    layout::BAKED_LOADED_HEIGHT,
                    content_end,
                    design_height,
                ),
            ] {
                p.image(
                    texture_id,
                    Rect::from_min_max(at(0., dst_a), at(layout::WIDTH, dst_b)),
                    Rect::from_min_max(
                        egui::pos2(0., src_a / layout::BAKED_LOADED_HEIGHT),
                        egui::pos2(1., src_b / layout::BAKED_LOADED_HEIGHT),
                    ),
                    Color32::WHITE,
                );
            }
            draw_wordmark(&p, at(139., layout::HEADER_Y), scale);
            let small_font = 9.5 * scale;
            let slot_size = Vec2::new(121., 10.);
            let slot_fill = Color32::from_rgb(12, 17, 18);
            let shelf: [Rect; SLOTS] = std::array::from_fn(|slot| {
                Rect::from_center_size(
                    at(329. + 148. * slot as f32, layout::HEADER_Y),
                    slot_size * scale,
                )
            });
            let drop_target = ui
                .input(|input| input.pointer.interact_pos())
                .and_then(|point| {
                    shelf
                        .iter()
                        .position(|rect| rect.expand(5. * scale).contains(point))
                });
            for ((number, module), rect) in order.into_iter().enumerate().zip(shelf) {
                let occupied = state.rack.enabled(module);
                let sense = if occupied && host.is_some() {
                    Sense::click_and_drag()
                } else {
                    Sense::click()
                };
                let hit_rect = rect.expand2(Vec2::new(0., 1.5) * scale);
                let response =
                    ui.interact(hit_rect, ui.id().with(("chain-position", number)), sense);
                #[cfg(test)]
                tests::remember_control(ui, &format!("Slot {}", number + 1), &response);
                let drop_highlight = state.dragged_slot.is_some() && drop_target == Some(number);
                let color = if number == state.active || response.hovered() || drop_highlight {
                    CYAN
                } else if occupied {
                    DIM
                } else {
                    Color32::from_rgb(111, 125, 125)
                };
                let label = if occupied {
                    SLOT_NAMES[module]
                } else {
                    "EMPTY"
                };
                p.rect_filled(
                    rect,
                    2.,
                    if drop_highlight {
                        Color32::from_rgb(16, 45, 46)
                    } else {
                        slot_fill
                    },
                );
                p.rect_stroke(
                    rect,
                    2.,
                    Stroke::new(scale * 0.7, color),
                    egui::StrokeKind::Inside,
                );
                text(
                    &p,
                    rect.center(),
                    small_font,
                    &format!("{}  {label}", number + 1),
                    color,
                );
                if response.clicked() {
                    state.select(number);
                }
                if response.drag_started() {
                    state.dragged_slot = Some(number);
                }
                if response.drag_stopped() && state.dragged_slot == Some(number) {
                    state.dragged_slot = None;
                    if let (Some(target), Some(host)) = (drop_target, &host) {
                        state.rack.move_position(number, target, host.as_ref());
                        state.select(target);
                    }
                }
            }
            workspace = Rect::from_min_size(
                at(layout::CONTENT_X, layout::CONTENT_Y),
                Vec2::new(layout::CONTENT_WIDTH, content_height) * scale,
            );
            let mid = layout::CONTENT_Y + content_height / 2.;
            let rail_center = (layout::FRAME_MARGIN + layout::WELL_X) / 2.;
            for (step, name, x) in [
                (-1, "Previous slot", rail_center),
                (1, "Next slot", layout::WIDTH - rail_center),
            ] {
                let rect =
                    Rect::from_center_size(at(x, mid), Vec2::new(slot_size.y, slot_size.x) * scale);
                let next = position
                    .checked_add_signed(step)
                    .filter(|&next| next < SLOTS);
                let sense = if next.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let hit_rect = rect.expand2(Vec2::new(7.5, 3.) * scale);
                let response = ui.interact(hit_rect, ui.id().with(name), sense);
                #[cfg(test)]
                tests::remember_control(ui, name, &response);
                response.clone().on_hover_text(name);
                let color = if next.is_none() {
                    Color32::from_rgb(48, 75, 76)
                } else if response.hovered() {
                    CYAN
                } else {
                    DIM
                };
                p.rect_filled(rect, 2., slot_fill);
                p.rect_stroke(
                    rect,
                    2.,
                    Stroke::new(scale * 0.7, color),
                    egui::StrokeKind::Inside,
                );
                let center = rect.center();
                let tip = Vec2::new(2.5 * step as f32, 0.) * scale;
                let end = Vec2::new(-2.5 * step as f32, 5.) * scale;
                p.line_segment(
                    [center + Vec2::new(end.x, -end.y), center + tip],
                    Stroke::new(1.4 * scale, color),
                );
                p.line_segment(
                    [center + tip, center + end],
                    Stroke::new(1.4 * scale, color),
                );
                if let Some(next) = next.filter(|_| response.clicked()) {
                    state.select(next);
                }
            }
            let label = if loaded {
                let (out, incoming) = state.rack.links.connected(index);
                if out + incoming == 0 { format!("{}  {}   ↪ —", position + 1, module_title(index)) }
                else { format!("{}  {}   ↪{out} ↩{incoming}", position + 1, module_title(index)) }
            } else {
                format!("{}  Empty slot", position + 1)
            };
            p.text(
                at(layout::CONTENT_X + 8., layout::TOOLBAR_Y),
                Align2::LEFT_CENTER,
                label,
                FontId::new(10. * scale, egui::FontFamily::Name("Cardinal".into())),
                CYAN,
            );
            let presets_rect =
                Rect::from_center_size(at(349., layout::TOOLBAR_Y), Vec2::new(104., 10.) * scale);
            p.rect_filled(presets_rect, 2., Color32::from_rgb(12, 17, 18));
            p.rect_stroke(
                presets_rect,
                2.,
                Stroke::new(0.7 * scale, DIM),
                egui::StrokeKind::Inside,
            );
            if shell_button(ui, presets_rect, "Rack Presets", small_font, host.is_some()) {
                state.browser = false;
                state.presets.open();
            }
            if shell_button(ui, Rect::from_center_size(at(687., layout::TOOLBAR_Y), Vec2::new(92., 12.) * scale),
                "Connections", small_font, host.is_some()) {
                state.connections_open = true;
            }
            if loaded {
                let button_rect = |x, w| {
                    Rect::from_center_size(at(x, layout::TOOLBAR_Y), Vec2::new(w, 12.) * scale)
                };
                for (step, name, x) in [(-1, "← Move earlier", 469.), (1, "Move later →", 578.)]
                {
                    let next = position
                        .checked_add_signed(step)
                        .filter(|&next| next < SLOTS);
                    if shell_button(
                        ui,
                        button_rect(x, 104.),
                        name,
                        small_font,
                        next.is_some() && host.is_some(),
                    ) {
                        if let (Some(next), Some(host)) = (next, &host) {
                            state.rack.move_position(position, next, host.as_ref());
                            state.select(next);
                        }
                    }
                }
                for (name, x, enabled) in [
                    ("Fit", 779., state.overview),
                    ("Window", 839., !state.overview),
                    ("Remove", 911., host.is_some()),
                ] {
                    if shell_button(ui, button_rect(x, 57.), name, small_font, enabled) {
                        match name {
                            "Fit" => { state.overview = false; },
                            "Window" => { state.overview = true; },
                            _ => {
                                if let Some(host) = &host {
                                    state.rack.set_enabled(index, false, host.as_ref());
                                }
                            }
                        }
                    }
                }
                if state.active == position && state.rack.enabled(index) && !state.overview {
                    let panel_rect = Rect::from_min_size(
                        workspace.min,
                        Vec2::new(workspace.width(), active_height * scale),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(panel_rect)
                            .id_salt(("fitted-module", index)),
                        |ui| {
                            ui.set_clip_rect(panel_rect);
                            module_panel(ui, &mut state.panels[index], host.as_ref(), index);
                        },
                    );
                }
            } else {
                let add = Rect::from_center_size(
                    workspace.center(),
                    Vec2::new(layout::ADD_WIDTH, layout::ADD_HEIGHT) * scale,
                );
                p.rect_filled(add, 2., Color32::from_rgb(12, 21, 21));
                p.rect_stroke(add, 2., Stroke::new(scale, DIM), egui::StrokeKind::Inside);
                if shell_button(ui, add, "+   ADD MODULE", 18. * scale, host.is_some()) {
                    state.browser = true;
                }
            }
            if let Some(resize) = &mut state.resize {
                resize.grip(ui, bounds);
            }
        });

    let index = state.rack.order()[state.active];
    if state.browser && !state.rack.enabled(index) {
        draw_browser(ctx, state, host.as_ref(), workspace);
    }
    rack_connections_ui::draw(ctx, state, host.as_ref());
    if let Some(host) = &host {
        if state
            .presets
            .draw(ctx, host.as_ref(), &state.rack, workspace)
        {
            state.active = state
                .rack
                .order()
                .iter()
                .position(|&slot| state.rack.enabled(slot))
                .unwrap_or(0);
            state.dragged_slot = None;
            state.browser = false;
            ctx.request_repaint();
        }
    }
    for (slot, panel) in state.panels.iter_mut().enumerate() {
        if (!state.overview && slot != index) || !state.rack.enabled(slot) {
            panel.hide();
        }
    }
    if let Some(host) = &host {
        for slot in mirror_rack_modulation::ui::take_replacements(ctx) {
            state.rack.links.invalidate(slot, host.as_ref());
            state.connection_message = format!("{} replaced; its rack connections were removed.", module_title(slot));
        }
        for request in mirror_rack_modulation::ui::finish_frame(ctx) {
            if state.rack.links.connect(&request, host.as_ref()) {
                state.connection_message = "Connected. Adjust its depth in Connections.".into();
            } else { state.connection_message = "Connection could not be added: module changed or all 32 routes are in use.".into(); }
        }
    }
    if let Some(resize) = &mut state.resize {
        resize.sync(ctx, design_height as u32);
    }
}

#[derive(Default)]
struct RackPresetPanel {
    visible: bool,
    names: Vec<String>,
    selected: Option<String>,
    name: String,
    feedback: Option<(String, bool)>,
}

impl RackPresetPanel {
    fn open(&mut self) {
        self.visible = true;
        self.feedback = None;
        match rack_presets::list() {
            Ok(names) => self.names = names,
            Err(error) => self.feedback = Some((error, false)),
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|name| !self.names.contains(name))
        {
            self.selected = None;
        }
    }

    fn draw(
        &mut self,
        ctx: &egui::Context,
        host: &dyn GuiContext,
        rack: &Rack,
        workspace: Rect,
    ) -> bool {
        if !self.visible {
            return false;
        }
        let mut visible = self.visible;
        let mut loaded = false;
        egui::Window::new("Rack Presets")
            .id(egui::Id::new("rack-presets"))
            .open(&mut visible)
            .default_pos(workspace.center() - Vec2::new(160., 120.))
            .constrain_to(ctx.content_rect())
            .fixed_size(Vec2::new(320., 224.))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(136.)
                    .show(ui, |ui| {
                        if self.names.is_empty() {
                            ui.label("No saved rack presets");
                        }
                        for name in &self.names {
                            if ui
                                .selectable_label(self.selected.as_ref() == Some(name), name)
                                .clicked()
                            {
                                self.selected = Some(name.clone());
                            }
                        }
                    });
                let load = ui.add_enabled(self.selected.is_some(), egui::Button::new("Load Rack"));
                #[cfg(test)]
                tests::remember_control(ui, "Load Rack", &load);
                if load.clicked() {
                    if let Some(name) = &self.selected {
                        match rack_presets::load(name)
                            .and_then(|state| apply_rack_preset(host, rack, state))
                        {
                            Ok(()) => {
                                self.feedback = Some((format!("Loaded {name}"), true));
                                loaded = true;
                            }
                            Err(error) => self.feedback = Some((error, false)),
                        }
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.name)
                            .hint_text("New rack preset name")
                            .desired_width(212.),
                    );
                    let save = ui
                        .add_enabled(!self.name.trim().is_empty(), egui::Button::new("Save Rack"));
                    #[cfg(test)]
                    tests::remember_control(ui, "Save Rack", &save);
                    if save.clicked() {
                        let name = self.name.trim().to_owned();
                        match rack_presets::save(&name, &host.get_state()) {
                            Ok(()) => {
                                self.open();
                                self.selected = Some(name.clone());
                                self.name.clear();
                                self.feedback = Some((format!("Saved {name}"), true));
                            }
                            Err(error) => self.feedback = Some((error, false)),
                        }
                    }
                });
                if let Some((message, success)) = &self.feedback {
                    let color = if *success {
                        Color32::LIGHT_GREEN
                    } else {
                        Color32::LIGHT_RED
                    };
                    ui.colored_label(color, message);
                }
            });
        self.visible = visible;
        loaded
    }
}

fn float_range_contains(range: FloatRange, value: f32) -> bool {
    match range {
        FloatRange::Linear { min, max }
        | FloatRange::Skewed { min, max, .. }
        | FloatRange::SymmetricalSkewed { min, max, .. } => (min..=max).contains(&value),
        FloatRange::Reversed(range) => float_range_contains(*range, value),
    }
}

fn apply_rack_preset(
    host: &dyn GuiContext,
    rack: &Rack,
    mut preset: PluginState,
) -> Result<(), String> {
    if !matches!(preset.params.get("module_order"), Some(ParamValue::I32(_))) {
        return Err("This rack preset is missing its chain order.".into());
    }
    crate::restore_ultra_transform_defaults(&mut preset);
    crate::rack_modulation::Connections::clear_legacy_state(&mut preset);
    let mut state = host.get_state();
    for (id, parameter, _) in rack.param_map() {
        let Some(value) = preset.params.remove(&id) else {
            continue;
        };
        // The pointers come from `rack`, which stays alive throughout validation.
        let valid = unsafe {
            match (parameter, &value) {
                (ParamPtr::FloatParam(p), ParamValue::F32(value)) => {
                    float_range_contains((*p).range(), *value)
                }
                (ParamPtr::IntParam(p), ParamValue::I32(value)) => {
                    let range = (*p).range();
                    let min = range.unnormalize(0.);
                    let max = range.unnormalize(1.);
                    (min.min(max)..=min.max(max)).contains(value)
                }
                (ParamPtr::BoolParam(_), ParamValue::Bool(_)) => true,
                (ParamPtr::EnumParam(p), ParamValue::I32(value)) => {
                    (0..(*p).len() as i32).contains(value)
                }
                (ParamPtr::EnumParam(p), ParamValue::String(value)) => (*p).has_id(value),
                _ => false,
            }
        };
        if !valid {
            return Err(format!("This rack preset has an invalid value for {id}."));
        }
        state.params.insert(id, value);
    }
    for (id, value) in preset.fields {
        if let Some(current) = state.fields.get_mut(&id) {
            let valid = match id.as_str() {
                "star_state" => crate::starried::decode_persisted_state(&value).is_some(),
                "h1_hu_state_version" => serde_json::from_str::<u32>(&value).is_ok(),
                _ => serde_json::from_str::<serde_json::Value>(&value)
                    .ok()
                    .zip(serde_json::from_str::<serde_json::Value>(current).ok())
                    .is_some_and(|(value, current)| {
                        std::mem::discriminant(&value) == std::mem::discriminant(&current)
                    }),
            };
            if !valid {
                return Err(format!("This rack preset has invalid saved data for {id}."));
            }
            *current = value;
        }
    }
    host.set_state(state);
    Ok(())
}

fn draw_browser(
    ctx: &egui::Context,
    state: &mut UiState,
    host: Option<&Arc<dyn GuiContext>>,
    workspace: Rect,
) {
    let mut open = true;
    egui::Window::new(format!("Add to slot {}", state.active + 1))
        .id(egui::Id::new("add-to-chain"))
        .open(&mut open)
        .default_pos(workspace.center() - Vec2::new(136., 104.))
        .default_width(272.)
        .resizable(false)
        .show(ctx, |ui| {
            let order = state.rack.order();
            for candidates in [
                &[0, 1][..],
                &[HYACINTH_SLOT],
                &[SUMMER_SLOT],
                &[STARRIED_SLOT],
            ] {
                let label = MODULE_NAMES[candidates[0]];
                let available = candidates
                    .iter()
                    .copied()
                    .find(|&index| !state.rack.enabled(index));
                let add = ui.add_enabled(
                    available.is_some() && host.is_some(),
                    egui::Button::new(egui::RichText::new(label).size(17.))
                        .min_size(Vec2::new(260., 35.)),
                );
                #[cfg(test)]
                tests::remember_control(ui, label, &add);
                if add.clicked() {
                    if let (Some(index), Some(host)) = (available, host) {
                        let previous = order.iter().position(|&slot| slot == index).unwrap();
                        state
                            .rack
                            .swap_positions(previous, state.active, host.as_ref());
                        state.rack.set_enabled(index, true, host.as_ref());
                        state.browser = false;
                    }
                }
            }
        });
    if !open {
        state.browser = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use color_distortion_ultra::EmbeddedMode;
    use nih_plug::prelude::PluginApi;

    #[test]
    fn overview_drags_a_real_source_between_scaled_module_screens() {
        let rack=Arc::new(Rack::new(EmbeddedMode::Instrument));
        let size=Arc::new(EditorSize::new((1040,1020)));
        let host:Arc<dyn GuiContext>=Arc::new(Host(size.clone()));
        rack.set_enabled(HYACINTH_SLOT,true,host.as_ref());
        let mut state=UiState::new(rack.clone());
        state.attach_editor(size,host);
        state.overview=true;
        state.overview_zoom=0.22;
        let ctx=egui::Context::default();
        setup(&ctx);
        for _ in 0..3 {frame(&ctx,&mut state,vec![]);}
        let source=mirror_rack_modulation::ui::widget_position(&ctx,true,0,0).expect("visible CD envelope source");
        let target=mirror_rack_modulation::ui::widget_position(&ctx,false,HYACINTH_SLOT,11).expect("visible Hyacinth master");
        let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
        frame(&ctx,&mut state,vec![egui::Event::PointerMoved(source),button(source,true)]);
        frame(&ctx,&mut state,vec![egui::Event::PointerMoved(source+egui::vec2(5.,5.))]);
        assert_eq!(mirror_rack_modulation::ui::active_source(&ctx),Some((0,0)));
        frame(&ctx,&mut state,vec![egui::Event::PointerMoved(target)]);
        frame(&ctx,&mut state,vec![button(target,false)]);
        let row=&rack.links.routes[0];
        assert!(row.enabled.value(),"{}",state.connection_message);
        assert_eq!(row.source_module.value(),0);
        assert_eq!(row.source.value(),0);
        assert_eq!(row.target_module.value(),HYACINTH_SLOT as i32);
        assert_eq!(row.target.value(),11);
        assert!(rack.hyacinth_controls().routes.iter().all(|r|r.source.value()==0));
    }

    struct Host(Arc<EditorSize>);

    impl GuiContext for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            self.0.commit(self.0.requested());
            true
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, param: ParamPtr, value: f32) {
            param.set_normalized_value(value);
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

    fn frame(
        ctx: &egui::Context,
        state: &mut UiState,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1040., 1020.))),
                max_texture_side: Some(8192),
                events,
                ..Default::default()
            },
            |ctx| draw(ctx, state),
        )
    }

    fn click(ctx: &egui::Context, state: &mut UiState, pos: Pos2) {
        for pressed in [true, false] {
            frame(
                ctx,
                state,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }

    pub(super) fn remember_control(ui: &egui::Ui, label: &str, response: &egui::Response) {
        let rect = ui
            .ctx()
            .layer_transform_to_global(response.layer_id)
            .map_or(response.rect, |transform| transform * response.rect);
        ui.ctx().data_mut(|data| {
            data.insert_temp(egui::Id::new(("rack-control", label)), rect.center())
        });
    }

    fn click_control(ctx: &egui::Context, state: &mut UiState, label: &str) {
        let id = egui::Id::new(("rack-control", label));
        let position = ctx.data(|data| data.get_temp::<Pos2>(id)).unwrap();
        click(ctx, state, position);
    }

    #[test]
    fn rack_recall_applies_chain_and_nested_state_in_one_host_update() {
        struct PresetHost(std::sync::Mutex<PluginState>);
        impl GuiContext for PresetHost {
            fn plugin_api(&self) -> PluginApi {
                PluginApi::Vst3
            }
            fn request_resize(&self) -> bool {
                false
            }
            unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
            unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, _: f32) {}
            unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
            fn get_state(&self) -> PluginState {
                self.0.lock().unwrap().clone()
            }
            fn set_state(&self, state: PluginState) {
                *self.0.lock().unwrap() = state;
            }
        }

        let rack = Rack::new(EmbeddedMode::Instrument);
        let host = PresetHost(std::sync::Mutex::new(PluginState {
            version: "current".into(),
            params: Default::default(),
            fields: rack.serialize_fields(),
        }));
        let mut preset = host.get_state();
        preset.params = [
            ("module_order".into(), ParamValue::I32(54)),
            ("loadh".into(), ParamValue::Bool(true)),
            ("loadrs".into(), ParamValue::Bool(true)),
            ("rs_mode".into(), ParamValue::String("transformer".into())),
            ("u1_engine_anna_amount_2".into(), ParamValue::F32(0.4)),
        ]
        .into();
        preset
            .fields
            .insert("u1_ultra_preset_name".into(), "\"Soft pad\"".into());
        preset
            .fields
            .insert("h1_hyacinth_ultra_preset".into(), "\"Long pluck\"".into());
        apply_rack_preset(&host, &rack, preset.clone()).unwrap();
        let restored = host.get_state();
        assert!(matches!(
            restored.params["u1_engine_anna_amount_2"],
            ParamValue::F32(0.4)
        ));
        assert!(matches!(
            restored.params["u2_engine_engine_blend_1"],
            ParamValue::F32(1.0)
        ));
        crate::restore_ultra_transform_defaults(&mut preset);
        crate::rack_modulation::Connections::clear_legacy_state(&mut preset);
        assert_eq!(
            serde_json::to_value(&restored).unwrap(),
            serde_json::to_value(&preset).unwrap()
        );

        preset
            .params
            .insert("rs_mode".into(), ParamValue::String("missing".into()));
        assert!(apply_rack_preset(&host, &rack, preset).is_err());
        assert_eq!(
            serde_json::to_value(host.get_state()).unwrap(),
            serde_json::to_value(restored).unwrap()
        );
    }

    #[test]
    fn real_summer_switches_saturation_and_limiter_independently() {
        use crate::real_summer::Saturation;

        let rack = Arc::new(Rack::new(EmbeddedMode::Effect));
        let size = Arc::new(EditorSize::new((1040, 780)));
        let ctx = egui::Context::default();
        setup(&ctx);
        let mut state = UiState::new(rack.clone());
        state.attach_editor(size.clone(), Arc::new(Host(size)));
        state.active = 1;
        state.browser = true;
        frame(&ctx, &mut state, vec![]);
        frame(&ctx, &mut state, vec![]);
        click_control(&ctx, &mut state, "Real Summer");
        assert!(rack.enabled(SUMMER_SLOT));
        assert_eq!(state.rack.order()[state.active], SUMMER_SLOT);
        assert!(!state.browser);

        frame(&ctx, &mut state, vec![]);
        frame(&ctx, &mut state, vec![]);
        let controls = rack.real_summer_controls();
        let prior_limiter = controls.limiter.value();
        click_control(&ctx, &mut state, "Transformer");
        assert!(controls.mode.value() == Saturation::Transformer);
        assert_eq!(controls.limiter.value(), prior_limiter);

        click_control(&ctx, &mut state, "Enabled");
        assert_eq!(controls.limiter.value(), !prior_limiter);
        click_control(&ctx, &mut state, "Clean");
        assert!(controls.mode.value() == Saturation::Clean);
        assert_eq!(controls.limiter.value(), !prior_limiter);
        assert!(!controls.bypass.value());
        click_control(&ctx, &mut state, "Bypass");
        assert!(controls.bypass.value());
        assert_eq!(controls.limiter.value(), !prior_limiter);
    }

    #[test]
    fn compact_chain_navigates_empty_slots_and_reorders_the_loaded_module() {
        let rack = Arc::new(Rack::new(EmbeddedMode::Instrument));
        let size = Arc::new(EditorSize::new((1040, initial_height(&rack))));
        let host = Arc::new(Host(size.clone()));
        let ctx = egui::Context::default();
        setup(&ctx);
        let mut state = UiState::new(rack.clone());
        state.attach_editor(size.clone(), host);

        frame(&ctx, &mut state, vec![]);
        assert_eq!(size.current(), (1040, 718));
        click_control(&ctx, &mut state, "Next slot");
        assert_eq!(state.active, 1);
        frame(&ctx, &mut state, vec![]);
        assert_eq!(size.current(), (1040, 718));
        click_control(&ctx, &mut state, "Previous slot");
        assert_eq!(state.active, 0);
        frame(&ctx, &mut state, vec![]);
        click_control(&ctx, &mut state, "Next slot");
        frame(&ctx, &mut state, vec![]);
        click_control(&ctx, &mut state, "+   ADD MODULE");
        frame(&ctx, &mut state, vec![]);
        frame(&ctx, &mut state, vec![]);
        click_control(&ctx, &mut state, "Starried");
        assert!(rack.enabled(STARRIED_SLOT));
        assert_eq!(rack.order()[1], STARRIED_SLOT);

        frame(&ctx, &mut state, vec![]);
        click_control(&ctx, &mut state, "← Move earlier");
        assert_eq!(state.active, 0);
        assert_eq!(rack.order()[0..2], [STARRIED_SLOT, 0]);
        let restored = Rack::new(EmbeddedMode::Instrument);
        let saved: std::collections::HashMap<_, _> = rack
            .param_map()
            .into_iter()
            .map(|(id, ptr, _)| (id, unsafe { ptr.unmodulated_normalized_value() }))
            .collect();
        for (id, ptr, _) in restored.param_map() {
            unsafe {
                ptr.set_normalized_value(saved[&id]);
            }
        }
        assert_eq!(restored.order(), rack.order());
        assert!(restored.enabled(STARRIED_SLOT));

        frame(&ctx, &mut state, vec![]);
        click_control(&ctx, &mut state, "Remove");
        assert_eq!(state.active, 0);
        assert!(!rack.enabled(STARRIED_SLOT));
        frame(&ctx, &mut state, vec![]);
        click_control(&ctx, &mut state, "Slot 2");
        assert_eq!(state.active, 1);
        assert!(rack.enabled(rack.order()[1]));

        let slot_center = |label| {
            ctx.data(|data| data.get_temp::<Pos2>(egui::Id::new(("rack-control", label))))
                .unwrap()
        };
        let source = slot_center("Slot 2");
        let target = slot_center("Slot 5");
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            &mut state,
            vec![egui::Event::PointerMoved(source), button(source, true)],
        );
        frame(&ctx, &mut state, vec![egui::Event::PointerMoved(target)]);
        assert_eq!(state.dragged_slot, Some(1));
        frame(&ctx, &mut state, vec![button(target, false)]);
        assert_eq!(state.active, 4);
        assert_eq!(rack.order()[4], 0);
    }

    #[test]
    fn rack_grip_requests_a_custom_size() {
        let rack = Arc::new(Rack::new(EmbeddedMode::Instrument));
        let size = Arc::new(EditorSize::new((1040, initial_height(&rack))));
        let host = Arc::new(Host(size.clone()));
        let ctx = egui::Context::default();
        setup(&ctx);
        let mut state = UiState::new(rack);
        state.attach_editor(size.clone(), host);
        frame(&ctx, &mut state, vec![]);
        let grip = ctx
            .data(|data| data.get_temp::<Pos2>(egui::Id::new(("rack-control", "Resize"))))
            .unwrap();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            &mut state,
            vec![egui::Event::PointerMoved(grip), button(grip, true)],
        );
        let end = grip + Vec2::new(-160., -100.);
        let output = frame(&ctx, &mut state, vec![egui::Event::PointerMoved(end)]);
        assert_eq!(size.current(), (880, 618));
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::InnerSize(Vec2::new(880., 618.))));
        frame(&ctx, &mut state, vec![button(end, false)]);
        assert!(state.resize.as_ref().unwrap().drag.is_none());
    }
}
