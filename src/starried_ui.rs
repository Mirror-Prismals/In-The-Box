//! The original Starried faceplate embedded in the In the Box workspace.
#[path = "starried_ui/drawing.rs"]
mod drawing;
#[path = "starried_ui/graphics.rs"]
mod graphics;
#[path = "starried_ui/presets.rs"]
mod presets;

use crate::starried::{format_value, parse_value, StarriedControls, StarriedDisplay};
use egui_baseview::egui::{self, vec2, Key, Rect, Response, Sense, Ui};
use graphics::{Art, Canvas, HEIGHT, WIDTH};
use nih_plug::prelude::GuiContext;
use starried_dsp::params::*;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

struct KnobDrag {
    id: usize,
    value: f64,
    host: Arc<dyn GuiContext>,
}

pub(super) struct StarriedPanel {
    controls: Arc<StarriedControls>,
    display: Arc<StarriedDisplay>,
    art: Art,
    selected: usize,
    advanced: bool,
    s_page: usize,
    chain_drag: Option<usize>,
    chain_target: usize,
    knob_drag: Option<KnobDrag>,
    focused: Option<usize>,
    typed: Option<(usize, String)>,
    preset_name: String,
    preset_reference: Values,
    error: Option<String>,
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    file_entry: Option<(bool, String)>,
}

impl StarriedPanel {
    pub(super) fn fresh_reference(&mut self) {
        self.preset_name = "Default".into();
        self.preset_reference = default_values();
    }

    pub(super) fn new(controls: Arc<StarriedControls>, display: Arc<StarriedDisplay>) -> Self {
        let values = controls.values();
        let preset_name = if matches_preset(&values, &default_values()) {
            "Default"
        } else if matches_preset(&values, &original_values()) {
            "Original"
        } else {
            "Session"
        };
        Self {
            controls,
            display,
            art: Art::default(),
            selected: 0,
            advanced: false,
            s_page: 0,
            chain_drag: None,
            chain_target: 0,
            knob_drag: None,
            focused: None,
            typed: None,
            preset_name: preset_name.into(),
            preset_reference: values,
            error: None,
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            file_entry: None,
        }
    }

    pub(super) fn preferred_size(&self) -> [f32; 2] {
        [WIDTH, HEIGHT]
    }

    pub(super) fn hide(&mut self) {
        self.finish_knob_drag();
        self.chain_drag = None;
        self.typed = None;
        self.focused = None;
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, host: Option<&Arc<dyn GuiContext>>) {
        let selected = self.engine();
        if self.selected != selected {
            self.hide();
            self.selected = selected;
            self.advanced = false;
        }
        self.art.prepare(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, HEIGHT), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        let canvas = Canvas::new(painter, rect.min, &self.art);
        canvas.background();
        self.draw_faceplate(&canvas, ui.ctx());
        self.rack_sources(ui, rect);
        if let Some(host) = host {
            self.chain_controls(ui, rect, host.as_ref());
            self.toolbar(ui, rect, host.as_ref());
            self.knobs(ui, rect, host);
            self.preset_picker(ui, rect, host.as_ref());
        }
        if let Some(error) = &self.error {
            let dismissed = egui::Window::new("Starried")
                .id(ui.id().with("preset-error"))
                .resizable(false)
                .collapsible(false)
                .show(ui.ctx(), |ui| {
                    ui.label(error);
                    ui.button("OK").clicked()
                })
                .and_then(|response| response.inner)
                .unwrap_or(false);
            if dismissed {
                self.error = None;
            }
        }
        // Match the standalone editor's live graph refresh without driving the rack at 60 fps.
        ui.ctx().request_repaint_after(Duration::from_millis(83));
    }

