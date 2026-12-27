use super::{
    button, constellation, history_lens, note_name, rgb, set, Controls, DisplayState,
    InputSource, Routing, Surface, SynthesisMode, UiState, BRASS, CLASSIC_KNOB_DIAMETER, DIM, IVORY,
};
use egui_baseview::egui::{self, Color32, Pos2, Rect, Response, Sense, Stroke, Vec2};
use ifs_dsp::{ColorEncoding, ColorOrder};
use nih_plug::prelude::*;
use std::sync::atomic::Ordering;

const SWITCH_X: [f32; 3] = [77., 161., 245.];
const CONTROL_X: [f32; 3] = [77., 203., 329.];
const MODE_X: [f32; 4] = [525., 655., 785., 915.];
const DIAL: f32 = CLASSIC_KNOB_DIAMETER;
const DIAL_LABEL_OFFSET: f32 = 62.;
const ENGINE_ROW: f32 = 237.;
const SECONDARY_ROW: f32 = 373.;
const OUTPUT_ROW: f32 = 509.;
pub(crate) const COLOR_DIAL_SCALE: f32 = 0.62;
const MODE_ROW: f32 = 190.;
const LENS_CENTER: (f32, f32) = (720., 490.);

pub(super) fn draw(
    ui: &mut egui::Ui,
    surface: &Surface,
    state: &mut UiState,
    controls: &Controls,
    display: &DisplayState,
    setter: Option<&ParamSetter>,
    modulation: Option<(&Routing<'_>, usize)>,
) {
    let painter = ui.painter().clone();
    let su3 = controls.mode.value() == SynthesisMode::Su3;
    let midi = state.trigger_mode == 1;
    let notes = display.midi_notes.load(Ordering::Relaxed);
    let pitch = f32::from_bits(display.midi_rate.load(Ordering::Relaxed));
    let live_output = display.live_output_level();
    let sample_rate = display.sample_rate.load(Ordering::Relaxed) as f32;
    draw_display(&painter, surface, state);
    let panel = Faceplate {
        ui,
        painter,
        surface,
        setter,
    };

    panel.switch(
        (SWITCH_X[0], 105.),
        "MPE",
        &controls.mpe,
        "OFF",
        "ON",
        "Enable per-note pitch bend, pressure and CC74.",
    );
    let pitch_range = modulation.and_then(|(routing, bank)| {
        routing.knob_range(crate::ultra_params::PITCH_BEND_START + bank)
    });
    let pitch_bend = panel.pitch_bend(
        (SWITCH_X[1], 105.), controls, display.live_pitch().filter(|_| pitch_range.is_none()),
    );
    if let Some(range) = pitch_range {
        let base = controls.transpose.preview_normalized(controls.pitch_semitones());
        range.draw(panel.ui, &pitch_bend, &controls.transpose, base);
    }
    if let Some((routing, bank)) = modulation {
        routing.knob_destination(panel.ui, &pitch_bend, crate::ultra_params::PITCH_BEND_START + bank);
    }
    panel.switch(
        (SWITCH_X[2], 105.),
        "BYPASS",
        &controls.bypass,
        "OFF",
        "ON",
        "Bypass this oscillator’s engine.",
    );
    panel.switch(
        (329., 105.), "TRANSFORM CONTROL", &controls.transform_knobs, "TOGGLES", "MIX KNOBS",
        "Choose toggles or mix knobs for CNOT, ICOSIK, SU(3), 8D, 21 Colors and Subhex.",
    );

    let rate_mode =
        ["RATE: FREE", "RATE: MIDI", "RATE: LOCK"][state.trigger_mode.clamp(0, 2) as usize];
    if button(
        panel.ui,
        &panel.painter,
        surface,
        43.,
        141.,
        108.,
        rate_mode,
        state.trigger_mode != 0,
    )
    .on_hover_text("Cycle Free, MIDI, and Lock trigger modes.")
    .clicked()
    {
        state.trigger_mode = (state.trigger_mode + 1) % 3;
        state.trigger_changed = true;
    }
    if state.trigger_mode != 0 {
        let mut voices = controls.voice_limit.value();
        panel.ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(surface.rect(161., 142., 111., 24.))
                .id_salt("voice-count"),
            |ui| {
                egui::ComboBox::from_id_salt("voices")
                    .selected_text(format!("VOICES: {voices}"))
                    .width(100.)
                    .show_ui(ui, |ui| {
                        for count in 1..=16 {
                            ui.selectable_value(&mut voices, count, count.to_string());
                        }
                    });
            },
        );
        if voices != controls.voice_limit.value() {
            set(setter, &controls.voice_limit, voices);
        }
        if let Some((routing, bank)) = modulation.filter(|_| midi) {
            panel.ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(surface.rect(116., ENGINE_ROW - DIAL_LABEL_OFFSET - 10., 20., 20.))
                    .id_salt("midi-pitch-source"),
                |ui| {
                    routing.source(ui, crate::ultra_params::MIDI_PITCH_START + bank);
                },
            );
        }
        let low = display.midi_min_note.load(Ordering::Relaxed).min(127) as u8;
        let high = display.midi_max_note.load(Ordering::Relaxed).min(127) as u8;
        panel.text(
            (333., 154.),
            &format!("{}–{} · {notes} VOICES", note_name(low), note_name(high)),
            9.,
            DIM,
        );
    }

    let (rate, feedback, wet, level) = if su3 {
        (
            &controls.su3_rate,
            &controls.su3_feedback,
            &controls.su3_wet,
            &controls.su3_level,
        )
    } else {
        (
            &controls.rate,
            &controls.feedback,
            &controls.wet,
            &controls.gain,
        )
    };
    let start = modulation.map(|(routing, bank)| (routing, 1 + bank * 8));
    let ranges: [_; 7] = std::array::from_fn(|offset| {
        start.and_then(|(routing, base)| routing.knob_range(base + offset))
    });
    let live = |offset: usize, param: &FloatParam| {
        start.and_then(|(routing, base)| routing.display.live_value(base + offset, param))
            .filter(|_| ranges[offset].is_none())
    };
    let rate_offset = start.and_then(|(routing, base)| routing.display.live_offset(base))
        .filter(|_| ranges[0].is_none());
    let rate_live = if midi {
        Some(if notes > 0 { pitch * (rate_offset.unwrap_or(0.) * 8.).exp2() } else { 0. })
    } else {
        rate_offset.map(|offset| rate.value() * (offset * 8.).exp2())
    };
    let rate_response = panel.continuous(
        (CONTROL_X[0], ENGINE_ROW),
        "CIRCUIT RATE",
        rate,
        rate_live,
        !midi,
        |value| {
            if midi && notes == 0 {
                "WAITING FOR NOTE".into()
            } else {
                let hz = if midi {
                    value
                } else {
                    let scale = display.live_pitch().filter(|_| pitch_range.is_none()).map_or_else(|| controls.pitch_scale(), crate::pitch_ratio);
                    controls.pitched_rate_with_scale(value, sample_rate, scale)
                };
                format!("{hz:.1} Hz")
            }
        },
    );
    let feedback_response = panel.continuous(
        (CONTROL_X[1], ENGINE_ROW),
        "FEEDBACK",
        feedback,
        display.live_feedback().filter(|_| ranges[1].is_none()),
        true,
        percent,
    );
    let mix_offset = start.and_then(|(routing, base)| routing.display.live_offset(base + 2));
    panel.engine_mixing((CONTROL_X[2], ENGINE_ROW), controls, start, mix_offset);
    let level_response = panel.continuous(
        (CONTROL_X[2], OUTPUT_ROW),
        "OUTPUT",
        level,
        live_output.filter(|_| ranges[6].is_none()),
        true,
        percent,
    );
    let wet_response = panel.continuous(
        (CONTROL_X[1], OUTPUT_ROW),
        "DRY / WET",
        wet,
        live(5, wet),
        true,
        percent,
    );
    if let Some((routing, start)) = start {
        for (offset, param, response) in [
            (0, rate, rate_response),
            (1, feedback, feedback_response),
            (5, wet, wet_response),
            (6, level, level_response),
        ] {
            if let Some(range) = ranges[offset] {
                let base = if offset == 0 && midi && notes > 0 {
                    param.preview_normalized(pitch)
                } else {
                    param.unmodulated_normalized_value()
                };
                range.draw(panel.ui, &response, param, base);
            }
            routing.knob_destination(panel.ui, &response, start + offset);
        }
    }
    let twist_center = (CONTROL_X[2], SECONDARY_ROW);
    let input_center = (CONTROL_X[0], OUTPUT_ROW);
    let twist_label = |v: f32| format!("{:+.1} %", v * 100.);
    if controls.effective_engine_blend() > 0. {
        let twist = panel.continuous(
            twist_center,
            "SU3 TWIST",
            &controls.su3_twist,
            live(3, &controls.su3_twist),
            true,
            twist_label,
        );
        let drive = panel.continuous(
            input_center,
            "SU3 INPUT",
            &controls.su3_drive,
            live(4, &controls.su3_drive),
            true,
            percent,
        );
        if let Some((routing, start)) = start {
            for (offset, param, response) in [
                (3, &controls.su3_twist, twist),
                (4, &controls.su3_drive, drive),
            ] {
                if let Some(range) = ranges[offset] {
                    range.draw(panel.ui, &response, param, param.unmodulated_normalized_value());
                }
                routing.knob_destination(panel.ui, &response, start + offset);
            }
        }
    } else {
        panel.disabled_dial(twist_center, "SU3 TWIST", &controls.su3_twist, twist_label);
        panel.disabled_dial(input_center, "SU3 INPUT", &controls.su3_drive, percent);
    }
    let knob_mode = controls.transform_knobs.value();
    panel.transform(
        (CONTROL_X[0], SECONDARY_ROW),
        "SU(3)",
        knob_mode,
        &controls.engine_blend,
        &controls.mode,
        SynthesisMode::Original,
        SynthesisMode::Su3,
    );
    panel.stepped(
        (MODE_X[0], MODE_ROW),
        "DYN",
        &controls.dyn_mode,
        8,
        |i| {
            if i == 0 {
                "OFF".into()
            } else {
                i.to_string()
            }
        },
    );
    panel.stepped(
        (MODE_X[1], MODE_ROW),
        "LAB",
        &controls.lab_mode,
        12,
        |i| {
            if i == 0 {
                "OFF".into()
            } else {
                i.to_string()
            }
        },
    );
    panel.stepped(
        (MODE_X[2], MODE_ROW),
        "MOTH",
        &controls.moth_mode,
        3,
        |i| crate::MOTH_MODES[i as usize].into(),
    );
    panel.stepped(
        (MODE_X[3], MODE_ROW),
        "ORDER",
        &controls.color_order,
        6,
        |i| ColorOrder::LABELS[i as usize].into(),
    );

    let mut input = controls.source.value();
    let feed = modulation.map(|(routing, bank)| routing.audio_feed(bank));
    let mut selected = feed.map_or(0, |p| p.value());
    let names = crate::ultra_params::AUDIO_FEEDS;
    panel.ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(surface.rect(43., 716., 126., 28.))
            .id_salt("input-source"),
        |ui| {
            let name = |source| match source {
                InputSource::Mid => "MID",
                InputSource::Left => "LEFT",
                InputSource::Right => "RIGHT",
                InputSource::Side => "SIDE",
            };
            egui::ComboBox::from_id_salt("input")
                .height(360.)
                .selected_text(format!("INPUT  {}", if selected == 0 { name(input) } else { names[selected as usize] }))
                .width(110.)
                .show_ui(ui, |ui| {
                    for source in [
                        InputSource::Mid,
                        InputSource::Left,
                        InputSource::Right,
                        InputSource::Side,
                    ] {
                        if ui.selectable_label(selected == 0 && input == source, name(source)).clicked() {
                            selected = 0;
                            input = source;
                        }
                    }
                    if feed.is_some() {
                        ui.separator();
                        for (index, label) in names.iter().enumerate().skip(1) {
                            ui.selectable_value(&mut selected, index as i32, *label);
                        }
                    }
                });
        },
    );
    if let Some(feed) = feed {
        if feed.value() != selected { set(setter, feed, selected); }
    }
    if input != controls.source.value() {
        set(setter, &controls.source, input);
    }
    if button(
        panel.ui,
        &panel.painter,
        surface,
        172.,
        716.,
        105.,
        "RESET CIRCUIT",
        false,
    )
    .clicked()
    {
        display.reset_requested.store(true, Ordering::Relaxed);
        state
            .ribbon
            .reset(state.snapshot.colors, controls.pitched_rate(controls.visual_rate(), sample_rate));
    }
    panel.text((350., 723.), "OUTPUT", 9., DIM);
    let meter = surface.rect(295., 733., 110., 4.);
    panel
        .painter
        .rect_filled(meter, 1., Color32::from_rgb(24, 22, 18));
    let fraction = state.snapshot.peak.clamp(0., 1.) as f32;
    panel.painter.rect_filled(
        Rect::from_min_size(
            meter.min,
            Vec2::new(meter.width() * fraction, meter.height()),
        ),
        1.,
        BRASS,
    );
}

