//! Ultra's extra wooden-panel controls. Coordinates are logical pixels: the
//! original 1000×740 instrument is neither resized nor covered by this layer.
use crate::{mod_drag::Routing, ui::bend_slider, ultra::UltraDisplay, UltraControls};
use egui_baseview::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use nih_plug::prelude::*;
use crate::{circuit,circuit_params};
use std::sync::atomic::Ordering;

// The divider in the panel artwork sits at x=1042 in logical pixels.
const SIDEBAR_LEFT: f32 = 1052.;
const SIDEBAR_WIDTH: f32 = 350.;
pub(crate) const SIDEBAR_CENTER: f32 = SIDEBAR_LEFT + SIDEBAR_WIDTH / 2.;
const IVORY: Color32 = Color32::from_rgb(226, 211, 179);
const DIM: Color32 = Color32::from_rgb(167, 155, 132);
const BRASS: Color32 = Color32::from_rgb(189, 153, 93);
const INSET: Color32 = Color32::from_rgb(24, 24, 21);
#[cfg(feature = "rack-preview")]
use crate::ultra_params::LFO_TARGET_START;
use crate::ultra_params::{
    FilterControls, ModRoute, BEND_RANGE_TARGET_START,
    FM_TARGET_START, MIXER_LEVEL_TARGET_START, SOURCE_LABELS as SOURCE_NAMES,

};

fn set<P: Param>(setter: Option<&ParamSetter>, p: &P, v: P::Plain) {
    if let Some(s) = setter {
        s.begin_set_parameter(p);
        s.set_parameter(p, v);
        s.end_set_parameter(p);
    }
}
fn local_style(ui: &mut egui::Ui) {
    let v = ui.visuals_mut();
    v.override_text_color = Some(IVORY);
    v.panel_fill = INSET;
    v.extreme_bg_color = Color32::from_rgb(14, 16, 15);
    v.widgets.inactive.bg_fill = INSET;
    v.widgets.inactive.weak_bg_fill = INSET;
    v.widgets.inactive.bg_stroke = Stroke::new(0.7, Color32::from_rgb(81, 65, 44));
    v.widgets.hovered.bg_fill = Color32::from_rgb(56, 49, 37);
    v.widgets.active.bg_fill = Color32::from_rgb(80, 61, 36);
    v.selection.bg_fill = Color32::from_rgb(89, 66, 31);
    ui.style_mut()
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(12.0));
    ui.style_mut()
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(11.0));
    ui.style_mut()
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(10.0));
}
fn text(ui: &egui::Ui, pos: Pos2, s: impl ToString, size: f32, color: Color32) {
    ui.painter().text(
        pos,
        egui::Align2::CENTER_CENTER,
        s.to_string(),
        FontId::proportional(size),
        color,
    );
}
fn within(
    ui: &mut egui::Ui,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    id: impl std::hash::Hash,
    add: impl FnOnce(&mut egui::Ui),
) {
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)))
            .id_salt(id),
        add,
    );
}
fn choice(
    ui: &mut egui::Ui,
    p: &IntParam,
    names: &[&str],
    width: f32,
    setter: Option<&ParamSetter>,
) {
    let mut v = p.value().clamp(0, names.len() as i32 - 1);
    egui::ComboBox::from_id_salt(("ultra-param", p as *const IntParam as usize))
        .width(width)
        .selected_text(names[v as usize])
        .show_ui(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                ui.selectable_value(&mut v, i as i32, *name);
            }
        });
    if v != p.value() {
        set(setter, p, v);
    }
}
fn filter_input(ui: &mut egui::Ui, filter: &FilterControls, setter: Option<&ParamSetter>) {
    let sources = crate::ultra_params::FILTER_FEEDS;
    let feed = &filter.audio_feed;
    let mut selected = feed.value();
    ui.horizontal(|ui| {
        ui.label("INPUT");
        ui.selectable_value(&mut selected, 0, "Oscillators")
            .on_hover_text("Use the oscillators routed to this filter.");
        ui.selectable_value(&mut selected, 1, sources[1])
            .on_hover_text("Feed the stereo plug-in input directly into this filter.");
        egui::ComboBox::from_id_salt("filter-modulator-input")
            .width(110.)
            .selected_text(if selected >= 2 { sources[selected as usize] } else { "ENV / LFO / SEQ" })
            .show_ui(ui, |ui| {
                for (index, source) in sources.iter().enumerate().skip(2) {
                    ui.selectable_value(&mut selected, index as i32, *source);
                }
            });
    });
    if selected != feed.value() {
        set(setter, feed, selected);
    }
}

