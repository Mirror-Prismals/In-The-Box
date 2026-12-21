//! The complete Original Hyacinth patch library.
use crate::ultra_presets;
use egui_baseview::egui::{self, Color32, RichText, ScrollArea, Stroke, Ui};
use nih_plug::prelude::GuiContext;
use std::io::ErrorKind;

const CHAMPAGNE: Color32 = Color32::from_rgb(237, 218, 190);
const IVORY: Color32 = Color32::from_rgb(244, 236, 250);
const DIM: Color32 = Color32::from_rgb(191, 174, 207);
const PANEL: Color32 = Color32::from_rgb(36, 29, 48);
const INSET: Color32 = Color32::from_rgb(24, 19, 34);
const OUTLINE: Color32 = Color32::from_rgb(106, 88, 126);
const SELECTED: Color32 = Color32::from_rgb(77, 61, 102);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Library {
    Factory,
    #[default]
    User,
}

#[derive(Clone, PartialEq, Eq)]
enum Selection {
    Factory(usize),
    User(String),
}

#[derive(Default)]
pub(super) struct Browser {
    open: bool,
    library: Library,
    category: Option<&'static str>,
    selected: Option<Selection>,
    user_names: Vec<String>,
    search: String,
    status: Option<(String, bool)>,
    draft: Option<String>,
    replace: Option<String>,
}