pub(crate) fn draw_color_transforms(
    ui: &mut egui::Ui,
    controls: &Controls,
    setter: Option<&ParamSetter>,
) {
    let surface = Surface {
        origin: Pos2::ZERO,
        scale: 1.,
    };
    let panel = Faceplate {
        painter: ui.painter().clone(),
        ui,
        surface: &surface,
        setter,
    };
    for (i, (title, amount, gate)) in [
        ("ICOSIK", &controls.icosik_amount, &controls.icosik),
        ("8D", &controls.anna_amount, &controls.anna),
        ("21 COLORS", &controls.palette21_amount, &controls.palette21),
        ("SUBHEX", &controls.subhex_amount, &controls.subhex),
    ].into_iter().enumerate() {
        panel.scaled_transform(
            (crate::ultra_ui::SIDEBAR_CENTER + (i as f32 - 1.5) * 90., 460.),
            title,
            controls.transform_knobs.value(),
            amount,
            gate,
            false,
            true,
            COLOR_DIAL_SCALE,
        );
    }
}

fn draw_display(p: &egui::Painter, s: &Surface, state: &UiState) {
    let lens = Surface {
        origin: s.point(LENS_CENTER.0 - 500., LENS_CENTER.1 - 305.),
        scale: s.scale,
    };
    history_lens(p, &lens, 125., 235., &state.ribbon, 0);
    history_lens(p, &lens, 55., -55., &state.ribbon, 3);
    let qutrit = state.mode == SynthesisMode::Su3;
    constellation(p, &lens, &state.snapshot.amplitudes, qutrit);
    s.text(
        p,
        720.,
        349.,
        if qutrit {
            "FIELD / SU(3) QUTRIT"
        } else {
            "FIELD / CNOT"
        },
        10.,
        DIM,
    );
    let state_label = if qutrit {
        let q = &state.snapshot.amplitudes;
        format!(
            "R {:.0}%   G {:.0}%   B {:.0}%",
            (q[0] * q[0] + q[1] * q[1]) * 100.,
            (q[2] * q[2] + q[3] * q[3]) * 100.,
            (q[4] * q[4] + q[5] * q[5]) * 100.
        )
    } else {
        format!("C  {:.3}", state.snapshot.concurrence)
    };
    s.text(p, 720., 635., state_label, 10., DIM);
    let show_icosik = state.encoding == ColorEncoding::Icosik;
    let code = state.snapshot.input_code;
    let input = if show_icosik {
        let [r, g, b] = [16, 8, 0].map(|shift| {
            (state.encoding.input_channel((code >> shift & 255) as u8) * 255.).round() as u16
        });
        format!("INPUT ICO  {r:03}/{g:03}/{b:03}")
    } else {
        format!("INPUT  #{:06X}", code & 0xff_ffff)
    };
    s.text(p, 720., 279., input, 11., IVORY);
    let bar = state.input_bar_color.unwrap_or([128., 0., 0.]);
    p.rect_filled(
        s.rect(650., 290., 140., 7.),
        2.,
        rgb(&bar.map(|v| v / 255.)),
    );
    for (x, label, offset) in [(475., "HEAD A", 0), (965., "HEAD B", 3)] {
        let v = &state.snapshot.colors[offset..offset + 3];
        let color = rgb(v);
        let value = if show_icosik && !state.snapshot.palette21 {
            format!(
                "ICO {:03}/{:03}/{:03}",
                (v[0] * 255.).round() as u16,
                (v[1] * 255.).round() as u16,
                (v[2] * 255.).round() as u16
            )
        } else {
            format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
        };
        s.text(p, x, 710., label, 11., BRASS);
        s.text(p, x, 729., value, 10., IVORY);
    }
    s.text(
        p,
        113.,
        65.,
        format!(
            "{} · v{}",
            if state.instrument { "MIDI" } else { "AUDIO" },
            env!("CARGO_PKG_VERSION")
        ),
        9.,
        DIM,
    );
}