fn target_choice(ui: &mut egui::Ui, route: &ModRoute, setter: Option<&ParamSetter>,controls:&UltraControls) {
    let before = route.target_index();
    let mut index = before;
    egui::ComboBox::from_id_salt(("mod-target", route as *const ModRoute as usize))
        .width(250.)
        .height(360.)
        .selected_text(if controls.modulation_target_available(before) {
            circuit_params::target_label(before)
        } else {
            "Inactive".into()
        })
        .show_ui(ui, |ui| {
            for i in 0..crate::ultra_params::TARGET_END {
                if !controls.modulation_target_available(i){continue;}
                ui.selectable_value(&mut index, i, circuit_params::target_label(i));
            }
        });
    if index != before {
        if route.is_empty() && route.amount.value() == 0. { set(setter, &route.amount, 1.); }
        let (legacy, extended) = ModRoute::target_values(index);
        let sine = crate::ultra_params::fm_sine_target_value(index);
        if sine != route.fm_sine_target.value() {
            set(setter, &route.fm_sine_target, sine);
        }
        let wet = crate::ultra_params::filter_wet_target_value(index);
        if wet != route.filter_wet_target.value() {
            set(setter, &route.filter_wet_target, wet);
        }
        let pitch = crate::ultra_params::pitch_bend_target_value(index);
        if pitch != route.pitch_bend_target.value() {
            set(setter, &route.pitch_bend_target, pitch);
        }
        let ring_rate = crate::ultra_params::ring_rate_target_value(index);
        if ring_rate != route.ring_rate_target.value() {
            set(setter, &route.ring_rate_target, ring_rate);
        }
        set(setter, &route.spectral_target, crate::ultra_params::spectral_target_value(index));
        set(setter,&route.circuit_target,circuit_params::target_value(index));
        if extended != route.extended_target.value() {
            set(setter, &route.extended_target, extended);
        }
        if legacy != route.target.value() {
            set(setter, &route.target, legacy);
        }
    }
}

fn source_choice(ui: &mut egui::Ui, route: &ModRoute, setter: Option<&ParamSetter>) {
    let before = route.source_index();
    let mut source = before;
    egui::ComboBox::from_id_salt(("mod-source", route as *const ModRoute as usize))
        .width(220.).height(360.)
        .selected_text(SOURCE_NAMES[before])
        .show_ui(ui, |ui| {
            for (index, label) in SOURCE_NAMES.iter().enumerate() {
                let response = ui.selectable_value(&mut source, index, *label);
                if index >= crate::ultra_params::MIDI_PITCH_START {
                    response.on_hover_text("Tracks the latest sounding note when this oscillator uses MIDI rate.");
                }
            }
        });
    if source != before {
        if before == 0 && matches!(route.amount.value(), 0.0 | 1.0) {
            let depth = crate::mod_drag::initial_depth(source);
            if route.amount.value() != depth {
                set(setter, &route.amount, depth);
            }
        }
        let (legacy, extended, motion, midi_pitch) = ModRoute::source_values(source);
        if midi_pitch != route.midi_pitch_source.value() {
            set(setter, &route.midi_pitch_source, midi_pitch);
        }
        set(setter, &route.motion_source, motion);
        set(setter, &route.extended_source, extended);
        set(setter, &route.source, legacy);
    }
}
fn filter_choice(ui: &mut egui::Ui, filter: &FilterControls, setter: Option<&ParamSetter>) {
    let before = filter.mode();
    let mut mode = before;
    let labels = ["Low-pass", "High-pass", "Band-pass", "Notch", "Comb"];
    let spectral = crate::ultra_params::SPECTRAL_NAMES;
    let all_pass = "All-pass";
    let selected = if let Some(k) = filter.design() {
        circuit::DESIGNS[k].name
    } else if let Some(kind) = filter.spectral_kind() {
        spectral[kind as usize]
    } else if mode == FilterControls::ALL_PASS_MODE {
        all_pass
    } else {
        labels[mode as usize]
    };
    egui::ComboBox::from_id_salt(("filter-mode", filter as *const FilterControls as usize))
        .width(235.)
        .height(310.)
        .selected_text(selected)
        .show_ui(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(135.);
                    for (i, label) in labels.into_iter().enumerate() {
                        ui.selectable_value(&mut mode, i as u8, label);
                    }
                    ui.selectable_value(&mut mode, FilterControls::ALL_PASS_MODE, all_pass)
                        .on_hover_text("Shifts phase without changing the frequency balance. Resonance sets the steepness around cutoff.");
                    ui.separator();
                    for (i, label) in spectral.into_iter().enumerate() {
                        ui.selectable_value(&mut mode, FilterControls::SPECTRAL_MODE + i as u8, label);
                    }
                });
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("CIRCUIT 2050").color(BRASS).small());
                    for (k, design) in circuit::DESIGNS.iter().enumerate() {
                        ui.selectable_value(&mut mode, circuit::FIRST_MODE + k as u8, design.name);
                    }
                });
            });
        });
    if mode != before {
        let circuit = if (circuit::FIRST_MODE..FilterControls::SPECTRAL_MODE).contains(&mode) {
            i32::from(mode - FilterControls::COMB_MODE)
        } else {
            0
        };
        if circuit != filter.circuit.value() {
            set(setter, &filter.circuit, circuit);
        }
        for (i, flag) in [&filter.surprise_mode, &filter.thermal_mode,
                          &filter.gravity_mode, &filter.temporal_mode].into_iter().enumerate() {
            let selected = mode == FilterControls::SPECTRAL_MODE + i as u8;
            if flag.value() != selected {
                set(setter, flag, selected);
            }
        }
        if mode < FilterControls::COMB_MODE && filter.kind.value() != i32::from(mode) {
            set(setter, &filter.kind, i32::from(mode));
        }
        for (flag, id) in [
            (&filter.comb, FilterControls::COMB_MODE),
            (&filter.all_pass, FilterControls::ALL_PASS_MODE),
        ] {
            if flag.value() != (mode == id) {
                set(setter, flag, mode == id);
            }
        }
    }
}
fn check(ui: &mut egui::Ui, p: &BoolParam, label: &str, setter: Option<&ParamSetter>) {
    let mut v = p.value();
    if ui.checkbox(&mut v, label).changed() {
        set(setter, p, v);
    }
}
fn voice_limit(
    ui: &mut egui::Ui,
    oscillator: &crate::ultra_params::OscillatorControls,
    setter: Option<&ParamSetter>,
) {
    let limit = &oscillator.engine.voice_limit;
    let mut voices = limit.value();
    let enabled = oscillator.trigger.value() != 0;
    let voice_label = |count| {
        if count == 1 {
            "1 (Mono)".to_owned()
        } else {
            format!("{count} voices")
        }
    };
    let row = ui.horizontal(|ui| {
        ui.label("VOICES");
        ui.add_enabled_ui(enabled, |ui| {
            let label = if enabled {
                voice_label(voices)
            } else {
                "Free running".to_owned()
            };
            egui::ComboBox::from_id_salt("voice-limit")
                .width(116.)
                .height(192.)
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for count in 1..=ifs_dsp::midi::MAX_VOICES as i32 {
                        ui.selectable_value(&mut voices, count, voice_label(count));
                    }
                });
        });
    });
    row.response
        .on_hover_text("Maximum simultaneous MIDI or Lock voices for this oscillator");
    if voices != limit.value() {
        set(setter, limit, voices);
    }
}

