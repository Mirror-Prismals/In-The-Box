use crate::real_summer::{RealSummerControls, RealSummerMeters, Saturation};
use egui_baseview::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Vec2,
};
use nih_plug::prelude::{BoolParam, FloatParam, GuiContext, Param, ParamSetter};
use realtape_dsp::linked_trims;
use std::{sync::Arc, time::Duration};

const SIZE: [f32; 2] = [1200.0, 900.0];
const FACEPLATE: &[u8] = include_bytes!("../assets/real-summer/faceplate.png");
const RED: Color32 = Color32::from_rgb(255, 68, 44);
const READOUT: Color32 = Color32::from_rgb(248, 233, 222);
const DIM: Color32 = Color32::from_rgb(158, 143, 142);

pub(super) struct RealSummerPanel {
    controls: Arc<RealSummerControls>,
    meters: Arc<RealSummerMeters>,
}

impl RealSummerPanel {
    pub(super) fn new(controls: Arc<RealSummerControls>, meters: Arc<RealSummerMeters>) -> Self {
        Self { controls, meters }
    }

    pub(super) fn preferred_size(&self) -> [f32; 2] {
        SIZE
    }

    pub(super) fn draw(&self, ui: &mut egui::Ui, host: Option<&Arc<dyn GuiContext>>) {
        let (panel, _) = ui.allocate_exact_size(Vec2::from(SIZE), Sense::hover());
        let texture_id = egui::Id::new("real-summer-faceplate");
        let texture = ui
            .ctx()
            .data(|data| data.get_temp::<egui::TextureHandle>(texture_id));
        let texture = texture.unwrap_or_else(|| {
            let pixels = image::load_from_memory_with_format(FACEPLATE, image::ImageFormat::Png)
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
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );

        let controls = &self.controls;
        let setter = host.map(|context| ParamSetter::new(context.as_ref()));
        let setter = setter.as_ref();
        let mode = controls.mode.value();
        let tape_supported = self.meters.tape_supported();
        let tape = mode == Saturation::Tape && tape_supported;
        let transformer = mode == Saturation::Transformer;
        let active = !controls.bypass.value();
        let limiter = controls.limiter.value();
        let surface = Deck {
            ui,
            origin: panel.min,
            controls,
        };
        for (setting, title, x) in [
            (Saturation::Tape, "Tape", 485.0),
            (Saturation::Transformer, "Transformer", 600.0),
            (Saturation::Clean, "Clean", 715.0),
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
        surface
            .toggle("Enabled", [600.0, 157.0], &controls.limiter, setter)
            .on_hover_text("True peak limiter");
        surface
            .toggle("Link trims", [464.0, 705.0], &controls.link_trims, setter)
            .on_hover_text("Link input and output trims");
        surface.toggle(
            "Auto Gain",
            [155.0, 705.0],
            &controls.auto_gain,
            setter.filter(|_| tape),
        );
        surface.toggle(
            "Delta",
            [939.0, 705.0],
            &controls.delta,
            setter.filter(|_| tape),
        );
        surface.toggle("Bypass", [1066.0, 705.0], &controls.bypass, setter);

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

        let reduction = if limiter && active {
            self.meters.gain_reduction_db().max(0.0)
        } else {
            0.0
        };
        surface.gain_reduction(reduction);
        let [input, output] = self.meters.rms_levels_db();
        surface.vu(244.4, input);
        surface.vu(955.6, output);
        let source_values = self.meters.rack_signals();
        for (x, y, signal, name) in [
            (
                244.4,
                532.,
                mirror_rack_modulation::INPUT_AMPLITUDE,
                "INPUT",
            ),
            (
                955.6,
                532.,
                mirror_rack_modulation::OUTPUT_AUDIO,
                "OUTPUT AUDIO",
            ),
            (
                600.,
                355.,
                mirror_rack_modulation::ACTIVITY,
                "GAIN REDUCTION",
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
        let displays = if !active {
            [("SIGNAL PATH", "BYPASS"), ("OUTPUT", right_level.as_str())]
        } else if tape {
            [
                ("DIGITAL TAPE / A", speed.as_str()),
                ("DIGITAL TAPE / B", speed.as_str()),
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
        for ((title, value), x) in displays.into_iter().zip([350.0, 850.0]) {
            surface.text(x, 178.0, title, 13.0, RED);
            surface.text(x, 217.0, value, 27.0, RED);
        }
        surface
            .ui
            .ctx()
            .request_repaint_after(Duration::from_millis(40));
    }
}

// Geometry is in pixels of the original 1200 × 900 orthographic Blender camera.
struct Deck<'a> {
    ui: &'a mut egui::Ui,
    origin: Pos2,
    controls: &'a RealSummerControls,
}

impl Deck<'_> {
    fn source(&self, x: f32, y: f32, signal: u32, name: &str, value: f32) {
        let response = self.ui.interact(
            Rect::from_center_size(self.point(x, y), Vec2::new(170., 22.)),
            self.ui.id().with(("rack-source", signal)),
            Sense::drag(),
        );
        self.text(
            x,
            y,
            &format!("✥ {name}"),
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
        self.ui.painter().text(
            self.point(x, y),
            Align2::CENTER_CENTER,
            value,
            FontId::monospace(size),
            color,
        );
    }

    fn switch(&self, name: &str, x: f32, y: f32, lit: bool, enabled: bool) -> Response {
        let rect = Rect::from_center_size(self.point(x, y), Vec2::new(106.0, 44.0));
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
        let led = self.point(x - 35.0, y - 1.8);
        let painter = self.ui.painter();
        if lit {
            painter.circle_filled(led, 6.0, Color32::from_rgba_unmultiplied(255, 45, 13, 65));
            painter.circle_filled(led, 3.7, RED);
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

    fn vu(&self, x: f32, dbfs: f32) {
        let vu = dbfs + 18.0;
        // The pivot, ellipse and meter law match the original Real Tape deck.
        let fraction =
            ((10.0f32.powf(vu / 20.0) - 0.1) / (10.0f32.powf(3.0 / 20.0) - 0.1)).clamp(0.0, 1.0);
        let angle = (140.0 - 100.0 * fraction).to_radians();
        let pivot = self.point(x, 468.9);
        let tip = pivot + 0.94 * Vec2::new(76.0 * angle.cos(), -69.55 * angle.sin());
        self.ui.painter().line_segment(
            [pivot, tip],
            Stroke::new(1.5, Color32::from_rgb(156, 22, 18)),
        );
        self.ui
            .painter()
            .circle_filled(pivot, 2.6, Color32::from_gray(30));
        let value = if vu >= -60.0 {
            format!("{vu:+.1} VU")
        } else {
            "−∞ VU".into()
        };
        self.text(x, 502.0, &value, 12.0, READOUT);
    }

    fn gain_reduction(&self, db: f32) {
        let segments = (db / 18.0 * 13.0).ceil().clamp(0.0, 13.0) as usize;
        for index in 0..segments {
            let center = self.point(535.0 + 10.8 * index as f32, 309.0);
            self.ui.painter().rect_filled(
                Rect::from_center_size(center, Vec2::new(7.8, 5.4)),
                1.0,
                RED,
            );
        }
        self.text(
            600.0,
            324.0,
            &format!("{db:.1} dB"),
            12.0,
            if segments > 0 { RED } else { DIM },
        );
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
        let mut display = param.normalized_value_to_string(movement.value, true);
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
            movement.value,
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
