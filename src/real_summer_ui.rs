use crate::real_summer::{RealSummerControls, RealSummerMeters, Saturation};
use egui_baseview::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Vec2,
};
use nih_plug::prelude::{BoolParam, FloatParam, GuiContext, Param, ParamSetter};
use realtape_dsp::linked_trims;
use std::{sync::Arc, time::Duration};

const SIZE: [f32; 2] = [1200.0, 820.0];
const HARDWARE_HEIGHT: f32 = 820.;
const FACEPLATE: &[u8] = include_bytes!("../assets/real-summer/faceplate-screens.png");
const CLASS_FACEPLATE: &[u8] =
    include_bytes!("../assets/real-summer/faceplate-class-d-screens.png");
const RED: Color32 = Color32::from_rgb(255, 68, 44);
const READOUT: Color32 = Color32::from_rgb(248, 233, 222);
const DIM: Color32 = Color32::from_rgb(158, 143, 142);

pub(crate) struct RealSummerPanel {
    controls: Arc<RealSummerControls>,
    meters: Arc<RealSummerMeters>,
}

impl RealSummerPanel {
    pub(crate) fn new(controls: Arc<RealSummerControls>, meters: Arc<RealSummerMeters>) -> Self {
        Self { controls, meters }
    }

    pub(crate) fn preferred_size(&self) -> [f32; 2] {
        SIZE
    }

    pub(crate) fn draw(&self, ui: &mut egui::Ui, host: Option<&Arc<dyn GuiContext>>) {
        self.draw_with_sources(ui, host, None);
    }

    pub(crate) fn draw_with_sources(
        &self,
        ui: &mut egui::Ui,
        host: Option<&Arc<dyn GuiContext>>,
        sources: Option<&mut dyn FnMut(&mut egui::Ui)>,
    ) {
        if let Some(draw) = sources {
            self.draw_screens(
                ui,
                host,
                Some(&mut |ui, right| {
                    if right {
                        ui.colored_label(RED, "MULTITRACK / INPUTS");
                    } else {
                        egui::ScrollArea::vertical().show(ui, |ui| draw(ui));
                    }
                }),
            );
        } else {
            self.draw_screens(ui, host, None);
        }
    }