fn glissando(
    ui: &mut egui::Ui,
    oscillator: &crate::ultra_params::OscillatorControls,
    setter: Option<&ParamSetter>,
) {
    let param = &oscillator.engine.glissando_ms;
    ui.add_enabled_ui(oscillator.trigger.value() == 1, |ui| {
        ui.label("GLISSANDO");
        let mut milliseconds = param.unmodulated_plain_value();
        let response = ui.add(
            egui::DragValue::new(&mut milliseconds)
                .range(0.0..=2000.0)
                .speed(2.0)
                .fixed_decimals(0)
                .update_while_editing(false)
                .custom_formatter(|value, _| {
                    param.normalized_value_to_string(param.preview_normalized(value as f32), true)
                })
                .custom_parser(|text| {
                    param
                        .string_to_normalized_value(text)
                        .map(|normalized| f64::from(param.preview_plain(normalized)))
                }),
        );
        apply_float_edit(setter, param, milliseconds, &response);
    })
    .response
    .on_hover_text("Play overlapping notes to step through semitones. Time is the full interval.")
    .on_disabled_hover_text("Glissando is available in MIDI trigger mode.");
}

fn slider(ui: &mut egui::Ui, p: &FloatParam, label: &str, setter: Option<&ParamSetter>) -> egui::Response {
    routed_slider(ui, p, label, setter, None)
}

fn routed_slider(
    ui: &mut egui::Ui,
    p: &FloatParam,
    label: &str,
    setter: Option<&ParamSetter>,
    target: Option<(&UltraDisplay, usize)>,
) -> egui::Response {
    let mut v = target.and_then(|(display, id)| {
        display.live_offset(id).or_else(|| mirror_rack_modulation::ui::display_offset(ui.ctx(), id as u32))
    })
        .map_or_else(|| p.unmodulated_normalized_value(), |offset| p.preview_normalized(p.value() + offset).clamp(0., 1.));
    let r = ui
        .push_id(("ultra-slider", p as *const FloatParam as usize), |ui| {
            ui.add(
                egui::Slider::new(&mut v, 0.0..=1.0)
                    .show_value(false)
                    .text(label),
            )
        })
        .inner;
    apply_float_edit(setter, p, p.preview_plain(v), &r);
    r.on_hover_text(p.normalized_value_to_string(v, true))
}

