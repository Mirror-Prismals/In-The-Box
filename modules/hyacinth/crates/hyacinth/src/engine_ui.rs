#[path = "engine_scene.rs"]
mod engine_scene;
#[path = "engine_visuals.rs"]
pub(crate) mod engine_visuals;
#[path = "modeled_ui.rs"]
mod modeled;
#[path = "engine_faces.rs"]
pub(crate) mod faces;
#[cfg(feature = "embedded")]
#[path = "ultra_engine_workspace.rs"]
pub(crate) mod workspace;
use crate::{worker, Controls, DisplayState};
use egui_baseview::egui::{self, Color32, Pos2, Sense, Stroke, Vec2};
use hyacinth_dsp::engines::{Action, Engine, Patch, View, SPECS};
use nih_plug::prelude::*;
use std::sync::Arc;
pub struct State {
    pub(crate) activity: crate::knob_activity::Activity,
    pub engine: usize,
    panels: Vec<Option<egui::TextureHandle>>,
    model_base: Option<egui::TextureHandle>,
    face_art: faces::Art,
    control_page: usize,
    knob_drag: [crate::knob_interaction::KnobState;24],
    tools_open: bool,
    soda_pad_gate: Option<f32>,
    glasswork_pad_gate: Option<f32>,
    elasticized_pad_gate: Option<f32>,
    pub values: [Option<f32>; 24],
    pub seed_text: String,
    pub rate_text: String,
    pub seed_engine: usize,
    pub hold: bool,
    pub octave: u8,
    pub note: Option<u8>,
    note_engine: Option<Engine>,
    pub view_engine: usize,
    pub plug_origin: Option<[f32; 2]>,
    pub running: bool,
    pub preview: Option<worker::Worker>,
    pub view: View,
}
impl Default for State {
    fn default() -> Self {
        Self {
            activity: Default::default(),
            engine: 0,
            panels: (0..16).map(|_|None).collect(),
            model_base: None,
            face_art: faces::Art::default(),
            control_page: 0,
            knob_drag: [crate::knob_interaction::KnobState::default();24],
            tools_open: false,
            soda_pad_gate: None,
            glasswork_pad_gate: None,
            elasticized_pad_gate: None,
            values: [None; 24],
            seed_text: String::new(),
            rate_text: String::new(),
            seed_engine: usize::MAX,
            hold: false,
            octave: 3,
            note: None,
            note_engine: None,
            view_engine: usize::MAX,
            plug_origin: None,
            running: false,
            preview: None,
            view: View::default(),
        }
    }
}
fn set(param: &FloatParam, v: f32, setter: Option<&ParamSetter>) {
    if let Some(s) = setter {
        s.begin_set_parameter(param);
        s.set_parameter(param, v);
        s.end_set_parameter(param);
    }
}
fn bus(state: &State, d: &DisplayState, setter: Option<&ParamSetter>) -> Option<Arc<worker::Bus>> {
    if setter.is_some() {
        d.bus.read().ok()?.clone()
    } else {
        state.preview.as_ref().map(|w| w.bus.clone())
    }
}
fn action(
    state: &mut State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    a: Action,
) {
    engine_action(state, d, setter, selected(state, c, setter), a);
}

fn engine_action(
    state: &State,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    engine: Engine,
    a: Action,
) {
    if matches!(a,Action::Trigger(_)|Action::Quiet){return;}
    if setter.is_some(){let _=d.engine_actions.push((engine,a));}
    else if let Some(b)=bus(state,d,setter){b.action(a);}
}

pub(crate) fn release_note(
    state: &mut State,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    current: Engine,
) {
    if let Some((engine, note)) = state.take_audition_note(current) {
        engine_action(state, d, setter, engine, Action::Note(note, false, 0.));
    }
}

impl State {
    pub(crate) fn take_audition_note(&mut self, current: Engine) -> Option<(Engine, u8)> {
        let engine = self.note_engine.take().unwrap_or(current);
        self.note.take().map(|note| (engine, note))
    }
}