    pub(crate) fn draw_screens(
        &self,
        ui: &mut egui::Ui,
        host: Option<&Arc<dyn GuiContext>>,
        mut screens: Option<&mut dyn FnMut(&mut egui::Ui, bool)>,
    ) {
        let (canvas, _) = ui.allocate_exact_size(Vec2::from(SIZE), Sense::hover());
        let panel = Rect::from_min_size(canvas.min, Vec2::new(1200., HARDWARE_HEIGHT));
        let class_d = self.controls.mode.value() == Saturation::ClassD;
        let texture_id = egui::Id::new(("real-summer-faceplate", class_d));
        let texture = ui
            .ctx()
            .data(|data| data.get_temp::<egui::TextureHandle>(texture_id));
        let texture = texture.unwrap_or_else(|| {
            let pixels = image::load_from_memory_with_format(
                if class_d { CLASS_FACEPLATE } else { FACEPLATE },
                image::ImageFormat::Png,
            )
            .expect("embedded Real Summer Blender render is valid PNG")
            .into_rgba8();
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [pixels.width() as usize, pixels.height() as usize],
                pixels.as_raw(),
            );
            let texture =
                ui.ctx()
                    .load_texture("Real Summer", pixels, egui::TextureOptions::LINEAR);
            ui.ctx()
                .data_mut(|data| data.insert_temp(texture_id, texture.clone()));
            texture
        });
        ui.painter().image(
            texture.id(),
            panel,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, HARDWARE_HEIGHT / 900.)),
            Color32::WHITE,
        );

        let button = Rect::from_min_size(canvas.min + Vec2::new(855., 38.), Vec2::new(270., 30.));
        let preset = ui.interact(button, ui.id().with("summer-presets"), Sense::click());
        ui.painter().rect_filled(
            button,
            3.,
            if preset.hovered() {
                Color32::from_gray(76)
            } else {
                Color32::from_gray(48)
            },
        );
        ui.painter().rect_stroke(
            button,
            3.,
            Stroke::new(1., Color32::from_gray(115)),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            button.center(),
            Align2::CENTER_CENTER,
            format!(
                "PRESETS  /  {}  ▾",
                crate::module_presets::current(ui.ctx(), self.controls.as_ref())
            ),
            FontId::monospace(11.),
            Color32::from_gray(230),
        );
        crate::module_presets::draw(ui, self.controls.as_ref(), host, preset.clicked());
        let lit_key = egui::Id::new(("summer-lit-hardware", class_d));
        let lit_texture = ui
            .ctx()
            .data(|d| d.get_temp::<egui::TextureHandle>(lit_key))
            .unwrap_or_else(|| {
                let bytes: &[u8] = if class_d {
                    include_bytes!("../assets/real-summer/faceplate-class-d-screens-on.png")
                } else {
                    include_bytes!("../assets/real-summer/faceplate-screens-on.png")
                };
                let pixels = image::load_from_memory(bytes).unwrap().into_rgba8();
                let texture = ui.ctx().load_texture(
                    "Real Summer illuminated switches",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [pixels.width() as usize, pixels.height() as usize],
                        pixels.as_raw(),
                    ),
                    egui::TextureOptions::LINEAR,
                );
                ui.ctx()
                    .data_mut(|d| d.insert_temp(lit_key, texture.clone()));
                texture
            });
        let state_a_texture = if class_d {
            let key = egui::Id::new("summer-amp-switch-state-a");
            ui.ctx()
                .data(|d| d.get_temp::<egui::TextureHandle>(key))
                .unwrap_or_else(|| {
                    let pixels = image::load_from_memory(include_bytes!(
                        "../assets/real-summer/faceplate-class-d-screens-a.png"
                    ))
                    .unwrap()
                    .into_rgba8();
                    let texture = ui.ctx().load_texture(
                        "Real Summer amplifier state A",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [pixels.width() as usize, pixels.height() as usize],
                            pixels.as_raw(),
                        ),
                        egui::TextureOptions::LINEAR,
                    );
                    ui.ctx().data_mut(|d| d.insert_temp(key, texture.clone()));
                    texture
                })
        } else {
            lit_texture.clone()
        };
        let controls = &self.controls;
        let setter = host.map(|context| ParamSetter::new(context.as_ref()));
        let setter = setter.as_ref();
        let mode = controls.mode.value();
        let tape_supported = self.meters.tape_supported();
        let tape = mode == Saturation::Tape && tape_supported;
        let transformer = mode == Saturation::Transformer;
        let active = !controls.bypass.value();
        let limiter = controls.limiter.value();
        let mut surface = Deck {
            ui,
            origin: panel.min,
            controls,
            lit_texture: lit_texture.id(),
            state_a_texture: state_a_texture.id(),
        };
        for (setting, title, x) in [
            (Saturation::Tape, "Tape", 427.5),
            (Saturation::Transformer, "Transformer", 542.5),
            (Saturation::Clean, "Clean", 657.5),
            (Saturation::ClassD, "Amp", 772.5),
        ] {
            let available = tape_supported || setting != Saturation::Tape;
            let response = surface.switch(
                title,
                x,
                404.0,
                mode == setting && available,
                available && setter.is_some(),
            );
            if !available {
                response
                    .clone()
                    .on_hover_text("Tape supports sample rates from 32 to 192 kHz");
            }
            if response.clicked() && mode != setting {
                set(setter, &controls.mode, setting);
            }
        }
        let limiter_button = surface.switch("Enabled", 600., 157., limiter, setter.is_some());
        if limiter_button.clicked() {
            // Opening an already-enabled processor's page must not bypass it.
            if !limiter || controls.limiter_screen.value() {
                set(setter, &controls.limiter, !limiter);
            }
            set(setter, &controls.limiter_screen, true);
            set(setter, &controls.clip_screen, false);
        }
        limiter_button.on_hover_text("Open True Peak controls. When this page is already open, click again to switch limiting on/off.");
        for (label, x, param, help) in [
            ("Auto Gain", 155., &controls.auto_gain, "Match level. Transformer uses loudness-weighted matching; Amp uses stereo RMS matching; Tape retains its original compensation. Input/output trims remain intentional gain changes."),
            ("I/O Link", 390., &controls.link_trims, "Link input and output trims inversely in every mode."),
            ("Soft Clipper", 625., &controls.peak_catch, "8x oversampled soft clipping before the separate true-peak limiter. Its filter latency is compensated in every mode."),
            ("Delta", 860., &controls.delta, "Hear only what the true-peak limiter removes. Silent when it applies no gain reduction; saturation and Auto Gain are excluded."),
            ("Bypass", 1066., &controls.bypass, "Bypass Real Summer."),
        ] {
            let response=surface.toggle(label,[x,755.],param,setter);
            if label=="Soft Clipper" && response.clicked(){set(setter,&controls.clip_screen,true);set(setter,&controls.limiter_screen,false);}
            response.on_hover_text(help);
        }

        let enable_limiter = setter.filter(|_| limiter);
        surface.knob(
            Knob::limiter(551.0),
            &controls.ceiling,
            None,
            enable_limiter,
        );
        surface.knob(
            Knob::limiter(649.0),
            &controls.release,
            None,
            enable_limiter,
        );
        surface.knob(
            Knob::main(172.5),
            &controls.input_trim,
            Some((&controls.output_trim, &controls.link_trims)),
            setter,
        );
        if class_d {
            for (x, param) in [
                (343.5, &controls.class_gain),
                (514.5, &controls.class_bass),
                (685.5, &controls.class_mid),
                (856.5, &controls.class_treble),
                (1027.5, &controls.output_trim),
            ] {
                surface.knob(
                    Knob::main(x),
                    param,
                    if x == 1027.5 {
                        Some((&controls.input_trim, &controls.link_trims))
                    } else {
                        None
                    },
                    setter,
                );
            }
            for (x, param) in [(210., &controls.mix), (890., &controls.class_bass_cut)] {
                surface.knob(Knob::small(x), param, None, setter);
            }
            let response = surface.state_switch(
                "Config",
                600.,
                465.,
                controls.amp_config(),
                setter.is_some(),
            );
            if response.clicked() {
                if let Some(host) = host {
                    controls.set_amp_config(
                        if controls.amp_config() == Some(0) {
                            1
                        } else {
                            0
                        },
                        host.as_ref(),
                    );
                }
            }
            response.on_hover_text("Switch routing A / B. A: series FETs, full bridge, reference load, split rails. B: parallel FETs, half bridge, inductive load, shared rails. Other knobs and Response stay unchanged.");
        } else {
            surface.knob(
                Knob::main(1027.5),
                &controls.output_trim,
                Some((&controls.input_trim, &controls.link_trims)),
                setter,
            );
            surface.knob(
                Knob::main(343.5),
                if transformer {
                    &controls.transformer_drive
                } else {
                    &controls.drive
                },
                None,
                setter.filter(|_| tape || transformer),
            );
            surface.knob(
                Knob::main(514.5),
                &controls.bias,
                None,
                setter.filter(|_| tape),
            );
            surface.knob(
                Knob::main(685.5),
                if transformer {
                    &controls.transformer_tone
                } else {
                    &controls.color
                },
                None,
                setter.filter(|_| tape || transformer),
            );
            surface.knob(
                Knob::main(856.5),
                &controls.mix,
                None,
                setter.filter(|_| tape || transformer),
            );
            surface.knob(
                Knob::small(806.0),
                &controls.temperature,
                None,
                setter.filter(|_| tape),
            );
            surface.stepped(
                Knob::small(298.8),
                &controls.speed,
                setter.filter(|_| tape),
                None,
            );
            surface.stepped(
                Knob::small(634.0),
                &controls.quality,
                setter.filter(|_| tape),
                Some(if controls.quality.value() {
                    "REFINED"
                } else {
                    "STANDARD"
                }),
            );
        }

        let reduction = if limiter && active {
            self.meters.gain_reduction_db().max(0.0)
        } else {
            0.0
        };
        surface.gain_reduction(reduction);
        let [input, output] = self.meters.rms_levels_db();
        if let Some(draw_screen) = screens.as_mut() {
            for x in [350., 850.] {
                let screen = Rect::from_center_size(surface.point(x, 225.), Vec2::new(232., 165.));
                surface
                    .ui
                    .scope_builder(egui::UiBuilder::new().max_rect(screen), |ui| {
                        ui.set_clip_rect(ui.clip_rect().intersect(screen));
                        draw_screen(ui, x > 500.);
                    });
            }
            return;
        }
        for x in [350., 850.] {
            let rect = Rect::from_center_size(surface.point(x, 225.), Vec2::new(350., 190.));
            let response = surface.ui.interact(
                rect,
                surface.ui.id().with(("screen-area", x as i32)),
                if setter.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            #[cfg(test)]
            super::tests::remember_control(
                surface.ui,
                if x == 350. {
                    "Left screen"
                } else {
                    "Right screen"
                },
                &response,
            );
            let (global_pointer, clicked) = surface.ui.input(|input| {
                (
                    input.pointer.interact_pos(),
                    input.pointer.primary_clicked(),
                )
            });
            let to_local = surface
                .ui
                .ctx()
                .layer_transform_to_global(surface.ui.layer_id())
                .unwrap_or_default()
                .inverse();
            let local_pointer = global_pointer.map(|p| to_local * p);
            let editing = controls.clip_screen.value() || controls.limiter_screen.value();
            let on_control = local_pointer.is_some_and(|p| {
                if controls.clip_screen.value() {
                    clip_control_rects(surface.origin)
                        .iter()
                        .any(|r| r.contains(p))
                } else if controls.limiter_screen.value() {
                    limiter_control_rects(surface.origin)
                        .iter()
                        .any(|r| r.contains(p))
                } else {
                    false
                }
            });
            let background_click = editing
                && clicked
                && local_pointer.is_some_and(|p| rect.contains(p))
                && surface
                    .ui
                    .ctx()
                    .memory(|memory| memory.is_above_modal_layer(surface.ui.layer_id()));
            if (response.clicked() || background_click) && !on_control {
                if editing {
                    set(setter, &controls.clip_screen, false);
                    set(setter, &controls.limiter_screen, false);
                } else {
                    set(setter, &controls.screen_vu, !controls.screen_vu.value());
                }
            }
            response.on_hover_text(
                "Click screen background to return from controls or switch readouts / VU meters",
            );
        }
        let source_values = self.meters.rack_signals();
        for (x, y, signal, name) in [
            (
                220.,
                518.,
                mirror_rack_modulation::INPUT_AMPLITUDE,
                "Input amplitude",
            ),
            (
                1075.,
                518.,
                mirror_rack_modulation::OUTPUT_AUDIO,
                "Output audio",
            ),
            (
                675.,
                285.,
                mirror_rack_modulation::ACTIVITY,
                "Limiter gain reduction",
            ),
        ] {
            surface.source(x, y, signal as u32, name, source_values[signal]);
        }
        let speed = controls
            .speed
            .normalized_value_to_string(controls.speed.modulated_normalized_value(), true);
        let left_level = format!("{input:+.1} dBFS");
        let right_level = format!("{output:+.1} dBFS");
        let drive = format!("{:.1} dB", controls.transformer_drive.value());
        let tone = format!("{:.0} %", controls.transformer_tone.value());
        let drive_class = format!("{:.1} dB", controls.class_gain.value());
        let config_class = match controls.amp_config() {
            Some(0) => "A",
            Some(_) => "B",
            None => "CUSTOM",
        };
        let displays = if !active {
            [("SIGNAL PATH", "BYPASS"), ("OUTPUT", right_level.as_str())]
        } else if tape {
            [
                ("DIGITAL TAPE / A", speed.as_str()),
                ("DIGITAL TAPE / B", speed.as_str()),
            ]
        } else if class_d {
            [
                ("AMP / GAIN", drive_class.as_str()),
                ("AMP / CONFIG", config_class),
            ]
        } else if transformer {
            [
                ("TRANSFORMER DRIVE", drive.as_str()),
                ("TRANSFORMER TONE", tone.as_str()),
            ]
        } else if !tape_supported && mode == Saturation::Tape {
            [
                ("TAPE UNAVAILABLE", "32–192 kHz"),
                ("CLEAN OUTPUT", right_level.as_str()),
            ]
        } else {
            [
                ("CLEAN INPUT", left_level.as_str()),
                ("CLEAN OUTPUT", right_level.as_str()),
            ]
        };
        if controls.clip_screen.value() {
            surface.clipper_screen(setter);
        } else if controls.limiter_screen.value() {
            surface.limiter_screen(setter, self.meters.limiter_latency_ms());
        } else {
            for (i, ((title, value), x)) in displays.into_iter().zip([350., 850.]).enumerate() {
                let vu = controls.screen_vu.value();
                if vu {
                    surface.digital_vu(
                        x,
                        if i == 0 { input } else { output },
                        if i == 0 { "INPUT" } else { "OUTPUT" },
                    );
                } else {
                    surface.text(x, 178., title, 13., RED);
                    surface.text(x, 217., value, 27., RED);
                }
            }
        }
        surface
            .ui
            .ctx()
            .request_repaint_after(Duration::from_millis(40));
    }
}