fn apply_float_edit(setter: Option<&ParamSetter>, p: &FloatParam, value: f32, r: &egui::Response) {
    if let Some(s) = setter {
        if r.drag_started() {
            s.begin_set_parameter(p);
        }
        if r.changed() {
            if !r.dragged() {
                s.begin_set_parameter(p);
            }
            s.set_parameter(p, value);
            if !r.dragged() {
                s.end_set_parameter(p);
            }
        }
        if r.drag_stopped() {
            s.end_set_parameter(p);
        }
    }
}
fn knob_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("ultra_original_knob_texture");
    if let Some(t) = ctx.data_mut(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let image = image::load_from_memory(include_bytes!("../assets/ultra-knob.png"))
        .expect("Ultra knob PNG")
        .to_rgba8();
    let texture = ctx.load_texture(
        "Unscaled original wooden control",
        egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    texture
}
fn knob(
    ui: &mut egui::Ui,
    center: Pos2,
    p: &FloatParam,
    label: &str,
    setter: Option<&ParamSetter>,
    live_value: Option<f32>,
) -> egui::Response {
    sized_knob(ui, center, p, label, setter, live_value, 1.0, None)
}

fn routed_knob(
    ui: &mut egui::Ui,
    center: Pos2,
    param: &FloatParam,
    label: &str,
    setter: Option<&ParamSetter>,
    routing: &Routing<'_>,
    target: usize,
    live: Option<f32>,
    scale: f32,
) {
    let range = routing.knob_range(target);
    let response = sized_knob(ui, center, param, label, setter, live, scale, range);
    routing.knob_destination(ui, &response, target);
}

fn sized_knob(
    ui: &mut egui::Ui,
    center: Pos2,
    p: &FloatParam,
    label: &str,
    setter: Option<&ParamSetter>,
    live_value: Option<f32>,
    scale: f32,
    range: Option<crate::mod_drag::KnobRange>,
) -> egui::Response {
    let texture = knob_texture(ui.ctx());
    ui.painter().image(
        texture.id(),
        Rect::from_center_size(center, Vec2::splat(124.0 * scale)),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
        Color32::WHITE,
    );
    let response = ui.interact(
        Rect::from_center_size(center, Vec2::splat(116.0 * scale)),
        ui.id()
            .with(("ultra-knob", p as *const FloatParam as usize)),
        Sense::click_and_drag(),
    );
    let mut normalized = p.unmodulated_normalized_value();
    let mut editing_base = false;
    let drag_id = response.id.with("drag_value");
    if let Some(s) = setter {
        if response.drag_started() {
            ui.ctx().data_mut(|d| d.insert_temp(drag_id, normalized));
            s.begin_set_parameter(p);
        }
        if response.dragged() {
            editing_base = true;
            let (delta, fine) = ui.input(|i| (i.pointer.delta(), i.modifiers.shift));
            let previous = ui
                .ctx()
                .data_mut(|d| d.get_temp::<f32>(drag_id))
                .unwrap_or(normalized);
            normalized =
                (previous + (delta.x - delta.y) / if fine { 1800.0 } else { 240.0 }).clamp(0., 1.);
            ui.ctx().data_mut(|d| d.insert_temp(drag_id, normalized));
            s.set_parameter(p, p.preview_plain(normalized));
        }
        if response.drag_stopped() {
            s.end_set_parameter(p);
        }
        if response.double_clicked() {
            editing_base = true;
            normalized = p.default_normalized_value();
            set(Some(s), p, p.default_plain_value());
        }
        if response.hovered() && !response.dragged() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0. {
                editing_base = true;
                normalized = (normalized + scroll * 0.001).clamp(0., 1.);
                set(Some(s), p, p.preview_plain(normalized));
            }
        }
    }
    let live_value = live_value.or_else(|| mirror_rack_modulation::ui::widget_offset(ui.ctx(), &response).map(|v| p.preview_plain((p.modulated_normalized_value() + v).clamp(0., 1.))));
    let display_value = live_value.filter(|_| !editing_base && range.is_none());
    if let Some(range) = range {
        range.draw(ui, &response, p, normalized);
    }
    if let Some(value) = display_value {
        normalized = p.preview_normalized(value);
    }
    let angle = (225.0 - 270.0 * normalized).to_radians();
    let v = Vec2::new(angle.cos(), -angle.sin());
    ui.painter().line_segment(
        [center + v * (21.0 * scale), center + v * (31.0 * scale)],
        Stroke::new(3., IVORY),
    );
    if response.hovered() {
        ui.painter()
            .circle_stroke(center, 46. * scale, Stroke::new(1., BRASS));
    }
    let label_size = if scale < 0.5 { 9.5 } else { 11. };
    text(ui, center - Vec2::new(0., 72. * scale), label, label_size, IVORY);
    text(
        ui,
        center + Vec2::new(0., 70. * scale),
        if p.unit() == " s" {
            let seconds = p.preview_plain(normalized);
            if seconds < 1.0 {
                format!("{:.0} ms", seconds * 1000.)
            } else {
                format!("{seconds:.2} s")
            }
        } else if let Some(hz) = display_value.filter(|_| p.unit() == " Hz") {
            format!("{hz:.1} Hz")
        } else {
            p.normalized_value_to_string(normalized, true)
        },
        if scale < 0.5 { 10. } else { 12. },
        IVORY,
    );
    let gestures =
        "Drag up/right. Hold Shift for fine adjustment. Double-click resets. Scroll adjusts.";
    if let Some(range) = range {
        let [lo, hi] = range.endpoints(p, normalized);
        let lo = p.normalized_value_to_string(lo, true);
        let hi = p.normalized_value_to_string(hi, true);
        response.on_hover_text(format!("Modulation range {lo} – {hi}. {gestures}"))
    } else if live_value.is_some() {
        let base = p.normalized_value_to_string(p.unmodulated_normalized_value(), true);
        response.on_hover_text(format!("Live value. Saved setting {base}. {gestures}"))
    } else {
        response.on_hover_text(gestures)
    }
}

pub fn draw(
    ctx: &egui::Context,
    c: &UltraControls,
    d: &UltraDisplay,
    setter: Option<&ParamSetter>,
    selected: &mut usize,
) {
    egui::Area::new(egui::Id::new("ultra_right_controls"))
        // Keep the sidebar hit area below the Presets toolbar.
        .default_size(Vec2::new(440., 664.))
        .fixed_pos(Pos2::new(1000., 76.))
        .order(egui::Order::Middle)
        .movable(false)
        .show(ctx, |ui| draw_right(ui, ctx, c, d, setter, selected, None));
    egui::Area::new(egui::Id::new("ultra_bottom_controls"))
        // egui otherwise guesses a taller area and shifts its hit region
        // over the faceplate input selector during the first frames.
        .default_size(Vec2::new(1440., 240.))
        .fixed_pos(Pos2::new(0., 740.))
        .order(egui::Order::Middle)
        .movable(false)
        .show(ctx, |ui| draw_bottom(ui, ctx, c, d, setter, selected, None));
    for (head, x) in [(0, 519.), (1, 1009.)] {
        egui::Area::new(egui::Id::new(("ultra-head-source", head)))
            .fixed_pos(Pos2::new(x, 701.))
            .order(egui::Order::Middle)
            .movable(false)
            .show(ctx, |ui| {
                Routing::new(c, d, setter).source(ui, crate::ultra_params::HEAD_SOURCE_START + *selected * 2 + head);
            });
    }
}

