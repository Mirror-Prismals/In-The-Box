//! Original Hyacinth's faceplate and attached routing and modulation panels.
#[cfg(test)]
use crate::ultra_controls::engine_target_is_db_output;
use crate::{
    ui,
    ultra_controls::{
        decode_engine_target, engine_has_internal_voices, engine_target, engine_target_is_output,
        engine_target_needs_free_mode, HyacinthUltraControls, ModRoute, FILTER_TARGET_START,
        FM_LABELS, FM_PAIRS, FM_TARGET_START, LFO_RATE_TARGET_START, MASTER_TARGET,
        RING_TARGET_START, SOURCE_LABELS, TARGET_LABELS,
    },
    ultra_mod_drag::Routing,
    DisplayState,
};
use egui_baseview::egui::{self, Color32, Rect, RichText, Sense, Stroke, Vec2};
use hyacinth_dsp::{engines::Engine, graph::specs};
use nih_plug::prelude::*;
use std::sync::{atomic::Ordering, Arc};

#[cfg(test)]
#[path = "ultra_face_preview.rs"]
mod ultra_face_preview;
#[path = "ultra_preset_browser.rs"]
mod ultra_preset_browser;
#[path = "ultra_right_bank.rs"]
mod ultra_right_bank;

const ACCENT: Color32 = Color32::from_rgb(224, 203, 251);
const PANEL: Color32 = Color32::from_rgb(44, 35, 58);
const EDGE: Color32 = Color32::from_rgb(138, 117, 156);
const CERAMIC: Color32 = Color32::from_rgb(239, 223, 200);
const CANVAS: [f32; 2] = [1440., 980.];
const BOUNDED_BUS_LABELS: [&str; 3] = ["Direct", "Filter A", "Filter B"];
const LANE_NAMES: [&str; 3] = ["Oscillator A", "Oscillator B", "Oscillator C"];
const LANE_SHORT_NAMES: [&str; 3] = ["Osc A", "Osc B", "Osc C"];
const LANE_MIX_TARGETS: [&str; 6] = [
    "Osc A mix level",
    "Osc A pan",
    "Osc B mix level",
    "Osc B pan",
    "Osc C mix level",
    "Osc C pan",
];

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Destination {
    Rack(usize),
    Engine(usize),
}

impl Destination {
    pub(crate) fn from_route(route: &ModRoute) -> Self {
        let rack = route.target_index();
        let engine = route.engine_target.value() as usize;
        if rack == 0 && engine != 0 {
            Self::Engine(engine)
        } else {
            Self::Rack(rack)
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Engine(target) => decode_engine_target(target)
                .map(|(lane, engine, param)| {
                    format!(
                        "{} · {} · {}",
                        LANE_SHORT_NAMES[lane],
                        engine.name(),
                        specs(engine as usize)[param].label
                    )
                })
                .unwrap_or_else(|| "Unavailable engine control".into()),
            Self::Rack(target @ 1..=6) => LANE_MIX_TARGETS[target - 1].into(),
            Self::Rack(MASTER_TARGET) => "Rack master level".into(),
            Self::Rack(target) => TARGET_LABELS
                .get(target)
                .copied()
                .unwrap_or("Unavailable")
                .into(),
        }
    }

    pub(crate) fn write(self, setter: Option<&ParamSetter<'_>>, route: &ModRoute) {
        set(setter,&route.spectral_target,if let Self::Rack(t)=self {if t>=crate::ultra_controls::SPECTRAL_TARGET_START {(t-crate::ultra_controls::SPECTRAL_TARGET_START+1)as i32}else{0}}else{0});
        match self {
            Self::Rack(0) => {
                set(setter, &route.engine_target, 0);
                set(setter, &route.target, 0);
            }
            Self::Rack(target) => {
                set(setter, &route.target, if target>=crate::ultra_controls::SPECTRAL_TARGET_START {0}else{target as i32});
                set(setter, &route.engine_target, 0);
            }
            Self::Engine(target) => {
                set(setter, &route.engine_target, target as i32);
                set(setter, &route.target, 0);
            }
        }
    }
}

#[cfg(test)]
#[path = "ultra_mod_drag_tests.rs"]
mod drag_tests;