fn clip_control_rects(origin: Pos2) -> [Rect; 3] {
    [(350., 207.), (350., 263.), (850., 207.)]
        .map(|(x, y)| Rect::from_center_size(origin + Vec2::new(x, y), Vec2::new(190., 28.)))
}
fn limiter_control_rects(origin: Pos2) -> [Rect; 4] {
    [(350., 207.), (850., 207.), (350., 263.), (850., 263.)]
        .map(|(x, y)| Rect::from_center_size(origin + Vec2::new(x, y), Vec2::new(190., 28.)))
}

fn vu_fraction(dbfs: f32) -> f32 {
    ((10_f32.powf((dbfs + 18.) / 20.) - 0.1) / (10_f32.powf(3. / 20.) - 0.1)).clamp(0., 1.)
}
#[cfg(test)]
mod screen_tests {
    #[test]
    fn digital_vu_retains_the_original_meter_law() {
        for dbfs in [-90., -38., -28., -25., -23., -21., -18., -15., 0.] {
            let original = ((10_f32.powf((dbfs + 18.) / 20.) - 0.1)
                / (10_f32.powf(3. / 20.) - 0.1))
                .clamp(0., 1.);
            assert_eq!(super::vu_fraction(dbfs), original);
        }
    }
}

// Geometry is in pixels of the original 1200 × 900 orthographic Blender camera.
struct Deck<'a> {
    ui: &'a mut egui::Ui,
    origin: Pos2,
    controls: &'a RealSummerControls,
    lit_texture: egui::TextureId,
    state_a_texture: egui::TextureId,
}

