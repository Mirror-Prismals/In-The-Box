//! The removable faceplate, patch-card workspace and shared preset shelf.
use crate::{
    presets::{self, Preset},
    Controls,
};
use egui_baseview::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use ifs_dsp::firmware::{FirmwareConfig, FEEDBACK_LABELS, KNOB_LABELS, OP_LABELS, SOURCE_LABELS};
use nih_plug::prelude::*;
use std::{fs, path::PathBuf};

const WIRE: Color32 = Color32::from_rgb(91, 193, 180);
const BRASS: Color32 = Color32::from_rgb(203, 164, 103);
struct Entry {
    label: String,
    file: Option<PathBuf>,
    factory: Option<Preset>,
}
pub(crate) struct State {
    pub open: bool,
    source: Option<u8>,
    entries: Vec<Entry>,
    selected: usize,
    name: String,
    message: String,
    refreshed: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            source: None,
            entries: Vec::new(),
            selected: 0,
            name: "My patch".into(),
            message: String::new(),
            refreshed: false,
        }
    }
}
impl State {
    fn refresh(&mut self, c: &Controls) {
        self.entries = presets::factory(c)
            .into_iter()
            .map(|p| Entry {
                label: p.name.clone(),
                file: None,
                factory: Some(p),
            })
            .collect();
        if let Ok(files) = fs::read_dir(presets::preset_directory()) {
            let mut paths: Vec<_> = files
                .filter_map(Result::ok)
                .map(|f| f.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .take(512)
                .collect();
            paths.sort();
            self.entries.extend(paths.into_iter().map(|file| {
                Entry {
                    label: file
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into(),
                    file: Some(file),
                    factory: None,
                }
            }));
        }
        self.selected = self.selected.min(self.entries.len().saturating_sub(1));
        self.refreshed = true;
    }
}
pub(crate) fn toolbar(
    ctx: &egui::Context,
    state: &mut State,
    c: &Controls,
    setter: Option<&ParamSetter>,
) {
    if !state.refreshed {
        state.refresh(c);
    }
    let width = (ctx.content_rect().width().min(1000.0) - 24.0).max(300.0);
    egui::Area::new("color-firmware-toolbar".into())
        .default_size(Vec2::new(width, 31.0))
        .sense(Sense::hover())
        .fixed_pos(ctx.content_rect().min + Vec2::new(12.0, 7.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            toolbar_contents(ui, state, c, setter, width);
        });
}

#[cfg(feature = "embedded")]
pub(crate) fn toolbar_in(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    setter: Option<&ParamSetter>,
) {
    if !state.refreshed {
        state.refresh(c);
    }
    let width = (ui.max_rect().width().min(1000.0) - 24.0).max(300.0);
    let at = ui.max_rect().min + Vec2::new(12.0, 7.0);
    let mut toolbar = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("firmware-toolbar")
            .max_rect(Rect::from_min_size(at, Vec2::new(width, 31.0))),
    );
    toolbar_contents(&mut toolbar, state, c, setter, width);
}