#[cfg(test)]
#[path = "ultra_voice_tests.rs"]
mod voice_tests;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Deck {
    #[default]
    Modulation,
    Routing,
    Phase,
}

pub struct EmbeddedHyacinthUltraPanel {
    controls: Arc<HyacinthUltraControls>,
    displays: [Arc<DisplayState>; 3],
    engines: [ui::UiState; 3],
    selected: usize,
    deck: Deck,
    right_bank: ultra_right_bank::RightBank,
    faceplate: Option<egui::TextureHandle>,
    pad_host: Option<Arc<dyn GuiContext>>,
    preset_browser: ultra_preset_browser::Browser,
}

impl EmbeddedHyacinthUltraPanel {
    pub fn new(controls: Arc<HyacinthUltraControls>, displays: [Arc<DisplayState>; 3]) -> Self {
        Self {
            controls,
            displays,
            engines: std::array::from_fn(|_| ui::UiState::default()),
            selected: 0,
            deck: Deck::default(),
            right_bank: ultra_right_bank::RightBank::default(),
            faceplate: None,
            pad_host: None,
            preset_browser: ultra_preset_browser::Browser::default(),
        }
    }

    pub fn clear_instance_ui(&self,ctx:&egui::Context){Routing::new(&self.controls,None).clear_instance(ctx);}

    pub fn preferred_size(&self) -> [f32; 2] {
        CANVAS
    }

