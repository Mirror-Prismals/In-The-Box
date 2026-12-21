//! Memory Material's physical enclosure shared by every sibling engine.
use super::*;
use crate::ui::{draw_knob_pointer, modulation_value, MOD_ARC};
use egui_baseview::egui::{Align2, FontId, Painter, Rect};
const INK: Color32 = Color32::from_rgb(56, 37, 68);
const IVORY: Color32 = Color32::from_rgb(240, 224, 199);
const LAV: Color32 = Color32::from_rgb(191, 167, 225);
const TEAL: Color32 = Color32::from_rgb(143, 204, 197);
fn text(p: &Painter, at: Pos2, size: f32, s: impl AsRef<str>, color: Color32) {
    p.text(
        at,
        Align2::CENTER_CENTER,
        s.as_ref(),
        FontId::proportional(size),
        color,
    );
}
fn button(ui: &mut egui::Ui, r: Rect, label: &str, on: bool, z: f32) -> bool {
    let response = ui.interact(r, ui.id().with(label), Sense::click());
    let p = ui.painter();
    p.rect_filled(
        r,
        5. * z,
        if on {
            INK
        } else {
            Color32::from_rgba_unmultiplied(86, 61, 100, if response.hovered() { 70 } else { 30 })
        },
    );
    p.rect_stroke(
        r,
        5. * z,
        Stroke::new(z, INK.gamma_multiply(0.6)),
        egui::StrokeKind::Inside,
    );
    text(p, r.center(), 11. * z, label, if on { IVORY } else { INK });
    response.clicked()
}
fn dark_button(ui: &mut egui::Ui, r: Rect, label: &str, on: bool, z: f32) -> bool {
    let response = ui.interact(r, ui.id().with(label), Sense::click());
    let p = ui.painter();
    p.rect_filled(
        r,
        5. * z,
        if on {
            INK
        } else {
            Color32::from_rgb(47, 35, 59)
        },
    );
    p.rect_stroke(
        r,
        5. * z,
        Stroke::new(
            z,
            IVORY.gamma_multiply(if response.hovered() { 0.9 } else { 0.45 }),
        ),
        egui::StrokeKind::Inside,
    );
    text(p, r.center(), 11. * z, label, IVORY);
    response.clicked()
}
pub(super) fn draw(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    e: Engine,
    patch: Patch,
    params: &[&FloatParam],
) {
    state.activity.refresh(ui, c, d, e, patch, if setter.is_some() { c.running.value() } else { state.running });
    if state.model_base.is_none() {
        state.model_base = Some(crate::ui::ceramic_texture(
            ui.ctx(),
            "hyacinth-reference-chassis",
        ));
    }

    let rect = ui.max_rect();
    let z = (rect.width() / 1100.).min(rect.height() / 760.);
    let o = rect.center() - Vec2::new(550., 380.) * z;
    let at = |x, y| o + Vec2::new(x, y) * z;
    let region = |x, y, w, h| Rect::from_center_size(at(x, y), Vec2::new(w, h) * z);
    let p = ui.painter().clone();
    p.image(
        state.model_base.as_ref().unwrap().id(),
        Rect::from_min_size(o, Vec2::new(1100., 760.) * z),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
        Color32::WHITE,
    );
    let signal_first = engine_visuals::primary_2d(e);
    let display_rect = Rect::from_min_max(at(58., 173.), at(1042., 407.));
    if signal_first {
        engine_visuals::draw_primary(&p, display_rect, e, &state.view);
    } else {
        engine_scene::draw(&p, display_rect, e, &state.view);
    }
    text(&p, at(550., 77.), 38. * z, "h y a c i n t h", INK);
    text(
        &p,
        at(550., 116.),
        11. * z,
        e.name().to_uppercase(),
        INK.gamma_multiply(0.8),
    );
    let mechanism = match e {
        Engine::Kick => "MEMBRANE / MODAL RESONATORS",
        Engine::Chain => "SIX QUDITS / COUPLED ROTATIONS",
        Engine::Airtrace => "RECEIVER ARRAY / SCAN MEMORY",
        Engine::Egress => "CROWD CONTACT / EXIT CONTOUR",
        Engine::Snow => "SIXFOLD CRYSTAL / WAVE PROJECTION",
        Engine::Tube => "HEATED BORE / ACOUSTIC MODES",
        Engine::Excitable => "32 SITES / EXCITATION & RECOVERY",
        Engine::Soliton => "24 MASSES / PERIODIC LATTICE",
        Engine::Omni => "DIVIDER PIPES / PULSE & SUB",
        Engine::Piano => "HAMMERS / STRINGS / SOUNDBOARD",
        Engine::Ember => "32 FUEL CELLS / HEAT & FRACTURE",
        Engine::Learning => "TARGET / ERROR / MECHANICAL MEMORY",
        Engine::Contact => "TWO CONTACTS / CHARGE & ARCS",
        Engine::Garden => "SIX COUPLED COMPLEX STATES",
        Engine::Prism => "FOUR ATTENTION HEADS / WAVE MEMORY",
        Engine::Loom => "WARP / WEFT / RECONSTRUCTION",
        Engine::Ubiquitin => "1UBQ / LIVE MOLECULAR DIPOLE / RGB24",
        Engine::Pneuma => "COUPLED JETS / PRESSURE & CONVECTIVE DELAY",
        Engine::Elasticized => "RUBBER / STEEL / VISCOELASTIC CONTACT & ADHESION",
        Engine::Glasswork => "TWO GLASS PLATES / COHESIVE FRACTURE / POWERED REGROWTH",
        Engine::Soda => "TWO LIQUID JETS / NONLINEAR BUBBLE FIELD",
        Engine::Katana => "TWO METAL BODIES / CONTINUOUS CONTACT / BINAURAL FIELD",
        Engine::Quadrature => "TWO SIGNALS / ONE WAVEFORM / ROTATING RECEIVER",
        Engine::Moonshine => "MONSTER CLASSES / STEREO ORBIT INTERFERENCE",
        Engine::Percolation => "ONE COMPLETE BURN / ONE OSCILLATOR CYCLE",
        _ => "",
    };
    text(&p, at(550., 185.), 10. * z, mechanism, LAV);
    let n = state.view.scope.len();
    if n > 1 && !signal_first {
        let points = (0..n)
            .map(|i| {
                at(
                    82. + 936. * i as f32 / (n - 1) as f32,
                    389. - state.view.scope[i].clamp(-1., 1.) * 12.,
                )
            })
            .collect();
        p.add(egui::Shape::line(points, Stroke::new(z, TEAL)));
    }
    if e == Engine::Quadrature {
        text(&p, at(745., 218.), 10. * z, &state.view.info, IVORY);
    }
    if e == Engine::Ubiquitin {
        text(&p, at(745., 218.), 10. * z, &state.view.info, IVORY);
    }
    if e == Engine::Percolation {
        let word = state.view.a.get(2).copied().unwrap_or(0.) as u32;
        let color = Color32::from_rgb((word >> 16) as u8, (word >> 8) as u8, word as u8);
        p.rect_filled(region(950., 218., 92., 22.), 3. * z, color);
        text(&p, at(730., 218.), 10. * z, &state.view.info, IVORY);
    }
    if e == Engine::Quadrature {
        let on = if setter.is_some() {
            params[14].value() >= 0.5
        } else {
            state.values[14].unwrap_or(patch.values[14] as f32) >= 0.5
        };
        if button(ui, region(220., 150., 280., 24.), "AUDIO INPUT", on, z) {
            let value = if on { 0. } else { 1. };
            set(params[14], value, setter);
            state.values[14] = Some(value);
        }
        text(
            &p,
            at(760., 162.),
            10. * z,
            if on {
                "TRACK AUDIO · NO MIDI REQUIRED"
            } else {
                "ORIGINAL SYNTH SOURCES"
            },
            INK,
        );
    }
    if e == Engine::Elasticized {
        let held = if setter.is_some() {
            params[14].value() >= 0.5
        } else {
            state.values[14].unwrap_or(patch.values[14] as f32) >= 0.5
        };
        if button(ui, region(265., 150., 230., 24.), "HOLD CONTACT", held, z) {
            change(state, params, 14, if held { 0. } else { 1. }, setter);
        }
        let mut regime = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("elasticized-regimes")
                .max_rect(region(550., 150., 250., 24.)),
        );
        egui::ComboBox::from_id_salt("contact-regime")
            .selected_text("CONTACT REGIME")
            .width(230. * z)
            .show_ui(&mut regime, |ui| {
                for (name, values) in crate::factory::presets(e) {
                    if ui.selectable_label(false, name).clicked() {
                        for (index, value) in
                            values.into_iter().filter(|(i, _)| matches!(i, 0..=8 | 10))
                        {
                            change(state, params, index, value as f32, setter);
                        }
                    }
                }
            });
        text(
            &p,
            at(835., 150.),
            10. * z,
            "DRAG THE FIELD · SLIP / COMPRESSION",
            INK,
        );
        let response = ui.interact(
            display_rect.shrink2(Vec2::new(12., 30.) * z),
            ui.id().with("elasticized-pressure-pad"),
            Sense::drag(),
        );
        if response.is_pointer_button_down_on() {
            if state.elasticized_pad_gate.is_none() {
                state.elasticized_pad_gate = Some(if setter.is_some() {
                    params[14].value()
                } else {
                    state.values[14].unwrap_or(patch.values[14] as f32)
                });
                change(state, params, 14, 1., setter);
            }
            if let Some(pos) = response.interact_pointer_pos() {
                let r = response.rect;
                let x = ((pos.x - r.left()) / r.width()).clamp(0., 1.);
                let y = ((pos.y - r.top()) / r.height()).clamp(0., 1.);
                change(
                    state,
                    params,
                    1,
                    0.02 * (x * (301f32).ln()).exp_m1(),
                    setter,
                );
                change(state, params, 0, -0.05 + 0.60 * y, setter);
            }
        } else if let Some(gate) = state.elasticized_pad_gate.take() {
            change(state, params, 14, gate, setter);
        }
        let pad = response.rect;
        let cycle = if setter.is_some() {
            params[1].value()
        } else {
            state.values[1].unwrap_or(patch.values[1] as f32)
        };
        let load = if setter.is_some() {
            params[0].value()
        } else {
            state.values[0].unwrap_or(patch.values[0] as f32)
        };
        let x =
            pad.left() + pad.width() * ((cycle.max(0.) / 0.02).ln_1p() / 301f32.ln()).clamp(0., 1.);
        let y = pad.top() + pad.height() * ((load + 0.05) / 0.60).clamp(0., 1.);
        let color = if held || state.elasticized_pad_gate.is_some() {
            Color32::from_rgba_unmultiplied(255, 193, 140, 145)
        } else {
            Color32::from_rgba_unmultiplied(159, 233, 255, 70)
        };
        p.line_segment(
            [Pos2::new(x, pad.top()), Pos2::new(x, pad.bottom())],
            Stroke::new(0.6 * z, color),
        );
        p.line_segment(
            [Pos2::new(pad.left(), y), Pos2::new(pad.right(), y)],
            Stroke::new(0.6 * z, color),
        );
        p.circle_stroke(Pos2::new(x, y), 5. * z, Stroke::new(z, color));
        response.on_hover_text("Slip/compression pad: right increases backing speed; down increases compression. Release returns to the Hold setting. MIDI sets normal oscillation rate; raise its depth to hear that modulation.");
        text(&p, at(550., 383.), 10. * z, &state.view.info, IVORY);
    }
    if e == Engine::Glasswork {
        let held = if setter.is_some() {
            params[14].value() >= 0.5
        } else {
            state.values[14].unwrap_or(patch.values[14] as f32) >= 0.5
        };
        if button(ui, region(265., 150., 230., 24.), "HOLD LOAD", held, z) {
            change(state, params, 14, if held { 0. } else { 1. }, setter);
        }
        let mut regime = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("glasswork-regimes")
                .max_rect(region(550., 150., 250., 24.)),
        );
        egui::ComboBox::from_id_salt("fracture-regime")
            .selected_text("FRACTURE REGIME")
            .width(230. * z)
            .show_ui(&mut regime, |ui| {
                for (name, values) in crate::factory::presets(e) {
                    if ui.selectable_label(false, name).clicked() {
                        for (index, value) in values
                            .into_iter()
                            .filter(|(i, _)| matches!(i, 0..=5 | 7 | 8))
                        {
                            change(state, params, index, value as f32, setter);
                        }
                    }
                }
            });
        text(
            &p,
            at(835., 150.),
            10. * z,
            "DRAG THE FIELD · RATE / LOAD",
            INK,
        );
        let response = ui.interact(
            display_rect.shrink2(Vec2::new(12., 30.) * z),
            ui.id().with("glasswork-pressure-pad"),
            Sense::drag(),
        );
        if response.is_pointer_button_down_on() {
            if state.glasswork_pad_gate.is_none() {
                state.glasswork_pad_gate = Some(if setter.is_some() {
                    params[14].value()
                } else {
                    state.values[14].unwrap_or(patch.values[14] as f32)
                });
                change(state, params, 14, 1., setter);
            }
            if let Some(pos) = response.interact_pointer_pos() {
                let r = response.rect;
                let x = ((pos.x - r.left()) / r.width()).clamp(0., 1.);
                let y = ((pos.y - r.top()) / r.height()).clamp(0., 1.);
                change(
                    state,
                    params,
                    1,
                    0.5 * (x * (1301f32).ln()).exp_m1(),
                    setter,
                );
                change(state, params, 0, 1.45 * (1. - y), setter);
            }
        } else if let Some(gate) = state.glasswork_pad_gate.take() {
            change(state, params, 14, gate, setter);
        }
        let pad = response.rect;
        let cycle = if setter.is_some() {
            params[1].value()
        } else {
            state.values[1].unwrap_or(patch.values[1] as f32)
        };
        let load = if setter.is_some() {
            params[0].value()
        } else {
            state.values[0].unwrap_or(patch.values[0] as f32)
        };
        let x =
            pad.left() + pad.width() * ((cycle.max(0.) / 0.5).ln_1p() / 1301f32.ln()).clamp(0., 1.);
        let y = pad.bottom() - pad.height() * (load / 1.45).clamp(0., 1.);
        let color = if held || state.glasswork_pad_gate.is_some() {
            Color32::from_rgba_unmultiplied(255, 193, 140, 145)
        } else {
            Color32::from_rgba_unmultiplied(159, 233, 255, 70)
        };
        p.line_segment(
            [Pos2::new(x, pad.top()), Pos2::new(x, pad.bottom())],
            Stroke::new(0.6 * z, color),
        );
        p.line_segment(
            [Pos2::new(pad.left(), y), Pos2::new(pad.right(), y)],
            Stroke::new(0.6 * z, color),
        );
        p.circle_stroke(Pos2::new(x, y), 5. * z, Stroke::new(z, color));
        response.on_hover_text("Fracture pad: left/right changes the contact cycle; up/down changes load. Use RATE: FREE for the manual cycle. Release returns to the Hold setting.");
        text(&p, at(550., 383.), 10. * z, &state.view.info, IVORY);
    }
    if e == Engine::Soda {
        let held = if setter.is_some() {
            params[13].value() >= 0.5
        } else {
            state.values[13].unwrap_or(patch.values[13] as f32) >= 0.5
        };
        if button(ui, region(265., 150., 230., 24.), "HOLD PRESSURE", held, z) {
            change(state, params, 13, if held { 0. } else { 1. }, setter);
        }
        let mut regime = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("soda-regimes")
                .max_rect(region(550., 150., 250., 24.)),
        );

        egui::ComboBox::from_id_salt("fluid-regime")
            .selected_text("FLUID REGIME")
            .width(230. * z)
            .show_ui(&mut regime, |ui| {
                for (name, values) in crate::factory::presets(e) {
                    if ui.selectable_label(false, name).clicked() {
                        for (index, value) in
                            values.into_iter().filter(|(i, _)| matches!(i, 0..=8 | 10))
                        {
                            change(state, params, index, value as f32, setter);
                        }
                    }
                }
            });
        text(
            &p,
            at(835., 150.),
            10. * z,
            "DRAG THE FIELD · RATE / PRESSURE",
            INK,
        );
        let response = ui.interact(
            display_rect.shrink2(Vec2::new(12., 30.) * z),
            ui.id().with("soda-pressure-pad"),
            Sense::drag(),
        );
        if response.is_pointer_button_down_on() {
            if state.soda_pad_gate.is_none() {
                state.soda_pad_gate = Some(if setter.is_some() {
                    params[13].value()
                } else {
                    state.values[13].unwrap_or(patch.values[13] as f32)
                });
                change(state, params, 13, 1., setter);
            }
            if let Some(pos) = response.interact_pointer_pos() {
                let r = response.rect;
                let x = ((pos.x - r.left()) / r.width()).clamp(0., 1.);
                let y = ((pos.y - r.top()) / r.height()).clamp(0., 1.);
                change(
                    state,
                    params,
                    0,
                    0.5 * (x * (2001f32).ln()).exp_m1(),
                    setter,
                );
                change(state, params, 1, 140. * (1. - y), setter);
            }
        } else if let Some(gate) = state.soda_pad_gate.take() {
            change(state, params, 13, gate, setter);
        }
        response.on_hover_text("Pressure pad: left/right changes the pressure cycle; up/down changes pressure swing. Use RATE: FREE for the manual cycle. Release returns to the Hold setting.");
        text(&p, at(550., 383.), 10. * z, &state.view.info, IVORY);
    }
    if e == Engine::Katana {
        for (pair, x, label, a, b) in [
            (0, 280., "SWORDS", 0., 0.),
            (1, 550., "PIPES", 1., 1.),
            (2, 820., "MIXED", 0., 1.),
        ] {
            let on = if setter.is_some() {
                params[8].value().round() == pair as f32
            } else {
                state.values[8].unwrap_or(patch.values[8] as f32).round() == pair as f32
            };
            if button(ui, region(x, 150., 230., 24.), label, on, z) {
                for (i, value) in [(8, pair as f32), (9, 0.), (10, a), (11, 0.), (12, b)] {
                    set(params[i], value, setter);
                    state.values[i] = Some(value);
                }
            }
        }
    }
    if e == Engine::Snow {
        for (i, x, label) in [
            (7, 210., "SCAN MOTOR"),
            (10, 490., "FREE-RUN MOTOR"),
            (9, 840., "NEW SNOWFLAKE / VOICE"),
        ] {
            let on = if setter.is_some() {
                params[i].value() >= 0.5
            } else {
                state.values[i].unwrap_or(patch.values[i] as f32) >= 0.5
            };
            if button(
                ui,
                region(x, 150., if i == 9 { 270. } else { 210. }, 24.),
                label,
                on,
                z,
            ) {
                let value = if on { 0. } else { 1. };
                set(params[i], value, setter);
                state.values[i] = Some(value);
            }
        }
    }
    let specs = SPECS[e as usize];
    let knob_count = if matches!(
        e,
        Engine::Quadrature | Engine::Glasswork | Engine::Elasticized
    ) {
        14
    } else {
        specs.len()
    };
    let pages = knob_count.div_ceil(7).max(1);
    state.control_page = state.control_page.min(pages - 1);
    for slot in 0..7 {
        let i = state.control_page * 7 + slot;
        let center = at(112. + slot as f32 * 146., 486.);
        if i >= knob_count || (e == Engine::Snow && i == 5) || (e == Engine::Soda && i == 13) {
            p.circle_filled(center, 35. * z, Color32::from_black_alpha(55));
            text(
                &p,
                center + Vec2::new(0., 60. * z),
                11. * z,
                "—",
                INK.gamma_multiply(0.35),
            );
            continue;
        }
        let spec = &specs[i];
        let param = params[i];
        let response = ui.interact(
            Rect::from_center_size(center, Vec2::splat(78. * z)),
            ui.id().with((e as usize, i, "model-knob")),
            Sense::click_and_drag(),
        );
        let base_plain = if setter.is_some() {
            param.unmodulated_plain_value()
        } else {
            state.values[i].unwrap_or(patch.values[i] as f32)
        };
        let (base, changed) = crate::knob_interaction::update(
            ui,
            &response,
            param,
            &mut state.knob_drag[i],
            param.preview_normalized(base_plain),
            z,
            setter,
        );
        if changed {
            state.values[i] = Some(param.preview_plain(base));
        }
        let live = setter.and_then(|_| modulation_value(d, e, i, param));
        let editing = changed || response.dragged();
        state.activity.draw(ui, i, center, 37. * z);
        let normalized = draw_knob_pointer(&p, center, z, base, live, editing);

        text(
            &p,
            center + Vec2::new(0., 60. * z),
            10. * z,
            spec.label.to_uppercase(),
            INK,
        );
        let describe_value = |normalized| {
            if spec.choices.is_empty() {
                let value = param.preview_plain(normalized);
                if spec.label.ends_with("dB") {
                    format!("{value:.1}")
                } else if live.is_some() && (value == 0. || value.abs() >= 0.001) {
                    format!("{value:.3}")
                } else {
                    param.normalized_value_to_string(normalized, true)
                }
            } else {
                let value = param.preview_plain(normalized) - spec.lo as f32;
                spec.choices
                    .get(value.round().max(0.) as usize)
                    .copied()
                    .unwrap_or("?")
                    .to_string()
            }
        };
        text(
            &p,
            center + Vec2::new(0., 80. * z),
            12. * z,
            describe_value(normalized),
            if live.is_some() && !editing {
                MOD_ARC
            } else {
                INK
            },
        );
        let gestures =
            "Drag up or right · Shift for fine control · double-click to reset · scroll to adjust";
        let tooltip = if let Some(live) = live {
            format!(
                "Live: {} · Base: {}\n{gestures}",
                describe_value(live),
                describe_value(base)
            )
        } else {
            gestures.to_owned()
        };
        response.on_hover_text(tooltip);
    }
    let running = if setter.is_some() {
        c.running.value()
    } else {
        state.running
    };
    let track_audio = e == Engine::Quadrature
        && if setter.is_some() {
            params[14].value() >= 0.5
        } else {
            state.values[14].unwrap_or(patch.values[14] as f32) >= 0.5
        };
    if button(
        ui,
        region(160., 604., 182., 31.),
        if track_audio {
            "TRACK AUDIO"
        } else if running {
            "RATE: FREE"
        } else if c.rate_lock.value() {
            "RATE: LOCK"
        } else {
            "RATE: MIDI"
        },
        running,
        z,
    ) && !track_audio
    {
        if let Some(s) = setter {
            let next=if running{1}else if c.rate_lock.value(){0}else{2};
            for(p,v)in[(&c.running,next==0),(&c.rate_lock,next==2)]{s.begin_set_parameter(p);s.set_parameter(p,v);s.end_set_parameter(p);}
        } else {
            state.running = !running;
        }
    }
    if button(ui, region(405., 604., 130., 31.), "< CONTROLS", false, z) {
        state.control_page = (state.control_page + pages - 1) % pages;
    }
    text(
        &p,
        at(550., 604.),
        11. * z,
        format!("{} / {}", state.control_page + 1, pages),
        INK,
    );
    if button(ui, region(695., 604., 130., 31.), "CONTROLS >", false, z) {
        state.control_page = (state.control_page + 1) % pages;
    }
    let reset_label = if e == Engine::Learning {
        "REBIRTH / SINE"
    } else {
        if e == Engine::Soda {
            "FRESH BUBBLES"
        } else if e == Engine::Glasswork {
            "FRESH GLASS"
        } else if e == Engine::Elasticized {
            "FRESH CONTACT"
        } else {
            "RESET ENGINE"
        }
    };
    if button(ui, region(940., 604., 182., 31.), reset_label, false, z) {
        if e == Engine::Learning {
            learning_rebirth(state, params, setter);
        }
        action(state, c, d, setter, Action::Reset);
    }
    if e == Engine::Learning {
        let mut preset_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("learning-preset-selector")
                .max_rect(region(216., 643., 270., 23.)),
        );
        learning_presets(&mut preset_ui, state, params, patch, setter, 254. * z);
        for (index, x, off, on) in [
            (13, 439., "LEARNING OFF", "LEARNING ON"),
            (14, 595., "EXPLORE OFF", "EXPLORE ON"),
            (15, 751., "FREEZE TIMBRE", "TIMBRE FROZEN"),
        ] {
            let enabled = patch.values[index] >= 0.5;
            if dark_button(
                ui,
                region(x, 643., 140., 27.),
                if enabled { on } else { off },
                enabled,
                z,
            ) {
                change(state, params, index, if enabled { 0. } else { 1. }, setter);
            }
        }
        if dark_button(
            ui,
            region(927., 643., 164., 27.),
            "NEW TRAJECTORY",
            false,
            z,
        ) {
            learning_mutate_targets(state, params, patch, setter);
            action(state, c, d, setter, Action::NewSeed);
        }
        let live_target = setter
            .and_then(|_| d.engine_modulation_value(e, 3))
            .filter(|value| value.is_finite());
        draw_learning_readout(&p, &at, &state.view, patch.values[3], live_target, z);
    }
    text(
        &p,
        at(if e == Engine::Learning { 684. } else { 400. }, 676.),
        11. * z,
        if state.view.fault {
            "MODEL STOPPED · RESET TO RESUME"
        } else if track_audio {
            "TRACK AUDIO · NO MIDI REQUIRED"
        } else if running {
            "FREE OSCILLATOR"
        } else {
            "MIDI NOTE TRIGGERING"
        },
        IVORY,
    );
    if e == Engine::Percolation
        && dark_button(ui, region(650., 676., 130., 30.), "NEW FOREST", false, z)
    {
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut seed = patch.seed;
        seed[0] = (time as u32) ^ seed[0].wrapping_mul(1664525);
        super::save_seed(c, e, seed);
        state.seed_engine = usize::MAX;
    }
    if dark_button(
        ui,
        region(930., 676., 145., 30.),
        "ENGINE TOOLS",
        state.tools_open,
        z,
    ) {
        state.tools_open = !state.tools_open;
    }
    text(
        &p,
        at(550., 739.),
        10. * z,
        "Drag up or right · Shift for fine control · double-click to reset · scroll to adjust",
        LAV,
    );
    if state.tools_open {
        let mut open = true;
        egui::Window::new(format!("{} — engine tools", e.name()))
            .id(egui::Id::new("engine-tools"))
            .open(&mut open)
            .default_width(900.)
            .vscroll(true)
            .show(ui.ctx(), |ui| {
                super::panel_content(ui, state, c, d, setter, e, patch, params)
            });
        state.tools_open = open;
    }
}