fn percent(value: f32) -> String {
    format!("{:.1} %", value * 100.)
}

struct Faceplate<'ui, 'args, 'host> {
    ui: &'ui mut egui::Ui,
    painter: egui::Painter,
    surface: &'args Surface,
    setter: Option<&'args ParamSetter<'host>>,
}

impl Faceplate<'_, '_, '_> {
    fn text(&self, (x, y): (f32, f32), text: &str, size: f32, color: Color32) {
        self.surface.text(&self.painter, x, y, text, size, color);
    }

    fn interaction(&self, center: (f32, f32), size: Vec2, title: &str, sense: Sense) -> Response {
        let center = self.surface.point(center.0, center.1);
        self.ui.interact(
            Rect::from_center_size(center, size * self.surface.scale),
            self.ui.id().with(("ultra-faceplate", title)),
            sense,
        )
    }

    fn artwork(&self, (x, y): (f32, f32), size: Vec2, name: &'static str, bytes: &[u8]) {
        let ctx = self.ui.ctx();
        let id = egui::Id::new(("ultra-control-art", name));
        let updated = ctx.data(|data| data.get_temp::<egui::TextureHandle>(id));
        let texture = updated.unwrap_or_else(|| {
            let image = image::load_from_memory(bytes)
                .expect("Ultra control art")
                .into_rgba8();
            let texture = ctx.load_texture(
                name,
                egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            );
            ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        });
        self.painter.image(
            texture.id(),
            Rect::from_center_size(self.surface.point(x, y), size * self.surface.scale),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            Color32::WHITE,
        );
    }

    fn switch(
        &self,
        center: (f32, f32),
        title: &str,
        param: &BoolParam,
        off: &str,
        on: &str,
        help: &str,
    ) {
        let enabled = param.value();
        let (name, bytes) = if enabled {
            (
                "switch-on",
                include_bytes!("../assets/ultra-switch-on.png").as_slice(),
            )
        } else {
            (
                "switch-off",
                include_bytes!("../assets/ultra-switch-off.png").as_slice(),
            )
        };
        let size = Vec2::new(72., 44.);
        self.artwork(center, size, name, bytes);
        self.text((center.0, center.1 - 26.), title, 9., IVORY);
        self.text(
            (center.0, center.1 + 24.),
            if enabled { on } else { off },
            9.,
            DIM,
        );
        if self
            .interaction(center, size, title, Sense::click())
            .on_hover_text(help)
            .clicked()
        {
            set(self.setter, param, !enabled);
        }
    }

    fn pitch_bend(&self, center: (f32, f32), controls: &Controls, live: Option<f32>) -> Response {
        let size = Vec2::splat(48.);
        let title = "PITCH BEND";
        let response = self.interaction(center, size, title, Sense::click_and_drag());
        let param = &controls.transpose;
        let base = param.preview_normalized(controls.pitch_semitones());
        let edited = self.edit_dial(&response, param, base, None);
        if edited.is_some() && controls.octave_down.value() {
            set(self.setter, &controls.octave_down, false);
        }
        let value = edited.map_or_else(
            || live.unwrap_or_else(|| controls.pitch_semitones()),
            |n| param.preview_plain(n),
        );
        self.artwork(
            center,
            size,
            "stepped",
            include_bytes!("../assets/ultra-stepped-knob.png"),
        );
        let point = self.surface.point(center.0, center.1);
        let (sin, cos) = (225. - 270. * param.preview_normalized(value))
            .to_radians()
            .sin_cos();
        let direction = Vec2::new(cos, -sin) * self.surface.scale;
        self.painter.line_segment(
            [point + direction * 8., point + direction * 14.],
            Stroke::new(2. * self.surface.scale, IVORY),
        );
        self.text((center.0, center.1 - 29.), title, 9., IVORY);
        self.text(
            (center.0, center.1 + 28.),
            &format!("{value:+.2} st"),
            10.,
            IVORY,
        );
        response.on_hover_text("Drag a modulation source here to bend pitch directly. Full depth spans 48 semitones. Shift-drag to fine tune. Double-click to center.")
    }

    fn engine_mixing(
        &self,
        center: (f32, f32),
        controls: &Controls,
        routing: Option<(&Routing<'_>, usize)>,
        mix_offset: Option<f32>,
    ) {
        let blend = controls.effective_engine_blend();
        let mixing = blend > 0.;
        // Only the compact rack preview shares a single slot.
        let compact = routing.is_none() && cfg!(feature = "rack-preview");
        let scale = if compact && mixing { 0.52 } else { 1. };
        let cnot_center = if compact && mixing { (center.0 - 32., center.1) } else { center };
        let mix_center = if compact {
            (center.0 + 32., center.1)
        } else {
            (CONTROL_X[1], SECONDARY_ROW)
        };
        let range = routing.and_then(|(routing, start)| routing.knob_range(start + 2));
        let destination = |response: &Response, param: &FloatParam| {
            if let Some((routing, start)) = routing {
                if let Some(range) = range {
                    range.draw(self.ui, response, param, param.unmodulated_normalized_value());
                }
                routing.knob_destination(self.ui, response, start + 2);
            }
        };

        let live = |param: &FloatParam| mix_offset.filter(|_| range.is_none())
            .map(|amount| (param.value() + amount).clamp(0., 1.));
        if !compact && blend == 1. {
            if controls.transform_knobs.value() {
                self.disabled_dial(cnot_center, "CNOT", &controls.cnot, percent);
            } else {
                self.paint_toggle(cnot_center, "CNOT", controls.cnot.unmodulated_plain_value(), 1., false);
                self.dim_dial(cnot_center);
            }
        } else {
            let response = if !controls.transform_knobs.value() {
                let value = controls.cnot.unmodulated_plain_value();
                let response = self.toggle_dial(
                    cnot_center, "CNOT", live(&controls.cnot).unwrap_or(value), scale,
                );
                if response.clicked() {
                    set(self.setter, &controls.cnot, if value >= 0.5 { 0. } else { 1. });
                }
                response
            } else {
                self.continuous_dial(
                    cnot_center, "CNOT", &controls.cnot, live(&controls.cnot), true, percent, scale,
                )
            };
            destination(&response, &controls.cnot);
        }
        if mixing {
            let response = self.continuous_dial(
                mix_center,
                "SU3 MIXING",
                &controls.su3_mix,
                live(&controls.su3_mix),
                true,
                percent,
                scale,
            );
            destination(&response, &controls.su3_mix);
        } else if !compact {
            self.disabled_dial(mix_center, "SU3 MIXING", &controls.su3_mix, percent);
        }
    }

    fn disabled_dial(
        &self,
        center: (f32, f32),
        title: &str,
        param: &FloatParam,
        label: impl Fn(f32) -> String,
    ) {
        // Paint the saved setting without registering an edit or drop target.
        self.rotary(
            center,
            title,
            &label(param.unmodulated_plain_value()),
            param.unmodulated_normalized_value(),
            false,
            false,
            1.,
        );
        self.dim_dial(center);
    }

    fn dim_dial(&self, center: (f32, f32)) {
        self.painter.circle_filled(
            self.surface.point(center.0, center.1),
            49. * self.surface.scale,
            Color32::from_black_alpha(155),
        );
    }

    fn rotary(
        &self,
        center: (f32, f32),
        title: &str,
        value: &str,
        normalized: f32,
        stepped: bool,
        hovered: bool,
        scale: f32,
    ) {
        let size = Vec2::splat(DIAL * scale);
        if stepped {
            self.artwork(
                center,
                size,
                "stepped",
                include_bytes!("../assets/ultra-stepped-knob.png"),
            );
        } else {
            self.artwork(
                center,
                size,
                "wooden",
                include_bytes!("../assets/ultra-knob.png"),
            );
        }
        let point = self.surface.point(center.0, center.1);
        let (sin, cos) = (225. - 270. * normalized).to_radians().sin_cos();
        let direction = Vec2::new(cos, -sin) * self.surface.scale * scale;
        let (inner, outer) = if stepped { (15., 23.) } else { (21., 31.) };
        self.painter.line_segment(
            [point + direction * inner, point + direction * outer],
            Stroke::new(3. * self.surface.scale, IVORY),
        );
        if hovered {
            self.painter.circle_stroke(
                point,
                46. * self.surface.scale * scale,
                Stroke::new(self.surface.scale, BRASS),
            );
        }
        self.text((center.0, center.1 - DIAL_LABEL_OFFSET * scale), title, 11., IVORY);
        self.text((center.0, center.1 + DIAL_LABEL_OFFSET * scale), value, 11., IVORY);
    }

    fn toggle_dial(&self, center: (f32, f32), title: &str, value: f32, scale: f32) -> Response {
        let response = self.interaction(center, Vec2::splat(DIAL * scale), title, Sense::click());
        self.paint_toggle(center, title, value, scale, response.hovered());
        response
    }

    fn paint_toggle(&self, center: (f32, f32), title: &str, value: f32, scale: f32, hovered: bool) {
        self.artwork(
            center,
            Vec2::splat(DIAL * scale),
            "wooden",
            include_bytes!("../assets/ultra-knob.png"),
        );
        let color = if value > 0. { BRASS } else { DIM };
        self.painter.circle_stroke(
            self.surface.point(center.0, center.1),
            34. * self.surface.scale * scale,
            Stroke::new(
                if hovered { 2. } else { 1. } * self.surface.scale,
                color,
            ),
        );
        let label = if value == 0. {
            "OFF"
        } else if value == 1. {
            "ON"
        } else {
            "MIX"
        };
        self.text(center, label, 15. * scale.sqrt(), color);
        self.text((center.0, center.1 - DIAL_LABEL_OFFSET * scale), title, 11., IVORY);
    }

    fn continuous(
        &self,
        center: (f32, f32),
        title: &str,
        parameter: &FloatParam,
        live: Option<f32>,
        editable: bool,
        label: impl Fn(f32) -> String,
    ) -> Response {
        self.continuous_dial(center, title, parameter, live, editable, label, 1.)
    }

    fn continuous_dial(
        &self,
        center: (f32, f32),
        title: &str,
        parameter: &FloatParam,
        live: Option<f32>,
        editable: bool,
        label: impl Fn(f32) -> String,
        scale: f32,
    ) -> Response {
        let response = self.interaction(
            center,
            Vec2::splat(DIAL * scale),
            title,
            if editable {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        let base = parameter.unmodulated_normalized_value();
        let edited = if editable {
            self.edit_dial(&response, parameter, base, None)
        } else {
            None
        };
        let value = edited
            .map(|n| parameter.preview_plain(n))
            .or(live)
            .or_else(|| mirror_rack_modulation::ui::widget_offset(self.ui.ctx(), &response).map(|offset| if title == "CIRCUIT RATE" { parameter.preview_plain(parameter.preview_normalized(parameter.value() * (offset * 8.).exp2()).clamp(0., 1.)) } else { parameter.preview_plain((base + offset).clamp(0., 1.)) }))
            .unwrap_or_else(|| parameter.unmodulated_plain_value());
        self.rotary(
            center,
            title,
            &label(value),
            parameter.preview_normalized(value).clamp(0., 1.),
            false,
            response.hovered(),
            scale,
        );
        response.on_hover_text(if editable {
            "Drag up or right to adjust. Shift is fine adjustment. Double-click resets."
        } else {
            "MIDI controls circuit rate. Use Free or Lock to edit the circuit rate."
        })
    }

    fn transform<P: Param>(
        &self,
        center: (f32, f32),
        title: &str,
        knob: bool,
        amount: &FloatParam,
        gate: &P,
        off: P::Plain,
        on: P::Plain,
    ) where
        P::Plain: PartialEq,
    {
        self.scaled_transform(center, title, knob, amount, gate, off, on, 1.);
    }

    fn scaled_transform<P: Param>(
        &self,
        center: (f32, f32),
        title: &str,
        knob: bool,
        amount: &FloatParam,
        gate: &P,
        off: P::Plain,
        on: P::Plain,
        scale: f32,
    ) where
        P::Plain: PartialEq,
    {
        let enabled = gate.unmodulated_plain_value() == on;
        let previous = if enabled {
            amount.unmodulated_plain_value()
        } else {
            0.
        };
        if knob {
            let response =
                self.interaction(center, Vec2::splat(DIAL * scale), title, Sense::click_and_drag());
            let edit = self.edit_dial(&response, amount, previous, None);
            if !enabled && edit.is_some_and(|value| value > 0.) {
                set(self.setter, gate, on);
            }
            let value = edit.unwrap_or(previous);
            self.rotary(
                center,
                title,
                &percent(value),
                value,
                false,
                response.hovered(),
                scale,
            );
            response.on_hover_text("Drag to blend the transform with its unprocessed signal.");
        } else if self.toggle_dial(center, title, previous, scale).clicked() {
            if enabled && previous > 0. {
                set(self.setter, gate, off);
            } else {
                if amount.value() != 1. {
                    set(self.setter, amount, 1.);
                }
                if !enabled {
                    set(self.setter, gate, on);
                }
            }
        }
    }

    fn stepped(
        &self,
        center: (f32, f32),
        title: &str,
        param: &IntParam,
        count: i32,
        label: impl Fn(i32) -> String,
    ) {
        let response = self.interaction(center, Vec2::splat(DIAL), title, Sense::click_and_drag());
        let normalized = param.unmodulated_normalized_value();
        let edited = self.edit_dial(&response, param, normalized, Some(count));
        let value = edited
            .map_or(param.value(), |n| param.preview_plain(n))
            .clamp(0, count - 1);
        self.rotary(
            center,
            title,
            &label(value),
            param.preview_normalized(value),
            true,
            response.hovered(),
            1.,
        );
        response.on_hover_text("Click to advance one mode. Drag or scroll to choose a detent.");
    }

    fn edit_dial<P: Param>(
        &self,
        response: &Response,
        parameter: &P,
        base: f32,
        steps: Option<i32>,
    ) -> Option<f32> {
        let setter = self.setter?;
        let drag_id = response.id.with("value");
        if response.drag_started() {
            self.ui
                .ctx()
                .data_mut(|data| data.insert_temp(drag_id, base));
            setter.begin_set_parameter(parameter);
        }
        let mut result = None;
        if response.dragged() {
            let previous = self
                .ui
                .ctx()
                .data(|data| data.get_temp::<f32>(drag_id))
                .unwrap_or(base);
            let fine = self.ui.input(|input| input.modifiers.shift);
            let delta = response.drag_delta();
            let value =
                (previous + (delta.x - delta.y) / if fine { 1800. } else { 240. }).clamp(0., 1.);
            self.ui
                .ctx()
                .data_mut(|data| data.insert_temp(drag_id, value));
            setter.set_parameter(parameter, parameter.preview_plain(value));
            result = Some(value);
        } else if response.hovered() {
            let scroll = self.ui.input(|i| i.raw_scroll_delta.y);
            let value = if let Some(count) = steps {
                let denominator = (count - 1) as f32;
                let index = (base * denominator).round() as i32;
                if response.clicked() {
                    Some(((index + 1) % count) as f32 / denominator)
                } else if scroll != 0. {
                    Some((index as f32 + scroll.signum()).clamp(0., denominator) / denominator)
                } else {
                    None
                }
            } else if response.double_clicked() {
                Some(parameter.default_normalized_value())
            } else if scroll != 0. {
                let delta = match parameter.step_count() {
                    Some(steps) if steps > 0 => scroll.signum() / steps as f32,
                    _ => scroll * 0.001,
                };
                Some((base + delta).clamp(0., 1.))
            } else {
                None
            };
            if let Some(value) = value {
                set(Some(setter), parameter, parameter.preview_plain(value));
                result = Some(value);
            }
        }
        if response.drag_stopped() {
            setter.end_set_parameter(parameter);
        }
        result
    }
}

#[cfg(feature="rack-preview")]
#[path="rack_engine.rs"]
pub(crate) mod rack_engine;