pub fn selected(s: &State, c: &Controls, setter: Option<&ParamSetter>) -> Engine {
    Engine::from_index(if setter.is_some() {
        c.engine.value() as usize
    } else {
        s.engine
    })
}
pub fn header(
    ui: &mut egui::Ui,
    state: &mut State,
    board: &mut crate::patchboard::State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    preview_material: Option<hyacinth_dsp::Params>,
) {
    egui::TopBottomPanel::top("engine selector").exact_height(42.).show_inside(ui, |ui| {
        ui.add_space(5.);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("HYACINTH").strong().size(18.));
            ui.separator();
            let old = selected(state, c, setter) as usize;
            let mut index = old;
            egui::ComboBox::from_id_salt("engine")
                .selected_text(Engine::from_index(index).name())
                .width(240.)
                .show_ui(ui, |ui| {
                    for i in 0..SPECS.len() {
                        ui.selectable_value(&mut index, i, Engine::from_index(i).name());
                    }
                });
            if old != index {
                let _ = c.board.replace(None);
                board.open = false;
                release_note(state, d, setter, Engine::from_index(old));
                if state.hold {
                    action(state, c, d, setter, Action::Hold(false));
                }
                state.plug_origin = None;
                state.values = [None; 24];
                state.engine = index;
                state.seed_engine = usize::MAX;
                state.note = None;
                state.hold = index == 2;
                if let Some(s) = setter {
                    s.begin_set_parameter(&c.engine);
                    s.set_parameter(&c.engine, index as i32);
                    s.end_set_parameter(&c.engine);
                }
            }
            ui.separator();
            let max_voices=match selected(state,c,setter){Engine::Percolation=>3,Engine::Ubiquitin=>4,_=>16};
            let mut voices=c.voices.value().min(max_voices);
            let previous_voices=voices;
            egui::ComboBox::from_id_salt("hyacinth-voices")
                .selected_text(if voices==0 { "VOICES: NATIVE".into() } else {format!("VOICES: {voices}")})
                .width(125.)
                .show_ui(ui,|ui| {
                    ui.selectable_value(&mut voices,0,"Native (legacy)");
                    for count in 1..=max_voices {ui.selectable_value(&mut voices,count,format!("{count} voices"));}
                });
            if voices!=previous_voices{if let Some(setter)=setter{setter.begin_set_parameter(&c.voices);setter.set_parameter(&c.voices,voices);setter.end_set_parameter(&c.voices);}}
                        crate::patchboard::header_button(ui, board, state, c, setter, preview_material);
        });
        ui.add_space(5.);
    });
}
pub fn panel(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
) {
    let e = selected(state, c, setter);
    let specs = SPECS[e as usize];
    let params = c.engines.floats(e);
    let mut patch = c.engines.patch(
        e,
        c.seeds
            .read()
            .unwrap()
            .get(e as usize)
            .copied()
            .unwrap_or(Patch::new(e).seed),
    );
    if setter.is_none() {
        for i in 0..specs.len() {
            if let Some(v) = state.values[i] {
                patch.values[i] = v as f64;
            }
        }
        if state.preview.is_none() {
            state.preview = Some(worker::Worker::with_board(48000., c.board.clone()));
        }
        if let Some(w) = &state.preview {
            let settings = worker::Settings {
                    rate_lock: c.rate_lock.value(),
                voices: c.voices.value() as usize,
                voice_amp: None,
                free_note: Some(c.free_note.value() as u8),
                engine: e,
                patch,
                running: state.running,
                material: c.dsp(),
                epoch: 0,
                rhythm: *c.rhythm.read().unwrap(),
            };
            let _ = w.bus.commands.push(worker::Command::Configure(settings));
            while w.bus.audio.pop().is_some() {}
        }
    }
    let bus = bus(state, d, setter);
    update_view(state, e, patch, bus);
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::from_rgb(18,19,18))).show_inside(ui, |ui| {
        modeled::draw(ui, state, c, d, setter, e, patch, &params)
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

fn update_view(state: &mut State, e: Engine, patch: Patch, bus: Option<Arc<worker::Bus>>) {
    if state.view_engine != e as usize {
        state.view = View::default();
        state.control_page = 0;
        state.knob_drag = [crate::knob_interaction::KnobState::default(); 24];
        for texture in &mut state.panels { *texture = None; }
        state.view_engine = e as usize;
    }
    if let Some(b) = bus {
        if let Ok(v) = b.view.try_lock() {
            if v.0 == e {
                state.view = v.1.clone();
            }
        }
    }
    if e==Engine::Ubiquitin && state.view.a.is_empty(){state.view=hyacinth_dsp::engines::ubiquitin_preview(patch);}
    if e==Engine::Percolation && state.view.a.is_empty() {state.view=hyacinth_dsp::engines::percolation_preview(patch);}
}

fn engine_actions(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    e: Engine,
    patch: Patch,
    params: &[&FloatParam],
) {
    let reset_label = match e {
        Engine::Learning => "Rebirth / sine",
        Engine::Loom => "Reset thread",
        Engine::Garden | Engine::Prism => "Clear memory",
        Engine::Piano | Engine::Omni | Engine::Contact => "Panic",
        _ => "Reset",
    };

    if ui.button(reset_label).clicked() {
        if e == Engine::Learning {
            learning_rebirth(state, params, setter);
        }

        if e == Engine::Contact {
            change(state, params, 12, 0., setter);
        }

        action(state, c, d, setter, Action::Reset);
    }

    for (label, command) in controls_for(e) {
        if matches!(command,Action::Trigger(_)|Action::Quiet){continue;}
        if ui.button(*label).clicked() {
            if matches!(command, Action::NewSeed) && e == Engine::Learning {
                learning_mutate_targets(state, params, patch, setter);
            }

            if matches!(command, Action::Measure(0)) && e == Engine::Loom {
                change(state, params, 17, 1., setter);
            }

            action(state, c, d, setter, *command);
        }
    }
    if e==Engine::Chain && ui.button("Measure Q1").clicked(){action(state,c,d,setter,Action::Measure(0));}
    if e==Engine::Tube && ui.button("Cold reset").clicked(){action(state,c,d,setter,Action::Cold);}
    if e==Engine::Soliton && ui.button("Reverse").clicked(){action(state,c,d,setter,Action::Reverse);}
}

fn factory_presets(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    e: Engine,
    patch: Patch,
    params: &[&FloatParam],
    width: f32,
) {
    let specs = SPECS[e as usize];
    if e == Engine::Learning {
        learning_presets(ui, state, params, patch, setter, width);
    } else {
        let presets = crate::factory::presets(e);
        if !presets.is_empty() {
            egui::ComboBox::from_id_salt("factory presets")
                .selected_text("Factory starting setups")
                .show_ui(ui, |ui| {
                    for (name, overrides) in presets {
                        if ui.selectable_label(false, name).clicked() {
                            if (e as usize) < Engine::Omni as usize {
                                for (i, spec) in specs.iter().enumerate() {
                                    change(state, params, i, spec.default as f32, setter);
                                }
                            }

                            for (i, v) in overrides {
                                change(state, params, i, v as f32, setter);
                            }

                            match e {
                                Engine::Ember => action(state, c, d, setter, Action::NewSeed),
                                Engine::Garden | Engine::Prism | Engine::Loom => {
                                    action(state, c, d, setter, Action::Trigger(1.))
                                }
                                _ if (e as usize) < Engine::Omni as usize => {
                                    action(state, c, d, setter, Action::Reset)
                                }
                                _ => {}
                            }
                            if setter.is_some() {
                                mirror_rack_modulation::ui::module_replaced(ui.ctx());
                            }
                        }
                    }
                });
        }
    }
}

fn panel_content(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    e: Engine,
    patch: Patch,
    params: &[&FloatParam],
) {
    let specs = SPECS[e as usize];

    ui.horizontal(|ui| {
        ui.heading(e.name());
        ui.separator();
        let mut running = if setter.is_some() {
            c.running.value()
        } else {
            state.running
        };
        if ui.button(if running { "RATE: FREE" } else { "RATE: MIDI" }).clicked() {
            running = !running;
            if let Some(s) = setter {
                s.begin_set_parameter(&c.running);
                s.set_parameter(&c.running, running);
                s.end_set_parameter(&c.running);
            } else {
                state.running = running;
            }
        }
        if running && matches!(e,Engine::Chain|Engine::Snow|Engine::Omni|Engine::Piano|Engine::Contact|Engine::Ubiquitin){
            let mut note=c.free_note.value();
            if ui.add(egui::Slider::new(&mut note,12..=108).text("Free note")).changed(){if let Some(setter)=setter{setter.begin_set_parameter(&c.free_note);setter.set_parameter(&c.free_note,note);setter.end_set_parameter(&c.free_note);}}
        }
        engine_actions(ui, state, c, d, setter, e, patch, params);
    });

    if e==Engine::Percolation {
        ui.horizontal(|ui| {
            ui.label("Exact circuit rate at C3 (Hz)");
            if state.rate_text.is_empty() {state.rate_text=format!("{:.8}",params[0].value());}
            let edit=ui.add(egui::TextEdit::singleline(&mut state.rate_text).desired_width(135.));
            if ui.button("Set rate").clicked() || (edit.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter))) {
                if let Ok(value)=state.rate_text.trim().replace(',',".").parse::<f32>() {if value.is_finite() {change(state,params,0,value.clamp(0.25,2000.),setter);}}
            }
            for rate in [2.,32.,128.,512.] {if ui.button(format!("{rate} Hz")).clicked(){change(state,params,0,rate,setter);state.rate_text=format!("{rate}");}}
        });
    }

    factory_presets(ui, state, c, d, setter, e, patch, params, 180.);

    ui.label(&state.view.info);
    if state.view.fault {
        ui.colored_label(Color32::LIGHT_RED, "Model stopped. Reset to resume.");
    }

    draw_field(ui, state, c, d, setter, e, params);

    if matches!(e, Engine::Snow | Engine::Chain) || e as usize >= Engine::Omni as usize {
        keyboard(ui, state, c, d, setter, e, params, false);
    }

    if e == Engine::Kick {
        ui.horizontal(|ui| {
            ui.label("Rhythm");
            for i in 0..16 {
                let v = state.view.b.get(i).copied().unwrap_or(0.);
                if ui
                    .add(
                        egui::Button::new(format!("{}{}", i + 1, if v == 2. { "!" } else { "" }))
                            .selected(v > 0.),
                    )
                    .clicked()
                {
                    {
                        let mut p = c.rhythm.write().unwrap();
                        p[i] = (p[i] + 1) % 3;
                    }
                }
            }
        });
    }

    if matches!(e, Engine::Snow | Engine::Chain | Engine::Airtrace | Engine::Percolation) {
        if state.seed_engine != e as usize {
            state.seed_text = if e == Engine::Snow {
                patch.seed.iter().map(|w| format!("{:08x}", w)).collect()
            } else {
                format!("{:08x}", patch.seed[0])
            };
            state.seed_engine = e as usize;
        }
        ui.horizontal(|ui| {
            ui.label(if e==Engine::Percolation {"Forest seed (hex)"} else {"Shape / chain seed"});
            ui.add(egui::TextEdit::singleline(&mut state.seed_text).desired_width(280.));
            if ui.button("Load seed").clicked() {
                let text = state.seed_text.trim();
                let parsed = if e == Engine::Snow && text.len() == 32 && text.is_ascii() {
                    let words = (0..4)
                        .map(|i| u32::from_str_radix(&text[i * 8..i * 8 + 8], 16))
                        .collect::<Result<Vec<_>, _>>();
                    words.ok().map(|w| [w[0], w[1], w[2], w[3]])
                } else {
                    u32::from_str_radix(text, 16)
                        .ok()
                        .map(|x| [x, patch.seed[1], patch.seed[2], patch.seed[3]])
                };
                if let Some(seed) = parsed {
                    save_seed(c, e, seed);
                }
            }
            if ui.button("New").clicked() {
                let time = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let mut seed = patch.seed;
                for (i, s) in seed.iter_mut().enumerate() {
                    *s = (time.rotate_left((i * 23) as u32) as u32) ^ s.wrapping_mul(1664525);
                }
                save_seed(c, e, seed);
                state.seed_engine = usize::MAX;
            }
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(state.seed_text.clone());
            }
        });
    }

    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("engine controls")
        .show(ui, |ui| {
            egui::Grid::new("parameter grid")
                .num_columns(4)
                .spacing([16., 10.])
                .show(ui, |ui| {
                    for (i, spec) in specs.iter().enumerate() {
                        if e==Engine::Snow&&i==5 {continue;}
                        ui.label(spec.label);
                        let mut v = patch.values[i] as f32;
                        let response = if !spec.choices.is_empty() {
                            let mut n = (v - spec.lo as f32).round() as usize;
                            egui::ComboBox::from_id_salt((e as usize, i))
                                .selected_text(spec.choices.get(n).copied().unwrap_or("?"))
                                .show_ui(ui, |ui| {
                                    for (j, name) in spec.choices.iter().enumerate() {
                                        ui.selectable_value(&mut n, j, *name);
                                    }
                                });
                            let old = v;
                            v = n as f32 + spec.lo as f32;
                            if old != v {
                                set(params[i], v, setter);
                                state.values[i] = Some(v);
                            }
                            None
                        } else {
                            Some(
                                ui.add(
                                    egui::Slider::new(&mut v, spec.lo as f32..=spec.hi as f32)
                                        .logarithmic(spec.log)
                                        .max_decimals(3),
                                ),
                            )
                        };
                        if let Some(r) = response {
                            if r.changed() {
                                set(params[i], v, setter);
                                state.values[i] = Some(v);
                            }
                        }
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
        });

    ui.separator();
    ui.small(match e{
Engine::Kick=>"Original 2× modal hit renderer · changing a sound builds the next strike",Engine::Chain=>"Six simulated qudits · interference / populations / correlations",Engine::Airtrace=>"Locally simulated transmissions · scan memory feeds three original readouts",Engine::Egress=>"Crowd contour becomes one oscillator cycle · pitch and motion remain independent",Engine::Snow=>"Sixfold geometry · density, outline or derivative projection · MIDI or keyboard",Engine::Tube=>"Six acoustic modes · stored heat and delayed feedback · power off retains thermal memory",Engine::Excitable=>"32-site Barkley-type field · recovery and pulse annihilation are part of the sound",Engine::Soliton=>"24-site Toda lattice · injected pulses evolve without a sustaining oscillator",_=>""}
);
}
fn draw_field(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    e: Engine,
    params: &[&FloatParam],
) {
    let (w, h) = (ui.available_width(), 220.);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 10., Color32::from_rgb(25, 30, 42));
    let mint = Color32::from_rgb(164, 224, 207);
    let gold = Color32::from_rgb(248, 204, 143);
    let center = rect.center();
    let r = h * 0.34;
    if e as usize >= Engine::Omni as usize {
        let running = if setter.is_some() {
            c.running.value()
        } else {
            state.running
        };
        engine_visuals::draw(&p, rect, e, &state.view, running);
        if e == Engine::Ember && response.clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                let col = ((at.x - rect.left()) / w * 8.).floor().clamp(0., 7.) as usize;
                let row = ((at.y - rect.top()) / h * 4.).floor().clamp(0., 3.) as usize;
                action(state, c, d, setter, Action::Trigger((row * 8 + col) as f64));
            }
        }
        if e == Engine::Contact {
            if response.drag_started() {
                state.plug_origin = Some(std::array::from_fn(|i| {
                    if setter.is_some() {
                        params[i].value()
                    } else {
                        state.values[i].unwrap_or(params[i].value())
                    }
                }));
            }
            if response.dragged() {
                if let (Some(old), Some(at), Some(start)) = (
                    state.plug_origin,
                    response.interact_pointer_pos(),
                    ui.input(|i| i.pointer.press_origin()),
                ) {
                    let d = at - start;
                    change(
                        state,
                        params,
                        0,
                        (old[0] + d.x / (w * 0.48)).clamp(0., 1.),
                        setter,
                    );
                    change(
                        state,
                        params,
                        1,
                        (old[1] - d.y / 160.).clamp(0., 1.),
                        setter,
                    );
                }
            }
            if response.drag_stopped() {
                state.plug_origin = None;
            }
        }
        return;
    }
    if matches!(e, Engine::Excitable | Engine::Soliton | Engine::Chain) {
        let n = if e == Engine::Chain {
            6
        } else {
            state.view.a.len().max(1)
        };
        let points: Vec<_> = (0..n)
            .map(|i| {
                let angle =
                    std::f32::consts::TAU * i as f32 / n as f32 - std::f32::consts::FRAC_PI_2;
                let amp = if e == Engine::Soliton {
                    1. + state.view.a.get(i).copied().unwrap_or(0.).clamp(-0.9, 1.25) as f32 * 0.52
                } else {
                    1.
                };
                center + Vec2::angled(angle) * r * amp
            })
            .collect();
        p.circle_stroke(center, r, Stroke::new(1., mint.gamma_multiply(0.3)));
        if e == Engine::Chain {
            for l in &state.view.lines {
                let (Some(&a), Some(&b)) = (points.get(l[0] as usize), points.get(l[1] as usize))
                else {
                    continue;
                };
                p.line_segment([a, b], Stroke::new(1. + l[2] as f32 * 5., gold));
            }
        } else if e == Engine::Soliton {
            let mut closed = points.clone();
            closed.push(points[0]);
            p.add(egui::Shape::line(closed, Stroke::new(2., mint)));
        }
        for (i, at) in points.iter().enumerate() {
            let u = state.view.a.get(i).copied().unwrap_or(0.);
            p.circle_filled(
                *at,
                if e == Engine::Chain { 14. } else { 4. },
                if u > 0.5 { gold } else { mint },
            );
        }
        if response.clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                let a = ((at.y - center.y).atan2(at.x - center.x) + std::f32::consts::FRAC_PI_2)
                    .rem_euclid(std::f32::consts::TAU);
                let site = (a / std::f32::consts::TAU * n as f32).round() as usize % n;
                action(
                    state,
                    c,
                    d,
                    setter,
                    if e == Engine::Chain {
                        Action::Measure(site)
                    } else {
                        Action::Trigger(site as f64)
                    },
                );
            }
        }
    } else if e == Engine::Snow {
        for s in &state.view.lines {
            p.line_segment(
                [
                    center + Vec2::new(s[0] as f32, s[1] as f32) * r,
                    center + Vec2::new(s[2] as f32, s[3] as f32) * r,
                ],
                Stroke::new(1.1, mint),
            );
        }
        if state.view.a.len() > 1 {
            let a = &state.view.a;
            let points = (0..a.len())
                .map(|i| {
                    Pos2::new(
                        rect.left() + i as f32 * w / (a.len() - 1) as f32,
                        rect.bottom() - 35. - a[i] as f32 * 18.,
                    )
                })
                .collect();
            p.add(egui::Shape::line(points, Stroke::new(1., gold)));
        }
    } else if e == Engine::Egress {
        for s in &state.view.lines {
            let center=rect.min+Vec2::new(s[0] as f32*w,s[1] as f32*h);
            if s[2]==0. {p.circle_filled(center,3.,gold);}else{
                let angle=s[3] as f32;let strain=s[2] as f32;
                let points=(0..24).map(|i|{let a=std::f32::consts::TAU*i as f32/24.;let x=3.*(1.-strain)*a.cos();let y=3.*(1.-0.35*strain)*a.sin();center+Vec2::new(x*angle.cos()-y*angle.sin(),x*angle.sin()+y*angle.cos())}).collect();
                p.add(egui::Shape::convex_polygon(points,gold,Stroke::NONE));
            }
        }
        if response.dragged() || response.clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                let x = ((at.x - rect.left()) / w).clamp(0., 1.);
                let y = ((at.y - rect.top()) / h).clamp(0., 1.);
                set(params[2], x, setter);
                set(params[3], y, setter);
                state.values[2] = Some(x);
                state.values[3] = Some(y);
            }
        }
    } else {
        let a = &state.view.a;
        if a.len() > 1 {
            let points = (0..a.len())
                .map(|i| {
                    Pos2::new(
                        rect.left() + i as f32 * w / (a.len() - 1) as f32,
                        center.y - a[i].clamp(-1., 1.) as f32 * h * 0.38,
                    )
                })
                .collect();
            p.add(egui::Shape::line(points, Stroke::new(1.5, mint)));
        }
        if e == Engine::Airtrace && (response.dragged() || response.clicked()) {
            if let Some(at) = response.interact_pointer_pos() {
                let x = ((at.x - rect.left()) / w).clamp(0., 1.);
                let y = (1. - (at.y - rect.top()) / h).clamp(0., 1.);
                set(params[0], x, setter);
                set(params[1], y, setter);
                state.values[0] = Some(x);
                state.values[1] = Some(y);
            }
        }
    }
    let scope = &state.view.scope;
    if scope.len() > 1 {
        p.add(egui::Shape::line(
            scope
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    Pos2::new(
                        rect.left() + w * i as f32 / (scope.len() - 1) as f32,
                        rect.bottom() - 12. - *v * 22.,
                    )
                })
                .collect(),
            Stroke::new(1., gold.gamma_multiply(0.65)),
        ));
    }
    let _ = c;
}