    pub fn set_visible(&mut self, visible: bool) {
        for (index, display) in self.displays.iter().enumerate() {
            let active = visible && self.selected == index;
            // Release the audition key when this oscillator leaves the screen.
            let was_active = display.open.swap(active, Ordering::AcqRel);
            if was_active && !active {
                self.engines[index].release_audition_key(self.controls.engine(index), display);
            }
            if !active {
                let setter = self
                    .pad_host
                    .as_ref()
                    .map(|host| ParamSetter::new(host.as_ref()));
                self.engines[index].release_soda_pad(self.controls.engine(index), setter.as_ref());
            }
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        host: Option<&Arc<dyn GuiContext>>,
        prefix: &'static str,
    ) {
        let setter = host.map(|host| ParamSetter::new(host.as_ref()));
        self.pad_host = host.cloned();
        let controls = Arc::clone(&self.controls);
        let current_preset = controls.preset_name.read().unwrap().clone();
        let routing = Routing::new(&controls, setter.as_ref());
        let (rect, _) = ui.allocate_exact_size(Vec2::from(CANVAS), Sense::hover());
        let at = |x, y, w, h| Rect::from_min_size(rect.min + Vec2::new(x, y), Vec2::new(w, h));
        let header = at(18., 17., 1016., 85.);
        let preset = at(1040., 30., 365., 33.);
        let engine = at(18., 114., 424., 621.);
        let visual = at(454., 114., 558., 621.);
        let modulators = at(1024., 114., 398., 621.);
        let deck = at(18., 747., 1404., 215.);
        let original = self.faceplate.get_or_insert_with(|| {
            ui::artwork_texture(
                ui.ctx(),
                "Original Hyacinth ceramic chassis",
                include_bytes!("../assets/hyacinth-ultra-faceplate.png"),
            )
        });
        let face_engine =
            Engine::from_index(controls.engine(self.selected).engine.value() as usize);
        let themed = crate::engine_ui::faces::ultra_faceplate(ui.ctx(), face_engine);
        let texture = themed.as_ref().unwrap_or(original);
        ui.painter().image(
            texture.id(),
            rect,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
        faceplate_style(ui);
        if crate::engine_ui::faces::themed(face_engine) {
            // Keep the original metal profile and widget geometry; replace the
            // original purple widget tint and ivory ink with neutral silver.
            let visuals = &mut ui.style_mut().visuals;
            visuals.override_text_color = Some(Color32::from_rgb(237, 239, 242));
            visuals.extreme_bg_color = Color32::from_rgb(25, 28, 31);
            visuals.widgets.inactive.bg_fill = Color32::from_rgb(62, 67, 72);
            visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(57, 62, 67);
            visuals.widgets.inactive.bg_stroke.color = Color32::from_rgb(135, 144, 151);
            visuals.selection.bg_fill = Color32::from_rgb(78, 89, 99);
            visuals.selection.stroke.color = Color32::from_rgb(225, 232, 238);
        }
        panel_region(ui, header.shrink2(Vec2::new(15., 8.)), "header", |ui| {
            self.header(ui, setter.as_ref(), &routing);
        });
        panel_region(ui, preset, "preset-button", |ui| {
            self.preset_browser
                .button(ui, &current_preset, host.is_some());
        });

        self.set_visible(true);
        let selected = self.selected;
        let engine_controls = controls.engine(selected);
        let display = &self.displays[selected];
        let state = &mut self.engines[selected];
        panel_region(ui, engine.shrink(12.), ("engine", selected), |ui| {
            ui::draw_ultra_engine_controls(
                ui,
                state,
                engine_controls,
                display,
                setter.as_ref(),
                Some((&routing, selected)),
            );
        });
        panel_region(ui, visual.shrink(12.), ("visual", selected), |ui| {
            ui::draw_ultra_engine_visual(ui, state, engine_controls, display, setter.as_ref());
        });
        panel_region(ui, modulators.shrink(12.), "modulators", |ui| {
            self.right_bank
                .draw(ui, &controls, setter.as_ref(), &routing, Engine::from_index(engine_controls.engine.value() as usize));
        });
        panel_region(ui, deck.shrink2(Vec2::new(13., 9.)), "deck", |ui| {
            ui.horizontal(|ui| {
                for (deck, label) in [
                    (Deck::Modulation, "Modulation"),
                    (Deck::Routing, "Oscillators & Routing"),
                    (Deck::Phase, "Phase & Ring"),
                ] {
                    if ui.selectable_label(self.deck == deck, label).clicked() {
                        self.deck = deck;
                    }
                }
                if let Some(message) = routing.feedback(ui.ctx()) {
                    ui.separator();
                    ui.label(RichText::new(message).color(ACCENT));
                }
            });
            ui.separator();
            match self.deck {
                Deck::Modulation => self.modulation(ui, setter.as_ref()),
                Deck::Routing => self.oscillator_routing(ui, setter.as_ref(), &routing),
                Deck::Phase => self.phase(ui, setter.as_ref(), &routing),
            }
        });
        if self.preset_browser.draw(
            ui.ctx(),
            host.map(|host| host.as_ref()),
            prefix,
            &current_preset,
        ) {
            self.set_visible(false);
            self.selected = 0;
            self.engines = std::array::from_fn(|_| ui::UiState::default());
        }
        self.set_visible(true);
        // The baseview backend reschedules delayed repaint on every tick.
        ui.ctx().request_repaint();
    }

    fn header(
        &mut self,
        ui: &mut egui::Ui,
        setter: Option<&ParamSetter<'_>>,
        routing: &Routing<'_>,
    ) {
        ui.horizontal(|ui| {
            // All five Blender plates reserve x=34..146 for the ORIGINAL tape.
            // Keep the live title and oscillator selectors clear of its lifted edge.
            ui.allocate_ui(Vec2::new(250., 0.), |ui| {
                ui.set_min_width(250.);
                ui.add_space(122.);
                let engine = self.loaded_engine(self.selected);
                let ink = if crate::engine_ui::faces::themed(engine) {
                    Color32::from_rgb(240, 242, 244)
                } else {
                    CERAMIC
                };
                ui.label(RichText::new("HYACINTH").color(ink).size(25.).strong());
            });
            for (index, name) in LANE_NAMES.iter().enumerate() {
                let engine = self.loaded_engine(index);
                let label = format!("{}  •  {}", name, engine.name());
                if ui.selectable_label(self.selected == index, label).clicked() {
                    self.selected = index;
                }
            }
        });
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let master = slider(ui, "Master", &self.controls.master, setter, 110., Some(MASTER_TARGET));
            routing.destination(ui, &master, Destination::Rack(MASTER_TARGET));
            let applied = f32::from_bits(self.displays[0].ultra_master_level.load(Ordering::Relaxed));
            if applied.is_finite() {
                ui.label(RichText::new(format!("Applied {:.0}%", applied * 100.)).small().color(ACCENT))
                    .on_hover_text("Master gain after envelopes and LFOs. The Master slider stores the base value; this readout shows the gain currently applied to the audio.");
            }
            toggle(ui, "Bypass", &self.controls.bypass, setter);
        });
    }

