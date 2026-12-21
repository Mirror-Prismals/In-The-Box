use crate::{
    ultra_factory::FACTORY,
    ultra_presets::{Expansion, ExpansionKind, Library, Preset},
    UltraControls,
};
use egui_baseview::egui::{self, Color32, Id, RichText, ScrollArea, Stroke, Ui};
use nih_plug::prelude::GuiContext;

const BRASS: Color32 = Color32::from_rgb(211, 168, 101);
const INK: Color32 = Color32::from_rgb(231, 222, 205);
const DIM: Color32 = Color32::from_rgb(169, 161, 148);
const PANEL: Color32 = Color32::from_rgb(27, 26, 24);
const INSET: Color32 = Color32::from_rgb(19, 19, 18);
const OUTLINE: Color32 = Color32::from_rgb(83, 68, 49);
const CATEGORIES: &[&str] = &["Bass", "Lead", "Keys", "Pad", "Drone", "FX", "Utility"];
const LIST_HEIGHT: f32 = 304.0;

pub(crate) struct Browser {
    pub open: bool,
    library: Option<Library>,
    expansion: String,
    category: Option<String>,
    preset: Option<String>,
    search: String,
    status: Option<(String, bool)>,
    save: Option<SaveDraft>,
    confirm_delete: bool,
    has_audio_input: bool,
}

fn preset_button(ui: &mut Ui, controls: &UltraControls) -> bool {
    let name = controls
        .preset_name
        .read()
        .unwrap_or_else(|error| error.into_inner());
    let label = if name.is_empty() {
        "Current patch"
    } else {
        name.as_str()
    };
    style(ui);
    ui.add_sized(
        [368.0, 25.0],
        egui::Button::new(RichText::new(format!("PRESETS   /   {label}")).color(BRASS)).truncate(),
    )
    .on_hover_text("Browse and save complete Color Distortion Original patches")
    .clicked()
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            open: false,
            library: None,
            expansion: "factory".into(),
            category: None,
            preset: None,
            search: String::new(),
            status: None,
            save: None,
            confirm_delete: false,
            has_audio_input: true,
        }
    }
}

struct SaveDraft {
    usage: String,
    name: String,
    category: String,
    description: String,
}

impl Browser {
    #[cfg(test)]
    pub fn show_preview(&mut self) {
        self.open = true;
        self.preset = Some("Copper Coil".into());
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        controls: &UltraControls,
        gui: Option<&dyn GuiContext>,
    ) {
        let open = egui::Area::new(Id::new("ultra_preset_browser_button"))
            .fixed_pos(egui::pos2(1029.0, 13.0))
            .order(egui::Order::Foreground)
            .movable(false)
            .show(ctx, |ui| preset_button(ui, controls))
            .inner;
        self.open |= open;
        self.draw_popup(ctx, controls, gui, Id::new("ultra_presets"));
    }