fn draw_learning_readout(
    painter: &Painter,
    at: &impl Fn(f32, f32) -> Pos2,
    view: &View,
    base_target: f64,
    live_target: Option<f32>,
    scale: f32,
) {
    let target = live_target.map(f64::from).unwrap_or(base_target) * 100.;
    let target_color = if live_target.is_some() { TEAL } else { IVORY };
    let size = (13. * scale).round().max(1.);
    let font = FontId::monospace(size);
    let readout = |x, y, value: String, color| {
        painter.text(at(x, y), Align2::CENTER_CENTER, value, font.clone(), color);
    };
    // Fixed-width fields keep the digit positions stable as the model evolves.
    text(painter, at(132., 676.), size, "Curiosity", IVORY);
    if let (Some(actual), Some(lag), Some(error)) = (view.a.get(15), view.a.get(3), view.a.get(4)) {
        readout(201., 676., format!("{:3.0}%", actual * 100.), IVORY);
        readout(236., 676., ">".into(), IVORY);
        readout(271., 676., format!("{target:3.0}%"), target_color);
        text(painter, at(353., 676.), size, "Pitch lag", IVORY);
        readout(414., 676., format!("{lag:5.2} s"), IVORY);
        text(painter, at(477., 676.), size, "Mismatch", IVORY);
        readout(543., 676., format!("{error:5.3}"), IVORY);
    } else {
        readout(236., 676., format!("Target {target:3.0}%"), target_color);
    }
    for (index, label, x) in [(0, "L", 104.), (1, "R", 803.)] {
        let word = view.a.get(index).copied().unwrap_or(8_388_608.) as u32;
        let [_, red, green, blue] = word.to_be_bytes();
        let swatch = Rect::from_center_size(at(x, 185.), Vec2::new(12., 9.) * scale);
        painter.rect_filled(swatch, 1. * scale, Color32::from_rgb(red, green, blue));
        painter.rect_stroke(
            swatch,
            1. * scale,
            Stroke::new(scale, LAV),
            egui::StrokeKind::Inside,
        );
        readout(x + 57., 185., format!("{label} #{word:06X}"), LAV);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elasticized_slip_pad_restores_hold_and_exposes_all_surface_choices() {
        let controls = Controls::default();
        let display = DisplayState::default();
        let engine = Engine::Elasticized;
        let params = controls.engines.floats(engine);
        let patch = Patch::new(engine);
        let mut state = State::default();
        let ctx = egui::Context::default();
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        draw(ui, state, &controls, &display, None, engine, patch, &params);
                    });
                },
            )
        };
        let out = frame(&mut state, vec![]);
        assert!(state.model_base.is_some());
        let hold = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "HOLD CONTACT" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap();
        let pointer = |at, pressed| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        let at = Pos2::new(550., 290.);
        frame(&mut state, pointer(at, true));
        assert_eq!(state.values[14], Some(1.));
        assert!(state.values[0].unwrap() > 0.);
        assert!(state.values[1].unwrap() > 0.);
        frame(&mut state, pointer(at, false));
        assert_eq!(state.values[14], Some(0.));
        for pressed in [true, false] {
            frame(&mut state, pointer(hold, pressed));
        }
        assert_eq!(state.values[14], Some(1.));
        frame(&mut state, pointer(at, true));
        frame(&mut state, pointer(at, false));
        assert_eq!(state.values[14], Some(1.));
        state.control_page = 1;
        let out = frame(&mut state, vec![]);
        for name in ["RUBBER COMPOUND", "STEEL BODY", "ACOUSTIC SPACE"] {
            assert!(out
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t)if t.galley.text()==name)));
        }
    }

    #[test]
    fn glasswork_load_pad_and_hold_share_the_native_chassis() {
        let controls = Controls::default();
        let display = DisplayState::default();
        let engine = Engine::Glasswork;
        let params = controls.engines.floats(engine);
        let patch = Patch::new(engine);
        let mut state = State::default();
        let ctx = egui::Context::default();
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        draw(ui, state, &controls, &display, None, engine, patch, &params);
                    });
                },
            )
        };
        let out = frame(&mut state, vec![]);
        assert!(state.model_base.is_some());
        let hold = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "HOLD LOAD" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap();
        let pointer = |at, pressed| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        let at = Pos2::new(550., 290.);
        frame(&mut state, pointer(at, true));
        assert_eq!(state.values[14], Some(1.));
        assert!(state.values[0].unwrap() > 0.);
        assert!(state.values[1].unwrap() > 0.);
        frame(&mut state, pointer(at, false));
        assert_eq!(state.values[14], Some(0.));
        for pressed in [true, false] {
            frame(&mut state, pointer(hold, pressed));
        }
        assert_eq!(state.values[14], Some(1.));
        frame(&mut state, pointer(at, true));
        frame(&mut state, pointer(at, false));
        assert_eq!(state.values[14], Some(1.));
        state.control_page = 1;
        let out = frame(&mut state, vec![]);
        for name in ["GLASS COMPOSITION", "BODY A", "BODY B", "ACOUSTIC SPACE"] {
            assert!(out
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t)if t.galley.text()==name)));
        }
    }

    #[test]
    fn soda_hold_and_pressure_pad_restore_the_previous_gate() {
        let controls = Controls::default();
        let display = DisplayState::default();
        let engine = Engine::Soda;
        let params = controls.engines.floats(engine);
        let patch = Patch::new(engine);
        let mut state = State::default();
        let ctx = egui::Context::default();
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        draw(ui, state, &controls, &display, None, engine, patch, &params);
                    });
                },
            )
        };
        let out = frame(&mut state, vec![]);
        assert!(state.model_base.is_some());
        let hold = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "HOLD PRESSURE" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap();
        let pointer = |at, pressed| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        let at = Pos2::new(550., 290.);
        frame(&mut state, pointer(at, true));
        assert_eq!(state.values[13], Some(1.));
        assert!(state.values[0].unwrap() > 0.);
        assert!(state.values[1].unwrap() > 0.);
        frame(&mut state, pointer(at, false));
        assert_eq!(state.values[13], Some(0.));
        for pressed in [true, false] {
            frame(&mut state, pointer(hold, pressed));
        }
        assert_eq!(state.values[13], Some(1.));
        frame(&mut state, pointer(at, true));
        frame(&mut state, pointer(at, false));
        assert_eq!(state.values[13], Some(1.));
        state.control_page = 2;
        let out = frame(&mut state, vec![]);
        for name in ["LIQUID A", "LIQUID B", "LISTENING POSITION"] {
            assert!(out
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t)if t.galley.text()==name)));
        }
    }

    #[test]
    fn katana_pair_buttons_replace_material_and_shape_together() {
        let controls = Controls::default();
        let display = DisplayState::default();
        let engine = Engine::Katana;
        let params = controls.engines.floats(engine);
        let patch = Patch::new(engine);
        let mut state = State::default();
        let ctx = egui::Context::default();
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        draw(ui, state, &controls, &display, None, engine, patch, &params);
                    });
                },
            )
        };
        let out = frame(&mut state, vec![]);
        assert!(state.model_base.is_some());
        let at = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "PIPES" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap();
        state.values[9] = Some(5.);
        for pressed in [true, false] {
            frame(
                &mut state,
                vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        for (index, value) in [(8, 1.), (9, 0.), (10, 1.), (11, 0.), (12, 1.)] {
            assert_eq!(state.values[index], Some(value));
        }
    }

    #[test]
    fn quadrature_uses_shared_chassis_and_main_panel_audio_switch() {
        let controls = Controls::default();
        let display = DisplayState::default();
        let engine = Engine::Quadrature;
        let params = controls.engines.floats(engine);
        let patch = Patch::new(engine);
        let mut state = State::default();
        let ctx = egui::Context::default();
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        draw(ui, state, &controls, &display, None, engine, patch, &params);
                    });
                },
            )
        };
        let out = frame(&mut state, vec![]);
        assert!(state.model_base.is_some(), "shared Blender panel missing");
        let at = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "AUDIO INPUT" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap();
        for pressed in [true, false] {
            frame(
                &mut state,
                vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(state.values[14], Some(1.));
        let out = frame(&mut state, vec![]);
        assert!(out
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t)if t.galley.text()=="TRACK AUDIO")));
        state.control_page = 2;
        frame(&mut state, vec![]);
        assert_eq!(
            state.control_page, 1,
            "audio switch must not create a third knob page"
        );
    }

    #[test]
    fn snowflake_motor_and_random_voice_switches_are_live_on_main_panel() {
        let controls = Controls::default();
        let display = DisplayState::default();
        let engine = Engine::Snow;
        let params = controls.engines.floats(engine);
        let patch = Patch::new(engine);
        let mut state = State::default();
        let ctx = egui::Context::default();
        let frame = |state: &mut State, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        draw(ui, state, &controls, &display, None, engine, patch, &params);
                    });
                },
            )
        };
        for (label, index) in [
            ("SCAN MOTOR", 7),
            ("FREE-RUN MOTOR", 10),
            ("NEW SNOWFLAKE / VOICE", 9),
        ] {
            let output = frame(&mut state, vec![]);
            let at = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .expect("Snowflake switch visible on main panel");
            for on in [true, false] {
                for pressed in [true, false] {
                    frame(
                        &mut state,
                        vec![
                            egui::Event::PointerMoved(at),
                            egui::Event::PointerButton {
                                pos: at,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                    );
                }
                assert_eq!(state.values[index], Some(if on { 1. } else { 0. }));
            }
        }
    }

    #[test]
    fn learning_presets_and_model_actions_are_on_the_main_panel() {
        let controls = Controls::default();
        let display = DisplayState::default();
        let engine = Engine::Learning;
        let params = controls.engines.floats(engine);
        let mut state = State {
            engine: engine as usize,
            ..Default::default()
        };
        state.values[6] = Some(3.);
        state.values[7] = Some(0.8);
        state.values[12] = Some(-24.);
        state.values[13] = Some(0.);
        state.values[14] = Some(1.);
        state.values[15] = Some(1.);
        state.view.a.resize(18, 0.);
        state.view.a[15] = 0.125;
        let ctx = egui::Context::default();
        let frame = |state: &mut State, events| {
            let mut patch = Patch::new(engine);
            for (index, value) in state.values.iter().enumerate() {
                if let Some(value) = value {
                    patch.values[index] = f64::from(*value);
                }
            }
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        draw(ui, state, &controls, &display, None, engine, patch, &params);
                    });
                },
            )
        };
        let position = |out: egui::FullOutput, label| {
            out.shapes
                .into_iter()
                .find_map(|shape| match shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing control {label}"))
        };
        let click = |state: &mut State, pos: Pos2| {
            for pressed in [true, false] {
                frame(
                    state,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
        };
        position(frame(&mut state, vec![]), "TIMBRE FROZEN");
        let presets_at = position(frame(&mut state, vec![]), "Preset · Newborn — pure sine");
        click(&mut state, presets_at);
        frame(&mut state, vec![]);
        let hologram_at = position(frame(&mut state, vec![]), "Hologram");
        click(&mut state, hologram_at);
        assert_eq!(state.values[3], Some(0.67));
        assert_eq!(state.values[8], Some(1.));
        assert_eq!(state.values[15], Some(0.));
        assert_eq!(state.values[6], Some(3.));
        assert_eq!(state.values[7], Some(0.8));
        assert_eq!(state.values[12], Some(-24.));
        assert_eq!(state.values[13], Some(0.));
        assert_eq!(state.values[14], Some(1.));

        let reset_at = position(frame(&mut state, vec![]), "REBIRTH / SINE");
        click(&mut state, reset_at);
        assert_eq!(state.values[3], Some(0.));
        assert_eq!(state.values[12], Some(-24.));
        let change_at = position(frame(&mut state, vec![]), "NEW TRAJECTORY");
        click(&mut state, change_at);
        assert_eq!(state.values[3], Some(0.55));
        assert!(state.tools_open == false);
    }

    #[test]
    fn all_modeled_engines_keep_every_parameter_accessible() {
        let controls = Controls::default();
        let display = DisplayState::default();
        for index in 1..hyacinth_dsp::engines::ENGINE_COUNT {
            let engine = Engine::from_index(index);
            let specs = SPECS[index];
            let params = controls.engines.floats(engine);
            let patch = controls.engines.patch(engine, Patch::new(engine).seed);
            let mut state = State::default();
            let ctx = egui::Context::default();
            for page in 0..specs.len().div_ceil(7) {
                state.control_page = page;
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            draw(
                                ui, &mut state, &controls, &display, None, engine, patch, &params,
                            )
                        });
                    },
                );
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                        _ => None,
                    })
                    .collect();
                assert!(labels.contains(&engine.name().to_uppercase()));
                for spec in specs
                    .iter()
                    .skip(page * 7)
                    .take(7)
                    .filter(|s| !(engine == Engine::Snow && s.key == "space"))
                {
                    assert!(
                        labels.contains(&spec.label.to_uppercase()),
                        "{} missing {}",
                        engine.name(),
                        spec.label
                    );
                }
            }
        }
    }
    #[test]
    fn modeled_knob_on_later_page_edits_the_correct_parameter() {
        let controls = Controls::default();
        let display = DisplayState::default();
        let engine = Engine::Kick;
        let params = controls.engines.floats(engine);
        let patch = controls.engines.patch(engine, Patch::new(engine).seed);
        let mut state = State::default();
        state.control_page = 2;
        let ctx = egui::Context::default();
        for (time, pos, pressed) in [
            (0., Pos2::new(114., 484.), None),
            (0.02, Pos2::new(114., 484.), Some(true)),
            (0.04, Pos2::new(114., 434.), None),
            (0.06, Pos2::new(114., 434.), Some(false)),
        ] {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        draw(
                            ui, &mut state, &controls, &display, None, engine, patch, &params,
                        )
                    });
                },
            );
        }
        assert!(state.values[14].is_some());
        assert!(state.values[0].is_none());
    }
}
