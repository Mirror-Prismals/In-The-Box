//! Compact engine controls and rotating live fields for the Hyacinth Ultra faceplate.
use super::*;
use crate::{ultra_controls::engine_target, ultra_editor::Destination, ultra_mod_drag::Routing};
use egui_baseview::egui::{Align2, FontId, Rect, RichText};
use hyacinth_dsp::graph;

const PANEL: Color32 = Color32::from_rgb(24, 19, 32);
const EDGE: Color32 = Color32::from_rgb(91, 73, 110);
const TEXT: Color32 = Color32::from_rgb(231, 216, 247);
const DIM: Color32 = Color32::from_rgb(186, 167, 206);

fn patch_for(c: &Controls, engine: Engine) -> Patch {
    let seed = c
        .seeds
        .read()
        .unwrap()
        .get(engine as usize)
        .copied()
        .unwrap_or(Patch::new(engine).seed);
    c.engines.patch(engine, seed)
}

fn pick_engine(
    ui: &mut egui::Ui,
    state: &mut State,
    board: &mut crate::patchboard::State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    engine: Engine,
) {
    let mut next = engine as usize;
    ui.add_enabled_ui(setter.is_some(), |ui| {
        egui::ComboBox::from_id_salt("engine")
            .selected_text(engine.name())
            .width(184.)
            .show_ui(ui, |ui| {
                for i in 0..SPECS.len() {
                    ui.selectable_value(&mut next, i, Engine::from_index(i).name());
                }
            });
    });
    if let Some(setter) = setter.filter(|_| next != engine as usize) {
        release_note(state, d, Some(setter), engine);
        if state.hold {
            engine_action(state, d, Some(setter), engine, Action::Hold(false));
        }
        if let Some(note) = board.take_audition_note() {
            if let Some(bus) = bus(state, d, Some(setter)) {
                let _ = bus.commands.push(worker::Command::TimedBoard(
                    Action::Note(note, false, 0.),
                    0,
                ));
            }
        }
        let _ = c.board.replace(None);
        board.open = false;
        state.plug_origin = None;
        state.values = [None; 24];
        state.seed_engine = usize::MAX;
        state.hold = Engine::from_index(next) == Engine::Chain;
        state.engine = next;
        setter.begin_set_parameter(&c.engine);
        setter.set_parameter(&c.engine, next as i32);
        setter.end_set_parameter(&c.engine);
    }
}

pub(crate) fn pick_voices(
    ui: &mut egui::Ui,
    c: &Controls,
    engine: Engine,
    setter: Option<&ParamSetter>,
) {
    let max = match engine {
        Engine::Percolation => 3,
        Engine::Ubiquitin => 4,
        _ => 16,
    };
    let saved = c.voices.value().min(max);
    let mut voices = saved;
    ui.add_enabled_ui(setter.is_some(), |ui| {
        ui.label("Voices");
        egui::ComboBox::from_id_salt(("hyacinth-voices", &c.voices as *const IntParam as usize))
            .selected_text(if voices == 0 {
                "Native voices".into()
            } else if voices == 1 {
                "1 (Mono)".into()
            } else {
                format!("{voices} voices")
            })
            .width(98.)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut voices, 0, "Native voices");
                for n in 1..=max {
                    let label = if n == 1 { "1 (Mono)".into() } else { format!("{n} voices") };
                    ui.selectable_value(&mut voices, n, label);
                }
            })
            .response
            .on_hover_text("Maximum simultaneous MIDI voices for this oscillator. 1 is monophonic. This setting is stored independently for A, B and C; Rate: Free runs the engine without MIDI voice allocation.");
    });
    if let Some(setter) = setter.filter(|_| voices != saved) {
        setter.begin_set_parameter(&c.voices);
        setter.set_parameter(&c.voices, voices);
        setter.end_set_parameter(&c.voices);
    }
}