    #[cfg(feature = "embedded")]
    pub(crate) fn draw_in(
        &mut self,
        ui: &mut Ui,
        controls: &UltraControls,
        gui: Option<&dyn GuiContext>,
    ) {
        let mut button_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("ultra-preset-button")
                .max_rect(egui::Rect::from_min_size(
                    egui::pos2(1029.0, 13.0),
                    egui::vec2(368.0, 25.0),
                )),
        );
        self.open |= preset_button(&mut button_ui, controls);
        self.draw_popup(ui.ctx(), controls, gui, ui.id().with("ultra-presets"));
    }

    fn draw_popup(
        &mut self,
        ctx: &egui::Context,
        controls: &UltraControls,
        gui: Option<&dyn GuiContext>,
        id: Id,
    ) {
        self.has_audio_input=!controls.instrument_variant;
        if !self.open {
            return;
        }
        let mut library = self
            .library
            .take()
            .unwrap_or_else(|| Library::open(FACTORY));
        let response = egui::Modal::new(id)
            .backdrop_color(Color32::from_black_alpha(162))
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0, BRASS))
                    .inner_margin(20.0)
                    .corner_radius(8.0),
            )
            .show(ctx, |ui| {
                style(ui);
                ui.set_width(890.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Presets").size(25.0).color(INK));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.open = false;
                        }
                        if ui.button("Refresh library").clicked() {
                            library.refresh();
                            self.status = None;
                        }
                    });
                });
                ui.add_space(10.0);
                if let Some(expansion) = self.library_view(ui, &library.expansions, gui) {
                    self.patch_actions(ui, &mut library, expansion, controls, gui);
                }
                if let Some((message, error)) = &self.status {
                    ui.add_space(6.0);
                    ui.label(RichText::new(message).color(if *error {
                        Color32::from_rgb(254, 164, 141)
                    } else {
                        BRASS
                    }));
                }
                if !library.warnings.is_empty() {
                    ui.collapsing(
                        format!("Library issues ({})", library.warnings.len()),
                        |ui| {
                            ScrollArea::vertical().max_height(100.0).show(ui, |ui| {
                                for warning in &library.warnings {
                                    ui.label(warning);
                                }
                            });
                        },
                    );
                }
            });
        if response.should_close() {
            self.open = false;
        }
        if !self.open {
            self.confirm_delete = false;
        }
        self.library = Some(library);
    }

    fn library_view(
        &mut self,
        ui: &mut Ui,
        expansions: &[Expansion],
        gui: Option<&dyn GuiContext>,
    ) -> Option<usize> {
        let mut index = expansions
            .iter()
            .position(|p| p.id == self.expansion)
            .unwrap_or(0);
        ui.horizontal_top(|ui| {
            column(ui, 171.0, "Expansion", |ui| {
                for (i, expansion) in expansions.iter().enumerate() {
                    if row(ui, index == i, &expansion.name, "").clicked() && index != i {
                        index = i;
                        self.expansion.clone_from(&expansion.id);
                        self.category = None;
                        self.preset = None;
                        self.search.clear();
                        self.status = None;
                        self.confirm_delete = false;
                    }
                }
            });

            let Some(expansion) = expansions.get(index) else {
                return;
            };
            let categories = expansion
                .presets
                .iter()
                .map(|patch| patch.category.as_str())
                .collect::<std::collections::BTreeSet<_>>();
            if self
                .category
                .as_deref()
                .is_some_and(|category| !categories.contains(category))
            {
                self.category = None;
                self.preset = None;
            }
            column(ui, 159.0, "Sound type", |ui| {
                if row(ui, self.category.is_none(), "All sounds", "").clicked() {
                    self.category = None;
                    self.select_patch(None);
                }
                for category in categories {
                    if row(ui, self.category.as_deref() == Some(category), category, "").clicked() {
                        self.category = Some(category.to_owned());
                        self.select_patch(None);
                    }
                }
            });
            column(ui, 516.0, "Patch", |ui| {
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search this expansion")
                        .desired_width(f32::INFINITY)
                        .char_limit(80),
                );
                if search.changed() {
                    self.select_patch(None);
                }
                ui.add_space(6.0);
                let query = self.search.trim().to_lowercase();
                let category = self.category.clone();
                let mut shown = 0;
                for patch in expansion.presets.iter().filter(|p| {
                    category
                        .as_ref()
                        .is_none_or(|category| category == &p.category)
                        && (query.is_empty()
                            || p.name.to_lowercase().contains(&query)
                            || p.description.to_lowercase().contains(&query)
                            || p.category.to_lowercase().contains(&query))
                }) {
                    shown += 1;
                    let current = self.preset.as_deref() == Some(&patch.name);
                    let response = ui.add_enabled_ui(self.available(patch),|ui|row(ui,current,&patch.name,&format!("{} · {}",voice_label(patch),usage_label(&patch.usage)))).inner;
                    if response.clicked() {
                        self.select_patch(Some(patch.name.clone()));
                    }
                    if response.double_clicked() {
                        self.load(patch, gui);
                    }
                }
                if shown == 0 {
                    let message =
                        if expansion.kind == ExpansionKind::User && expansion.presets.is_empty() {
                            "Save your current patch to start your library."
                        } else {
                            "No patches match these filters."
                        };
                    ui.label(RichText::new(message).color(DIM));
                }
            });
        });
        expansions.get(index).map(|_| index)
    }

    fn select_patch(&mut self, name: Option<String>) {
        self.preset = name;
        self.status = None;
        self.confirm_delete = false;
    }

    fn available(&self,patch:&Preset)->bool{self.has_audio_input||patch.usage!="AudioInput"}

    fn load(&mut self, patch: &Preset, gui: Option<&dyn GuiContext>) {
        if !self.available(patch){return;}
        if let Some(gui) = gui {
            patch.apply(gui);
            self.status = None;
            self.open = false;
        }
    }

    fn patch_actions(
        &mut self,
        ui: &mut Ui,
        library: &mut Library,
        index: usize,
        controls: &UltraControls,
        gui: Option<&dyn GuiContext>,
    ) {
        let expansion = &library.expansions[index];
        let patch = self
            .preset
            .as_ref()
            .and_then(|name| expansion.presets.iter().find(|p| &p.name == name));
        let mut delete = None;
        ui.add_space(12.0);
        if let Some(patch) = patch {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&patch.name).strong().size(17.0));
                ui.label(
                    RichText::new(format!("{}  /  {}", patch.category, voice_label(patch)))
                        .color(BRASS),
                );
            });
            ui.label(RichText::new(&patch.description).color(DIM));
        } else {
            ui.label(RichText::new("Select a patch to see its details.").color(DIM));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    patch.is_some_and(|p|self.available(p)) && gui.is_some(),
                    egui::Button::new("Load patch"),
                )
                .clicked()
            {
                self.load(patch.expect("enabled only with a selection"), gui);
            }
            if patch.is_some() && expansion.kind == ExpansionKind::User {
                if self.confirm_delete {
                    if ui.button("Delete this patch").clicked() {
                        delete = self.preset.clone();
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_delete = false;
                    }
                } else if ui.button("Delete…").clicked() {
                    self.confirm_delete = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(gui.is_some(), egui::Button::new("Save current as…"))
                    .clicked()
                {
                    self.save = Some(SaveDraft {
                        usage: "Unspecified".into(),
                        name: String::new(),
                        category: self.category.clone().unwrap_or_else(|| "Utility".into()),
                        description: String::new(),
                    });
                }
            });
        });
        if let Some(name) = delete {
            match library.delete_user(&name) {
                Ok(()) => {
                    self.select_patch(None);
                    self.status = Some((format!("Deleted {name}"), false));
                }
                Err(error) => self.status = Some((error, true)),
            }
        }
        self.save_form(ui, library, controls, gui);
    }

    fn save_form(
        &mut self,
        ui: &mut Ui,
        library: &mut Library,
        controls: &UltraControls,
        gui: Option<&dyn GuiContext>,
    ) {
        let (Some(mut draft), Some(gui)) = (self.save.take(), gui) else {
            return;
        };
        ui.add_space(8.0);
        ui.separator();
        let mut keep_draft = true;
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.add(
                egui::TextEdit::singleline(&mut draft.name)
                    .char_limit(80)
                    .desired_width(318.0),
            );
            ui.label("Sound type");
            egui::ComboBox::from_id_salt("save_category")
                .width(160.0)
                .selected_text(&draft.category)
                .show_ui(ui, |ui| {
                    for category in CATEGORIES {
                        ui.selectable_value(&mut draft.category, (*category).into(), *category);
                    }
                });
        });
        egui::ComboBox::from_id_salt("save_usage").selected_text(usage_label(&draft.usage)).show_ui(ui,|ui|{for usage in ["Unspecified","Either","AudioInput","MidiNotes"]{ui.selectable_value(&mut draft.usage,usage.into(),usage_label(usage));}});
        ui.horizontal(|ui| {
            ui.label("Description");
            ui.add(
                egui::TextEdit::singleline(&mut draft.description)
                    .char_limit(200)
                    .desired_width(450.0),
            );
            if ui
                .add_enabled(
                    !draft.name.trim().is_empty(),
                    egui::Button::new("Save to User"),
                )
                .clicked()
            {
                match library.save_user_with_usage(gui, &draft.name, &draft.category, &draft.description,&draft.usage) {
                    Ok(()) => {
                        let name = draft.name.trim().to_owned();
                        *controls
                            .preset_name
                            .write()
                            .unwrap_or_else(|e| e.into_inner()) = name.clone();
                        self.status = Some((format!("Saved {name} to User"), false));
                        self.expansion = "user".into();
                        self.category = Some(draft.category.clone());
                        self.preset = Some(name);
                        self.search.clear();
                        keep_draft = false;
                    }
                    Err(error) => self.status = Some((error, true)),
                }
            }
            if ui.button("Cancel").clicked() {
                keep_draft = false;
            }
        });
        if keep_draft {
            self.save = Some(draft);
        }
    }
}