impl Deck<'_> {
    fn source(&self, x: f32, y: f32, signal: u32, name: &str, value: f32) {
        let response = self.ui.interact(
            Rect::from_center_size(self.point(x, y), Vec2::new(20., 20.)),
            self.ui.id().with(("rack-source", signal)),
            Sense::drag(),
        );
        self.text(
            x,
            y,
            "✥",
            11.,
            if response.hovered() { RED } else { READOUT },
        );
        mirror_rack_modulation::ui::source(self.ui, &response, signal, name);
        response.on_hover_text(format!("Drag to a control in another module · {value:.3}"));
    }
    fn point(&self, x: f32, y: f32) -> Pos2 {
        self.origin + Vec2::new(x, y)
    }

    fn text(&self, x: f32, y: f32, value: &str, size: f32, color: Color32) {
        if color.r() > 200 && color.g() < 110 && color.b() < 100 {
            for (radius, alpha) in [(1.2, 18), (2.8, 9), (5., 4)] {
                for (dx, dy) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)] {
                    self.ui.painter().text(
                        self.point(x + dx * radius, y + dy * radius),
                        Align2::CENTER_CENTER,
                        value,
                        FontId::monospace(size),
                        Color32::from_rgba_unmultiplied(255, 48, 20, alpha),
                    );
                }
            }
        }
        self.ui.painter().text(
            self.point(x, y),
            Align2::CENTER_CENTER,
            value,
            FontId::monospace(size),
            color,
        );
    }

    fn switch(&self, name: &str, x: f32, y: f32, lit: bool, enabled: bool) -> Response {
        let rect = Rect::from_center_size(
            self.point(x, y),
            Vec2::new(if name == "Config" { 236. } else { 106. }, 44.0),
        );
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = self.ui.interact(rect, self.ui.id().with(name), sense);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, lit, name)
        });
        #[cfg(test)]
        super::tests::remember_control(self.ui, name, &response);
        let painter = self.ui.painter();
        if lit {
            let uv = Rect::from_min_max(
                Pos2::new(
                    (rect.min.x - self.origin.x) / 1200.,
                    (rect.min.y - self.origin.y) / 900.,
                ),
                Pos2::new(
                    (rect.max.x - self.origin.x) / 1200.,
                    (rect.max.y - self.origin.y) / 900.,
                ),
            );
            painter.image(self.lit_texture, rect, uv, Color32::WHITE);
        }
        if enabled && (response.hovered() || response.has_focus()) {
            painter.rect_stroke(
                rect.shrink(2.0),
                2.0,
                Stroke::new(1.1, RED),
                egui::StrokeKind::Inside,
            );
        }
        response
    }

    fn state_switch(
        &self,
        name: &str,
        x: f32,
        y: f32,
        state: Option<usize>,
        enabled: bool,
    ) -> Response {
        if state == Some(0) {
            let rect = Rect::from_center_size(self.point(x, y), Vec2::new(236., 44.));
            let uv = Rect::from_min_max(
                Pos2::new(
                    (rect.min.x - self.origin.x) / 1200.,
                    (rect.min.y - self.origin.y) / 900.,
                ),
                Pos2::new(
                    (rect.max.x - self.origin.x) / 1200.,
                    (rect.max.y - self.origin.y) / 900.,
                ),
            );
            self.ui
                .painter()
                .image(self.state_a_texture, rect, uv, Color32::WHITE);
        }
        self.switch(name, x, y, state == Some(1), enabled)
    }

    fn toggle(
        &self,
        name: &str,
        at: [f32; 2],
        param: &BoolParam,
        setter: Option<&ParamSetter<'_>>,
    ) -> Response {
        let value = param.value();
        let response = self.switch(
            name,
            at[0],
            at[1],
            value && setter.is_some(),
            setter.is_some(),
        );
        if response.clicked() {
            set(setter, param, !param.unmodulated_plain_value());
        }
        response
    }

    fn limiter_screen(&mut self, setter: Option<&ParamSetter<'_>>, latency_ms: f32) {
        for x in [350., 850.] {
            self.text(
                x,
                156.,
                if self.controls.limiter.value() {
                    "TRUE PEAK / ON"
                } else {
                    "TRUE PEAK / OFF"
                },
                13.,
                RED,
            );
        }
        for (index, (x, y, title, param, suffix, range)) in [
            (
                350.,
                183.,
                "CEILING",
                &self.controls.ceiling,
                " dBTP",
                -18.0..=0.0,
            ),
            (
                850.,
                183.,
                "RELEASE",
                &self.controls.release,
                " ms",
                10.0..=500.0,
            ),
            (
                350.,
                239.,
                "ATTACK",
                &self.controls.limiter_attack,
                " ms",
                0.1..=10.0,
            ),
            (
                850.,
                239.,
                "LOOKAHEAD",
                &self.controls.limiter_lookahead,
                " ms",
                0.25..=20.0,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.text(x, y, title, 10., RED);
            let rect = limiter_control_rects(self.origin)[index];
            let mut value = param.value();
            self.ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(("limiter-control",index)),|ui|{
                ui.visuals_mut().override_text_color=Some(RED);
                ui.visuals_mut().widgets.inactive.bg_fill=Color32::from_rgb(14,6,4);
                ui.visuals_mut().widgets.inactive.weak_bg_fill=Color32::from_rgb(14,6,4);
                ui.visuals_mut().widgets.inactive.bg_stroke=Stroke::new(0.6,Color32::from_rgb(65,21,14));
                ui.visuals_mut().widgets.hovered.bg_fill=Color32::from_rgb(35,12,8);
                ui.visuals_mut().widgets.hovered.weak_bg_fill=Color32::from_rgb(35,12,8);
                ui.visuals_mut().selection.bg_fill=Color32::from_rgb(83,27,17);
                ui.style_mut().override_font_id=Some(FontId::monospace(15.));
                let response=ui.add_enabled_ui(setter.is_some(),|ui|ui.add_sized(rect.size(),egui::DragValue::new(&mut value).speed(if index==1{1.}else if index==0{0.1}else{0.05}).range(range).suffix(suffix).max_decimals(2))).inner;
                #[cfg(test)] super::tests::remember_control(ui,["Limiter screen ceiling","Limiter screen release","Limiter screen attack","Limiter screen lookahead"][index],&response);
                if response.changed(){set(setter,param,value);}
                if let Some(target)=self.controls.rack_target(param){mirror_rack_modulation::ui::destination(ui,&response,target);}
                response.on_hover_text(if index>=2{"Changes timing at the next audio block and refills the delay. Effective lookahead is raised when needed for the attack; latency compensation follows automatically."}else{"Drag the value or click to type. Uses the same automated parameter as the physical knob."});
            });
        }
        self.text(350., 299., "CLICK SCREEN TO RETURN", 9., DIM);
        self.text(
            850.,
            299.,
            &format!("LIMITER LATENCY {latency_ms:.2} ms"),
            9.,
            DIM,
        );
    }

    fn clipper_screen(&mut self, setter: Option<&ParamSetter<'_>>) {
        self.text(350., 156., "SOFT CLIPPER", 13., RED);
        self.text(350., 183., "THRESHOLD", 10., RED);
        self.text(350., 239., "SOFTNESS", 10., RED);
        self.text(850., 156., "SOFT CLIPPER", 13., RED);
        self.text(850., 183., "CEILING", 10., RED);
        for (index, param) in [
            &self.controls.clip_threshold,
            &self.controls.clip_softness,
            &self.controls.clip_ceiling,
        ]
        .into_iter()
        .enumerate()
        {
            let rect = clip_control_rects(self.origin)[index];
            let percent = index == 1;
            let mut value = if percent {
                param.value() * 100.
            } else {
                nih_plug::util::gain_to_db(param.value())
            };
            let range = if percent {
                0.1..=100.
            } else if index == 0 {
                -30.0..=0.0
            } else {
                -18.0..=0.0
            };
            self.ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(("clip-control",index)),|ui|{
                ui.visuals_mut().override_text_color=Some(RED);
                ui.visuals_mut().widgets.inactive.bg_fill=Color32::from_rgb(14,6,4);
                ui.visuals_mut().widgets.inactive.weak_bg_fill=Color32::from_rgb(14,6,4);
                ui.visuals_mut().widgets.inactive.bg_stroke=Stroke::new(0.6,Color32::from_rgb(65,21,14));
                ui.visuals_mut().widgets.hovered.bg_fill=Color32::from_rgb(35,12,8);
                ui.visuals_mut().widgets.hovered.weak_bg_fill=Color32::from_rgb(35,12,8);
                ui.visuals_mut().selection.bg_fill=Color32::from_rgb(83,27,17);
                ui.style_mut().override_font_id=Some(FontId::monospace(15.));
                let response=ui.add_enabled_ui(setter.is_some(),|ui|ui.add_sized(rect.size(),egui::DragValue::new(&mut value).speed(if percent{0.5}else{0.1}).range(range).suffix(if percent{" %"}else{" dB"}).max_decimals(2))).inner;
                #[cfg(test)] super::tests::remember_control(ui,param.name(),&response);
                if response.changed(){set(setter,param,if percent{value*0.01}else{nih_plug::util::db_to_gain(value)});}
                if let Some(target)=self.controls.rack_target(param){mirror_rack_modulation::ui::destination(ui,&response,target);}
                response.on_hover_text("Drag the digital value or click to type. This control saves with the preset and supports automation and modulation.");
            });
        }
        // Transfer curve uses the same threshold, softness and ceiling as DSP.
        let ceiling = self.controls.clip_ceiling.value();
        let threshold = self.controls.clip_threshold.value().min(ceiling);
        let softness = self.controls.clip_softness.value();
        let area = Rect::from_center_size(self.point(850., 262.), Vec2::new(185., 56.));
        self.ui.painter().line_segment(
            [area.left_bottom(), area.right_bottom()],
            Stroke::new(1., Color32::from_gray(48)),
        );
        let mut previous = area.left_bottom();
        for i in 1..=64 {
            let x = i as f32 / 64. * 1.5;
            let over = (x - threshold).max(0.);
            let y = if over > 0. {
                threshold + (ceiling - threshold) * over / (softness + over)
            } else {
                x
            };
            let at = Pos2::new(
                area.left() + area.width() * i as f32 / 64.,
                area.bottom() - area.height() * (y / 1.5),
            );
            self.ui.painter().line_segment(
                [previous, at],
                Stroke::new(4., Color32::from_rgba_unmultiplied(255, 48, 20, 18)),
            );
            self.ui
                .painter()
                .line_segment([previous, at], Stroke::new(1.4, RED));
            previous = at;
        }
        self.text(350., 299., "CLICK SCREEN TO RETURN", 9., DIM);
        self.text(
            850.,
            299.,
            if self.controls.clip_threshold.value() > ceiling {
                "THRESHOLD LIMITED TO CEILING"
            } else {
                "CLICK SCREEN TO RETURN"
            },
            9.,
            DIM,
        );
    }

    fn digital_vu(&self, x: f32, dbfs: f32, label: &str) {
        // Keep the original RMS ballistics, +18 dB reference and amplitude law.
        let vu = dbfs + 18.;
        let fraction = vu_fraction(dbfs);
        let center = self.point(x, 235.);
        let radial = |value: f32, r: f32| {
            let a = (210. - value * 240.).to_radians();
            center + Vec2::new(a.cos() * r, -a.sin() * r)
        };
        let painter = self.ui.painter();
        self.text(x, 165., &format!("{label} / VU"), 13., RED);
        for index in 0..48 {
            let f = index as f32 / 48.;
            let live = f <= fraction && vu >= -60.;
            let color = if live {
                if f > vu_fraction(-18.) {
                    Color32::from_rgb(255, 173, 76)
                } else {
                    RED
                }
            } else {
                Color32::from_rgb(60, 37, 34)
            };
            if live {
                for (width, alpha) in [(9., 10), (5., 22)] {
                    painter.line_segment(
                        [radial(f, 87.), radial(f, 99.)],
                        Stroke::new(width, Color32::from_rgba_unmultiplied(255, 55, 20, alpha)),
                    );
                }
            }
            painter.line_segment([radial(f, 87.), radial(f, 99.)], Stroke::new(2.3, color));
        }
        for tick in [-20., -10., -7., -5., -3., 0., 3.] {
            let f = vu_fraction(tick - 18.);
            let at = radial(f, 115.);
            painter.text(
                at,
                Align2::CENTER_CENTER,
                format!("{tick:.0}"),
                FontId::monospace(10.),
                if tick >= 0. { RED } else { DIM },
            );
        }
        self.text(
            x,
            218.,
            &if vu >= -60. {
                format!("{vu:+.1} VU")
            } else {
                "−∞ VU".into()
            },
            25.,
            RED,
        );
        self.text(x, 250., "0 VU = −18 dBFS", 10., DIM);
    }

    fn gain_reduction(&self, db: f32) {
        let segments = (db / 18.0 * 13.0).ceil().clamp(0.0, 13.0) as usize;
        for index in 0..segments {
            let center = self.point(535.0 + 10.8 * index as f32, 309.0);
            let segment = Rect::from_center_size(center, Vec2::new(7.8, 5.4));
            for (radius, alpha) in [(6., 5), (3., 16)] {
                self.ui.painter().rect_filled(
                    segment.expand(radius),
                    radius,
                    Color32::from_rgba_unmultiplied(255, 45, 15, alpha),
                );
            }
            self.ui.painter().rect_filled(segment, 1.0, RED);
        }
        self.text(600.0, 324.0, &format!("{db:.1} dB"), 12.0, RED);
    }

    fn knob(
        &self,
        position: Knob,
        param: &FloatParam,
        linked: Option<(&FloatParam, &BoolParam)>,
        setter: Option<&ParamSetter<'_>>,
    ) {
        let id = self.ui.id().with(param.name());
        let response = self.knob_response(position, id, setter.is_some());
        let mut movement = knob_movement(self.ui, &response, param);
        let shown = self
            .controls
            .rack_target(param)
            .and_then(|target| mirror_rack_modulation::ui::display_offset(self.ui.ctx(), target))
            .map(|offset| (param.modulated_normalized_value() + offset).clamp(0., 1.));
        let mut display = param.normalized_value_to_string(shown.unwrap_or(movement.value), true);
        let response = response.on_hover_text(format!("{}: {display}", param.name()));
        if let Some(target) = self.controls.rack_target(param) {
            if setter.is_some() {
                mirror_rack_modulation::ui::destination(self.ui, &response, target);
            }
        }
        if let Some(setter) = setter {
            if let Some(value) = self.edit_readout(position, id, param) {
                movement = KnobMovement {
                    value,
                    begin: true,
                    change: true,
                    end: true,
                };
                display = param.normalized_value_to_string(value, true);
            }
            let pair_id = id.with("linked-trims");
            let linked = linked.and_then(|(other, link)| {
                let ctx = self.ui.ctx();
                if movement.begin {
                    ctx.data_mut(|data| data.insert_temp(pair_id, link.value()));
                }
                ctx.data(|data| data.get_temp::<bool>(pair_id))
                    .unwrap_or(false)
                    .then_some(other)
            });
            if movement.begin {
                setter.begin_set_parameter(param);
                if let Some(linked) = linked {
                    setter.begin_set_parameter(linked);
                }
            }
            if movement.change {
                let value = param.preview_plain(movement.value);
                if let Some(other) = linked {
                    let [value, other_value] = linked_trims(
                        f64::from(param.unmodulated_plain_value()),
                        f64::from(other.unmodulated_plain_value()),
                        0,
                        f64::from(value),
                    );
                    setter.set_parameter(param, value as f32);
                    setter.set_parameter(other, other_value as f32);
                } else {
                    setter.set_parameter(param, value);
                }
            }
            if movement.end {
                if let Some(linked) = linked {
                    setter.end_set_parameter(linked);
                }
                setter.end_set_parameter(param);
            }
        }
        self.indicator(
            position,
            shown.unwrap_or(movement.value),
            setter.is_some(),
            response.hovered(),
        );
        let (display, color) = if setter.is_some() {
            (display.as_str(), READOUT)
        } else {
            ("—", DIM)
        };
        self.text(position.x, position.value_y, display, 12.0, color);
    }

    fn edit_readout(&self, position: Knob, id: egui::Id, param: &FloatParam) -> Option<f32> {
        let response = self
            .ui
            .interact(position.readout(self), id.with("readout"), Sense::click());
        let response = response.on_hover_text("Click to enter a value");
        let ctx = self.ui.ctx();
        let draft_id = id.with("numeric-edit");
        if response.clicked() {
            let draft =
                param.normalized_value_to_string(param.unmodulated_normalized_value(), false);
            ctx.data_mut(|data| data.insert_temp(draft_id, draft));
        }
        let mut result = None;
        egui::Popup::menu(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                let mut draft = ctx
                    .data(|data| data.get_temp::<String>(draft_id))
                    .unwrap_or_default();
                ui.label(param.name());
                let field = ui.add(egui::TextEdit::singleline(&mut draft).desired_width(110.0));
                if response.clicked() {
                    field.request_focus();
                }
                let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                let parsed = param
                    .string_to_normalized_value(&draft)
                    .filter(|value| value.is_finite());
                if ui
                    .add_enabled(parsed.is_some(), egui::Button::new("Set"))
                    .clicked()
                    || enter
                {
                    if let Some(value) = parsed {
                        result = Some(value.clamp(0.0, 1.0));
                        ui.close();
                    }
                }
                ctx.data_mut(|data| data.insert_temp(draft_id, draft));
            });
        result
    }

    fn stepped<P: Param>(
        &self,
        position: Knob,
        param: &P,
        setter: Option<&ParamSetter<'_>>,
        name: Option<&str>,
    ) {
        let response =
            self.knob_response(position, self.ui.id().with(param.name()), setter.is_some());
        let movement = knob_movement(self.ui, &response, param);
        if let Some(setter) = setter {
            if movement.begin {
                setter.begin_set_parameter(param);
            }
            if movement.change {
                setter.set_parameter(param, param.preview_plain(movement.value));
            }
            if movement.end {
                setter.end_set_parameter(param);
            }
        }
        let value = param.preview_normalized(param.preview_plain(movement.value));
        let display = name
            .map(String::from)
            .unwrap_or_else(|| param.normalized_value_to_string(value, true));
        self.indicator(position, value, setter.is_some(), response.hovered());
        response.on_hover_text(format!("{}: {display}", param.name()));
        let text = if setter.is_some() {
            display.as_str()
        } else {
            "—"
        };
        self.text(
            position.x,
            position.value_y,
            text,
            12.0,
            if setter.is_some() { READOUT } else { DIM },
        );
    }

    fn knob_response(&self, position: Knob, id: egui::Id, enabled: bool) -> Response {
        let cap = self.point(position.x, position.y);
        let target = Rect::from_center_size(cap, Vec2::splat(2.6 * position.radius));
        let sense = if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        self.ui.interact(target, id, sense)
    }

    fn indicator(&self, position: Knob, value: f32, enabled: bool, hovered: bool) {
        let cap = self.point(position.x, position.y);
        let angle = (225.0 - value * 270.0).to_radians();
        let ray = |r| position.radius * r * Vec2::new(angle.cos(), -0.914 * angle.sin());
        let points = [cap + ray(0.42), cap + ray(0.9)];
        let color = if enabled { RED } else { DIM };
        self.ui
            .painter()
            .line_segment(points, Stroke::new(4.0, Color32::from_gray(32)));
        self.ui
            .painter()
            .line_segment(points, Stroke::new(2.0, color));
        if enabled && hovered {
            self.ui
                .painter()
                .circle_stroke(cap, position.radius * 1.35, Stroke::new(1.0, color));
        }
    }
}