#[cfg(feature = "embedded")]
pub(crate) fn draw_in(
    ui: &mut egui::Ui,
    c: &UltraControls,
    d: &UltraDisplay,
    setter: Option<&ParamSetter>,
    selected: &mut usize,
) {
    let ctx = ui.ctx().clone();
    let scope = Some(ui.id());
    let child = |id, rect| egui::UiBuilder::new().id_salt(id).max_rect(rect);
    let mut right = ui.new_child(child(
        "ultra-right",
        Rect::from_min_max(Pos2::new(1000., 76.), Pos2::new(1440., 740.)),
    ));
    draw_right(&mut right, &ctx, c, d, setter, selected, scope);
    let mut bottom = ui.new_child(child(
        "ultra-bottom",
        Rect::from_min_max(Pos2::new(0., 740.), Pos2::new(1440., 980.)),
    ));
    draw_bottom(&mut bottom, &ctx, c, d, setter, selected, scope);
    for (head, x) in [(0, 519.), (1, 1009.)] {
        let mut source = ui.new_child(
            egui::UiBuilder::new().id_salt(("ultra-head-source", head))
                .max_rect(Rect::from_min_size(Pos2::new(x, 701.), Vec2::splat(20.))),
        );
        Routing::new(c, d, setter).source(&mut source, crate::ultra_params::HEAD_SOURCE_START + *selected * 2 + head);
    }
}