    fn rack_sources(&self, ui: &Ui, panel: Rect) {
        let values = self.display.rack_signals();
        let activity = mirror_rack_modulation::ACTIVITY + [0, 1, 2, 7][self.selected];
        let engine_label = ["Q ACTIVITY", "R ACTIVITY", "T ACTIVITY", "S ACTIVITY"][self.selected];
        let mut signals = vec![
            (activity, engine_label),
            (mirror_rack_modulation::INPUT_AMPLITUDE, "INPUT"),
            (mirror_rack_modulation::OUTPUT_AUDIO, "OUTPUT"),
        ];
        if self.selected == 2 {
            signals.extend([
                (mirror_rack_modulation::ACTIVITY + 4, "HEAT IN"),
                (mirror_rack_modulation::ACTIVITY + 5, "HEAT OUT"),
            ]);
        }
        for (i, (source, label)) in signals.into_iter().enumerate() {
            let rect = area(panel, 395. + i as f32 * 112., 420., 110., 16.);
            let response = ui.interact(rect, ui.id().with(("rack-source", source)), Sense::drag());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("✥ {label}"),
                egui::FontId::monospace(10.),
                egui::Color32::from_rgb(131, 216, 213),
            );
            mirror_rack_modulation::ui::source(ui, &response, source as u32, label);
            response.on_hover_text(format!("Drag to another module · {:.3}", values[source]));
        }
    }

    fn engine(&self) -> usize {
        selected_engine(&self.controls.values())
    }
    fn order(&self) -> [usize; 4] {
        engine_order(&self.controls.values())
    }
    fn select_engine(&self, engine: usize, host: &dyn GuiContext) {
        self.set(SSelected, f64::from(engine == 3), host);
        if engine != 3 {
            self.set(Engine, engine as f64 / 2., host);
        }
    }

    fn ids(&self) -> &'static [usize] {
        if self.selected == 3 {
            return match self.s_page {
                1 => &[
                    SLeftDelay,
                    SLength1,
                    SLength2,
                    SLength3,
                    SLength4,
                    SRightDelay,
                    SRightLength1,
                    SRightLength2,
                    SRightLength3,
                    SRightLength4,
                ],
                2 => &[SMode, SExcite, SListen],
                _ => &[
                    SMix,
                    SDecay,
                    SCoupling,
                    SDispersion,
                    SDamping,
                    SWidth,
                    SDrive,
                    SOutput,
                ],
            };
        }
        match (self.selected, self.advanced) {
            (0, _) => &[QSpace, QDecay, QFlux, QDamping, QWet, QLevel],
            (1, _) => &[
                CSize, CDecay, CDamping, CMotion, CDrive, CCharacter, CWet, CLevel,
            ],
            (_, true) => &[
                TSpeed, TMomentum, TTension, TCuriosity, TDamping, TWidth, TPredelay, TInput,
            ],
            (_, false) => &[
                TSize, TDecay, THeat, TCooling, TMotion, TColor, TWet, TOutput,
            ],
        }
    }

    fn set(&self, id: usize, value: f64, host: &dyn GuiContext) {
        self.controls.begin(id, host);
        self.controls.set_value(id, value.clamp(0., 1.), host);
        self.controls.end(id, host);
    }

    fn toggle(&self, id: usize, host: &dyn GuiContext) {
        self.set(id, 1. - self.controls.value(id), host);
    }

    fn dragged_slot(&self) -> Option<usize> {
        self.chain_drag
    }

    fn chain_controls(&mut self, ui: &Ui, panel: Rect, host: &dyn GuiContext) {
        for (slot, engine) in self.order().into_iter().enumerate() {
            let left = 554. + 110. * slot as f32;
            let label = [
                "Quantum Walk",
                "Complex Interference",
                "Thermal Motion",
                "Resonator",
            ][engine];
            let select = ui
                .interact(
                    area(panel, left, 76., 62., 48.),
                    ui.id().with(("realm", engine)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text(format!("{label} • Drag to reorder"));
            if select.drag_started() {
                self.chain_drag = Some(slot);
                self.chain_target = slot;
            }
            if self.chain_drag == Some(slot) && (select.dragged() || select.drag_stopped()) {
                if let Some(pointer) = select.interact_pointer_pos() {
                    let x = pointer.x - panel.left();
                    self.chain_target = ((x - 554.) / 110.).floor().clamp(0., 3.) as usize;
                }
                if select.drag_stopped() {
                    self.controls.move_engine(slot, self.chain_target, host);
                    self.chain_drag = None;
                    self.select_engine(engine, host);
                }
            }
            if select.clicked() {
                self.select_engine(engine, host);
            }
            let id = branch_id(engine);
            let power = action(
                ui,
                area(panel, left + 62., 76., 42., 48.),
                ("realm-power", engine),
                label,
            );
            if power
                .on_hover_text(format!(
                    "{} {label}",
                    if self.controls.value(id) > 0.5 {
                        "Bypass"
                    } else {
                        "Enable"
                    }
                ))
                .clicked()
            {
                self.toggle(id, host);
            }
        }
    }

    fn toolbar(&mut self, ui: &Ui, panel: Rect, host: &dyn GuiContext) {
        let hit = |label, x, width| action(ui, area(panel, x, 436., width, 30.), label, label);
        if hit("Bypass", 28., 90.).clicked() {
            self.toggle(Bypass, host);
        }
        if hit("Clear Tail", 125., 100.).clicked() {
            self.controls.command(ClearTail);
        }
        if self.selected == 1 {
            if hit("CNOT", 232., 92.).clicked() {
                self.toggle(CCnot, host);
            }
        } else if self.selected != 3 && hit("New Pattern", 232., 110.).clicked() {
            self.controls.command(NewPattern);
        }
        if self.selected == 2 {
            if hit("Dump Heat", 349., 96.).clicked() {
                self.controls.command(DumpHeat);
            }
            if hit("Hold Routing", 452., 119.).clicked() {
                self.toggle(THold, host);
            }
            egui::Popup::menu(&hit("Color mode", 578., 91.)).show(|ui| {
                let active = (self.controls.value(TMode) * 3.).round() as usize;
                for (index, mode) in ["Prism", "Orbit", "Fold", "Braid"].into_iter().enumerate() {
                    if ui.selectable_label(index == active, mode).clicked() {
                        self.set(TMode, index as f64 / 3., host);
                        ui.close();
                    }
                }
            });
            for (name, x, width, advanced) in [
                ("Main", 676., 75., false),
                ("Motion / Mix", 758., 123., true),
            ] {
                if hit(name, x, width).clicked() && self.advanced != advanced {
                    self.finish_knob_drag();
                    self.focused = None;
                    self.typed = None;
                    self.advanced = advanced;
                }
            }
        }
        if self.selected == 3 {
            for (i, (name, x)) in [("Sound", 232.), ("Timing", 349.), ("Routing", 466.)]
                .into_iter()
                .enumerate()
            {
                if hit(name, x, 110.).clicked() {
                    self.finish_knob_drag();
                    self.s_page = i;
                    self.typed = None;
                }
            }
        }
        if hit("Test Burst", 898., 114.).clicked() {
            self.controls.command(TestBurst);
        }
    }

    fn knobs(&mut self, ui: &Ui, panel: Rect, host: &Arc<dyn GuiContext>) {
        let ids = self.ids();
        let slot = 944. / ids.len() as f32;
        self.focused = None;
        for (i, &id) in ids.iter().enumerate() {
            let name = definition(id).unwrap().name;
            let response = ui
                .interact(
                    area(panel, 48. + i as f32 * slot, 478., slot, 127.),
                    ui.id().with(("knob", id)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeVertical)
                .on_hover_text(format!(
                    "{name} • Drag vertically • Shift for fine control • Double-click to type • Option/Alt-click to reset"
                ));
            response.widget_info(|| {
                egui::WidgetInfo::slider(
                    true,
                    definition(id).unwrap().plain(self.controls.value(id)),
                    name,
                )
            });
            if crate::starried::rack_target_supported(id) {
                mirror_rack_modulation::ui::destination(ui, &response, id as u32 + 1);
            } else {
                response.clone().on_hover_text("This control rebuilds or switches the resonator structure; continuous modulation is unavailable.");
            }
            let modifiers = ui.input(|input| input.modifiers);
            let typed_open = response.double_clicked()
                || (response.has_focus() && ui.input(|input| input.key_pressed(Key::Enter)));
            if typed_open && !self.typed.as_ref().is_some_and(|(key, _)| key == &id) {
                self.typed = Some((id, format_value(id, self.controls.value(id))));
            } else if response.clicked() && modifiers.alt {
                self.set(id, default_values()[id], host.as_ref());
            } else if response.clicked() || response.drag_started() {
                response.request_focus();
            }
            if response.drag_started() {
                self.finish_knob_drag();
                self.controls.begin(id, host.as_ref());
                self.knob_drag = Some(KnobDrag {
                    id,
                    value: self.controls.value(id),
                    host: host.clone(),
                });
            }
            if let Some(drag) = self.knob_drag.as_mut().filter(|drag| drag.id == id) {
                if response.dragged() {
                    let scale = if modifiers.shift { 1000. } else { 200. };
                    let distance = if response.drag_started() {
                        response.total_drag_delta().unwrap_or_default().y
                    } else {
                        response.drag_delta().y
                    };
                    drag.value = (drag.value - f64::from(distance) / scale).clamp(0., 1.);
                    self.controls.set_value(id, drag.value, host.as_ref());
                } else if response.drag_stopped() || !ui.input(|input| input.pointer.primary_down())
                {
                    self.finish_knob_drag();
                }
            }
            let key_step = if response.has_focus() && self.typed.is_none() {
                self.focused = Some(id);
                ui.input(|input| {
                    if input.key_pressed(Key::ArrowUp) || input.key_pressed(Key::ArrowRight) {
                        0.01
                    } else if input.key_pressed(Key::ArrowDown) || input.key_pressed(Key::ArrowLeft)
                    {
                        -0.01
                    } else {
                        0.
                    }
                })
            } else {
                0.
            };
            // Consume a knob wheel edit so it can't be reused by a surrounding host panel.
            let wheel = if response.hovered() {
                ui.input_mut(|input| {
                    let offset = input.smooth_scroll_delta.y;
                    input.smooth_scroll_delta.y = 0.;
                    f64::from(offset) / 40.
                })
            } else {
                0.
            };
            let step = key_step + wheel * if modifiers.shift { 0.001 } else { 0.01 };
            if step != 0. {
                self.set(id, self.controls.value(id) + step, host.as_ref());
            }
            self.typed_value(ui, &response, id, host.as_ref(), typed_open);
        }
    }

    fn typed_value(
        &mut self,
        ui: &Ui,
        response: &Response,
        id: usize,
        host: &dyn GuiContext,
        opened: bool,
    ) {
        let Some((_, text)) = self.typed.as_mut().filter(|(edited, _)| *edited == id) else {
            return;
        };
        let mut open = true;
        let mut result = None;
        egui::Popup::from_response(response)
            .open_bool(&mut open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|popup| {
                popup.label(definition(id).unwrap().name);
                let field = popup.add(egui::TextEdit::singleline(text).desired_width(128.));
                if opened {
                    field.request_focus();
                }
                let enter = ui.input(|input| input.key_pressed(Key::Enter)) && !opened;
                if popup.button("Apply").clicked() || enter {
                    if let Some(value) = parse_value(id, text) {
                        result = Some(value);
                        popup.close();
                    } else {
                        popup.label("Enter a value in the displayed unit.");
                    }
                }
            });
        if let Some(value) = result {
            self.set(id, value, host);
        }
        if !open {
            self.typed = None;
            response.request_focus();
        }
    }

    fn finish_knob_drag(&mut self) {
        if let Some(drag) = self.knob_drag.take() {
            self.controls.end(drag.id, drag.host.as_ref());
        }
    }

    fn preset_modified(&self) -> bool {
        !matches_preset(&self.controls.values(), &self.preset_reference)
    }

    fn load_preset(
        &mut self,
        name: &str,
        values: Values,
        host: &dyn GuiContext,
        ctx: &egui::Context,
    ) {
        if self.controls.load_preset(values, host) {
            mirror_rack_modulation::ui::module_replaced(ctx);
            self.preset_name = name.into();
            self.preset_reference = self.controls.values();
        } else {
            self.error = Some("These Starried preset settings could not be applied.".into());
        }
    }

    fn load_path(&mut self, path: &Path, host: &dyn GuiContext, ctx: &egui::Context) {
        match presets::load(path) {
            Ok(values) => self.load_preset(
                &path.file_stem().unwrap_or_default().to_string_lossy(),
                values,
                host,
                ctx,
            ),
            Err(error) => self.error = Some(error),
        }
    }

    fn save_path(&mut self, path: PathBuf) {
        let path = if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("vstpreset"))
        {
            path
        } else {
            path.with_extension("vstpreset")
        };
        let values = self.controls.values();
        match presets::save(&path, &values) {
            Ok(()) => {
                self.preset_name = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.preset_reference = values;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn preset_picker(&mut self, ui: &Ui, panel: Rect, host: &dyn GuiContext) {
        let picker = action(
            ui,
            area(panel, 88., 142., 255., 22.),
            "preset-picker",
            &format!(
                "Presets · {}{}",
                self.preset_name,
                if self.preset_modified() { " *" } else { "" }
            ),
        );
        egui::Popup::menu(&picker).show(|ui| {
            let modified = self.preset_modified();
            for (label, values) in [
                ("Default", default_values()),
                ("Original", original_values()),
            ] {
                if ui
                    .selectable_label(!modified && self.preset_name == label, label)
                    .clicked()
                {
                    self.load_preset(label, values, host, ui.ctx());
                    ui.close();
                }
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(200.)
                .show(ui, |ui| {
                    let files = presets::list();
                    if files.is_empty() {
                        ui.weak("No saved presets");
                    }
                    for path in files {
                        let label = path.file_stem().unwrap_or_default().to_string_lossy();
                        if ui
                            .selectable_label(
                                !modified && self.preset_name == label,
                                label.as_ref(),
                            )
                            .clicked()
                        {
                            self.load_path(&path, host, ui.ctx());
                            ui.close();
                        }
                    }
                });
            ui.separator();
            if ui.button("Save As…").clicked() {
                self.choose_file(true, host, ui.ctx());
                ui.close();
            }
            if ui.button("Load…").clicked() {
                self.choose_file(false, host, ui.ctx());
                ui.close();
            }
            if ui.button("Show Presets Folder").clicked() {
                self.show_presets_folder();
                ui.close();
            }
        });
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        self.file_dialog(ui, host);
    }

    fn show_presets_folder(&mut self) {
        let directory = presets::directory();
        if let Err(error) = std::fs::create_dir_all(&directory) {
            self.error = Some(format!("Could not open the presets folder. {error}"));
            return;
        }
        let opener = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else if cfg!(target_os = "windows") {
            "explorer.exe"
        } else {
            "xdg-open"
        };
        match std::process::Command::new(opener).arg(directory).spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(error) => self.error = Some(format!("Could not open the presets folder. {error}")),
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn choose_file(&mut self, save: bool, host: &dyn GuiContext, ctx: &egui::Context) {
        let directory = presets::directory();
        let mut picker = rfd::FileDialog::new().add_filter("Starried preset", &["vstpreset"]);
        if directory.is_dir() || (save && std::fs::create_dir_all(&directory).is_ok()) {
            picker = picker.set_directory(directory);
        }
        if save {
            let title = match self.preset_name.as_str() {
                "Default" | "Original" | "Session" => "My Preset",
                name => name,
            };
            if let Some(path) = picker
                .set_title("Save Starried Preset")
                .set_file_name(format!("{title}.vstpreset"))
                .save_file()
            {
                self.save_path(path);
            }
        } else if let Some(path) = picker.set_title("Load Starried Preset").pick_file() {
            self.load_path(&path, host, ctx);
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn choose_file(&mut self, save: bool, _: &dyn GuiContext, _: &egui::Context) {
        let path = presets::directory().join(if save { "My Preset.vstpreset" } else { "" });
        self.file_entry = Some((save, path.to_string_lossy().into_owned()));
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn file_dialog(&mut self, ui: &Ui, host: &dyn GuiContext) {
        let Some((save, text)) = self.file_entry.as_mut() else {
            return;
        };
        let save = *save;
        let mut open = true;
        let mut chosen = None;
        egui::Window::new(if save {
            "Save Starried Preset"
        } else {
            "Load Starried Preset"
        })
        .id(ui.id().with("preset-path"))
        .open(&mut open)
        .collapsible(false)
        .show(ui.ctx(), |ui| {
            ui.label("Preset file path");
            ui.add(egui::TextEdit::singleline(text).desired_width(340.));
            if ui.button(if save { "Save" } else { "Open" }).clicked() {
                chosen = Some(PathBuf::from(text.trim()));
            }
        });
        if let Some(path) = chosen {
            if save {
                self.save_path(path);
            } else {
                self.load_path(&path, host, ui.ctx());
            }
            open = false;
        }
        if !open {
            self.file_entry = None;
        }
    }
}

impl Drop for StarriedPanel {
    fn drop(&mut self) {
        self.finish_knob_drag();
    }
}

fn matches_preset(a: &Values, b: &Values) -> bool {
    DEFINITIONS.iter().all(|definition| {
        definition.scale == Scale::Action
            || [Engine, LegacyEngine, SevenEngine].contains(&definition.id)
            || (a[definition.id] - b[definition.id]).abs() <= 1e-6
    })
}

fn area(panel: Rect, x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(panel.min + vec2(x, y), vec2(width, height))
}

fn action(ui: &Ui, rect: Rect, id: impl std::hash::Hash, label: &str) -> Response {
    let response = ui
        .interact(rect, ui.id().with(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Event, Modifiers, PointerButton, Pos2, RawInput};
    use nih_plug::prelude::{ParamPtr, PluginApi, PluginState};

    struct Host;
    impl GuiContext for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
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

    #[test]
    fn explicit_preset_reloads_invalidate_routes_even_if_values_match() {
        let controls = Arc::new(StarriedControls::default());
        let mut panel = StarriedPanel::new(controls, Arc::default());
        let ctx = egui::Context::default();
        mirror_rack_modulation::ui::set_module(&ctx, Some(4));
        panel.load_preset("Default", default_values(), &Host, &ctx);
        assert_eq!(mirror_rack_modulation::ui::take_replacements(&ctx), vec![4]);
        panel.load_preset("Default", default_values(), &Host, &ctx);
        assert_eq!(mirror_rack_modulation::ui::take_replacements(&ctx), vec![4]);
        let mut invalid = default_values();
        invalid[QWet] = f64::NAN;
        panel.load_preset("Invalid", invalid, &Host, &ctx);
        assert!(mirror_rack_modulation::ui::take_replacements(&ctx).is_empty());
    }

    fn pointer(pos: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    fn frame(
        ctx: &egui::Context,
        panel: &mut StarriedPanel,
        host: &Arc<dyn GuiContext>,
        events: Vec<Event>,
    ) -> egui::FullOutput {
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, HEIGHT))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        panel.draw(ui, Some(host));
                    });
            },
        )
    }

    fn click(ctx: &egui::Context, panel: &mut StarriedPanel, host: &Arc<dyn GuiContext>, at: Pos2) {
        frame(ctx, panel, host, pointer(at, true));
        frame(ctx, panel, host, pointer(at, false));
        frame(ctx, panel, host, vec![]);
    }

    #[test]
    fn resonator_s_selection_power_pages_and_parameters_are_live() {
        let controls = Arc::new(StarriedControls::default());
        let mut panel = StarriedPanel::new(controls.clone(), Arc::default());
        let ctx = egui::Context::default();
        let host: Arc<dyn GuiContext> = Arc::new(Host);
        frame(&ctx, &mut panel, &host, vec![]);
        frame(&ctx, &mut panel, &host, vec![]);
        assert_eq!(panel.order(), [0, 1, 3, 2]);
        click(&ctx, &mut panel, &host, pos2(806., 100.));
        assert_eq!(panel.selected, 3);
        assert_eq!(panel.ids()[0], SMix);
        assert_eq!(controls.value(SEnabled), 0.);
        click(&ctx, &mut panel, &host, pos2(861., 100.));
        assert_eq!(controls.value(SEnabled), 1.);
        click(&ctx, &mut panel, &host, pos2(400., 451.));
        assert_eq!(panel.ids()[0], SLeftDelay);
        click(&ctx, &mut panel, &host, pos2(520., 451.));
        assert_eq!(panel.ids()[0], SMode);
        let at = pos2(205., 542.);
        let end = pos2(205., 430.);
        frame(&ctx, &mut panel, &host, pointer(at, true));
        frame(&ctx, &mut panel, &host, vec![Event::PointerMoved(end)]);
        frame(&ctx, &mut panel, &host, pointer(end, false));
        assert!(controls.value(SMode) > 0.);
        assert_eq!(panel.selected, 3);
        let state = controls.values();
        let mut audio = starried_dsp::Processor::new(48000.).unwrap();
        audio.set_values(state).unwrap();
        assert_eq!(audio.selected_engine(), 3);
    }

    #[test]
    fn starried_faceplate_keeps_branch_power_knobs_and_drag_reordering_live() {
        let controls = Arc::new(StarriedControls::default());
        let mut panel = StarriedPanel::new(controls.clone(), Arc::new(StarriedDisplay::default()));
        let ctx = egui::Context::default();
        let host: Arc<dyn GuiContext> = Arc::new(Host);
        let first = frame(&ctx, &mut panel, &host, vec![]);
        assert!(first.shapes.len() > 100);
        assert!(first.textures_delta.set.len() > 10);
        frame(&ctx, &mut panel, &host, vec![]);

        click(&ctx, &mut panel, &host, pos2(916., 100.));
        assert_eq!(controls.value(Engine), 1.);
        assert_eq!(panel.selected, 2);
        click(&ctx, &mut panel, &host, pos2(806., 451.));
        assert!(panel.advanced);
        assert_eq!(panel.ids()[0], TSpeed);

        let before = controls.value(TSpeed);
        let at = pos2(106., 542.);
        let end = pos2(106., 512.);
        frame(&ctx, &mut panel, &host, pointer(at, true));
        frame(&ctx, &mut panel, &host, vec![Event::PointerMoved(end)]);
        frame(&ctx, &mut panel, &host, pointer(end, false));
        assert!(controls.value(TSpeed) > before);
        assert!(panel.knob_drag.is_none());

        click(&ctx, &mut panel, &host, pos2(641., 100.));
        assert_eq!(controls.value(BranchEnabled0), 0.);
        assert_eq!(controls.value(Engine), 1.);

        let from = pos2(586., 100.);
        let to = pos2(916., 100.);
        frame(&ctx, &mut panel, &host, pointer(from, true));
        frame(&ctx, &mut panel, &host, vec![Event::PointerMoved(to)]);
        frame(&ctx, &mut panel, &host, pointer(to, false));
        assert_eq!(panel.order(), [1, 3, 2, 0]);
        assert_eq!(controls.value(Engine), 0.);
        assert_eq!(controls.value(BranchEnabled0), 0.);
    }
}