    fn oscillator_routing(
        &self,
        ui: &mut egui::Ui,
        setter: Option<&ParamSetter<'_>>,
        routing: &Routing<'_>,
    ) {
        ui.columns(3, |columns| {
            for (index, ui) in columns.iter_mut().enumerate() {
                let lane = &self.controls.oscillators[index];
                card(ui, LANE_NAMES[index], |ui| {
                    ui.horizontal(|ui| {
                        toggle(ui, "Enabled", &lane.enabled, setter);
                        crate::engine_ui::workspace::pick_voices(
                            ui,
                            self.controls.engine(index),
                            self.loaded_engine(index),
                            setter,
                        );
                    });
                    choices(ui, "Output", &lane.route, &BOUNDED_BUS_LABELS, setter, 124.);
                    ui.add_space(5.);
                    let level = slider(ui, "Mix level", &lane.level, setter, 168., Some(1 + index * 2)).on_hover_text(
                        "Level of this oscillator in the rack mix, before its output routing.",
                    );
                    let pan = slider(ui, "Pan", &lane.pan, setter, 168., Some(2 + index * 2));
                    routing.destination(ui, &level, Destination::Rack(1 + index * 2));
                    routing.destination(ui, &pan, Destination::Rack(2 + index * 2));
                });
            }
        });
    }