fn draw_right(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    c: &UltraControls,
    d: &UltraDisplay,
    setter: Option<&ParamSetter>,
    selected: &mut usize,
    scope: Option<egui::Id>,
) {
    let state_id = |label| scope.map_or(egui::Id::new(label), |id| id.with(label));
    let routing = Routing::new(c, d, setter);
    ui.set_min_size(Vec2::new(440., 664.));
    local_style(ui);
    within(ui, SIDEBAR_LEFT, 101., SIDEBAR_WIDTH, 34., "engine_select", |ui| {
        ui.horizontal(|ui| {
            ui.add_space(46.);
            for (i, label) in ["OSCILLATOR A", "OSCILLATOR B", "OSCILLATOR C"]
                .iter()
                .enumerate()
            {
                ui.selectable_value(selected, i, *label);
            }
        });
    });
    let mode_id = state_id("ultra_modulator_tab");
    let mut mode = ctx.data_mut(|d| d.get_temp::<usize>(mode_id)).unwrap_or(0);
    within(ui, SIDEBAR_LEFT, 149., SIDEBAR_WIDTH, 45., "modulator_select", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(20.);
            for (i, label) in ["ENVELOPES", "LFOS", "FILTERS", "COLOR", "MACROS", "SEQ"]
                .iter()
                .enumerate()
            {
                ui.selectable_value(&mut mode, i, *label);
            }
        });
    });
    ctx.data_mut(|d| d.insert_temp(mode_id, mode));
    match mode {
        4 => {
            for i in 0..4 {
                let x=SIDEBAR_CENTER-100.+(i%2)as f32*200.;let y=321.+(i/2)as f32*191.;
                knob(ui,Pos2::new(x,y),&c.motion.macros[i].value,&format!("MACRO {}",i+1),setter,None);
                within(ui,x-70.,y-110.,160.,28.,("macro-source",i),|ui|{ui.horizontal(|ui|{ui.label(format!("Macro {}",i+1));routing.source(ui,35+i);});});
            }
        }
        5 => {
            within(ui,SIDEBAR_LEFT,205.,SIDEBAR_WIDTH,520.,"motion-sources",|ui|{
                surprise_controls::motion::sequences(ui,&c.motion,setter,|ui,i|{routing.source(ui,35+i);});
            });
        }
        0 => {
            let id = state_id("ultra_envelope_tab");
            let mut n = ctx.data_mut(|d| d.get_temp::<usize>(id)).unwrap_or(0);
            within(ui, SIDEBAR_CENTER - 146., 195., 300., 28., "env_number", |ui| {
                ui.horizontal(|ui| {
                    for i in 0..4 {
                        ui.selectable_value(&mut n, i, format!("ENV {}", i + 1));
                        routing.source(ui, i + 1);
                    }
                });
            });
            ctx.data_mut(|d| d.insert_temp(id, n));
            envelope_ui::draw(
                ui, &c.envelopes[n], n, &routing, setter,
                Rect::from_min_max(
                    Pos2::new(SIDEBAR_LEFT + 13., 239.),
                    Pos2::new(SIDEBAR_LEFT + SIDEBAR_WIDTH - 13., 413.),
                ),
                Pos2::new(SIDEBAR_CENTER - 138., 513.), 92., 0.7,
            );
        }
        1 => {
            let id = state_id("ultra_lfo_tab");
            let mut n = ctx.data_mut(|d| d.get_temp::<usize>(id)).unwrap_or(0);
            within(ui, SIDEBAR_CENTER - 146., 195., 300., 28., "lfo_number", |ui| {
                ui.horizontal(|ui| {
                    for i in 0..4 {
                        ui.selectable_value(&mut n, i, format!("LFO {}", i + 1));
                        routing.source(ui, i + 5);
                    }
                });
            });
            ctx.data_mut(|d| d.insert_temp(id, n));
            let l = &c.lfos[n];
            lfo_ui::draw(ui, l, n, &routing, setter);
            within(ui, SIDEBAR_LEFT, 562., SIDEBAR_WIDTH, 26., "lfo_shape", |ui| {
                ui.horizontal(|ui| {
                    ui.label("SHAPE");
                    choice(
                        ui,
                        &l.shape,
                        &["Sine", "Triangle", "Saw", "Square", "Sample & hold"],
                        105.,
                        setter,
                    );
                    check(ui, &l.retrigger, "RETRIGGER ON MIDI NOTE", setter);
                });
            });
            within(ui, SIDEBAR_LEFT, 588., 186., 27., "lfo_timing", |ui| {
                if l.sync.value() {
                    surprise_controls::motion::timing(ui, &l.hz, &l.sync, &l.beats, setter);
                } else {
                    ui.horizontal(|ui| {
                        check(ui, &l.sync, "DAW sync", setter);
                        let mut hz = l.hz.value();
                        let speed = (hz * 0.01).max(0.01);
                        let response = ui.add_enabled(setter.is_some(), egui::DragValue::new(&mut hz)
                            .range(0.01..=crate::ultra_params::MODULATOR_MAX_HZ)
                            .speed(speed).suffix(" Hz"));
                        apply_float_edit(setter, &l.hz, hz, &response);
                    });
                }
            });
            within(ui, SIDEBAR_CENTER + 16., 588., 159., 27., "lfo_phase", |ui| {
                ui.horizontal(|ui| {
                    ui.label("START PHASE");
                    let mut degrees = l.start_phase.value();
                    let response = ui.add_enabled(setter.is_some(), egui::DragValue::new(&mut degrees)
                        .range(0.0..=360.0).speed(1.0).suffix("°"));
                    apply_float_edit(setter, &l.start_phase, degrees, &response);
                });
            });
        }
        3 => {
            let engine = &c.oscillators[*selected].engine;
            let offsets = [
                (&engine.lab_clip_l, "L* OFFSET", SIDEBAR_CENTER - 110.),
                (&engine.lab_clip_a, "a* OFFSET", SIDEBAR_CENTER),
                (&engine.lab_clip_b, "b* OFFSET", SIDEBAR_CENTER + 110.),
            ];
            within(
                ui,
                SIDEBAR_LEFT + 17.,
                197.,
                334.,
                36.,
                ("lab_clip_options", *selected),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("LAB CLIP").color(BRASS));
                        check(ui, &engine.lab_clip_enabled, "ENABLED", setter);
                        ui.add_space(16.);
                        if ui.button("RESET OFFSETS").clicked() {
                            for (param, _, _) in offsets {
                                let default = param.default_plain_value();
                                if param.unmodulated_plain_value() != default {
                                    set(setter, param, default);
                                }
                            }
                        }
                    });
                },
            );
            for (param, label, x) in offsets {
                sized_knob(
                    ui, Pos2::new(x, 300.), param, label, setter, None, crate::ui::COLOR_DIAL_SCALE, None,
                );
            }
            ui.painter().hline(SIDEBAR_LEFT..=SIDEBAR_LEFT + SIDEBAR_WIDTH, 376., Stroke::new(1., BRASS.gamma_multiply(0.5)));
            crate::ui::draw_color_transforms(ui, engine, setter);
        }
        _ => {
            let id = state_id("ultra_filter_tab");
            let mut n = ctx.data_mut(|d| d.get_temp::<usize>(id)).unwrap_or(0);
            filter_ui::draw(ui, c, &mut n, &routing, setter);
            ctx.data_mut(|d| d.insert_temp(id, n));
        }
    }
    let feedback = routing.feedback(ctx);
    text(
        ui,
        Pos2::new(SIDEBAR_CENTER, 625.),
        feedback.as_deref().unwrap_or(match mode {
            2 => "",
            3 => "",
            _ => "Drag a source onto a highlighted control",
        }),
        11.,
        if feedback.is_some() { IVORY } else { DIM },
    );
    within(ui, SIDEBAR_LEFT, 642., SIDEBAR_WIDTH, 24., "input-sources", |ui| {
        let amplitude = f32::from_bits(d.sources[8].load(Ordering::Relaxed));
        let pitch = f32::from_bits(d.pitch.load(Ordering::Relaxed));
        let confidence = f32::from_bits(d.confidence.load(Ordering::Relaxed));
        ui.horizontal(|ui| {
            ui.small("INPUT AMP");
            routing.source(ui, 9);
            ui.add_sized(
                [34., 20.],
                egui::Label::new(egui::RichText::new(format!("{:.0}%", amplitude * 100.)).small()),
            );
            ui.add_space(8.);
            ui.small("PITCH");
            routing.source(ui, 10);
            ui.small(if pitch > 0. {
                format!("{pitch:.1} Hz  {:.0}% confidence", confidence * 100.)
            } else {
                "waiting".into()
            });
        });
    });
    within(ui, SIDEBAR_LEFT, 678., SIDEBAR_WIDTH, 39., "master", |ui| {
        ui.horizontal(|ui| {
            let master = routed_slider(ui, &c.master, "MASTER", setter, Some((d, 29)));
            routing.destination(ui, &master, 29);
            check(ui, &c.bypass, "BYPASS", setter);
        });
    });
}