fn toolbar_contents(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    setter: Option<&ParamSetter>,
    width: f32,
) {
    egui::Frame::new().fill(Color32::from_rgba_unmultiplied(20,25,27,245)).corner_radius(6).inner_margin(6).show(ui,|ui| {
        ui.set_max_width(width);ui.horizontal_wrapped(|ui| {
            if ui.button(if state.open {"Replace faceplate"} else {"Remove faceplate"}).clicked(){state.open=!state.open;state.source=None;}
            let bent=c.firmware().is_bent();
            ui.colored_label(if bent {Color32::from_rgb(246,181,77)}else{Color32::from_rgb(84,105,96)},if bent {"● BENT"}else{"● NORMAL"}).on_hover_text("BENT indicates an edited internal circuit or knob assignment; ordinary sound settings do not light it.");
            let selected=state.entries.get(state.selected).map(|e|e.label.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("preset-list").selected_text(selected).width(185.0).show_ui(ui,|ui| {
                for (i,entry) in state.entries.iter().enumerate(){ui.selectable_value(&mut state.selected,i,&entry.label);}
            });
            if ui.add_enabled(setter.is_some(),egui::Button::new("Load")).clicked() {
                let loaded=state.entries.get(state.selected).ok_or_else(||"Choose a preset.".to_string()).and_then(|e|match &e.factory{Some(p)=>Ok(p.clone()),None=>Preset::load(e.file.as_ref().unwrap(),c)});
                match loaded.and_then(|p|{p.apply(c,setter.unwrap())?;state.name=p.name.clone();Ok(p.name)}) {
                    Ok(name)=>{mirror_rack_modulation::ui::module_replaced(ui.ctx());state.message=format!("Loaded {name}");},
                    Err(e)=>state.message=e,
                }
            }
            ui.add(egui::TextEdit::singleline(&mut state.name).desired_width(125.0).hint_text("Preset name"));
            if ui.button("Save engine").on_hover_text("Saves the selected oscillator. The Color Distortion Original preset browser saves the complete patch.").clicked() {
                match Preset::capture(&state.name,c).and_then(|p|p.save(&presets::preset_directory())) {Ok(path)=>{state.message=format!("Saved {}",state.name);state.refresh(c);state.selected=state.entries.iter().position(|e|e.file.as_ref()==Some(&path)).unwrap_or(0);},Err(e)=>state.message=e}
            }
            let user_file=state.entries.get(state.selected).and_then(|e|e.file.clone());
            if ui.add_enabled(user_file.is_some(),egui::Button::new("Delete")).clicked() {
                match fs::remove_file(user_file.unwrap()){Ok(())=>{state.message="Deleted user preset".into();state.refresh(c);},Err(e)=>state.message=e.to_string()}
            }
            if ui.button("Refresh").clicked(){state.refresh(c);}
        });
        if !state.message.is_empty(){ui.small(&state.message);}
    });
}
fn set_i(setter: Option<&ParamSetter>, p: &IntParam, v: i32) {
    if let Some(s) = setter {
        s.begin_set_parameter(p);
        s.set_parameter(p, v);
        s.end_set_parameter(p);
    }
}
fn selector(
    ui: &mut egui::Ui,
    p: &IntParam,
    labels: &[&str],
    id: impl std::hash::Hash,
    setter: Option<&ParamSetter>,
) {
    let mut v = p.value();
    let old = v;
    egui::ComboBox::from_id_salt(id)
        .selected_text(labels[v.clamp(0, labels.len() as i32 - 1) as usize])
        .width(130.0)
        .show_ui(ui, |ui| {
            for (i, label) in labels.iter().enumerate() {
                ui.selectable_value(&mut v, i as i32, *label);
            }
        });
    if v != old {
        set_i(setter, p, v);
    }
}
fn card(ui: &mut egui::Ui, r: Rect, title: &str, contents: impl FnOnce(&mut egui::Ui)) {
    ui.painter()
        .rect_filled(r, 7.0, Color32::from_rgb(34, 43, 47));
    ui.painter().rect_stroke(
        r,
        7.0,
        Stroke::new(1.0, Color32::from_rgb(80, 93, 91)),
        egui::StrokeKind::Inside,
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink(13.0)), |ui| {
        ui.colored_label(BRASS, title);
        ui.add_space(6.0);
        contents(ui);
    });
}
fn port(ui: &mut egui::Ui, point: Pos2, id: impl std::hash::Hash, selected: bool) -> bool {
    ui.painter()
        .circle_filled(point, 6.5, if selected { BRASS } else { WIRE });
    ui.painter()
        .circle_stroke(point, 6.5, Stroke::new(1.5, Color32::BLACK));
    ui.interact(
        Rect::from_center_size(point, Vec2::splat(22.0)),
        ui.id().with(id),
        Sense::click(),
    )
    .clicked()
}
fn wire(a: Pos2, b: Pos2, active: bool) -> egui::Shape {
    let middle = (a.x + b.x) * 0.5;
    egui::Shape::line(
        vec![a, Pos2::new(middle, a.y), Pos2::new(middle, b.y), b],
        Stroke::new(
            if active { 2.7 } else { 1.3 },
            if active {
                BRASS
            } else {
                WIRE.gamma_multiply(0.55)
            },
        ),
    )
}
pub(crate) fn workspace(
    ctx: &egui::Context,
    state: &mut State,
    c: &Controls,
    setter: Option<&ParamSetter>,
) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::from_rgb(18, 23, 26)))
        .show(ctx, |ui| {
            workspace_in(ui, state, c, setter);
        });
}