fn voice_label(patch: &Preset) -> String {
    match patch.voices {
        Some(1) => "Mono".into(),
        Some(voices) => format!("Poly · {voices}"),
        None => "Free".into(),
    }
}

fn column(ui: &mut Ui, width: f32, caption: &str, contents: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.label(RichText::new(caption).color(BRASS).strong());
        egui::Frame::new()
            .inner_margin(8.0)
            .fill(INSET)
            .stroke(Stroke::new(1.0, OUTLINE))
            .corner_radius(4.0)
            .show(ui, |ui| {
                ui.set_min_size(egui::vec2(width - 18.0, LIST_HEIGHT));
                ScrollArea::vertical()
                    .id_salt(caption)
                    .max_height(LIST_HEIGHT)
                    .auto_shrink([false, false])
                    .show(ui, contents);
            });
    });
}

fn row(ui: &mut Ui, selected: bool, label: &str, detail: &str) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 27.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    if selected || response.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, Color32::from_rgb(64, 49, 31));
    }
    let font = egui::FontId::proportional(13.0);
    let color = if selected { BRASS } else { INK };
    let painter = ui.painter().with_clip_rect(rect);
    painter.text(
        rect.left_center() + egui::vec2(7.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    if !detail.is_empty() {
        let width = 100.0;
        let details =
            egui::Rect::from_min_max(egui::pos2(rect.right() - width, rect.top()), rect.max);
        painter.rect_filled(
            details,
            3.0,
            if selected || response.hovered() {
                Color32::from_rgb(64, 49, 31)
            } else {
                INSET
            },
        );
        painter.text(
            rect.right_center() - egui::vec2(8.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            detail,
            egui::FontId::proportional(12.0),
            DIM,
        );
    }
    response
}

fn style(ui: &mut Ui) {
    let v = ui.visuals_mut();
    v.override_text_color = Some(INK);
    v.panel_fill = PANEL;
    v.extreme_bg_color = INSET;
    v.widgets.inactive.weak_bg_fill = INSET;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, OUTLINE);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(64, 49, 31);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(91, 62, 31);
}

fn usage_label(usage:&str)->&'static str{match usage{"AudioInput"=>"External audio required","MidiNotes"=>"MIDI notes required","Either"=>"Audio or MIDI",_=>"Usage unspecified"}}