fn draw_bottom(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    c: &UltraControls,
    d: &UltraDisplay,
    setter: Option<&ParamSetter>,
    selected: &mut usize,
    scope: Option<egui::Id>,
) {
    let state_id = |label| scope.map_or(egui::Id::new(label), |id| id.with(label));
    let routing = Routing::new(c, d, setter);
    ui.set_min_size(Vec2::new(1440., 240.));
    local_style(ui);
    let tab_id = state_id("ultra_bottom_tab");
    let mut tab = ctx.data_mut(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0);
    within(ui, 55., 756., 1300., 27., "bottom_tabs", |ui| {
        ui.horizontal(|ui| {
            for (i, label) in [
                "OSCILLATORS & ROUTING",
                "FM",
                "RING MOD",
                "MOD-MATRIX",
                "BEND RANGE",
            ]
            .iter()
            .enumerate()
            {
                ui.selectable_value(&mut tab, i, *label);
            }
        });
    });
    ctx.data_mut(|d| d.insert_temp(tab_id, tab));
    match tab {
        0 => {
            for n in 0..3 {
                let x = 60. + n as f32 * 448.;
                let o = &c.oscillators[n];
                within(ui, x, 795., 405., 150., ("osc", n), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("OSCILLATOR {}", ['A', 'B', 'C'][n]))
                                .color(BRASS),
                        );
                        check(ui, &o.enabled, "ON", setter);
                        if ui.small_button("EDIT ENGINE").clicked() {
                            *selected = n;
                        }
                    });
                    ui.add_space(9.);
                    ui.horizontal(|ui| {
                        ui.label("TRIGGER");
                        choice(ui, &o.trigger, &["Free", "MIDI", "Lock"], 130., setter);
                        ui.label("TO");
                        choice(
                            ui,
                            &o.route,
                            &["Direct", "Filter A", "Filter B"],
                            116.,
                            setter,
                        );
                    });
                    ui.add_space(7.);
                    let level = routed_slider(ui, &o.level, "LEVEL", setter, Some((d, MIXER_LEVEL_TARGET_START + n)));
                    routing.destination(ui, &level, MIXER_LEVEL_TARGET_START + n);
                    let pan = routed_slider(ui, &o.pan, "PAN", setter, Some((d, 8 + 8 * n)));
                    routing.destination(ui, &pan, 8 + 8 * n);
                    ui.add_space(7.);
                    ui.horizontal(|ui| {
                        voice_limit(ui, o, setter);
                        ui.add_space(12.);
                        glissando(ui, o, setter);
                    });
                });
            }
        }
        1 => {
            use crate::ultra_params::{FM_INPUTS, FM_SINE, FM_SINE_START, OscillatorControls};
            for (i, o) in c.oscillators.iter().enumerate() {
                let x = 196. + i as f32 * 450.;
                let lane = ['A', 'B', 'C'][i];
                let source = o.fm_source.value();
                if o.uses_fm_amount() {
                    for (slot, (param, name)) in [(&o.fm_amount, "FM"), (&o.fm_rate, "RATE")].into_iter().enumerate() {
                        if slot == 1 && source != FM_SINE {
                            continue;
                        }
                        let live = f32::from_bits(d.wave_fm_values[i][slot].load(Ordering::Relaxed));
                        routed_knob(
                            ui, Pos2::new(x + slot as f32 * 137., 858.), param,
                            &format!("{lane} {name}"), setter, &routing, FM_SINE_START + i * 2 + slot,
                            live.is_finite().then_some(live), 1.,
                        );
                    }
                } else {
                    for (slot, &input) in FM_INPUTS[i].iter().enumerate() {
                        if source != 0 && source != slot as i32 + 2 {
                            continue;
                        }
                        let from = ['A', 'B', 'C'][OscillatorControls::RING_SOURCES[i][slot]];
                        let label = if source == 0 { format!("{from} to {lane}") } else { format!("{lane} FM") };
                        let depth = f32::from_bits(d.fm_depths[input].load(Ordering::Relaxed));
                        let offset = if source == 0 { slot as f32 * 137. } else { 0. };
                        routed_knob(
                            ui, Pos2::new(x + offset, 858.), &c.fm[input].depth,
                            &label, setter, &routing, FM_TARGET_START + input,
                            depth.is_finite().then_some(depth), 1.,
                        );
                    }
                }
                within(ui, x + 205., 818., 126., 112., ("fm", i), |ui| {
                    ui.label(format!("{lane} SOURCE"));
                    let mut choice = source;
                    egui::ComboBox::from_id_salt(("fm-source", i))
                        .width(106.)
                        .selected_text(o.fm_source.to_string())
                        .show_ui(ui, |ui| {
                            for value in [FM_SINE, 2, 3, 4, 5, 6, 7, 0] {
                                let label = o.fm_source.normalized_value_to_string(o.fm_source.preview_normalized(value), false);
                                ui.selectable_value(&mut choice, value, label);
                            }
                        });
                    if choice != source {
                        set(setter, &o.fm_source, choice);
                    }
                });
            }
        }
        2 => {
            for i in 0..3 {
                let x = 196. + i as f32 * 450.;
                let o = &c.oscillators[i];
                let lane = ['A', 'B', 'C'][i];
                routed_knob(
                    ui, Pos2::new(x, 858.), &o.ring_amount, &format!("{lane} MIX"),
                    setter, &routing, 30 + i, d.ring_value(i, 0), 1.,
                );
                if o.ring_sine.value() && o.ring_lfo.value() == 0 {
                    routed_knob(
                        ui, Pos2::new(x + 137., 858.), &o.ring_rate, &format!("{lane} RATE"),
                        setter, &routing, crate::ultra_params::RING_RATE_START + i, d.ring_value(i, 1), 1.,
                    );
                }
                within(ui, x + 205., 818., 126., 112., ("ring", i), |ui| {
                    ui.label("SOURCE");
                    let others = crate::ultra_params::OscillatorControls::RING_SOURCES[i];
                    let labels = [
                        "Sine".to_owned(),
                        format!("Oscillator {}", ['A', 'B', 'C'][others[0]]),
                        format!("Oscillator {}", ['A', 'B', 'C'][others[1]]),
                        "LFO 1".into(), "LFO 2".into(), "LFO 3".into(), "LFO 4".into(),
                    ];
                    let mut source = if o.ring_lfo.value() > 0 {
                        2 + o.ring_lfo.value() as usize
                    } else if o.ring_sine.value() {
                        0
                    } else {
                        1 + o.ring_source.value().clamp(0, 1) as usize
                    };
                    egui::ComboBox::from_id_salt(("ring-source", i))
                        .width(106.)
                        .selected_text(labels[source].as_str())
                        .show_ui(ui, |ui| {
                            for (index, label) in labels.iter().enumerate() {
                                ui.selectable_value(&mut source, index, label.as_str());
                            }
                        });
                    let lfo = (source as i32 - 2).max(0);
                    if o.ring_lfo.value() != lfo {
                        set(setter, &o.ring_lfo, lfo);
                    }
                    if (1..=2).contains(&source) && o.ring_source.value() != source as i32 - 1 {
                        set(setter, &o.ring_source, source as i32 - 1);
                    }
                    if lfo == 0 && o.ring_sine.value() != (source == 0) {
                        set(setter, &o.ring_sine, source == 0);
                    }
                    ui.add_space(7.);
                    check(ui, &o.ring_bypass, "BYPASS", setter);
                });
            }
        }
        4 => {
            for (bank, oscillator) in c.oscillators.iter().enumerate() {
                let x = 60. + bank as f32 * 448.;
                let engine = &oscillator.engine;
                let target = BEND_RANGE_TARGET_START + bank * 2;
                within(ui, x, 795., 405., 150., ("pitch_bend", bank), |ui| {
                    ui.label(
                        egui::RichText::new(format!("OSCILLATOR {}", ['A', 'B', 'C'][bank]))
                            .color(BRASS),
                    );
                    ui.spacing_mut().slider_width = 200.;
                    ui.add_space(12.);
                    let bend = bend_slider(ui, &engine.bend_range, "BEND", setter, d.live_value(target, &engine.bend_range));
                    routing.destination(ui, &bend, target);
                    ui.add_space(12.);
                    let mpe = bend_slider(ui, &engine.mpe_bend_range, "MPE BEND", setter, d.live_value(target + 1, &engine.mpe_bend_range));
                    routing.destination(ui, &mpe, target + 1);
                });
            }
        }
        _ => {
            within(ui, 58., 794., 1320., 150., "mod_matrix", |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("modulation_routes")
                    .max_height(148.)
                    .show(ui, |ui| {
                        egui::Grid::new("modulation_matrix")
                            .num_columns(6)
                            .spacing([15., 7.])
                            .show(ui, |ui| {
                                ui.label("ROUTE");
                                ui.label("SOURCE");
                                ui.label("DESTINATION");
                                ui.label("DEPTH");
                                ui.label("");
                                ui.label("");
                                ui.end_row();
                                for (i, r) in c.routes.iter().enumerate() {
                                    ui.label(format!("{:02}", i + 1));
                                    source_choice(ui, r, setter);
                                    target_choice(ui, r, setter,c);
                                    slider(ui, &r.amount, "", setter);
                                    ui.label(format!("{:+.0}%", r.amount.value() * 100.));
                                    if ui
                                        .add_enabled(
                                            setter.is_some() && !r.is_empty(),
                                            egui::Button::new("Clear"),
                                        )
                                        .on_hover_text("Clear this modulation row")
                                        .clicked()
                                    {
                                        set(setter, &r.midi_pitch_source, 0);
                                        set(setter, &r.motion_source, 0);
                                        set(setter, &r.source, 0);
                                        set(setter, &r.extended_source, 0);
                                        set(setter, &r.target, 0);
                                        set(setter, &r.extended_target, 0);
                                        set(setter, &r.spectral_target, 0);
                                        set(setter, &r.circuit_target, 0);
                                        set(setter, &r.ring_rate_target, 0);
                                        set(setter, &r.pitch_bend_target, 0);
                                        set(setter, &r.filter_wet_target, 0);
                                        set(setter, &r.fm_sine_target, 0);
                                        set(setter, &r.amount, 1.);
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            });
        }
    }
}

#[path = "ultra_filter_ui.rs"]
mod filter_ui;

#[path = "ultra_lfo_ui.rs"]
mod lfo_ui;

#[path = "ultra_envelope_ui.rs"]
mod envelope_ui;

#[cfg(test)]
#[path = "ultra_ui_interaction_tests.rs"]
mod interaction_tests;

#[cfg(feature="rack-preview")]
#[path="rack_preview.rs"]
pub mod rack_preview;