pub(crate) fn workspace_in(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    setter: Option<&ParamSetter>,
) {
    egui::ScrollArea::both().show(ui, |ui| {
        let (_, area) = ui.allocate_space(Vec2::new(1000.0, 790.0));
        let origin = area.min + Vec2::new(0.0, 65.0);
        let rect = |x, y, w, h| Rect::from_min_size(origin + Vec2::new(x, y), Vec2::new(w, h));
        let modules = [
            rect(205., 25., 225., 218.), rect(475., 25., 225., 218.),
            rect(205., 285., 225., 218.), rect(475., 285., 225., 218.),
        ];
        // Reserve this paint slot so cables sit behind the cards, but derive
        // their endpoints from the actual controls rather than decorative positions.
        let cable_layer = ui.painter().add(egui::Shape::Noop);
        let mut sources = [Pos2::ZERO; 10];
        let mut inputs = [[Pos2::ZERO; 2]; 4];
        let mut destinations = [Pos2::ZERO; 3];
        let config = c.firmware();
        let params = c.firmware_parameters();
        card(ui, rect(20., 25., 150., 286.), "SIGNALS", |ui| {
            for (i, label) in SOURCE_LABELS.iter().take(6).enumerate() {
                let row = ui.add_sized([120., 36.], egui::Label::new(*label));
                sources[i] = Pos2::new(origin.x + 170., row.rect.center().y);
            }
        });
        for (i, position) in sources.iter().enumerate().take(6) {
            if port(ui, *position, ("source", i), state.source == Some(i as u8)) {
                state.source = Some(i as u8);
            }
        }
        for (i, r) in modules.into_iter().enumerate() {
            card(ui, r, &format!("MODULE {}", i + 1), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Op"); selector(ui, params[i * 3], &OP_LABELS, ('o', i), setter);
                });
                for slot in 0..2 {
                    ui.add_space(12.0);
                    let row = ui.horizontal(|ui| {
                        ui.label(if slot == 0 { "A" } else { "B" });
                        selector(ui, params[i * 3 + 1 + slot], &SOURCE_LABELS, ('i', i, slot), setter);
                    });
                    inputs[i][slot] = Pos2::new(r.left(), row.response.rect.center().y);
                }
            });
            sources[i + 6] = r.right_bottom() - Vec2::new(0., 35.);
            ui.painter().text(sources[i + 6] - Vec2::new(18., 0.), egui::Align2::RIGHT_CENTER,
                "Colour out", egui::FontId::proportional(12.), Color32::LIGHT_GRAY);
            for slot in 0..2 {
                if port(ui, inputs[i][slot], ("in", i, slot), false) {
                    if let Some(source) = state.source {
                        set_i(setter, params[i * 3 + 1 + slot], i32::from(source));
                    }
                }
            }
            if port(ui, sources[i + 6], ("source", i + 6), state.source == Some((i + 6) as u8)) {
                state.source = Some((i + 6) as u8);
            }
        }
        card(ui, rect(755., 25., 225., 218.), "OUTPUT / FEEDBACK", |ui| {
            for (i, label) in ["Left", "Right", "Loop"].into_iter().enumerate() {
                if i > 0 { ui.add_space(15.0); }
                let row = ui.horizontal(|ui| {
                    ui.label(label);
                    selector(ui, params[12 + i], if i == 2 { &FEEDBACK_LABELS } else { &SOURCE_LABELS }, ("output", i), setter);
                });
                destinations[i] = Pos2::new(origin.x + 755., row.response.rect.center().y);
            }
            ui.add_space(10.0);
            ui.small("Feedback uses the previous frame.");
        });
        for (i, destination) in destinations.iter().enumerate() {
            if port(ui, *destination, ("out-in", i), false) {
                if let Some(source) = state.source {
                    if i < 2 { set_i(setter, params[12 + i], i32::from(source)); }
                    else if source >= 2 { set_i(setter, params[14], i32::from(source - 1)); }
                    else { set_i(setter, params[14], 0); }
                }
            }
        }
        let mut cables = Vec::with_capacity(11);
        for (i, node) in config.nodes.iter().enumerate() {
            for (slot, source) in [node.a, node.b].into_iter().enumerate() {
                cables.push(wire(sources[source as usize], inputs[i][slot], state.source == Some(source)));
            }
        }
        for (i, source) in config.outputs.into_iter().enumerate() {
            cables.push(wire(sources[source as usize], destinations[i], state.source == Some(source)));
        }
        if config.feedback > 0 {
            let source = config.feedback + 1;
            cables.push(wire(sources[source as usize], destinations[2], state.source == Some(source)));
        }
        ui.painter().set(cable_layer, egui::Shape::Vec(cables));
        card(ui, rect(755., 285., 225., 325.), "FRONT-CONTROL ASSIGNMENTS", |ui| {
            for (i, label) in KNOB_LABELS.iter().enumerate() {
                ui.label(format!("{label} ←"));
                selector(ui, params[15 + i], &KNOB_LABELS, ('k', i), setter);
            }
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect(20., 350., 155., 360.)), |ui| {
            ui.label("Click a signal port, then a module input or output port. The menus provide the same wiring.");
            ui.add_space(8.0);
            ui.colored_label(BRASS, "Connect a module to an output or feedback to hear it.");
            ui.add_space(12.0);
            if let Some(source) = state.source {
                ui.colored_label(BRASS, format!("Cable: {}", SOURCE_LABELS[source as usize]));
                if ui.button("Put cable down").clicked() { state.source = None; }
            }
            ui.add_space(12.0);
            if ui.add_enabled(setter.is_some(), egui::Button::new("Reset firmware")).clicked() {
                c.apply_firmware(setter.unwrap(), FirmwareConfig::default()); state.source = None;
            }
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect(205., 540., 495., 130.)), |ui| {
            ui.label("Modules run in order. Self/forward connections and feedback read the preceding frame; no patch can recurse indefinitely.");
            ui.small("Assignments select which front control drives each target. In Original mode, Phase twist and Input influence use the retained SU(3) controls.");
            ui.small("The Loop port accepts input, previous-output and module signals. Connecting Circuit A/B restores Native feedback.");
        });
    });
}