    fn modulation(&self, ui: &mut egui::Ui, setter: Option<&ParamSetter<'_>>) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("hyacinth-ultra-modulation")
                    .striped(true)
                    .spacing(Vec2::new(18., 9.))
                    .show(ui, |ui| {
                        for label in ["", "Source", "Destination", "Depth", "Status", ""] {
                            ui.label(RichText::new(label).color(ACCENT).strong());
                        }
                        ui.end_row();
                        for (index, route) in self.controls.routes.iter().enumerate() {
                            ui.label(format!("{}", index + 1));
                            ui.push_id(("source", index), |ui| {
                                let mut index=route.source_index();let before=index;
                                egui::ComboBox::from_id_salt("source").width(208.).selected_text(SOURCE_LABELS[index]).show_ui(ui,|ui|{for(i,label)in SOURCE_LABELS.iter().enumerate(){ui.selectable_value(&mut index,i,*label);}});
                                if index!=before {if route.is_empty() && route.amount.value()==0. { set(setter,&route.amount,1.); } set(setter,&route.motion_source,index.saturating_sub(8)as i32);set(setter,&route.source,if index<=8{index as i32}else{0});}
                            });
                            ui.push_id(("destination", index), |ui| {
                                self.destination_picker(ui, route, setter);
                            });
                            ui.push_id(("depth", index), |ui| {
                                slider(ui, "", &route.amount, setter, 192., None);
                            });
                            let (status, explanation) = self.route_status(
                                route.source_index() as i32,
                                Destination::from_route(route),
                                route.amount.value(),
                            );
                            let label = match status {
                                "Active" | "Per-note amp envelope" | "Shared amp envelope" => {
                                    RichText::new(status).color(Color32::LIGHT_GREEN)
                                }
                                "Paused" => RichText::new(status).color(Color32::LIGHT_YELLOW),
                                _ => RichText::new(status).weak(),
                            };
                            ui.add_sized([165., 18.], egui::Label::new(label).truncate())
                                .on_hover_text(explanation);
                            if ui
                                .add_enabled(
                                    setter.is_some() && !route.is_empty(),
                                    egui::Button::new("Clear"),
                                )
                                .on_hover_text("Clear this modulation row.")
                                .clicked()
                            {
                                set(setter, &route.motion_source, 0);
                                set(setter, &route.source, 0);
                                Destination::Rack(0).write(setter, route);
                                set(setter, &route.amount, 1.);
                            }
                            ui.end_row();
                        }
                    });
            });
    }

    fn loaded_engine(&self, lane: usize) -> Engine {
        Engine::from_index(self.controls.engine(lane).engine.value() as usize)
    }

    fn destination_picker(
        &self,
        ui: &mut egui::Ui,
        route: &ModRoute,
        setter: Option<&ParamSetter<'_>>,
    ) {
        let destination = Destination::from_route(route);
        let mut selected = destination;
        let label = destination.label();
        let response = ui
            .add_enabled_ui(setter.is_some(), |ui| {
                egui::ComboBox::from_id_salt("controls")
                    .selected_text(&label)
                    .width(420.)
                    .height(393.)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut selected, Destination::Rack(0), "Off");
                        for (lane, name) in LANE_NAMES.iter().enumerate() {
                            let engine = self.loaded_engine(lane);
                            ui.separator();
                            let availability = if self.controls.oscillators[lane].enabled.value() {
                                ""
                            } else {
                                " · Disabled"
                            };
                            ui.label(
                                RichText::new(format!("{name} · {}{availability}", engine.name()))
                                    .strong(),
                            );
                            for (param, spec) in specs(engine as usize).iter().enumerate() {
                                if let Some(target) = engine_target(lane, engine, param) {
                                    let source = if engine_target_needs_free_mode(engine, param) {
                                        format!("    {} · Free / Lock", spec.label)
                                    } else {
                                        format!("    {}", spec.label)
                                    };
                                    ui.selectable_value(
                                        &mut selected,
                                        Destination::Engine(target),
                                        source,
                                    );
                                }
                            }
                        }
                        ui.separator();
                        ui.label(RichText::new("Rack controls").strong());
                        for target in 1..TARGET_LABELS.len() {
                            if !self.controls.modulation_target_available(target){continue;}
                            let destination = Destination::Rack(target);
                            let option =
                                ui.selectable_value(&mut selected, destination, destination.label());
                            if matches!(target, 1 | 3 | 5) {
                                option.on_hover_text(
                                    "Level of this oscillator in the rack mix, before its output routing.",
                                );
                            }
                        }
                    })
                    .response
            })
            .inner;
        response.on_hover_text(label);
        if selected != destination {
            if route.is_empty() && route.amount.value() == 0. { set(setter, &route.amount, 1.); }
            selected.write(setter, route);
        }
    }

    fn route_status(
        &self,
        source: i32,
        destination: Destination,
        depth: f32,
    ) -> (&'static str, String) {
        if source == 0 || destination == Destination::Rack(0) {
            return ("Off", "Choose a source and a destination.".into());
        }
        let paused = |explanation: String| ("Paused", explanation);
        let oscillator_disabled = |lane: usize| {
            (!self.controls.oscillators[lane].enabled.value())
                .then(|| paused(format!("Enable {} to resume this route.", LANE_NAMES[lane])))
        };
        let mut amplitude_envelope_free_mode = None;
        let mut internal_voice_envelope = false;
        if let Destination::Rack(target)=destination {if !self.controls.modulation_target_available(target){return paused("This destination belongs to a different filter type.".into());}}
        match destination {
            Destination::Engine(target) => {
                let Some((lane, engine, parameter)) = decode_engine_target(target) else {
                    return paused("Choose an available engine control.".into());
                };
                if self.loaded_engine(lane) != engine {
                    return paused(format!(
                        "Load {} on {} to resume this route.",
                        engine.name(),
                        LANE_NAMES[lane]
                    ));
                }
                if let Some(status) = oscillator_disabled(lane) {
                    return status;
                }
                if engine_target_needs_free_mode(engine, parameter)
                    && !self.controls.engine(lane).running.value()
                    && !self.controls.engine(lane).rate_lock.value()
                {
                    return paused(
                        "Use Rate: Free or Rate: Lock to modulate its manual tuning control."
                            .into(),
                    );
                }
                if (1..=4).contains(&source) && engine_target_is_output(engine, parameter) {
                    amplitude_envelope_free_mode = Some(self.controls.engine(lane).running.value());
                    internal_voice_envelope = engine_has_internal_voices(engine);
                }
            }
            Destination::Rack(target) if (1..FILTER_TARGET_START).contains(&target) => {
                if let Some(status) = oscillator_disabled((target - 1) / 2) {
                    return status;
                }
            }
            Destination::Rack(target) if (FILTER_TARGET_START..MASTER_TARGET).contains(&target) => {
                let filter = (target - FILTER_TARGET_START) / 2;
                if !self.controls.filters[filter].enabled.value() {
                    return paused(format!(
                        "Enable Filter {} to resume this route.",
                        if filter == 0 { "A" } else { "B" }
                    ));
                }
            }
            Destination::Rack(target)
                if (FM_TARGET_START..LFO_RATE_TARGET_START).contains(&target) =>
            {
                let start = if target >= RING_TARGET_START {
                    RING_TARGET_START
                } else {
                    FM_TARGET_START
                };
                let (from, to) = FM_PAIRS[target - start];
                if let Some(status) = oscillator_disabled(from).or_else(|| oscillator_disabled(to))
                {
                    return status;
                }
            }
            Destination::Rack(target) if target >= TARGET_LABELS.len() => {
                return paused("Choose an available destination.".into());
            }
            _ => {}
        }
        if self.controls.bypass.value() {
            return paused("Turn off Original Hyacinth bypass to resume this route.".into());
        }
        if depth == 0. {
            return (
                "Off",
                "Increase or invert the depth to apply modulation.".into(),
            );
        }
        if internal_voice_envelope {
            return ("Shared amp envelope", "This engine mixes its voices internally; the envelope shapes their combined output.".into());
        }
        match amplitude_envelope_free_mode {
            Some(false) => (
                "Per-note amp envelope",
                "This envelope shapes each MIDI note before the notes are mixed.".into(),
            ),
            Some(true) => (
                "Active",
                "In Free mode, this envelope is shared across the engine output.".into(),
            ),
            None => (
                "Active",
                "This route applies modulation when the source is running.".into(),
            ),
        }
    }

    fn phase(&self, ui: &mut egui::Ui, setter: Option<&ParamSetter<'_>>, routing: &Routing<'_>) {
        ui.columns(2, |columns| {
            for (group, (column, labels)) in columns.iter_mut().zip(FM_LABELS.chunks(3)).enumerate()
            {
                egui::Grid::new(("hyacinth-ultra-phase", group))
                    .striped(true)
                    .spacing(Vec2::new(18., 10.))
                    .show(column, |ui| {
                        for label in ["Direction", "Phase modulation", "Ring modulation"] {
                            ui.label(RichText::new(label).color(ACCENT).strong());
                        }
                        ui.end_row();
                        for (row, label) in labels.iter().enumerate() {
                            let index = group * 3 + row;
                            ui.label(*label);
                            let phase =
                                slider(ui, "", &self.controls.fm[index].depth, setter, 150., Some(FM_TARGET_START + index));
                            let ring =
                                slider(ui, "", &self.controls.ring[index].depth, setter, 150., Some(RING_TARGET_START + index));
                            routing.destination(
                                ui,
                                &phase,
                                Destination::Rack(FM_TARGET_START + index),
                            );
                            routing.destination(
                                ui,
                                &ring,
                                Destination::Rack(RING_TARGET_START + index),
                            );
                            ui.end_row();
                        }
                    });
            }
        });
    }
}

