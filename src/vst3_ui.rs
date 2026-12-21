use super::{egui, Arc, CYAN};
use crate::vst3_host::{self as host, Patch, Slot};
use mirror_rack_modulation as link;

pub struct Browser {
    files: Vec<(String, String)>,
    selected: Option<(String, Vec<(String, String)>)>,
    query: String,
    pub error: String,
}
impl Browser {
    pub fn new() -> Self {
        Self {
            files: host::installed(),
            selected: None,
            query: String::new(),
            error: String::new(),
        }
    }
    pub fn draw(&mut self, ui: &mut egui::Ui) -> Option<(String, Patch)> {
        if !self.error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &self.error);
        }
        if let Some((path, classes)) = &self.selected {
            let mut choice = None;
            for (uid, name) in classes {
                if ui.button(name).clicked() {
                    choice = Some((path.clone(), Patch::new(path, uid.clone(), name.clone())));
                }
            }
            if ui.button("Back to installed plug-ins").clicked() {
                self.selected = None;
            }
            return choice;
        }
        ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search installed VST3s"));
        if self.files.is_empty() {
            ui.label("No VST3s in the system or user plug-in folders.");
        }
        let filter = self.query.to_lowercase();
        let mut choice = None;
        egui::ScrollArea::vertical()
            .max_height(220.)
            .show(ui, |ui| {
                for (path, name) in &self.files {
                    if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                        continue;
                    }
                    let item = ui
                        .add_sized([254., 27.], egui::Button::new(name).truncate())
                        .on_hover_text(path);
                    #[cfg(test)]
                    super::tests::remember_control(ui, name, &item);
                    if item.clicked() {
                        self.error.clear();
                        let mut classes = host::classes(path);
                        match classes.len() {
                            0 => self.error = format!("No compatible VST3 in {name}."),
                            1 => {
                                let (uid, title) = classes.pop().unwrap();
                                choice = Some((path.clone(), Patch::new(path, uid, title)));
                            }
                            _ => self.selected = Some((path.clone(), classes)),
                        }
                        break;
                    }
                }
            });
        choice
    }
}

pub struct Panel {
    slot: Arc<Slot>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    editor: Option<host::Editor>,
    unavailable: bool,
    query: String,
}
impl Panel {
    pub fn new(slot: Arc<Slot>) -> Self {
        Self {
            slot,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            editor: None,
            unavailable: false,
            query: String::new(),
        }
    }
    pub fn hide(&mut self) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.editor = None;
        }
        self.unavailable = false;
    }
    pub fn draw(&mut self, ui: &mut egui::Ui, editable: bool) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if self.editor.as_ref().is_some_and(|e| !e.visible(&self.slot)) {
            self.hide();
        }
        let (params, error) = self.slot.view();
        let name = self.slot.name();
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(10, 19, 20))
            .inner_margin(28)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal(|ui| {
                    ui.colored_label(CYAN, egui::RichText::new("VST3").monospace().size(18.));
                    ui.add_sized(
                        [370., 36.],
                        egui::Label::new(egui::RichText::new(name).size(25.)).truncate(),
                    );
                    #[cfg(any(target_os = "macos", target_os = "windows"))]
                    {
                        let parent = ui
                            .ctx()
                            .data(|d| d.get_temp::<usize>(egui::Id::new("itb-native-parent")))
                            .unwrap_or_default();
                        let open = self.editor.is_some();
                        let button =
                            egui::Button::new(if open { "Close Editor" } else { "Open Editor" })
                                .min_size(egui::vec2(124., 30.));
                        if ui
                            .add_enabled(parent != 0 && error.is_empty() && editable, button)
                            .clicked()
                        {
                            if open {
                                self.hide();
                            } else {
                                self.editor = host::Editor::open(&self.slot, parent);
                                self.unavailable = self.editor.is_none();
                            }
                        }
                    }
                    for (key, title) in [
                        (link::INPUT_AMPLITUDE, "Input amplitude"),
                        (link::OUTPUT_AUDIO, "Output audio"),
                    ] {
                        let r = ui.add_sized(
                            [154., 30.],
                            egui::Button::new(title).sense(egui::Sense::drag()),
                        );
                        link::ui::source(ui, &r, key as u32, title);
                    }
                });
                ui.separator();
                if !error.is_empty() {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                    return;
                }
                if self.unavailable {
                    ui.label("Native editor unavailable. Use the rack parameters below.");
                }
                if !params.iter().any(Option::is_some) {
                    ui.label("This plug-in exposes no editable parameters.");
                    return;
                }
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text("Search parameters")
                            .desired_width(320.)
                            .font(egui::FontId::proportional(18.)),
                    );
                    if ui.button("Clear").clicked() {
                        self.query.clear();
                    }
                    ui.label("Drop a rack source on a slider to modulate it.");
                });
                ui.add_space(12.);
                let q = self.query.to_lowercase();
                let rows: Vec<_> = params
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| p.as_ref().map(|p| ((i + 1) as u32, p)))
                    .filter(|(_, p)| q.is_empty() || p.label.to_lowercase().contains(&q))
                    .collect();
                if rows.is_empty() {
                    ui.label("No matching parameters.");
                }
                ui.spacing_mut().slider_width = 430.;
                ui.spacing_mut().interact_size.y = 27.;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, 35., rows.len(), |ui, range| {
                        for i in range {
                            let (key, p) = rows[i];
                            ui.push_id(key, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [273., 31.],
                                        egui::Label::new(egui::RichText::new(&p.label).size(17.))
                                            .truncate(),
                                    )
                                    .on_hover_text(&p.label);
                                    let mut v = p.value();
                                    let mut slider =
                                        egui::Slider::new(&mut v, 0.0..=1.0).show_value(false);
                                    if p.steps > 0 {
                                        slider = slider.step_by(1. / p.steps as f64);
                                    }
                                    let r = ui.add_enabled(editable, slider);
                                    if r.changed() {
                                        p.set(v);
                                        #[cfg(any(target_os = "macos", target_os = "windows"))]
                                        if let Some(editor) = &self.editor {
                                            editor.update(p);
                                        }
                                    }
                                    link::ui::destination(ui, &r, key);
                                    ui.monospace(format!("{:5.1}%", p.value() * 100.));
                                    if let Some(delta) = link::ui::display_offset(ui.ctx(), key) {
                                        let live = (p.value() + delta).clamp(0., 1.);
                                        ui.colored_label(CYAN, format!("→ {:.1}%", live * 100.));
                                    }
                                })
                            });
                        }
                    });
            });
    }
}
