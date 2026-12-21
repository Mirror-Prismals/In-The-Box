//! Ultra's extra wooden-panel controls. Coordinates are logical pixels: the
//! original 1000×740 instrument is neither resized nor covered by this layer.
use crate::{mod_drag::Routing, ui::bend_slider, ultra::UltraDisplay, UltraControls};
use egui_baseview::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use nih_plug::prelude::*;
use std::sync::atomic::Ordering;

const IVORY: Color32 = Color32::from_rgb(226, 211, 179);
const DIM: Color32 = Color32::from_rgb(167, 155, 132);
const BRASS: Color32 = Color32::from_rgb(189, 153, 93);
const INSET: Color32 = Color32::from_rgb(24, 24, 21);
use crate::ultra_params::{
    FilterControls, ModRoute, BEND_RANGE_TARGET_START, ENVELOPE_TARGET_START, FILTER_TARGET_START,
    FM_TARGET_START, LFO_TARGET_START, MIXER_LEVEL_TARGET_START, SOURCE_LABELS as SOURCE_NAMES,
    TARGET_LABELS as TARGET_NAMES,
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
fn target_choice(ui: &mut egui::Ui, route: &ModRoute, setter: Option<&ParamSetter>,controls:&UltraControls) {
    let before = route.target_index();
    let mut index = before;
    egui::ComboBox::from_id_salt(("mod-target", route as *const ModRoute as usize))
        .width(250.)
        .height(360.)
        .selected_text(TARGET_NAMES[before])
        .show_ui(ui, |ui| {
            for (i, name) in TARGET_NAMES.iter().enumerate() {
                if !controls.modulation_target_available(i){continue;}
                ui.selectable_value(&mut index, i, *name);
            }
        });
    if index != before {
        if route.is_empty() && route.amount.value() == 0. { set(setter, &route.amount, 1.); }
        let (legacy, extended) = ModRoute::target_values(index);
        set(setter,&route.spectral_target,if index>=crate::ultra_params::SPECTRAL_TARGET_START {(index-crate::ultra_params::SPECTRAL_TARGET_START+1)as i32}else{0});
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
                ui.selectable_value(&mut source, index, *label);
            }
        });
    if source != before {
        if route.is_empty() && route.amount.value() == 0. { set(setter, &route.amount, 1.); }
        let (legacy, extended) = ModRoute::source_values(source);
        set(setter, &route.motion_source, source.saturating_sub(34) as i32);
        set(setter, &route.extended_source, extended);
        set(setter, &route.source, legacy);
    }
}
fn filter_choice(ui: &mut egui::Ui, filter: &FilterControls, setter: Option<&ParamSetter>) {
    let before = filter.mode();
    let mut mode = before;
    let labels = ["Low-pass", "High-pass", "Band-pass", "Notch", "Comb", "Surprise", "Thermal", "Gravity", "Temporal"];
    egui::ComboBox::from_id_salt(("filter-mode", filter as *const FilterControls as usize))
        .width(180.)
        .selected_text(labels[mode as usize])
        .show_ui(ui, |ui| {
            for (i, label) in labels.into_iter().enumerate() {
                ui.selectable_value(&mut mode, i as u8, label);
            }
        });
    if mode != before {
        if filter.temporal_mode.value()!=(mode==8){set(setter,&filter.temporal_mode,mode==8);}
        if filter.gravity_mode.value()!=(mode==7){set(setter,&filter.gravity_mode,mode==7);}
        if filter.thermal_mode.value()!=(mode==6){set(setter,&filter.thermal_mode,mode==6);}
        if filter.surprise_mode.value()!=(mode==FilterControls::SURPRISE_MODE){set(setter,&filter.surprise_mode,mode==FilterControls::SURPRISE_MODE);}
        let comb = mode == FilterControls::COMB_MODE;
        if mode<4 && filter.kind.value() != i32::from(mode) {
            set(setter, &filter.kind, i32::from(mode));
        }
        // If leaving Comb, set the classic mode before removing the override.
        if comb != filter.comb.value() {
            set(setter, &filter.comb, comb);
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
    target: Option<usize>,
) -> egui::Response {
    let mut v = target.and_then(|id| mirror_rack_modulation::ui::display_offset(ui.ctx(), id as u32))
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
    let texture = knob_texture(ui.ctx());
    ui.painter().image(
        texture.id(),
        Rect::from_center_size(center, Vec2::splat(124.0)),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
        Color32::WHITE,
    );
    let response = ui.interact(
        Rect::from_center_size(center, Vec2::splat(116.0)),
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
    let display_value = live_value.filter(|_| !editing_base);
    if let Some(value) = display_value {
        normalized = p.preview_normalized(value);
    }
    let angle = (225.0 - 270.0 * normalized).to_radians();
    let v = Vec2::new(angle.cos(), -angle.sin());
    ui.painter().line_segment(
        [center + v * 21.0, center + v * 31.0],
        Stroke::new(3., IVORY),
    );
    if response.hovered() {
        ui.painter()
            .circle_stroke(center, 46., Stroke::new(1., BRASS));
    }
    text(ui, center - Vec2::new(0., 72.), label, 11., IVORY);
    text(
        ui,
        center + Vec2::new(0., 70.),
        if let Some(hz) = display_value.filter(|_| p.unit() == " Hz") {
            format!("{hz:.1} Hz")
        } else {
            p.normalized_value_to_string(normalized, true)
        },
        12.,
        IVORY,
    );
    let gestures =
        "Drag up/right. Hold Shift for fine adjustment. Double-click resets. Scroll adjusts.";
    if live_value.is_some() {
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
        .fixed_pos(Pos2::new(1000., 76.))
        .order(egui::Order::Middle)
        .movable(false)
        .show(ctx, |ui| draw_right(ui, ctx, c, d, setter, selected, None));
    egui::Area::new(egui::Id::new("ultra_bottom_controls"))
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
                Routing::new(c, setter).source(ui, crate::ultra_params::HEAD_SOURCE_START + *selected * 2 + head);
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
        Routing::new(c, setter).source(&mut source, crate::ultra_params::HEAD_SOURCE_START + *selected * 2 + head);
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
    let routing = Routing::new(c, setter);
    ui.set_min_size(Vec2::new(440., 664.));
    local_style(ui);
    within(ui, 1030., 101., 375., 34., "engine_select", |ui| {
        ui.horizontal(|ui| {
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
    within(ui, 1030., 149., 375., 45., "modulator_select", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (i, label) in ["ENVELOPES", "LFOS", "FILTERS", "LAB CLIP", "MACROS", "SEQ"]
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
                let x=1118.+(i%2)as f32*200.;let y=321.+(i/2)as f32*191.;
                knob(ui,Pos2::new(x,y),&c.motion.macros[i].value,&format!("MACRO {}",i+1),setter,None);
                within(ui,x-70.,y-110.,160.,28.,("macro-source",i),|ui|{ui.horizontal(|ui|{ui.label(format!("Macro {}",i+1));routing.source(ui,35+i);});});
            }
        }
        5 => {
            within(ui,1050.,205.,345.,520.,"motion-sources",|ui|{
                surprise_controls::motion::sequences(ui,&c.motion,setter,|ui,i|{routing.source(ui,35+i);});
            });
        }
        0 => {
            let id = state_id("ultra_envelope_tab");
            let mut n = ctx.data_mut(|d| d.get_temp::<usize>(id)).unwrap_or(0);
            within(ui, 1075., 195., 300., 28., "env_number", |ui| {
                ui.horizontal(|ui| {
                    for i in 0..4 {
                        ui.selectable_value(&mut n, i, format!("ENV {}", i + 1));
                        routing.source(ui, i + 1);
                    }
                });
            });
            ctx.data_mut(|d| d.insert_temp(id, n));
            let e = &c.envelopes[n];
            for (index, (param, label, x, y)) in [
                (&e.attack, "ATTACK", 1118., 321.),
                (&e.decay, "DECAY", 1318., 321.),
                (&e.sustain, "SUSTAIN", 1118., 512.),
                (&e.release, "RELEASE", 1318., 512.),
            ]
            .into_iter()
            .enumerate()
            {
                let response = knob(ui, Pos2::new(x, y), param, label, setter, None);
                routing.knob_destination(ui, &response, ENVELOPE_TARGET_START + 4 * n + index);
            }
        }
        1 => {
            let id = state_id("ultra_lfo_tab");
            let mut n = ctx.data_mut(|d| d.get_temp::<usize>(id)).unwrap_or(0);
            within(ui, 1075., 195., 300., 28., "lfo_number", |ui| {
                ui.horizontal(|ui| {
                    for i in 0..4 {
                        ui.selectable_value(&mut n, i, format!("LFO {}", i + 1));
                        routing.source(ui, i + 5);
                    }
                });
            });
            ctx.data_mut(|d| d.insert_temp(id, n));
            let l = &c.lfos[n];
            let rate = knob(ui, Pos2::new(1118., 330.), &l.hz, "RATE", setter, None);
            routing.knob_destination(ui, &rate, LFO_TARGET_START + 2 * n);
            let beats = knob(
                ui,
                Pos2::new(1318., 330.),
                &l.beats,
                "SYNC RATE",
                setter,
                None,
            );
            routing.knob_destination(ui, &beats, LFO_TARGET_START + 2 * n + 1);
            within(ui, 1060., 447., 330., 36., "lfo_shape", |ui| {
                ui.horizontal(|ui| {
                    ui.label("SHAPE");
                    choice(
                        ui,
                        &l.shape,
                        &["Sine", "Triangle", "Saw", "Square", "Sample & hold"],
                        235.,
                        setter,
                    );
                });
            });
            within(ui, 1060., 504., 330., 70., "lfo_options", |ui| {
                surprise_controls::motion::timing(ui,&l.hz,&l.sync,&l.beats,setter);
                ui.horizontal(|ui| {
                    ui.label("START PHASE");
                    let mut degrees = l.start_phase.value();
                    let response = ui.add_enabled(setter.is_some(), egui::DragValue::new(&mut degrees)
                        .range(0.0..=360.0).speed(1.0).suffix("°"));
                    apply_float_edit(setter, &l.start_phase, degrees, &response);
                });
                check(ui, &l.retrigger, "RETRIGGER ON MIDI NOTE", setter);
            });
        }
        3 => {
            let engine = &c.oscillators[*selected].engine;
            let offsets = [
                (&engine.lab_clip_l, "L* OFFSET", 1084.),
                (&engine.lab_clip_a, "a* OFFSET", 1218.),
                (&engine.lab_clip_b, "b* OFFSET", 1352.),
            ];
            within(
                ui,
                1060.,
                197.,
                334.,
                36.,
                ("lab_clip_options", *selected),
                |ui| {
                    ui.horizontal(|ui| {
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
                knob(ui, Pos2::new(x, 321.), param, label, setter, None);
            }
        }
        _ => {
            let id = state_id("ultra_filter_tab");
            let mut n = ctx.data_mut(|d| d.get_temp::<usize>(id)).unwrap_or(0);
            within(ui, 1120., 195., 220., 28., "filter_number", |ui| {
                ui.horizontal(|ui| {
                    for (i, label) in ["FILTER A", "FILTER B"].iter().enumerate() {
                        ui.selectable_value(&mut n, i, *label);
                    }
                });
            });
            ctx.data_mut(|d| d.insert_temp(id, n));
            let f = &c.filters[n];
            let cutoff = knob(
                ui,
                Pos2::new(1118., 330.),
                if f.temporal_mode.value(){&f.temporal.density}else if f.gravity_mode.value(){&f.gravity.center}else if f.thermal_mode.value(){&f.thermal.temperature}else if f.surprise_mode.value(){&f.surprise.focus}else{&f.cutoff},
                if f.temporal_mode.value(){"DENSITY"}else if f.gravity_mode.value(){"CENTER"}else if f.thermal_mode.value(){"TEMPERATURE"}else if f.surprise_mode.value(){"FOCUS"}else{"CUTOFF"},
                setter,
                if f.surprise_mode.value()||f.thermal_mode.value()||f.gravity_mode.value()||f.temporal_mode.value(){None}else{d.filter_value(n, 0)},
            );
            routing.knob_destination(ui,&cutoff,if let Some(kind)=f.spectral_kind(){crate::ultra_params::SPECTRAL_TARGET_START+36*n+match kind{surprise_dsp::Kind::Surprise=>0,surprise_dsp::Kind::Thermal=>9,surprise_dsp::Kind::Gravity=>18,surprise_dsp::Kind::Temporal=>27}+0}else{FILTER_TARGET_START+2*n+0});
            let resonance = knob(
                ui,
                Pos2::new(1318., 330.),
                if f.temporal_mode.value(){&f.temporal.dispersion}else if f.gravity_mode.value(){&f.gravity.gravity}else if f.thermal_mode.value(){&f.thermal.pressure}else if f.surprise_mode.value(){&f.surprise.expectation}else{&f.resonance},
                if f.temporal_mode.value(){"DISPERSION"}else if f.gravity_mode.value(){"GRAVITY"}else if f.thermal_mode.value(){"PRESSURE"}else if f.surprise_mode.value(){"EXPECTATION"}else{"RESONANCE"},
                setter,
                if f.surprise_mode.value()||f.thermal_mode.value()||f.gravity_mode.value()||f.temporal_mode.value(){None}else{d.filter_value(n, 1)},
            );
            routing.knob_destination(ui,&resonance,if let Some(kind)=f.spectral_kind(){crate::ultra_params::SPECTRAL_TARGET_START+36*n+match kind{surprise_dsp::Kind::Surprise=>0,surprise_dsp::Kind::Thermal=>9,surprise_dsp::Kind::Gravity=>18,surprise_dsp::Kind::Temporal=>27}+1}else{FILTER_TARGET_START+2*n+1});
            within(ui, 1060., 447., 330., 36., "filter_shape", |ui| {
                ui.horizontal(|ui| {
                    check(ui, &f.enabled, "ENABLED", setter);
                    filter_choice(ui, f, setter);
                });
            });
            if f.temporal_mode.value(){within(ui,1060.,474.,330.,30.,"temporal-details",|ui|{surprise_controls::temporal_details_routed(ui,&f.temporal,setter,if n==0{"Filter A"}else{"Filter B"},&f.surprise.meter,|ui,response,i|routing.destination(ui,response,crate::ultra_params::SPECTRAL_TARGET_START+36*n+27+i));});}
            else if f.gravity_mode.value(){within(ui,1060.,474.,330.,30.,"gravity-details",|ui|{surprise_controls::gravity_details_routed(ui,&f.gravity,setter,if n==0{"Filter A"}else{"Filter B"},&f.surprise.meter,|ui,response,i|routing.destination(ui,response,crate::ultra_params::SPECTRAL_TARGET_START+36*n+18+i));});}
            else if f.thermal_mode.value(){within(ui,1060.,474.,330.,30.,"thermal-details",|ui|{surprise_controls::thermal_details_routed(ui,&f.thermal,setter,if n==0{"Filter A"}else{"Filter B"},&f.surprise.meter,|ui,response,i|routing.destination(ui,response,crate::ultra_params::SPECTRAL_TARGET_START+36*n+9+i));});}
            else if f.surprise_mode.value(){within(ui,1060.,474.,330.,30.,"surprise-details",|ui|{surprise_controls::details_routed(ui,&f.surprise,setter,if n==0{"Filter A"}else{"Filter B"},|ui,response,i|routing.destination(ui,response,crate::ultra_params::SPECTRAL_TARGET_START+36*n+0+i));});}
            within(ui, 1060., 516., 330., 60., "filter_order", |ui| {
                ui.label("FILTER ROUTING");
                choice(
                    ui,
                    &c.filter_order,
                    &["Parallel", "A to B", "B to A"],
                    300.,
                    setter,
                );
            });
        }
    }
    let feedback = routing.feedback(ctx);
    text(
        ui,
        Pos2::new(1218., 625.),
        feedback.as_deref().unwrap_or(match mode {
            2 => "Send any oscillator to either filter below",
            3 => "",
            _ => "Drag a source onto a highlighted control",
        }),
        11.,
        if feedback.is_some() { IVORY } else { DIM },
    );
    within(ui, 1044., 642., 350., 24., "input-sources", |ui| {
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
    within(ui, 1050., 678., 348., 39., "master", |ui| {
        ui.horizontal(|ui| {
            let master = slider(ui, &c.master, "MASTER", setter);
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
    let routing = Routing::new(c, setter);
    ui.set_min_size(Vec2::new(1440., 240.));
    local_style(ui);
    let tab_id = state_id("ultra_bottom_tab");
    let mut tab = ctx.data_mut(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0);
    within(ui, 55., 756., 1300., 27., "bottom_tabs", |ui| {
        ui.horizontal(|ui| {
            for (i, label) in [
                "OSCILLATORS & ROUTING",
                "CROSS-MODULATION",
                "RING MOD",
                "MODULATION",
                "PITCH BEND",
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
                    let level = routed_slider(ui, &o.level, "LEVEL", setter, Some(MIXER_LEVEL_TARGET_START + n));
                    routing.destination(ui, &level, MIXER_LEVEL_TARGET_START + n);
                    let pan = routed_slider(ui, &o.pan, "PAN", setter, Some(8 + 8 * n));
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
            for (i, label) in ["A to B", "A to C", "B to A", "B to C", "C to A", "C to B"]
                .iter()
                .enumerate()
            {
                let depth = f32::from_bits(d.fm_depths[i].load(Ordering::Relaxed));
                let response = knob(
                    ui,
                    Pos2::new(158. + i as f32 * 224., 858.),
                    &c.fm[i].depth,
                    label,
                    setter,
                    depth.is_finite().then_some(depth),
                );
                routing.knob_destination(ui, &response, FM_TARGET_START + i);
            }
        }
        2 => {
            for i in 0..3 {
                let x = 200. + i as f32 * 450.;
                let o = &c.oscillators[i];
                let response = knob(
                    ui,
                    Pos2::new(x, 858.),
                    &o.ring_amount,
                    &format!("OSC {} RING", ['A', 'B', 'C'][i]),
                    setter,
                    None,
                );
                routing.knob_destination(ui, &response, 30 + i);
                within(ui, x + 100., 818., 215., 112., ("ring", i), |ui| {
                    ui.label("MULTIPLY BY");
                    let others = crate::ultra_params::OscillatorControls::RING_SOURCES[i];
                    let mut source = o.ring_source.value().clamp(0, 1) as usize;
                    egui::ComboBox::from_id_salt(("ring-source", i))
                        .width(190.)
                        .selected_text(format!("Oscillator {}", ['A', 'B', 'C'][others[source]]))
                        .show_ui(ui, |ui| {
                            for (slot, &n) in others.iter().enumerate() {
                                ui.selectable_value(
                                    &mut source,
                                    slot,
                                    format!("Oscillator {}", ['A', 'B', 'C'][n]),
                                );
                            }
                        });
                    if source as i32 != o.ring_source.value() {
                        set(setter, &o.ring_source, source as i32);
                    }
                    ui.add_space(7.);
                    check(ui, &o.ring_bypass, "BYPASS", setter);
                    ui.add_space(5.);
                    ui.label(
                        egui::RichText::new("Uses this oscillator's level, pan and filter route")
                            .size(10.)
                            .color(DIM),
                    );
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
                    let bend = bend_slider(ui, &engine.bend_range, "BEND", setter);
                    routing.destination(ui, &bend, target);
                    ui.add_space(12.);
                    let mpe = bend_slider(ui, &engine.mpe_bend_range, "MPE BEND", setter);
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
                                        set(setter, &r.motion_source, 0);
                                        set(setter, &r.source, 0);
                                        set(setter, &r.extended_source, 0);
                                        set(setter, &r.target, 0);
                                        set(setter, &r.extended_target, 0);set(setter,&r.spectral_target,0);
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

#[cfg(test)]
#[path = "ultra_ui_interaction_tests.rs"]
mod interaction_tests;