impl Browser {
    pub(super) fn button(&mut self, ui: &mut Ui, current: &str, has_host: bool) {
        style(ui);
        let current = nonempty_name(current);
        let button =
            egui::Button::new(RichText::new(format!("PRESETS   /   {current}")).color(CHAMPAGNE))
                .truncate()
                .min_size(egui::vec2(ui.available_width(), 24.));
        if ui
            .add_enabled(has_host, button)
            .on_hover_text(format!(
                "Browse and save Original Hyacinth presets · {current}"
            ))
            .clicked()
        {
            self.open = true;
            self.search.clear();
            self.category = None;
            self.refresh();
            self.select_current(current);
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn draw(
        &mut self,
        ctx: &egui::Context,
        host: Option<&dyn GuiContext>,
        prefix: &str,
        current: &str,
    ) -> bool {
        if !self.open {
            return false;
        }
        let viewport = ctx.content_rect();
        let width = (viewport.width() - 56.).clamp(1., 844.);
        let height = (viewport.height() - 64.).clamp(1., 588.);
        let list_height = (height - 233.).clamp(116., 350.);
        let response = egui::Modal::new(egui::Id::new(("hyacinth-ultra-preset-browser", prefix)))
            .backdrop_color(Color32::from_black_alpha(158))
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(1., OUTLINE))
                    .inner_margin(15.)
                    .corner_radius(8.),
            )
            .show(ctx, |ui| {
                style(ui);
                ui.set_width(width);
                self.contents(ui, host, prefix, current, width, list_height)
            });
        if response.should_close() || !self.open {
            self.open = false;
            self.draft = None;
            self.replace = None;
        }
        response.inner
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        host: Option<&dyn GuiContext>,
        prefix: &str,
        current: &str,
        width: f32,
        list_height: f32,
    ) -> bool {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Original Hyacinth presets")
                    .size(23.)
                    .color(IVORY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    self.open = false;
                }
                if ui
                    .button("Refresh")
                    .on_hover_text("Refresh the User library")
                    .clicked()
                {
                    self.refresh();
                }
            });
        });
        ui.add_space(8.);
        let navigation_width = (width * 0.23).clamp(88., 166.);
        let patch_width = (width - navigation_width - ui.spacing().item_spacing.x).max(1.);
        let mut load = false;
        ui.horizontal_top(|ui| {
            inset(
                ui,
                navigation_width,
                list_height,
                "library-navigation",
                |ui| {
                    self.navigation(ui);
                },
            );
            inset(ui, patch_width, list_height, "preset-list", |ui| {
                load = self.patches(ui, host.is_some());
            });
        });
        ui.add_space(8.);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 66.),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(66.);
                self.details(ui, current);
            },
        );
        ui.add_space(6.);
        ui.horizontal(|ui| {
            load |= ui
                .add_enabled(
                    host.is_some() && self.selected.is_some(),
                    egui::Button::new(RichText::new("Load preset").strong()).fill(SELECTED),
                )
                .clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(host.is_some(), egui::Button::new("Save current as…"))
                    .clicked()
                {
                    self.draft = Some(String::new());
                    self.replace = None;
                }
            });
        });
        if load && self.open && self.load(host, prefix) {
            return true;
        }
        self.save_form(ui, host, prefix);
        if let Some((status, error)) = &self.status {
            ui.add_space(5.);
            ui.label(RichText::new(status).color(if *error {
                Color32::from_rgb(255, 162, 166)
            } else {
                CHAMPAGNE
            }));
        }
        false
    }

    fn navigation(&mut self, ui: &mut Ui) {
        self.library=Library::User;
        if matches!(self.selected,Some(Selection::Factory(_))){self.selected=None;}
        ui.label(RichText::new("Library").color(CHAMPAGNE).strong());
        ui.add_space(4.);
        for (library, label) in [(Library::User, "User")] {
            if row(ui, self.library == library, label).clicked() && self.library != library {
                self.library = library;
                self.category = None;
                self.selected = None;
                self.search.clear();
                self.status = None;
            }
        }
        if self.library != Library::Factory {
            return;
        }
        ui.add_space(10.);
        ui.label(RichText::new("Sound type").color(CHAMPAGNE).strong());
        ui.add_space(4.);
        if row(ui, self.category.is_none(), "All sounds").clicked() {
            self.category = None;
            self.selected = None;
        }
        let categories = (0..ultra_presets::FACTORY.len())
            .map(ultra_presets::factory_category)
            .filter(|name| !name.is_empty())
            .collect::<std::collections::BTreeSet<_>>();
        for category in categories {
            if row(ui, self.category == Some(category), category).clicked() {
                self.category = Some(category);
                self.selected = None;
            }
        }
    }

    fn patches(&mut self, ui: &mut Ui, has_host: bool) -> bool {
        if ui
            .add(
                egui::TextEdit::singleline(&mut self.search)
                    .id_salt("hyacinth-preset-search")
                    .hint_text("Search presets")
                    .char_limit(80)
                    .desired_width(ui.available_width()),
            )
            .changed()
        {
            self.selected = None;
        }
        ui.add_space(7.);
        let query = self.search.trim().to_lowercase();
        let mut shown = false;
        let mut load = false;
        match self.library {
            Library::Factory => {
                for (index, &(name, description)) in ultra_presets::FACTORY.iter().enumerate() {
                    let category = ultra_presets::factory_category(index);
                    if self.category.is_some_and(|selected| selected != category)
                        || (!query.is_empty()
                            && ![
                                name,
                                description,
                                category,
                                ultra_presets::factory_engines(index),
                            ]
                            .into_iter()
                            .any(|text| text.to_lowercase().contains(&query)))
                    {
                        continue;
                    }
                    shown = true;
                    let response = row(ui, self.selected == Some(Selection::Factory(index)), name);
                    if response.clicked() {
                        self.selected = Some(Selection::Factory(index));
                    }
                    load |= has_host && response.double_clicked();
                }
            }
            Library::User => {
                for name in &self.user_names {
                    if !query.is_empty() && !name.to_lowercase().contains(&query) {
                        continue;
                    }
                    shown = true;
                    let selected = matches!(&self.selected, Some(Selection::User(s)) if s == name);
                    let response = row(ui, selected, name);
                    if response.clicked() {
                        self.selected = Some(Selection::User(name.clone()));
                    }
                    load |= has_host && response.double_clicked();
                }
            }
        }
        if !shown {
            let message = if self.library == Library::User && self.user_names.is_empty() {
                "Your saved presets will appear here."
            } else {
                "No presets match these filters."
            };
            ui.label(RichText::new(message).color(DIM));
        }
        load
    }

    fn details(&self, ui: &mut Ui, current: &str) {
        let (name, category, description, engines) = match &self.selected {
            Some(Selection::Factory(index)) => {
                let (name, description) = ultra_presets::FACTORY[*index];
                (
                    name,
                    ultra_presets::factory_category(*index),
                    description,
                    ultra_presets::factory_engines(*index),
                )
            }
            Some(Selection::User(name)) => (name.as_str(), "User preset", "", ""),
            None => (nonempty_name(current), "", "", ""),
        };
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(name).size(16.).strong()).truncate());
            if !category.is_empty() {
                ui.label(RichText::new(category).color(CHAMPAGNE));
            }
        });
        if !description.is_empty() {
            ui.label(RichText::new(description).color(DIM));
        }
        if !engines.is_empty() {
            ui.label(RichText::new(engines).size(12.).color(CHAMPAGNE));
        }
    }

    fn refresh(&mut self) -> bool {
        match ultra_presets::list() {
            Ok(names) => {
                self.user_names = names;
                if matches!(&self.selected, Some(Selection::User(name)) if !self.user_names.contains(name))
                {
                    self.selected = None;
                }
                self.status = None;
                true
            }
            Err(error) => {
                self.status = Some((format!("Could not refresh User presets. {error}"), true));
                false
            }
        }
    }

    fn select_current(&mut self, current: &str) {
        let factory = ultra_presets::FACTORY
            .iter()
            .position(|entry| entry.0 == current);
        let user = self.user_names.iter().find(|name| name.as_str() == current);
        if self.library == Library::User && user.is_some() {
            self.selected = user.cloned().map(Selection::User);
        } else if let Some(index) = factory {
            self.library = Library::Factory;
            self.selected = Some(Selection::Factory(index));
        } else if let Some(name) = user {
            self.library = Library::User;
            self.selected = Some(Selection::User(name.clone()));
        } else {
            self.selected = None;
        }
    }

    fn load(&mut self, host: Option<&dyn GuiContext>, prefix: &str) -> bool {
        let (Some(host), Some(selection)) = (host, &self.selected) else {
            return false;
        };
        let result = match selection {
            Selection::Factory(index) => ultra_presets::load_factory(host, prefix, *index),
            Selection::User(name) => ultra_presets::load(host, prefix, name),
        };
        match result {
            Ok(()) => {
                self.status = None;
                self.open = false;
                true
            }
            Err(error) => {
                self.status = Some((format!("Could not load the preset. {error}"), true));
                false
            }
        }
    }

    fn save_form(&mut self, ui: &mut Ui, host: Option<&dyn GuiContext>, prefix: &str) {
        let (Some(host), Some(mut draft)) = (host, self.draft.take()) else {
            return;
        };
        ui.add_space(8.);
        ui.separator();
        let mut keep_draft = true;
        let mut save = None;
        if let Some(name) = self.replace.clone() {
            ui.label(format!("Replace the saved preset “{name}”?"));
            ui.horizontal(|ui| {
                if ui.button("Replace preset").clicked() {
                    save = Some((name, true));
                }
                if ui.button("Keep existing").clicked() {
                    self.replace = None;
                }
            });
        } else {
            ui.horizontal(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut draft)
                        .id_salt("hyacinth-preset-name")
                        .hint_text("Preset name")
                        .char_limit(80)
                        .desired_width((ui.available_width() * 0.55).min(320.)),
                );
                let submit = ui
                    .add_enabled(!draft.trim().is_empty(), egui::Button::new("Save to User"))
                    .clicked()
                    || (field.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                if submit && !draft.trim().is_empty() {
                    save = Some((draft.trim().to_owned(), false));
                }
                if ui.button("Cancel").clicked() {
                    keep_draft = false;
                    self.status = None;
                }
            });
        }
        if let Some((name, replace)) = save {
            match ultra_presets::save(host, prefix, &name, replace) {
                Ok(()) => {
                    keep_draft = false;
                    self.replace = None;
                    self.library = Library::User;
                    self.category = None;
                    self.search.clear();
                    if self.refresh() {
                        self.selected = self
                            .user_names
                            .iter()
                            .find(|saved| **saved == name)
                            .or_else(|| {
                                let lowercase_name = name.to_lowercase();
                                self.user_names
                                    .iter()
                                    .find(|saved| saved.to_lowercase() == lowercase_name)
                            })
                            .cloned()
                            .map(Selection::User);
                        self.status = Some((format!("Saved “{name}” to User."), false));
                    }
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists && !replace => {
                    self.replace = Some(name);
                    self.status = None;
                }
                Err(error) => {
                    self.status = Some((format!("Could not save the preset. {error}"), true));
                }
            }
        }
        if keep_draft {
            self.draft = Some(draft);
        }
    }
}

fn nonempty_name(current: &str) -> &str {
    if current.trim().is_empty() {
        "Current patch"
    } else {
        current
    }
}

fn inset(ui: &mut Ui, width: f32, height: f32, id: &'static str, contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(INSET)
        .stroke(Stroke::new(1., OUTLINE))
        .inner_margin(8.)
        .corner_radius(5.)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((width - 18.).max(1.));
                ScrollArea::vertical()
                    .id_salt(id)
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, contents);
            });
        });
}

fn row(ui: &mut Ui, selected: bool, name: &str) -> egui::Response {
    ui.add(
        egui::Button::selectable(selected, name)
            .truncate()
            .min_size(egui::vec2(ui.available_width(), 23.)),
    )
    .on_hover_text(name)
}

fn style(ui: &mut Ui) {
    let visuals = ui.visuals_mut();
    visuals.override_text_color = Some(IVORY);
    visuals.panel_fill = PANEL;
    visuals.extreme_bg_color = INSET;
    visuals.widgets.inactive.weak_bg_fill = INSET;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1., OUTLINE);
    visuals.widgets.hovered.weak_bg_fill = SELECTED;
    visuals.widgets.active.weak_bg_fill = SELECTED;
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(1., CHAMPAGNE);
}