impl Drop for EmbeddedHyacinthUltraPanel {
    fn drop(&mut self) {
        self.set_visible(false);
    }
}

fn panel_region(
    ui: &mut egui::Ui,
    rect: Rect,
    id: impl std::hash::Hash,
    draw: impl FnOnce(&mut egui::Ui),
) {
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
    child.set_clip_rect(child.clip_rect().intersect(rect));
    draw(&mut child);
}

fn faceplate_style(ui: &mut egui::Ui) {
    let style = ui.style_mut();
    style.spacing.item_spacing = Vec2::new(10., 6.);
    style.visuals.override_text_color = Some(Color32::from_rgb(233, 222, 245));
    style.visuals.extreme_bg_color = Color32::from_rgb(27, 22, 37);
    style.visuals.faint_bg_color = Color32::from_white_alpha(10);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(65, 52, 78);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(61, 49, 75);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(0.9, EDGE.gamma_multiply(0.48));
    style.visuals.selection.bg_fill = Color32::from_rgb(89, 66, 115);
    style.visuals.selection.stroke = Stroke::new(1., ACCENT);
}

fn card(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(PANEL)
        .inner_margin(13)
        .corner_radius(4)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).color(ACCENT).size(19.).strong());
            ui.add_space(7.);
            body(ui);
        });
}