fn save_seed(c: &Controls, e: Engine, seed: [u32; 4]) {
    let mut seeds = c.seeds.write().unwrap();
    while seeds.len() < SPECS.len() {
        let i = seeds.len();
        seeds.push(Patch::new(Engine::from_index(i)).seed);
    }
    seeds[e as usize] = seed;
}
fn change(
    state: &mut State,
    params: &[&FloatParam],
    i: usize,
    v: f32,
    setter: Option<&ParamSetter>,
) {
    set(params[i], v, setter);
    state.values[i] = Some(v);
}

fn learning_rebirth(state: &mut State, params: &[&FloatParam], setter: Option<&ParamSetter>) {
    for (index, spec) in SPECS[Engine::Learning as usize].iter().enumerate() {
        if index != 12 {
            change(state, params, index, spec.default as f32, setter);
        }
    }
}

fn learning_mutate_targets(
    state: &mut State,
    params: &[&FloatParam],
    patch: Patch,
    setter: Option<&ParamSetter>,
) {
    change(state, params, 15, 0., setter);
    if patch.values[3] < 0.12 {
        change(state, params, 3, 0.55, setter);
    }
}

fn learning_presets(
    ui: &mut egui::Ui,
    state: &mut State,
    params: &[&FloatParam],
    patch: Patch,
    setter: Option<&ParamSetter>,
    width: f32,
) {
    let presets = crate::factory::presets(Engine::Learning);
    let selected = presets.iter().position(|(_, targets)| {
        targets.iter().all(|&(index, value)| {
            index == 15 || (patch.values[index] - value).abs() <= 1e-6 * value.abs().max(1.)
        })
    });
    let name = selected.map_or("Custom", |index| presets[index].0);
    egui::ComboBox::from_id_salt("learning-sound-preset")
        .selected_text(format!("Preset · {name}"))
        .width(width)
        .show_ui(ui, |ui| {
            for (index, (name, targets)) in presets.into_iter().enumerate() {
                if ui.selectable_label(selected == Some(index), name).clicked() {
                    for (parameter, target) in targets {
                        change(state, params, parameter, target as f32, setter);
                    }
                    if setter.is_some() {
                        mirror_rack_modulation::ui::module_replaced(ui.ctx());
                    }
                }
            }
        });
}
pub(crate) fn controls_for(e: Engine) -> &'static [(&'static str, Action)] {
    match e {
        Engine::Percolation => &[("Restart", Action::Reset)],
        Engine::Ember => &[
            ("New fuel", Action::NewSeed),
            ("Stoke", Action::Trigger(-1.)),
        ],
        Engine::Learning => &[("New trajectory", Action::NewSeed)],
        Engine::Garden => &[
            ("Strike", Action::Trigger(1.)),
            ("New seed", Action::NewSeed),
        ],
        Engine::Prism => &[
            ("Pulse", Action::Trigger(1.)),
            ("New seed", Action::NewSeed),
        ],
        Engine::Loom => &[
            ("Pulse", Action::Trigger(1.)),
            ("One step", Action::Measure(0)),
            ("New seed", Action::NewSeed),
        ],
        _ => &[],
    }
}
fn keyboard(
    ui: &mut egui::Ui,
    state: &mut State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
    e: Engine,
    params: &[&FloatParam],
    compact: bool,
) {
    let controls = |ui: &mut egui::Ui, state: &mut State| {
        if ui.button("Oct −").clicked() {
            state.octave = state.octave.saturating_sub(1).max(1);
        }
        ui.label(format!("C{}", state.octave));
        if ui.button("Oct +").clicked() {
            state.octave = (state.octave + 1).min(6);
        }
        if matches!(
            e,
            Engine::Omni | Engine::Chain | Engine::Snow | Engine::Contact | Engine::Piano | Engine::Percolation | Engine::Ubiquitin | Engine::Quadrature
        ) {
            let label = if e == Engine::Piano {
                "Sustain"
            } else {
                "Hold"
            };
            if ui.toggle_value(&mut state.hold, label).changed() {
                let on = state.hold;
                action(state, c, d, setter, Action::Hold(on));
            }
        }
    };
    if compact {
        ui.horizontal(|ui| controls(ui, state));
    }
    ui.horizontal(|ui| {
        if !compact {
            controls(ui, state);
        }
        let key_width = if compact {
            ui.spacing_mut().item_spacing.x = 3.;
            ((ui.available_width() - 36.) / 13.).clamp(12., 46.)
        } else {
            (ui.available_width() / 13. - 4.).clamp(16., 46.)
        };
        for k in 0..13 {
            let n = 12 * (state.octave + 1) + k;
            let name = engine_visuals::note_name(n);
            let r = ui.add_sized(
                [key_width, 38.],
                egui::Button::new(name).selected(state.note == Some(n)),
            );
            if r.is_pointer_button_down_on() && state.note != Some(n) {
                release_note(state, d, setter, e);
                let free = setter.map_or(state.running, |_| c.running.value());
                if matches!(e, Engine::Garden | Engine::Prism | Engine::Loom)
                    || (e == Engine::Learning && free)
                {
                    let hz = 440. * 2f32.powf((n as f32 - 69.) / 12.);
                    let spec = &SPECS[e as usize][0];
                    change(
                        state,
                        params,
                        0,
                        hz.clamp(spec.lo as f32, spec.hi as f32),
                        setter,
                    );
                } else if e == Engine::Ember {
                    change(state, params, 15, n as f32, setter);
                }
                let velocity = if e == Engine::Piano {
                    0.22 + 0.78
                        * r.interact_pointer_pos().map_or(0.65, |p| {
                            ((p.y - r.rect.top()) / r.rect.height()).clamp(0., 1.)
                        })
                } else {
                    1.
                };
                action(state, c, d, setter, Action::Note(n, true, velocity as f64));
                state.note = Some(n);
                state.note_engine = Some(e);
            }
        }
    });
    if !ui.input(|i| i.pointer.primary_down()) {
        release_note(state, d, setter, e);
    }
}