pub(crate) fn draw_controls(
    ui: &mut egui::Ui,
    state: &mut State,
    board: &mut crate::patchboard::State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    routing: Option<(&Routing<'_>, usize)>,
) {
    let engine = Engine::from_index(c.engine.value() as usize);
    state.engine = engine as usize;
    let memory = engine == Engine::Memory;
    let patch = patch_for(c, engine);
    let params = if memory {
        c.floats().to_vec()
    } else {
        c.engines.floats(engine)
    };
    let specs = if memory {
        &graph::specs(0)[1..]
    } else {
        SPECS[engine as usize]
    };
    let running = c.running.value();
    let mut board_active = c.board.active(engine);
    ui.horizontal(|ui| {
        pick_engine(ui, state, board, c, d, setter, engine);
    });
    ui.horizontal_wrapped(|ui| {
        pick_voices(ui, c, engine, setter);
        if let Some(setter) = setter {
            if ui
                .selectable_label(running, if running { "Rate: Free" } else { "Rate: MIDI" })
                .clicked()
            {
                setter.begin_set_parameter(&c.running);
                setter.set_parameter(&c.running, !running);
                setter.end_set_parameter(&c.running);
            }
            crate::patchboard::header_button(ui, board, state, c, Some(setter), None);
            board_active = c.board.active(engine);
        } else {
            ui.add_enabled(
                false,
                egui::Button::new(if running { "Rate: Free" } else { "Rate: MIDI" }),
            );
        }
        if !memory && !board_active && ui.button("Engine tools").clicked() {
            state.tools_open = !state.tools_open;
        }
    });

    if board_active {
        ui.small("Use the active patchboard’s controls to edit this sound.");
        let mut open = true;
        if board.open {
            egui::Window::new("Engine patchboard")
                .id(ui.id().with("ultra-patchboard"))
                .open(&mut open)
                .default_size(Vec2::new(1020., 700.))
                .show(ui.ctx(), |ui| {
                    crate::patchboard::show(ui, board, state, c, d, setter);
                });
        }
        if !open {
            board.open = false;
        }
        return;
    }

    ui.horizontal_wrapped(|ui| {
        if memory {
            let mut sustain = c.sustain.value();
            if ui
                .add_enabled(
                    setter.is_some(),
                    egui::Checkbox::new(&mut sustain, "Sustain motor"),
                )
                .changed()
            {
                if let Some(setter) = setter {
                    setter.begin_set_parameter(&c.sustain);
                    setter.set_parameter(&c.sustain, sustain);
                    setter.end_set_parameter(&c.sustain);
                }
            }
            if ui
                .add_enabled(setter.is_some(), egui::Button::new("Reset material"))
                .clicked()
            {
                d.actions
                    .fetch_or(128, std::sync::atomic::Ordering::Release);
            }
        } else {
            ui.add_enabled_ui(setter.is_some(), |ui| {
                engine_actions(ui, state, c, d, setter, engine, patch, &params);
            });
        }
    });
    ui.add_enabled_ui(setter.is_some(), |ui| {
        if !memory {
            factory_presets(ui, state, c, d, setter, engine, patch, &params, 250.);
        }
    });
    if running
        && matches!(
            engine,
            Engine::Chain
                | Engine::Snow
                | Engine::Omni
                | Engine::Piano
                | Engine::Contact
                | Engine::Ubiquitin
        )
    {
        let mut note = c.free_note.value();
        if ui
            .add_enabled(
                setter.is_some(),
                egui::Slider::new(&mut note, 12..=108).text("Free note"),
            )
            .changed()
        {
            if let Some(setter) = setter {
                setter.begin_set_parameter(&c.free_note);
                setter.set_parameter(&c.free_note, note);
                setter.end_set_parameter(&c.free_note);
            }
        }
    }

    ui.add_space(10.);
    let cols = match params.len() {
        0..=9 => 3,
        10..=16 => 4,
        _ => 5,
    };
    let rows = params.len().div_ceil(cols);
    let row_gap = 3.;
    let width = ui.available_width() / cols as f32;
    let label_height = 28.;
    let available_per_row =
        (ui.available_height() - row_gap * rows.saturating_sub(1) as f32) / rows as f32;
    let knob_size = (width - 10.)
        .min(116.)
        .min(available_per_row - label_height);
    let height = knob_size + label_height;
    let texture = crate::ui::ultra_ceramic_knob(ui.ctx());
    ui.push_id(("engine-knobs", engine as usize), |ui| {
        ui.spacing_mut().item_spacing.y = row_gap;
        for start in (0..params.len()).step_by(cols) {
            let (row, _) =
                ui.allocate_exact_size(Vec2::new(cols as f32 * width, height), Sense::hover());
            for i in start..(start + cols).min(params.len()) {
                let x = row.left() + ((i - start) as f32 + 0.5) * width;
                let center = Pos2::new(x, row.top() + knob_size * 0.5);
                let response = draw_knob(
                    ui, state, d, setter, engine, &texture, params[i], &specs[i], i, center, width,
                    knob_size,
                );
                if let Some((routing, lane)) = routing {
                    // The Memory graph starts with its separate sustain switch.
                    let parameter = i + usize::from(memory);
                    if let Some(target) = engine_target(lane, engine, parameter) {
                        routing.knob_destination(ui, &response, Destination::Engine(target));
                    }
                }
            }
        }
    });
    if state.tools_open {
        let mut open = true;
        egui::Window::new(format!("{} — engine tools", engine.name()))
            .id(ui.id().with("ultra-engine-tools"))
            .open(&mut open)
            .default_size(Vec2::new(920., 640.))
            .vscroll(true)
            .show(ui.ctx(), |ui| {
                panel_content(ui, state, c, d, setter, engine, patch, &params)
            });
        state.tools_open = open;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_knob(
    ui: &mut egui::Ui,
    state: &mut State,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    engine: Engine,
    texture: &egui::TextureHandle,
    param: &FloatParam,
    spec: &hyacinth_dsp::engines::Spec,
    i: usize,
    center: Pos2,
    cell_width: f32,
    size: f32,
) -> egui::Response {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let response = ui.interact(
        rect,
        ui.id().with((engine as usize, i, "knob")),
        if setter.is_some() {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let base = param.unmodulated_normalized_value();
    let scale = size / 104.;
    let (base, changed) = crate::knob_interaction::update(
        ui,
        &response,
        param,
        &mut state.knob_drag[i],
        base,
        scale,
        setter,
    );
    let live =
        crate::ui::modulation_value(d, engine, i + usize::from(engine == Engine::Memory), param);
    let p = ui.painter();
    p.image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
        Color32::WHITE,
    );
    let normalized =
        crate::ui::draw_knob_pointer(p, center, scale, base, live, response.dragged() || changed);
    let describe = |n| {
        if engine == Engine::Memory {
            crate::ui::memory_knob_value(i, param.preview_plain(n))
        } else if spec.choices.is_empty() {
            param.normalized_value_to_string(n, true)
        } else {
            let index = (param.preview_plain(n) - spec.lo as f32).round().max(0.) as usize;
            spec.choices.get(index).copied().unwrap_or("—").to_owned()
        }
    };
    centered_label(
        p,
        Pos2::new(center.x, rect.bottom() + 4.),
        spec.label,
        cell_width,
        TEXT,
    );
    centered_label(
        p,
        Pos2::new(center.x, rect.bottom() + 17.),
        &describe(normalized),
        cell_width,
        if live.is_some() {
            Color32::from_rgb(156, 224, 208)
        } else {
            DIM
        },
    );
    response.on_hover_text(format!(
        "{}\nValue: {} · Base: {}\nDrag to adjust. Shift: fine control. Double-click: default.",
        spec.label,
        describe(normalized),
        describe(base)
    ))
}

fn centered_label(p: &egui::Painter, at: Pos2, label: &str, width: f32, color: Color32) {
    let font = FontId::proportional(11.5);
    let galley = p.layout_no_wrap(label.to_owned(), font.clone(), color);
    let size = font.size * ((width - 6.) / galley.size().x.max(1.)).clamp(0.65, 1.);
    p.text(
        at,
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(size),
        color,
    );
}

pub(crate) fn draw_visual(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    snapshot: hyacinth_dsp::Snapshot,
) {
    let engine = Engine::from_index(c.engine.value() as usize);
    if state.view_engine != engine as usize && state.view_engine != usize::MAX {
        let previous = Engine::from_index(state.view_engine);
        release_note(state, d, setter, previous);
        if state.hold {
            engine_action(state, d, setter, previous, Action::Hold(false));
        }
        state.hold = engine == Engine::Chain;
    }
    let patch = patch_for(c, engine);
    let bus = d.bus.try_read().ok().and_then(|bus| bus.clone());
    update_view(state, engine, patch, bus);
    ui.label(RichText::new(engine.name()).size(16.).color(TEXT).strong());
    ui.add_space(4.);

    let keys = !c.board.active(engine)
        && (matches!(engine, Engine::Snow | Engine::Chain)
            || engine as usize >= Engine::Omni as usize);
    let footer = if keys { 117. } else { 59. };
    let height = (ui.available_height() - footer).max(1.);
    let (frame, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let painter = ui.painter().with_clip_rect(frame);
    painter.rect_filled(frame, 7., PANEL);
    painter.rect_stroke(
        frame.shrink(1.),
        7.,
        Stroke::new(1., EDGE),
        egui::StrokeKind::Inside,
    );
    let visual = frame.shrink(12.);
    if engine == Engine::Memory {
        let at = |x: f32, y: f32| {
            visual.min
                + Vec2::new(
                    (x - 56.) * visual.width() / 988.,
                    (y - 172.) * visual.height() / 234.,
                )
        };
        crate::ui::draw_memory_field(&painter, &at, (visual.width() / 988.).max(0.82), snapshot);
        painter.text(
            Pos2::new(frame.center().x, frame.top() + 20.),
            Align2::CENTER_CENTER,
            "Six masses / seven yielding links",
            FontId::proportional(12.),
            DIM,
        );
    } else if engine_visuals::primary_2d(engine) {
        engine_visuals::draw_primary(&painter, visual, engine, &state.view);
    } else {
        engine_scene::draw(&painter, visual, engine, &state.view);
        if state.view.scope.len() > 1 {
            let scope = &state.view.scope;
            let points = scope
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    Pos2::new(
                        visual.left() + index as f32 * visual.width() / (scope.len() - 1) as f32,
                        visual.bottom() - 11. - value.clamp(-1., 1.) * 9.,
                    )
                })
                .collect();
            painter.add(egui::Shape::line(
                points,
                Stroke::new(1., Color32::from_rgb(143, 204, 197)),
            ));
        }
    }
    ui.add_space(7.);
    if engine == Engine::Memory {
        let hardened = snapshot.hard.iter().sum::<f64>() / 7.;
        ui.horizontal(|ui| {
            ui.colored_label(DIM, format!("Retained hardening {:.0}%", hardened * 100.));
            ui.colored_label(DIM, format!("Model energy {:.3}", snapshot.energy));
        });
        if snapshot.fault {
            ui.colored_label(Color32::LIGHT_RED, "Safety stop. Reset material to resume.");
        }
    } else if state.view.fault {
        ui.colored_label(Color32::LIGHT_RED, "Model stopped. Reset to resume.");
    } else if !state.view.info.is_empty() {
        ui.add(egui::Label::new(RichText::new(&state.view.info).color(DIM)).truncate())
            .on_hover_text(&state.view.info);
    }
    if keys {
        ui.add_space(4.);
        let params = c.engines.floats(engine);
        keyboard(ui, state, c, d, setter, engine, &params, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestHost;
    impl GuiContext for TestHost {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }

        fn request_resize(&self) -> bool {
            true
        }

        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, _: f32) {}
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
    fn every_engine_shows_all_knob_labels_on_one_faceplate() {
        let ctx = egui::Context::default();
        let host = TestHost;
        let setter = ParamSetter::new(&host);
        let controls = Controls::default();
        let display = DisplayState::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400., 597.));
        let mut board = crate::patchboard::State::default();
        let mut state = State::default();
        for (index, engine_specs) in SPECS.iter().enumerate() {
            let engine = Engine::from_index(index);
            unsafe {
                controls
                    .engine
                    .as_ptr()
                    .set_normalized_value(controls.engine.preview_normalized(index as i32));
                controls.running.as_ptr().set_normalized_value(1.);
            }
            let report = ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            draw_controls(
                                ui,
                                &mut state,
                                &mut board,
                                &controls,
                                &display,
                                Some(&setter),
                                None,
                            );
                        });
                },
            );
            let specs = if engine == Engine::Memory {
                &graph::specs(0)[1..]
            } else {
                engine_specs
            };
            for spec in specs {
                assert!(
                    report.shapes.iter().any(|shape| {
                        let egui::Shape::Text(text) = &shape.shape else {
                            return false;
                        };
                        text.galley.text() == spec.label
                            && rect
                                .expand(1.)
                                .contains_rect(Rect::from_min_size(text.pos, text.galley.size()))
                    }),
                    "{}: {} is missing or clipped",
                    engine.name(),
                    spec.label
                );
            }
        }
    }
}