fn set<P: Param>(setter: Option<&ParamSetter<'_>>, parameter: &P, value: P::Plain) {
    if let Some(setter) = setter {
        setter.begin_set_parameter(parameter);
        setter.set_parameter(parameter, value);
        setter.end_set_parameter(parameter);
    }
}

fn toggle(ui: &mut egui::Ui, label: &str, parameter: &BoolParam, setter: Option<&ParamSetter<'_>>) {
    let mut checked = parameter.value();
    if ui
        .add_enabled(setter.is_some(), egui::Checkbox::new(&mut checked, label))
        .changed()
    {
        set(setter, parameter, checked);
    }
}

fn choices(
    ui: &mut egui::Ui,
    label: &str,
    parameter: &IntParam,
    names: &[&str],
    setter: Option<&ParamSetter<'_>>,
    width: f32,
) {
    let mut index = parameter.value();
    ui.horizontal(|ui| {
        if !label.is_empty() {
            ui.label(label);
        }
        ui.add_enabled_ui(setter.is_some(), |ui| {
            egui::ComboBox::from_id_salt(parameter as *const IntParam as usize)
                .selected_text(names.get(index as usize).copied().unwrap_or("—"))
                .width(width)
                .show_ui(ui, |ui| {
                    for (i, name) in names.iter().enumerate() {
                        ui.selectable_value(&mut index, i as i32, *name);
                    }
                });
        });
    });
    if index != parameter.value() {
        set(setter, parameter, index);
    }
}

