//! Opt-in compact editor for the standalone layout study.
use super::*;
use std::sync::Arc;
const TABS: [&str; 9] = [
    "ENGINE",
    "OSCILLATORS & ROUTING",
    "COLOR",
    "FILTERS",
    "ENVELOPES",
    "LFOS",
    "LAB CLIP",
    "MACROS",
    "SEQ",
];
pub struct Rack {
    pub controls: Arc<UltraControls>,
    display: Arc<UltraDisplay>,
    wood: Option<egui::TextureHandle>,
    pub tab: usize,
    selected: usize,
    bank: [usize; TABS.len()],
}
impl Default for Rack {
    fn default() -> Self {
        Self {
            controls: crate::EmbeddedUltra::rack_controls_for(crate::EmbeddedMode::Effect),
            display: Arc::default(),
            wood: None,
            tab: 0,
            selected: 0,
            bank: [0; TABS.len()],
        }
    }
}
impl Rack {
    pub fn bind_display(&mut self,display:Arc<UltraDisplay>){self.display=display;}
    pub fn wood_id(&self)->Option<egui::TextureId>{self.wood.as_ref().map(|t|t.id())}

    pub fn draw(&mut self, parent: &mut egui::Ui, host: &dyn GuiContext) {
        let setter = ParamSetter::new(host);
        let setter = Some(&setter);
        let c = &self.controls;
        let area = parent.max_rect();
        let scale = (area.width() / 1440.).min(area.height() / 288.);
        if scale <= 0. {
            return;
        }
        let layer = egui::LayerId::new(egui::Order::Middle, parent.id().with("rack"));
        let ctx = parent.ctx().clone();
        // Use the bottom editor's own logical coordinates so its widgets and popups stay aligned.
        let rect = Rect::from_min_size(Pos2::new(0., 692.), Vec2::new(1440., 288.));
        let transform = egui::emath::TSTransform::new(
            area.center().to_vec2() - rect.center().to_vec2() * scale,
            scale,
        );
        ctx.set_transform_layer(layer, transform);
        let mut child = parent.new_child(
            egui::UiBuilder::new()
                .layer_id(layer)
                .max_rect(rect)
                .id_salt("cd-rack"),
        );
        child.set_clip_rect(rect.intersect(transform.inverse() * parent.clip_rect()));
        let ui = &mut child;
        local_style(ui);
        let texture = self.wood.get_or_insert_with(|| {
            let img = image::load_from_memory(include_bytes!("../assets/ultra-wooden-panel.png"))
                .unwrap()
                .into_rgba8();
            ctx.load_texture(
                "walnut",
                egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let patch = |x, y, w, h, [a, b, r, d]: [f32; 4]| {
            ui.painter().image(
                texture.id(),
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)),
                Rect::from_min_max(
                    Pos2::new(a / 1440., b / 980.),
                    Pos2::new(r / 1440., d / 980.),
                ),
                Color32::WHITE,
            )
        };
        patch(0., 692., 1440., 20., [0., 0., 1440., 42.]);
        patch(0., 712., 1440., 248., [0., 132., 1440., 253.]);
        patch(1036., 712., 10., 248., [1050., 132., 1060., 253.]);
        patch(0., 960., 1440., 20., [0., 938., 1440., 980.]);
        if self.tab == 1 {
            patch(28., 698., 254., 52., [533., 40., 907., 121.]);
        } else {
            patch(28., 700., 272., 78., [548., 24., 892., 123.]);
            patch(28., 778., 272., 180., [548., 123., 892., 253.]);
        }
        let mut x = 330.;
        for (i, label) in TABS.iter().enumerate() {
            let w = if i == 1 { 195. } else { 99. };
            let b = Rect::from_min_size(Pos2::new(x, 710.), Vec2::new(w, 27.));
            let response = ui.interact(b, ui.id().with(("tab", i)), Sense::click());
            if response.clicked() {
                self.tab = i;
            }
            ui.painter().rect_filled(
                b,
                2.,
                if self.tab == i || response.hovered() {
                    Color32::from_rgb(89, 66, 31)
                } else {
                    INSET
                },
            );
            text(
                ui,
                b.center(),
                label,
                13.,
                if self.tab == i { IVORY } else { BRASS },
            );
            x += w + 9.;
        }
        if self.tab == 1 {
            let mut bottom = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("bottom")
                    .max_rect(Rect::from_min_max(Pos2::new(0., 740.), rect.max)),
            );
            let mut edit = usize::MAX;
            let scope = bottom.id();
            draw_bottom(
                &mut bottom,
                &ctx,
                c,
                &self.display,
                setter,
                &mut edit,
                Some(scope),
            );
            if edit < 3 {
                self.selected = edit;
                self.tab = 0;
            }
            return;
        }
        within(ui, 330., 749., 700., 28., "osc", |ui| {
            ui.horizontal(|ui| {
                for (i, name) in ["OSCILLATOR A", "OSCILLATOR B", "OSCILLATOR C"]
                    .iter()
                    .enumerate()
                {
                    ui.selectable_value(&mut self.selected, i, *name);
                }
            });
        });
        within(ui, 43., 936., 260., 24., "master", |ui| {
            ui.horizontal(|ui| {
                routed_slider(ui, &c.master, "MASTER", setter, Some((&self.display, 29)));
                check(ui, &c.bypass, "BYPASS", setter);
            });
        });
        if self.tab == 0 || self.tab == 2 {
            crate::ui::rack_engine::draw(
                ui,
                c,
                self.selected,
                &self.display,
                setter,
                self.tab == 2,
            );
            return;
        }
        let routing = Routing::new(c, &self.display, setter);
        let n = &mut self.bank[self.tab];
        if let Some((name, count)) = match self.tab {
            3 => Some(("FILTER", 2)),
            4 => Some(("ENV", 4)),
            5 => Some(("LFO", 4)),
            _ => None,
        } {
            within(ui, 60., 819., 224., 82., "bank", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for i in 0..count {
                        let label = if count == 2 {
                            format!("FILTER {}", ["A", "B"][i])
                        } else {
                            format!("{name} {}", i + 1)
                        };
                        ui.selectable_value(n, i, label);
                        if count == 4 {
                            routing.source(ui, i + if self.tab == 4 { 1 } else { 5 });
                        }
                    }
                });
            });
        }
        let n = *n;
        match self.tab {
            3 => {
                filter_ui::draw_compact(ui, c, n, &routing, setter);
            }
            4 => {
                envelope_ui::draw(
                    ui, &c.envelopes[n], n, &routing, setter,
                    Rect::from_min_max(Pos2::new(323., 797.), Pos2::new(735., 929.)),
                    Pos2::new(827., 863.), 164., 1.0,
                );
            }
            5 => {
                let l = &c.lfos[n];
                let base = LFO_TARGET_START + 2 * n;
                let rate = knob(ui, Pos2::new(450., 863.), &l.hz, "RATE", setter, self.display.live_value(base, &l.hz));
                routing.knob_destination(ui, &rate, base);
                let beats = knob(
                    ui,
                    Pos2::new(670., 863.),
                    &l.beats,
                    "SYNC RATE",
                    setter,
                    self.display.live_value(base + 1, &l.beats),
                );
                routing.knob_destination(ui, &beats, base + 1);
                within(ui, 830., 790., 525., 158., "lfo", |ui| {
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
                    surprise_controls::motion::timing(ui, &l.hz, &l.sync, &l.beats, setter);
                    ui.horizontal(|ui| {
                        ui.label("START PHASE");
                        let mut v = l.start_phase.value();
                        let r = ui.add(egui::DragValue::new(&mut v).range(0.0..=360.).suffix("°"));
                        apply_float_edit(setter, &l.start_phase, v, &r);
                    });
                    check(ui, &l.retrigger, "RETRIGGER ON MIDI NOTE", setter);
                });
            }
            6 => {
                let e = &c.oscillators[self.selected].engine;
                let offsets = [
                    (&e.lab_clip_l, "L* OFFSET"),
                    (&e.lab_clip_a, "a* OFFSET"),
                    (&e.lab_clip_b, "b* OFFSET"),
                ];
                within(ui, 76., 814., 200., 90., "lab", |ui| {
                    check(ui, &e.lab_clip_enabled, "ENABLED", setter);
                    if ui.button("RESET OFFSETS").clicked() {
                        for (p, _) in offsets {
                            set(setter, p, p.default_plain_value());
                        }
                    }
                });
                for (i, (p, label)) in offsets.into_iter().enumerate() {
                    knob(
                        ui,
                        Pos2::new(490. + 350. * i as f32, 863.),
                        p,
                        label,
                        setter,
                        None,
                    );
                }
            }
            7 => {
                for i in 0..4 {
                    let x = 450. + 260. * i as f32;
                    knob(
                        ui,
                        Pos2::new(x, 863.),
                        &c.motion.macros[i].value,
                        &format!("MACRO {}", i + 1),
                        setter,
                        None,
                    );
                    within(ui, x + 68., 849., 32., 32., ("macro", i), |ui| {
                        routing.source(ui, 35 + i);
                    });
                }
            }
            8 => within(ui, 335., 779., 1030., 171., "seq", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(171.)
                    .show(ui, |ui| {
                        surprise_controls::motion::sequences(ui, &c.motion, setter, |ui, i| {
                            routing.source(ui, 35 + i);
                        })
                    });
            }),
            _ => {}
        }
    }
}