#[derive(Clone, Copy)]
struct Knob {
    x: f32,
    y: f32,
    radius: f32,
    value_y: f32,
    value_width: f32,
}

impl Knob {
    fn main(x: f32) -> Self {
        Self {
            x,
            y: 564.1,
            radius: 37.6,
            value_y: 643.0,
            value_width: 72.0,
        }
    }

    fn small(x: f32) -> Self {
        Self {
            x,
            y: 688.5,
            radius: 16.6,
            value_y: 732.0,
            value_width: 80.0,
        }
    }

    fn limiter(x: f32) -> Self {
        Self {
            x,
            y: 227.0,
            radius: 16.6,
            value_y: 269.0,
            value_width: 73.0,
        }
    }

    fn readout(self, surface: &Deck<'_>) -> Rect {
        Rect::from_center_size(
            surface.point(self.x, self.value_y),
            Vec2::new(self.value_width, 19.0),
        )
    }
}

struct KnobMovement {
    value: f32,
    begin: bool,
    change: bool,
    end: bool,
}

fn knob_movement<P: Param>(ui: &egui::Ui, response: &Response, param: &P) -> KnobMovement {
    let mut value = param.unmodulated_normalized_value();
    let mut begin = response.drag_started();
    let mut change = response.dragged();
    let mut end = response.drag_stopped();
    if change {
        let id = response.id.with("drag-value");
        let previous = if begin {
            value
        } else {
            ui.ctx()
                .data(|data| data.get_temp::<f32>(id))
                .unwrap_or(value)
        };
        let delta = response.drag_delta();
        let speed = if ui.input(|input| input.modifiers.shift) {
            1800.0
        } else {
            240.0
        };
        value = (previous + (delta.x - delta.y) / speed).clamp(0.0, 1.0);
        ui.ctx().data_mut(|data| data.insert_temp(id, value));
    } else if response.double_clicked() {
        value = param.default_normalized_value();
        (begin, change, end) = (true, true, true);
    } else if response.has_focus() {
        let (step, fine) = ui.input(|input| {
            let more =
                input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::ArrowRight);
            let less =
                input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowLeft);
            (i32::from(more) - i32::from(less), input.modifiers.shift)
        });
        if step != 0 {
            value = if step > 0 {
                param.next_normalized_step(value, fine)
            } else {
                param.previous_normalized_step(value, fine)
            };
            (begin, change, end) = (true, true, true);
        }
    }
    KnobMovement {
        value,
        begin,
        change,
        end,
    }
}

fn set<P: Param>(setter: Option<&ParamSetter<'_>>, param: &P, value: P::Plain) {
    if let Some(setter) = setter {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
    }
}