fn slider(
    ui: &mut egui::Ui,
    label: &str,
    parameter: &FloatParam,
    setter: Option<&ParamSetter<'_>>,
    width: f32,
    target: Option<usize>,
) -> egui::Response {
    let offset = target
        .and_then(|target| mirror_rack_modulation::ui::display_offset(ui.ctx(), target as u32));
    let mut normalized = offset.map(|amount| parameter.preview_normalized(parameter.value() + amount))
        .unwrap_or_else(|| parameter.unmodulated_normalized_value()).clamp(0., 1.);
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = width;
            ui.add_enabled(
                setter.is_some(),
                egui::Slider::new(&mut normalized, 0.0..=1.0)
                    .text(label)
                    .custom_formatter(|number, _| {
                        parameter.normalized_value_to_string(number as f32, true)
                    })
                    .custom_parser(|value| {
                        parameter.string_to_normalized_value(value).map(f64::from)
                    }),
            )
        })
        .inner;
    if let Some(setter) = setter {
        if response.drag_started() {
            setter.begin_set_parameter(parameter);
        }
        if response.changed() {
            if response.dragged() || response.drag_stopped() {
                setter.set_parameter_normalized(parameter, normalized);
            } else {
                set(Some(setter), parameter, parameter.preview_plain(normalized));
            }
        }
        if response.drag_stopped() {
            setter.end_set_parameter(parameter);
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_route_keeps_its_destination_when_the_loaded_engine_changes() {
        let panel = EmbeddedHyacinthUltraPanel::new(
            Arc::new(HyacinthUltraControls::default()),
            std::array::from_fn(|_| Arc::new(DisplayState::default())),
        );
        let route = &panel.controls.routes[0];
        let target = engine_target(0, Engine::Learning, 3).unwrap();
        let load = &panel.controls.engine(0).engine;
        unsafe {
            route
                .engine_target
                .as_ptr()
                .set_normalized_value(route.engine_target.preview_normalized(target as i32));
            load.as_ptr()
                .set_normalized_value(load.preview_normalized(Engine::Learning as i32));
        }
        let dest = Destination::from_route(route);
        assert_eq!(dest.label(), "Osc A · Learning Oscillator · Curiosity");
        assert_eq!(panel.route_status(5, dest, 0.6).0, "Active");

        unsafe {
            load.as_ptr()
                .set_normalized_value(load.preview_normalized(Engine::Ember as i32));
        }
        let dest = Destination::from_route(route);
        assert_eq!(dest.label(), "Osc A · Learning Oscillator · Curiosity");
        let (status, explanation) = panel.route_status(5, dest, 0.6);
        assert_eq!(status, "Paused");
        assert!(explanation.contains("Load Learning Oscillator on Oscillator A"));

        // A legacy rack destination takes precedence if both route fields are set.
        unsafe {
            route
                .target
                .as_ptr()
                .set_normalized_value(route.target.preview_normalized(1));
        }
        let dest = Destination::from_route(route);
        assert_eq!(dest.label(), "Osc A mix level");
        assert_eq!(panel.route_status(1, dest, 1.).0, "Active");
    }

    #[test]
    fn native_output_route_identifies_a_midi_amp_envelope() {
        let panel = EmbeddedHyacinthUltraPanel::new(
            Arc::new(HyacinthUltraControls::default()),
            std::array::from_fn(|_| Arc::new(DisplayState::default())),
        );
        let engine = Engine::Learning;
        let parameter = specs(engine as usize)
            .iter()
            .enumerate()
            .find(|(parameter, _)| engine_target_is_output(engine, *parameter))
            .unwrap()
            .0;
        let controls = panel.controls.engine(0);
        unsafe {
            controls
                .engine
                .as_ptr()
                .set_normalized_value(controls.engine.preview_normalized(engine as i32));
        }
        let dest = Destination::Engine(engine_target(0, engine, parameter).unwrap());
        assert!(dest.label().ends_with("Output dB"));
        assert_eq!(panel.route_status(1, dest, 1.).0, "Per-note amp envelope");
        assert_eq!(panel.route_status(5, dest, 1.).0, "Active");
        assert_eq!(panel.route_status(1, dest, 0.).0, "Off");

        unsafe {
            controls
                .running
                .as_ptr()
                .set_normalized_value(controls.running.preview_normalized(true));
        }
        let (status, explanation) = panel.route_status(1, dest, 1.);
        assert_eq!(status, "Active");
        assert!(explanation.contains("shared across the engine output"));
    }

    #[test]
    fn every_deck_keeps_the_selected_engine_visible_on_the_fixed_canvas() {
        let ctx = egui::Context::default();
        let mut panel = EmbeddedHyacinthUltraPanel::new(
            Arc::new(HyacinthUltraControls::default()),
            std::array::from_fn(|_| Arc::new(DisplayState::default())),
        );
        let canvas =
            egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::from(panel.preferred_size()));
        for (index, deck) in [Deck::Modulation, Deck::Routing, Deck::Phase]
            .into_iter()
            .enumerate()
        {
            panel.deck = deck;
            panel.selected = index % LANE_NAMES.len();
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            panel.draw(ui, None, "h1_");
                            assert_eq!(ui.min_rect(), canvas);
                        });
                },
            );
            let labels = |text: &str, min_x: f32, max_x: f32| {
                output.shapes.iter().any(|shape| match &shape.shape {
                    egui::Shape::Text(label) => {
                        (min_x..max_x).contains(&label.pos.x) && label.galley.text() == text
                    }
                    _ => false,
                })
            };
            assert!(labels("HYACINTH", 150., 165.));
            assert!(labels("Envelopes", 1024., 1422.));
            assert!(labels("PRESETS   /   Current patch", 1040., 1405.));
            assert!(labels("Modulation", 18., 420.));
            let deck_controls: &[&str] = match deck {
                Deck::Modulation => &["Source", "Destination", "Depth", "Status"],
                Deck::Routing => &LANE_NAMES,
                Deck::Phase => &FM_LABELS,
            };
            for control in deck_controls {
                assert!(
                    output.shapes.iter().any(|shape| match &shape.shape {
                        egui::Shape::Text(label) => {
                            label.pos.y > 747.
                                && label.galley.text() == *control
                                && shape.clip_rect.contains_rect(Rect::from_min_size(
                                    label.pos,
                                    label.galley.size(),
                                ))
                        }
                        _ => false,
                    }),
                    "{control} is clipped or missing from the lower panel"
                );
            }
            for (lane, display) in panel.displays.iter().enumerate() {
                assert_eq!(display.open.load(Ordering::Acquire), lane == panel.selected);
            }
        }
    }
}
