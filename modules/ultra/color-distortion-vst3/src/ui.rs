use crate::{
    mod_drag::Routing, ultra_params::BEND_RANGE_TARGET_START, Controls, DisplayState, InputSource,
    SynthesisMode,
};
use egui_baseview::egui::ecolor::{gamma_u8_from_linear_f32, linear_from_gamma};
use egui_baseview::egui::{self, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use ifs_dsp::{ColorEncoding, Processor, Snapshot};
use nih_plug::prelude::*;
use std::{collections::VecDeque, sync::atomic::Ordering};

#[path = "ultra_faceplate_ui.rs"]
mod ultra_faceplate_ui;

const IVORY: Color32 = Color32::from_rgb(226, 211, 179);
const DIM: Color32 = Color32::from_rgb(167, 155, 132);
const BRASS: Color32 = Color32::from_rgb(189, 153, 93);
const CLASSIC_KNOB_DIAMETER: f32 = 116.0;

pub struct UiState {
    pub ultra: bool,
    pub trigger_mode: i32,
    pub trigger_changed: bool,
    pub snapshot: Snapshot,
    pub mode: SynthesisMode,
    pub encoding: ColorEncoding,
    pub instrument: bool,
    last_mode: SynthesisMode,
    last_encoding: ColorEncoding,
    last_palette21: bool,
    palette_refresh_until: Option<f64>,
    ribbon: ColorRibbon,
    input_bar_color: Option<[f64; 3]>,
    last_frames: u64,
    last_visual_time: Option<f64>,
    pub(crate) texture: Option<egui::TextureHandle>,
    drag_values: [f32; 5],
    pub firmware_ui: crate::firmware_ui::State,
}
impl Default for UiState {
    fn default() -> Self {
        Self {
            ultra: false,
            trigger_mode: 0,
            trigger_changed: false,
            snapshot: Processor::new(48000.0).snapshot(),
            mode: SynthesisMode::Original,
            encoding: ColorEncoding::Rgb,
            instrument: cfg!(feature = "midi-instrument"),
            last_mode: SynthesisMode::Original,
            last_encoding: ColorEncoding::Rgb,
            last_palette21: false,
            palette_refresh_until: None,
            ribbon: ColorRibbon::default(),
            input_bar_color: None,
            last_frames: 0,
            last_visual_time: None,
            texture: None,
            drag_values: [0.0; 5],
            firmware_ui: Default::default(),
        }
    }
}

// This entire animation state belongs to the editor, never the audio thread.
// Another 8x magnification of the previous ten-interval ribbon viewport.
const VISIBLE_COLOR_INTERVALS: f64 = 10.0 / 8.0;
const RIBBON_COLOR_POINTS: usize = 4;
const VISUAL_SPEED_EASE_SECONDS: f64 = 0.6;
const PALETTE_REFRESH_SECONDS: f64 = 0.05;
const LIVE_COLOR_BLEND_START: f64 = 0.83;
const LIVE_COLOR_TIP_START: f64 = 0.94;
const LENS_SEGMENTS: usize = 180;
const LENS_COLOR_EASE_SECONDS: f64 = 0.30;
// A slow redraw or a resumed editor should never skip the visible transition.
const MAX_LENS_COLOR_STEP_SECONDS: f64 = 1.0 / 30.0;

#[derive(Clone, Copy, Default)]
struct LensColor {
    eased: [f32; 6],
    visible: [f32; 6],
}

struct ColorRibbon {
    colors: VecDeque<[f64; 6]>,
    phase: f64,
    speed: f64,
    lens: [LensColor; LENS_SEGMENTS + 1],
}
impl Default for ColorRibbon {
    fn default() -> Self {
        Self {
            colors: VecDeque::with_capacity(RIBBON_COLOR_POINTS),
            phase: 0.0,
            speed: 0.0,
            lens: [LensColor::default(); LENS_SEGMENTS + 1],
        }
    }
}
impl ColorRibbon {
    fn target_speed(rate: f32) -> f64 {
        let rate = if rate.is_finite() {
            rate.clamp(1.0, 4000.0) as f64
        } else {
            2.0
        };
        if rate < 2.0 {
            return 0.12 * rate / 2.0;
        }
        let throttle = (rate / 2.0).ln() / 2000.0_f64.ln();
        // Exponential acceleration across the logarithmic Circuit Rate knob.
        // Preserve the gentle minimum, with four times the previous maximum.
        let acceleration = (4.0_f64.powf(throttle) - 1.0) / 3.0;
        0.12 + 3.24 * acceleration
    }
    fn reset(&mut self, colors: [f64; 6], rate: f32) {
        // Keep the displayed colors through note, preset, and circuit resets.
        self.colors.clear();
        self.colors
            .extend(std::iter::repeat_n(colors, RIBBON_COLOR_POINTS));
        self.phase = 0.0;
        self.speed = Self::target_speed(rate);
    }
    fn advance(&mut self, colors: [f64; 6], rate: f32, dt: f64) {
        if self.colors.is_empty() {
            self.reset(colors, rate);
        }
        // Ignore long host stalls instead of visibly jumping across the ribbon.
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let target = Self::target_speed(rate);
        let decay = (-dt / VISUAL_SPEED_EASE_SECONDS).exp();
        // Integrate the eased velocity: motion is independent of redraw rate.
        self.phase +=
            target * dt + (self.speed - target) * VISUAL_SPEED_EASE_SECONDS * (1.0 - decay);
        self.speed = target + (self.speed - target) * decay;
        while self.phase >= 1.0 {
            self.phase -= 1.0;
            self.colors.pop_front();
            self.colors.push_back(colors);
        }
    }
    fn refresh_recent(&mut self, colors: [f64; 6]) {
        // Show a newly applied mode at the end of the lens without resetting
        // the oldest color or the scroll phase.
        for sample in self.colors.iter_mut().skip(1) {
            *sample = colors;
        }
    }
    fn color_at(&self, position: f64) -> [f64; 6] {
        if self.colors.is_empty() {
            return [0.0; 6];
        }
        let x = position.clamp(0.0, 1.0) * VISIBLE_COLOR_INTERVALS + self.phase;
        let index = (x.floor() as usize).min(self.colors.len() - 2);
        let t = (x - index as f64).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        std::array::from_fn(|c| self.colors[index][c] * (1.0 - t) + self.colors[index + 1][c] * t)
    }
    fn lens_color_at(&self, position: f64, current: Option<[f64; 6]>) -> [f64; 6] {
        let Some(current) = current.filter(|_| position > LIVE_COLOR_BLEND_START) else {
            return self.color_at(position);
        };
        if position >= LIVE_COLOR_TIP_START {
            return current;
        }
        let history = self.color_at(position);
        let t =
            (position - LIVE_COLOR_BLEND_START) / (LIVE_COLOR_TIP_START - LIVE_COLOR_BLEND_START);
        let blend = t * t * (3.0 - 2.0 * t);
        std::array::from_fn(|c| history[c] * (1.0 - blend) + current[c] * blend)
    }

    fn ease_lens_colors(&mut self, current: Option<[f64; 6]>, dt: f64) {
        let step = dt.min(MAX_LENS_COLOR_STEP_SECONDS) / LENS_COLOR_EASE_SECONDS;
        let decay = (-step).exp();
        let blend = (1.0 - decay) as f32;
        let carry = (step * decay) as f32;
        // Smooth the final history + live tip in linear light. Two cascaded
        // stages attenuate rapid contrast reversals while still tracking a new
        // color across the whole band. Integrate both stages over elapsed time.
        for segment in 0..=LENS_SEGMENTS {
            let position = segment as f64 / LENS_SEGMENTS as f64;
            let targets = self.lens_color_at(position, current);
            let color = &mut self.lens[segment];
            for (channel, target) in targets.into_iter().enumerate() {
                let target = linear_from_gamma(target.clamp(0.0, 1.0) as f32);
                let eased = &mut color.eased[channel];
                let visible = &mut color.visible[channel];
                *visible += (target - *visible) * blend + (*eased - target) * carry;
                *eased += (target - *eased) * blend;
            }
        }
    }

    fn displayed_color(&self, segment: usize, offset: usize) -> Color32 {
        let values = &self.lens[segment].visible;
        let [r, g, b] = [offset, offset + 1, offset + 2]
            .map(|channel| gamma_u8_from_linear_f32(values[channel]));
        Color32::from_rgb(r, g, b)
    }
}
impl UiState {
    fn animate_ribbon(&mut self, now: f64, rate: f32) {
        let dt = self.last_visual_time.map_or(0.0, |previous| now - previous);
        self.last_visual_time = Some(now);
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        if self.snapshot.frames < self.last_frames
            || self.mode != self.last_mode
            || self.encoding != self.last_encoding
        {
            self.last_mode = self.mode;
            self.last_encoding = self.encoding;
            self.ribbon.reset(self.snapshot.colors, rate);
        }
        self.last_frames = self.snapshot.frames;
        self.ribbon.advance(self.snapshot.colors, rate, dt);
        // Use the applied audio mode so the display follows automation and
        // recall without advancing ahead of the processor.
        let palette21 = self.ultra && self.snapshot.palette21;
        if palette21 != self.last_palette21 {
            self.last_palette21 = palette21;
            self.palette_refresh_until = Some(now + PALETTE_REFRESH_SECONDS);
        }
        if let Some(until) = self.palette_refresh_until {
            self.ribbon.refresh_recent(self.snapshot.colors);
            if now >= until {
                self.palette_refresh_until = None;
            }
        }
        self.ribbon
            .ease_lens_colors(palette21.then_some(self.snapshot.colors), dt);

        let code = self.snapshot.input_code;
        let target = [
            self.encoding.input_channel((code >> 16 & 255) as u8) * 255.0,
            self.encoding.input_channel((code >> 8 & 255) as u8) * 255.0,
            self.encoding.input_channel((code & 255) as u8) * 255.0,
        ];
        let color = self.input_bar_color.get_or_insert(target);
        let blend = 1.0 - (-dt / 0.8).exp();
        for i in 0..3 {
            color[i] += (target[i] - color[i]) * blend;
        }
    }
}

struct Surface {
    origin: Pos2,
    scale: f32,
}
impl Surface {
    fn point(&self, x: f32, y: f32) -> Pos2 {
        self.origin + Vec2::new(x, y) * self.scale
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.point(x, y), Vec2::new(w, h) * self.scale)
    }
    fn text(
        &self,
        p: &egui::Painter,
        x: f32,
        y: f32,
        text: impl ToString,
        size: f32,
        color: Color32,
    ) {
        p.text(
            self.point(x, y),
            egui::Align2::CENTER_CENTER,
            text.to_string(),
            FontId::proportional(size * self.scale),
            color,
        );
    }
}

pub fn draw(
    ctx: &egui::Context,
    state: &mut UiState,
    controls: &Controls,
    display: &DisplayState,
    setter: &ParamSetter,
    instrument: bool,
) {
    state.instrument = instrument;
    display.read(&mut state.snapshot, &mut state.mode, &mut state.encoding);
    draw_panel(ctx, state, controls, display, Some(setter), None);
}

pub(crate) fn draw_panel(
    ctx: &egui::Context,
    state: &mut UiState,
    controls: &Controls,
    display: &DisplayState,
    setter: Option<&ParamSetter>,
    modulation: Option<(&Routing<'_>, usize)>,
) {
    crate::firmware_ui::toolbar(ctx, &mut state.firmware_ui, controls, setter);
    if state.firmware_ui.open {
        ctx.request_repaint();
        crate::firmware_ui::workspace(ctx, &mut state.firmware_ui, controls, setter);
        return;
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::from_rgb(18, 19, 18)))
        .show(ctx, |ui| {
            draw_panel_in(ui, state, controls, display, setter, modulation)
        });
}

pub(crate) fn draw_panel_in(
    ui: &mut egui::Ui,
    state: &mut UiState,
    controls: &Controls,
    display: &DisplayState,
    setter: Option<&ParamSetter>,
    modulation: Option<(&Routing<'_>, usize)>,
) {
    let ctx = ui.ctx().clone();
    // The pinned backend moves delayed repaint deadlines on every timer tick.
    // This continuously animated editor must render on the current tick.
    ctx.request_repaint();
    if state.texture.is_none() {
        let bytes: &[u8] = if state.ultra {
            include_bytes!("../assets/ultra-wooden-panel.png")
        } else {
            include_bytes!("../assets/wooden-panel.png")
        };
        let image = image::load_from_memory(bytes)
            .expect("embedded Blender panel must be a validated PNG")
            .to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        state.texture = Some(ctx.load_texture(
            "Blender walnut instrument",
            egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
            egui::TextureOptions::LINEAR,
        ));
    }
    let manual_octave_scale = if state.ultra && state.trigger_mode != 1 {
        controls.octave_scale()
    } else {
        1.0
    };
    let manual_visual_rate = controls.visual_rate() * manual_octave_scale;
    let note_rate = f32::from_bits(display.midi_rate.load(Ordering::Relaxed));
    let visual_rate = if (if state.ultra {
        state.trigger_mode == 1
    } else {
        controls.midi_trigger.value()
    }) && note_rate.is_finite()
        && note_rate > 0.0
    {
        note_rate
    } else {
        manual_visual_rate
    };
    state.animate_ribbon(ctx.input(|i| i.time), visual_rate);
    let available = ui.max_rect();
    let scale = if state.ultra {
        1.0
    } else {
        (available.width() / 1000.0).min(available.height() / 740.0)
    };
    let size = if state.ultra {
        Vec2::new(1440.0, 980.0)
    } else {
        Vec2::new(1000.0, 740.0) * scale
    };
    let s = Surface {
        origin: if state.ultra {
            available.min
        } else {
            available.center() - size / 2.0
        },
        scale,
    };
    let p = ui.painter().clone();
    p.image(
        state.texture.as_ref().unwrap().id(),
        Rect::from_min_size(s.origin, size),
        Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
        Color32::WHITE,
    );

    if state.ultra {
        ultra_faceplate_ui::draw(ui, &s, state, controls, display, setter, modulation);
        return;
    }

    history_lens(&p, &s, 125.0, 235.0, &state.ribbon, 0);
    history_lens(&p, &s, 55.0, -55.0, &state.ribbon, 3);
    let su3 = controls.mode.value() == SynthesisMode::Su3;
    let midi = if state.ultra {
        state.trigger_mode == 1
    } else {
        controls.midi_trigger.value()
    };
    let locked = state.ultra && state.trigger_mode == 2;
    let active_notes = display.midi_notes.load(Ordering::Relaxed);
    let live_rate = f32::from_bits(display.midi_rate.load(Ordering::Relaxed));
    let qutrit_state = state.mode == SynthesisMode::Su3;
    constellation(&p, &s, &state.snapshot.amplitudes, qutrit_state);
    s.text(
        &p,
        223.0,
        133.5,
        format!(
            "{} · v{}",
            if state.instrument { "MIDI" } else { "AUDIO" },
            env!("CARGO_PKG_VERSION")
        ),
        9.0,
        DIM,
    );
    if button(ui, &p, &s, 60.0, 121.0, 110.0,
        if controls.mpe.value() { "MPE: ON" } else { "MPE: OFF" }, controls.mpe.value())
        .on_hover_text("Enable per-note pitch bend, pressure and CC74 timbre. Native host note tuning is also supported.")
        .clicked() {
        set(setter, &controls.mpe, !controls.mpe.value());
    }
    if button(ui, &p, &s, 302.0, 121.0, 190.0,
        if su3 { "ENGINE: SU(3)" } else { "ENGINE: ORIGINAL" }, su3)
        .on_hover_text("Switch engines. Each engine keeps its own settings and state; the audio crossfades over 20 ms.")
        .clicked() {
        set(setter, &controls.mode, if su3 { SynthesisMode::Original } else { SynthesisMode::Su3 });
    }
    let icosik = controls.icosik.value();
    if button(ui, &p, &s, 508.0, 121.0, 190.0,
        if icosik { "COLOR: ICOSIK" } else { "COLOR: RGB" }, icosik)
        .on_hover_text("Use Icosik for input, feedback, and audio readout in either engine. Switches crossfade over 20 ms without resetting the circuit.")
        .clicked() {
        set(setter, &controls.icosik, !icosik);
    }
    if button(
        ui,
        &p,
        &s,
        708.0,
        121.0,
        85.0,
        "SUBHEX",
        controls.subhex.value(),
    )
    .on_hover_text("Apply the independent Subhex output transform.")
    .clicked()
    {
        set(setter, &controls.subhex, !controls.subhex.value());
    }
    let dyn_mode = controls.dyn_mode.value();
    if button(
        ui,
        &p,
        &s,
        801.0,
        121.0,
        70.0,
        &if dyn_mode == 0 {
            "DYN: OFF".into()
        } else {
            format!("DYN: {dyn_mode}")
        },
        dyn_mode != 0,
    )
    .on_hover_text("Cycle DYN output transformations: Off, then modes 1–7.")
    .clicked()
    {
        set(setter, &controls.dyn_mode, (dyn_mode + 1) % 8);
    }
    let lab_mode = controls.lab_mode.value();
    if button(
        ui,
        &p,
        &s,
        879.0,
        121.0,
        70.0,
        &if lab_mode == 0 {
            "LAB: OFF".into()
        } else {
            format!("LAB: {lab_mode}")
        },
        lab_mode != 0,
    )
    .on_hover_text("Cycle LAB output transformations: Off, then modes 1–11.")
    .clicked()
    {
        set(setter, &controls.lab_mode, (lab_mode + 1) % 12);
    }
    if state.ultra {
        let anna = controls.anna.value();
        if button(ui, &p, &s, 772.0, 153.0, 70.0,
            if anna { "8D: ON" } else { "8D: OFF" }, anna)
            .on_hover_text("Spread red and blue apart, keeping green fixed. Applies after Subhex and before DYN and LAB.")
            .clicked() {
            set(setter, &controls.anna, !anna);
        }
        let order = controls.color_order.value().clamp(0, 5) as usize;
        let labels = ifs_dsp::ColorOrder::LABELS;
        if button(
            ui,
            &p,
            &s,
            850.0,
            153.0,
            99.0,
            &format!("ORDER: {}", labels[order]),
            order != 0,
        )
        .on_hover_text("Cycle the packed RGB byte order before Subhex, DYN and LAB.")
        .clicked()
        {
            set(
                setter,
                &controls.color_order,
                ((order + 1) % labels.len()) as i32,
            );
        }
        let moth_mode = controls.moth_mode.value().clamp(0, 2) as usize;
        let moth_label = crate::MOTH_MODES[moth_mode];
        if button(ui, &p, &s, 850.0, 185.0, 99.0,
            &format!("MOTH: {moth_label}"), moth_mode != 0)
            .on_hover_text("Moth Dance. Four color steps per circuit period. JI ends on full red. ET returns to the starting color.")
            .clicked() {
            set(setter, &controls.moth_mode, ((moth_mode + 1) % crate::MOTH_MODES.len()) as i32);
        }
        let palette21 = controls.palette21.value();
        if button(
            ui,
            &p,
            &s,
            850.0,
            217.0,
            99.0,
            if palette21 {
                "21 COLORS: ON"
            } else {
                "21 COLORS: OFF"
            },
            palette21,
        )
        .on_hover_text("Quantize the wet oscillator output to the nearest of 21 RGB colors.")
        .clicked()
        {
            set(setter, &controls.palette21, !palette21);
        }
    }
    s.text(
        &p,
        500.0,
        169.0,
        if qutrit_state {
            "FIELD / SU(3) QUTRIT"
        } else if controls.cnot.value() < 0.5 {
            "FIELD / CNOT OFF"
        } else {
            "FIELD / CNOT ON"
        },
        10.0,
        DIM,
    );
    s.text(
        &p,
        500.0,
        440.0,
        if qutrit_state {
            let q = &state.snapshot.amplitudes;
            format!(
                "R {:.0}%   G {:.0}%   B {:.0}%",
                (q[0] * q[0] + q[1] * q[1]) * 100.0,
                (q[2] * q[2] + q[3] * q[3]) * 100.0,
                (q[4] * q[4] + q[5] * q[5]) * 100.0
            )
        } else {
            format!("C  {:.3}", state.snapshot.concurrence)
        },
        10.0,
        DIM,
    );
    for (x, offset) in [(138.0, 0), (862.0, 3)] {
        let c = rgb(&state.snapshot.colors[offset..offset + 3]);
        s.text(
            &p,
            x,
            328.0,
            if state.encoding == ColorEncoding::Icosik {
                let v = &state.snapshot.colors[offset..offset + 3];
                format!(
                    "ICO {:03}/{:03}/{:03}",
                    (v[0] * 255.0).round() as u16,
                    (v[1] * 255.0).round() as u16,
                    (v[2] * 255.0).round() as u16
                )
            } else {
                format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
            },
            11.0,
            IVORY,
        );
    }
    let input_code = state.snapshot.input_code & 0x00ff_ffff;
    let bar = state.input_bar_color.unwrap_or([128.0, 0.0, 0.0]);
    let input_color = Color32::from_rgb(
        bar[0].round() as u8,
        bar[1].round() as u8,
        bar[2].round() as u8,
    );
    let input_label = if state.encoding == ColorEncoding::Icosik {
        let values = [16, 8, 0].map(|shift| {
            (state
                .encoding
                .input_channel((input_code >> shift & 255) as u8)
                * 255.0)
                .round() as u16
        });
        format!(
            "INPUT ICO {:03}/{:03}/{:03}",
            values[0], values[1], values[2]
        )
    } else {
        format!("INPUT  #{input_code:06X}")
    };
    s.text(&p, 500.0, 91.0, input_label, 10.0, IVORY);
    p.rect_filled(s.rect(442.0, 101.0, 116.0, 9.0), 3.0 * s.scale, BRASS);
    p.rect_filled(s.rect(443.0, 102.0, 114.0, 7.0), 2.0 * s.scale, input_color);
    let toggle_mode = controls.cnot_toggle_ui.value();
    if button(ui, &p, &s, 100.0, 494.0, 120.0,
        if locked { "RATE: LOCK" } else if midi { "RATE: MIDI" } else { "RATE: FREE" }, midi || locked)
        .on_hover_text("Free runs continuously at the knob rate. MIDI gates notes and follows their pitch. In Ultra, Lock gates notes at the manual circuit rate; note pitch and bend do not retune it.")
        .clicked() {
        if state.ultra {state.trigger_mode=(state.trigger_mode+1)%3;state.trigger_changed=true;}else{set(setter, &controls.midi_trigger, !midi);}
    }
    if midi || locked {
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(s.rect(235.0, 494.0, 155.0, 25.0)),
            |ui| {
                let mut voices = controls.voice_limit.value();
                egui::ComboBox::from_id_salt("voice-count")
                    .selected_text(format!("VOICES: {voices}"))
                    .width(145.0 * s.scale)
                    .show_ui(ui, |ui| {
                        for count in 1..=16 {
                            ui.selectable_value(
                                &mut voices,
                                count,
                                if count == 1 {
                                    "1 — Mono".into()
                                } else {
                                    format!("{count} voices")
                                },
                            );
                        }
                    });
                if voices != controls.voice_limit.value() {
                    set(setter, &controls.voice_limit, voices);
                }
            },
        );
        let low = display.midi_min_note.load(Ordering::Relaxed).min(127) as u8;
        let high = display.midi_max_note.load(Ordering::Relaxed).min(127) as u8;
        s.text(
            &p,
            160.0,
            476.0,
            format!(
                "{}–{} · {} VOICES",
                note_name(low),
                note_name(high),
                active_notes
            ),
            9.0,
            DIM,
        );
    }
    if state.ultra {
        let octave_down = controls.octave_down.value();
        if button(
            ui,
            &p,
            &s,
            399.0,
            494.0,
            42.0,
            if octave_down { "OCT −1" } else { "OCT 0" },
            octave_down,
        )
        .on_hover_text("Lower this oscillator by one octave in Free, MIDI, and Lock.")
        .clicked()
        {
            set(setter, &controls.octave_down, !octave_down);
        }
    }
    if !su3 && button(ui, &p, &s, 447.0, 494.0, 106.0,
        if toggle_mode { "MODE: TOGGLE" } else { "MODE: KNOB" }, toggle_mode)
        .on_hover_text("Switch CNOT between a crossfade knob and an on/off button. Existing automation is preserved.")
        .clicked()
    {
        set(setter, &controls.cnot_toggle_ui, !toggle_mode);
    }
    let live_output = display.live_output_level();
    if su3 {
        let wet = compact_control(
            ui,
            &s,
            &controls.su3_wet,
            "DRY / WET",
            100.0,
            441.0,
            setter,
            None,
        );
        let output = compact_control(
            ui,
            &s,
            &controls.su3_level,
            "OUTPUT",
            730.0,
            486.0,
            setter,
            live_output,
        );
        if let Some((routing, bank)) = modulation {
            let start = 1 + bank * 8;
            routing.destination(ui, &wet, start + 5);
            routing.destination(ui, &output, start + 6);
        }
    }
    let knobs = if su3 {
        [
            (&controls.su3_rate, "CIRCUIT RATE"),
            (&controls.su3_feedback, "FEEDBACK"),
            (&controls.su3_mix, "MIXING"),
            (&controls.su3_twist, "PHASE TWIST"),
            (&controls.su3_drive, "INPUT INFLUENCE"),
        ]
    } else {
        [
            (&controls.rate, "CIRCUIT RATE"),
            (&controls.feedback, "FEEDBACK"),
            (&controls.cnot, "CNOT"),
            (&controls.wet, "DRY / WET"),
            (&controls.gain, "OUTPUT"),
        ]
    };
    let targets = if su3 { [0, 1, 2, 3, 4] } else { [0, 1, 2, 5, 6] };
    for (i, ((param, title), target)) in knobs.into_iter().zip(targets).enumerate() {
        let response = if i == 2 && toggle_mode && !su3 {
            cnot_toggle(ui, &p, &s, param, setter)
        } else {
            let live_value = match i {
                0 if midi => Some(if active_notes > 0 { live_rate } else { 0.0 }),
                4 if !su3 => live_output,
                _ => None,
            };
            knob(
                ui,
                &p,
                &s,
                state,
                i,
                param,
                title,
                setter,
                live_value,
                manual_octave_scale,
            )
        };
        if let Some((routing, bank)) = modulation {
            routing.knob_destination(ui, &response, 1 + bank * 8 + target);
        }
    }
    // Discrete controls are compact inset buttons, outside the state well.
    s.text(&p, 109.0, 694.0, "INPUT", 10.0, DIM);
    for (i, (source, label)) in [
        (InputSource::Mid, "MID"),
        (InputSource::Left, "LEFT"),
        (InputSource::Right, "RIGHT"),
        (InputSource::Side, "SIDE"),
    ]
    .into_iter()
    .enumerate()
    {
        if button(
            ui,
            &p,
            &s,
            148.0 + i as f32 * 54.0,
            681.0,
            50.0,
            label,
            controls.source.value() == source,
        )
        .clicked()
        {
            set(setter, &controls.source, source);
        }
    }
    if button(ui, &p, &s, 479.0, 681.0, 84.0, "RESET", false).clicked() {
        display.reset_requested.store(true, Ordering::Relaxed);
        state
            .ribbon
            .reset(state.snapshot.colors, manual_visual_rate);
    }
    if button(
        ui,
        &p,
        &s,
        578.0,
        681.0,
        85.0,
        "BYPASS",
        controls.bypass.value(),
    )
    .clicked()
    {
        set(setter, &controls.bypass, !controls.bypass.value());
    }
    s.text(&p, 793.0, 683.0, "OUTPUT", 8.0, DIM);
    let meter = s.rect(730.0, 695.0, 126.0, 3.0);
    p.rect_filled(meter, 1.0, Color32::from_rgb(24, 22, 18));
    p.rect_filled(
        Rect::from_min_size(
            meter.min,
            Vec2::new(
                meter.width() * state.snapshot.peak.clamp(0.0, 1.0) as f32,
                meter.height(),
            ),
        ),
        1.0,
        BRASS,
    );
    let bend = bend_control(ui, &s, &controls.bend_range, "BEND", (100., 713.), setter);
    let mpe_bend = bend_control(ui, &s, &controls.mpe_bend_range, "MPE BEND", (575., 713.), setter);
    if let Some((routing, bank)) = modulation {
        let start = BEND_RANGE_TARGET_START + bank * 2;
        routing.destination(ui, &bend, start);
        routing.destination(ui, &mpe_bend, start + 1);
    }
}

fn rgb(v: &[f64]) -> Color32 {
    Color32::from_rgb(
        (v[0].clamp(0.0, 1.0) * 255.0) as u8,
        (v[1].clamp(0.0, 1.0) * 255.0) as u8,
        (v[2].clamp(0.0, 1.0) * 255.0) as u8,
    )
}
fn set<P: Param>(setter: Option<&ParamSetter>, param: &P, value: P::Plain) {
    if let Some(setter) = setter {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
    }
}
fn history_lens(
    p: &egui::Painter,
    s: &Surface,
    start: f32,
    end: f32,
    ribbon: &ColorRibbon,
    offset: usize,
) {
    // The new 70 px color aperture is over four times the old 15 px swatch.
    // Slightly elliptical channels occupy more of the face without shrinking
    // the central state display. Geometry matches the Blender model.
    let point = |fraction: f32, radius: f32| {
        let a = (start + (end - start) * fraction).to_radians();
        s.point(500.0 + radius * a.cos(), 305.0 - radius * 0.85 * a.sin())
    };
    // Shared vertices interpolate the magnified colors across the surface,
    // avoiding hard stripe edges and reducing geometry versus the old bars.
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve((LENS_SEGMENTS + 1) * 4);
    mesh.indices.reserve(LENS_SEGMENTS * 18);
    for i in 0..=LENS_SEGMENTS {
        let u = i as f64 / LENS_SEGMENTS as f64;
        let color = ribbon.displayed_color(i, offset);
        let a = (start + (end - start) * (0.012 + 0.976 * u as f32)).to_radians();
        let (sin, cos) = a.sin_cos();
        for (radius, shade) in [(235.0, 0.65), (248.0, 1.0), (292.0, 1.0), (305.0, 0.65)] {
            mesh.colored_vertex(
                s.point(500.0 + radius * cos, 305.0 - radius * 0.85 * sin),
                color.gamma_multiply(shade),
            );
        }
        if i > 0 {
            let base = (i as u32 - 1) * 4;
            for row in 0..3 {
                let k = base + row;
                mesh.add_triangle(k, k + 4, k + 1);
                mesh.add_triangle(k + 4, k + 5, k + 1);
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
    for radius in [236.0, 304.0] {
        let points = (0..=100)
            .map(|i| point(0.012 + 0.976 * i as f32 / 100.0, radius))
            .collect();
        p.add(egui::Shape::line(
            points,
            Stroke::new(0.8 * s.scale, Color32::from_white_alpha(32)),
        ));
    }
}
fn constellation(p: &egui::Painter, s: &Surface, values: &[f64; 8], qutrit: bool) {
    let center = s.point(500.0, 305.0);
    let r = 119.0 * s.scale;
    let grid = Color32::from_rgb(44, 63, 60);
    for fraction in [0.5, 1.0] {
        p.circle_stroke(center, r * fraction, Stroke::new(0.8 * s.scale, grid));
    }
    for axis in [Vec2::X, Vec2::Y] {
        p.line_segment(
            [center - axis * r, center + axis * r],
            Stroke::new(0.6 * s.scale, grid),
        );
    }
    let colors = [
        Color32::from_rgb(114, 222, 214),
        Color32::from_rgb(206, 225, 133),
        Color32::from_rgb(210, 167, 239),
        Color32::from_rgb(244, 180, 125),
    ];
    let points: [Pos2; 4] = std::array::from_fn(|i| {
        center + Vec2::new(values[i * 2] as f32, -values[i * 2 + 1] as f32) * r
    });
    let count = if qutrit { 3 } else { 4 };
    for i in 0..count {
        for j in i + 1..count {
            p.line_segment(
                [points[i], points[j]],
                Stroke::new(
                    0.6 * s.scale,
                    Color32::from_rgba_unmultiplied(140, 185, 172, 45),
                ),
            );
        }
        p.line_segment(
            [center, points[i]],
            Stroke::new(1.4 * s.scale, colors[i].gamma_multiply(0.65)),
        );
        p.circle_filled(points[i], 7.0 * s.scale, colors[i].gamma_multiply(0.12));
        p.circle_filled(points[i], 3.5 * s.scale, colors[i]);
        p.text(
            points[i]
                + Vec2::new(
                    if i < 2 { 12.0 } else { -17.0 },
                    if i % 2 == 0 { -12.0 } else { 12.0 },
                ) * s.scale,
            egui::Align2::CENTER_CENTER,
            if qutrit {
                ["R", "G", "B", ""][i]
            } else {
                ["00", "01", "10", "11"][i]
            },
            FontId::monospace(10.0 * s.scale),
            colors[i],
        );
    }
    s.text(p, 637.0, 305.0, "Re", 9.0, DIM);
    s.text(p, 500.0, 177.0, "", 9.0, DIM);
}
fn button(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    s: &Surface,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    active: bool,
) -> egui::Response {
    let rect = s.rect(x, y, w, 25.0);
    let response = ui.interact(rect, ui.id().with(label), Sense::click());
    p.rect_filled(
        rect,
        3.0,
        if response.hovered() {
            Color32::from_rgb(56, 49, 37)
        } else {
            Color32::from_rgb(26, 26, 23)
        },
    );
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(
            0.7 * s.scale,
            if active {
                BRASS
            } else {
                Color32::from_rgb(81, 65, 44)
            },
        ),
        egui::StrokeKind::Inside,
    );
    s.text(
        p,
        x + w / 2.0,
        y + 12.5,
        label,
        9.0,
        if active { IVORY } else { DIM },
    );
    response
}
fn compact_control(
    ui: &mut egui::Ui,
    s: &Surface,
    param: &FloatParam,
    title: &str,
    x: f32,
    y: f32,
    setter: Option<&ParamSetter>,
    live_value: Option<f32>,
) -> egui::Response {
    let rect = s.rect(x, y, 170.0, 32.0);
    let max = param.preview_plain(1.0);
    let base = param.unmodulated_plain_value();
    let mut value = live_value.unwrap_or(base).clamp(0.0, max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(title), |ui| {
        ui.visuals_mut().override_text_color = Some(IVORY);
        let response = ui.add(
            egui::Slider::new(&mut value, 0.0..=max)
                .text(title)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
        );
        let response = if live_value.is_some() {
            response.on_hover_text(format!(
                "Live output. Drag to set the base level ({:.1}%).",
                base * 100.0
            ))
        } else {
            response
        };
        if let Some(setter) = setter {
            if response.drag_started() {
                setter.begin_set_parameter(param);
            }
            if response.changed() {
                if !response.dragged() {
                    setter.begin_set_parameter(param);
                }
                setter.set_parameter(param, value);
                if !response.dragged() {
                    setter.end_set_parameter(param);
                }
            }
            if response.drag_stopped() {
                setter.end_set_parameter(param);
            }
        }
        response
    })
    .inner
}

fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", NAMES[(note % 12) as usize], note as i16 / 12 - 1)
}

fn bend_control(
    ui: &mut egui::Ui,
    s: &Surface,
    param: &FloatParam,
    title: &str,
    (x, y): (f32, f32),
    setter: Option<&ParamSetter>,
) -> egui::Response {
    let rect = s.rect(x, y, 320.0, 24.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(title), |ui| {
        bend_slider(ui, param, title, setter)
    })
    .inner
}

pub(crate) fn bend_slider(
    ui: &mut egui::Ui,
    param: &FloatParam,
    title: &str,
    setter: Option<&ParamSetter>,
) -> egui::Response {
    let mut value = param.unmodulated_plain_value();
    ui.visuals_mut().override_text_color = Some(DIM);
    let response = ui
        .add(
            egui::Slider::new(&mut value, param.preview_plain(0.0)..=param.preview_plain(1.0))
                .step_by(1.0)
                .suffix(" st")
                .text(title),
        )
        .on_hover_text("Pitch-bend range in semitones. MIDI RPN bend-range messages can override this for individual channels.");
    if let Some(setter) = setter {
        if response.drag_started() {
            setter.begin_set_parameter(param);
        }
        if response.changed() {
            if !response.dragged() {
                setter.begin_set_parameter(param);
            }
            setter.set_parameter(param, value);
            if !response.dragged() {
                setter.end_set_parameter(param);
            }
        }
        if response.drag_stopped() {
            setter.end_set_parameter(param);
        }
    }
    response
}

fn cnot_toggle(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    s: &Surface,
    param: &FloatParam,
    setter: Option<&ParamSetter>,
) -> egui::Response {
    let response = ui.interact(
        s.rect(458.0, 554.0, 84.0, 84.0),
        ui.id().with("cnot-toggle"),
        Sense::click(),
    );
    let value = param.unmodulated_plain_value();
    if response.clicked() {
        set(setter, param, if value >= 0.5 { 0.0 } else { 1.0 });
    }
    let label = if value <= 0.0 {
        "OFF"
    } else if value >= 1.0 {
        "ON"
    } else {
        "MIX"
    };
    let center = s.point(500.0, 596.0);
    p.circle_stroke(
        center,
        34.0 * s.scale,
        Stroke::new(
            if response.hovered() { 2.0 } else { 1.0 } * s.scale,
            if value >= 0.5 { BRASS } else { DIM },
        ),
    );
    s.text(p, 500.0, 535.0, "CNOT", 11.0, IVORY);
    s.text(
        p,
        500.0,
        596.0,
        label,
        15.0,
        if value >= 0.5 { IVORY } else { DIM },
    );
    s.text(
        p,
        500.0,
        659.0,
        format!("{:.1} %", value * 100.0),
        13.0,
        IVORY,
    );
    response.on_hover_text("Click to switch CNOT fully off or on. MIX indicates an intermediate preset or automation value.")
}

fn knob(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    s: &Surface,
    state: &mut UiState,
    index: usize,
    param: &FloatParam,
    title: &str,
    setter: Option<&ParamSetter>,
    live_value: Option<f32>,
    manual_octave_scale: f32,
) -> egui::Response {
    let x = 160.0 + index as f32 * 170.0;
    let rect = Rect::from_center_size(
        s.point(x, 596.0),
        Vec2::splat(CLASSIC_KNOB_DIAMETER * s.scale),
    );
    let follows_pitch = index == 0 && live_value.is_some();
    let response = ui.interact(
        rect,
        ui.id().with((index, title)),
        if follows_pitch {
            Sense::hover()
        } else {
            Sense::click_and_drag()
        },
    );
    let mut normalized = param.unmodulated_normalized_value();
    let mut editing_base = false;
    if let Some(setter) = setter.filter(|_| !follows_pitch) {
        if response.drag_started() {
            state.drag_values[index] = normalized;
            setter.begin_set_parameter(param);
        }
        if response.dragged() {
            editing_base = true;
            // Use per-frame movement so Shift can change sensitivity mid-drag.
            let (delta, fine) = ui.input(|i| (i.pointer.delta(), i.modifiers.shift));
            state.drag_values[index] = (state.drag_values[index]
                + (delta.x - delta.y) / (s.scale * if fine { 1800.0 } else { 240.0 }))
            .clamp(0.0, 1.0);
            normalized = state.drag_values[index];
            setter.set_parameter(param, param.preview_plain(normalized));
        }
        if response.drag_stopped() {
            setter.end_set_parameter(param);
        }
        if response.double_clicked() {
            editing_base = true;
            normalized = param.default_normalized_value();
            set(Some(setter), param, param.default_plain_value());
        }
        if response.hovered() && !response.dragged() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                editing_base = true;
                normalized = (normalized + scroll * 0.001).clamp(0.0, 1.0);
                set(Some(setter), param, param.preview_plain(normalized));
            }
        }
    }
    if let Some(value) = live_value.filter(|_| !editing_base) {
        normalized = param.preview_normalized(value).clamp(0.0, 1.0);
    }
    let angle = (225.0 - 270.0 * normalized).to_radians();
    let v = Vec2::new(angle.cos(), -angle.sin());
    let center = s.point(x, 596.0);
    p.line_segment(
        [center + v * 21.0 * s.scale, center + v * 31.0 * s.scale],
        Stroke::new(3.0 * s.scale, IVORY),
    );
    if response.hovered() {
        p.circle_stroke(center, 46.0 * s.scale, Stroke::new(1.0 * s.scale, BRASS));
    }
    s.text(p, x, 535.0, title, 11.0, IVORY);
    let value = param.preview_plain(normalized);
    let text = if follows_pitch && live_value == Some(0.0) {
        "WAITING FOR NOTE".to_string()
    } else if index == 0 {
        let rate = if follows_pitch && state.ultra {
            live_value.unwrap_or(value)
        } else {
            value * manual_octave_scale
        };
        format!("{rate:.1} Hz")
    } else if title == "PHASE TWIST" {
        format!("{:+.1} %", value * 100.0)
    } else {
        format!("{:.1} %", value * 100.0)
    };
    s.text(p, x, 659.0, text, 13.0, IVORY);
    response.on_hover_text(if follows_pitch {
        "MIDI controls circuit rate. Change to RATE: FREE to use this knob.".to_string()
    } else if index == 0 && manual_octave_scale < 1.0 {
        "Drag to set the base circuit rate. Octave Down halves the displayed rate.".to_string()
    } else if live_value.is_some() {
        format!("Live output. Drag to set the base level ({:.1}%).", param.unmodulated_plain_value() * 100.0)
    } else {
        format!("{title}: drag up or right to increase. Shift = fine adjustment. Double-click = default. Scroll to adjust.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct TestHost(std::sync::Mutex<Vec<(u8, f32)>>);
    impl GuiContext for TestHost {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            true
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {
            self.0.lock().unwrap().push((0, 0.0));
        }
        unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, value: f32) {
            self.0.lock().unwrap().push((1, value));
        }
        unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {
            self.0.lock().unwrap().push((2, 0.0));
        }
        fn get_state(&self) -> PluginState {
            PluginState {
                version: "test".into(),
                params: Default::default(),
                fields: Default::default(),
            }
        }
        fn set_state(&self, _: PluginState) {}
    }
    #[test]
    fn removable_faceplate_exposes_live_ports_and_parameter_gestures() {
        let controls = Controls::default();
        let display = DisplayState::default();
        let mut state = UiState::default();
        let ctx = egui::Context::default();
        let host = TestHost::default();
        let setter = ParamSetter::new(&host);
        let mut tick = 0;
        let mut frame = |state: &mut UiState, pos: Pos2, pressed: Option<bool>| {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            let output = ctx.run(
                egui::RawInput {
                    time: Some(tick as f64 / 60.0),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 740.0))),
                    events,
                    ..Default::default()
                },
                |ctx| draw_panel(ctx, state, &controls, &display, Some(&setter), None),
            );
            tick += 1;
            output
        };
        frame(&mut state, Pos2::ZERO, None);
        frame(&mut state, Pos2::ZERO, None);
        for pressed in [None, Some(true), Some(false)] {
            frame(&mut state, egui::pos2(70., 22.), pressed);
        }
        assert!(state.firmware_ui.open);
        let output = frame(&mut state, Pos2::ZERO, None);
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"MODULE 1"));
        assert!(labels.contains(&"OUTPUT / FEEDBACK"));
        assert!(labels.contains(&"Connect a module to an output or feedback to hear it."));
        // Hit the rendered output port of module 1, then the actual left output
        // input. The latter must issue a real host automation gesture for source 6.
        let circles: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Circle(c) if c.radius == 6.5 => Some(c.center),
                _ => None,
            })
            .collect();
        let module_port = *circles
            .iter()
            .filter(|p| (p.x - 430.).abs() < 0.1)
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .expect("module output port");
        let left_output = *circles
            .iter()
            .filter(|p| (p.x - 755.).abs() < 0.1)
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .expect("left output port");
        for target in [module_port, left_output] {
            for pressed in [None, Some(true), Some(false)] {
                frame(&mut state, target, pressed);
            }
        }
        assert_eq!(
            *host.0.lock().unwrap(),
            vec![(0, 0.), (1, 6.0 / 9.0), (2, 0.)]
        );
    }

    #[test]
    fn audio_and_instrument_show_all_modes_and_midi_voice_selector() {
        for instrument in [false, true] {
            let controls = Controls {
                midi_trigger: BoolParam::new("MIDI triggered circuit", true),
                ..Controls::default()
            };
            let display = DisplayState::default();
            let mut state = UiState {
                instrument,
                ..UiState::default()
            };
            let ctx = egui::Context::default();
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 740.))),
                    ..Default::default()
                },
                |ctx| draw_panel(ctx, &mut state, &controls, &display, None, None),
            );
            let labels: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text()),
                    _ => None,
                })
                .collect();
            for label in [
                "ENGINE: ORIGINAL",
                "COLOR: RGB",
                "SUBHEX",
                "DYN: OFF",
                "LAB: OFF",
                "RATE: MIDI",
                "VOICES: 16",
            ] {
                assert!(
                    labels.contains(&label),
                    "missing {label}, instrument={instrument}"
                );
            }
            assert!(!labels.iter().any(|label| label.starts_with("21 COLORS: ")));
            assert!(!labels.iter().any(|label| label.starts_with("OCT ")));
        }
    }

    #[test]
    fn ultra_octave_toggle_sends_host_gestures_in_all_rate_modes() {
        for (trigger_mode, rate_label) in ["RATE: FREE", "RATE: MIDI", "RATE: LOCK"]
            .into_iter()
            .enumerate()
        {
            for enabled in [false, true] {
                let controls = Controls {
                    octave_down: BoolParam::new("Octave Down", enabled),
                    rate: FloatParam::new(
                        "Circuit Rate",
                        2.0,
                        FloatRange::Linear {
                            min: 2.0,
                            max: 4000.0,
                        },
                    ),
                    ..Controls::default()
                };
                let mut state = UiState {
                    ultra: true,
                    trigger_mode: trigger_mode as i32,
                    ..UiState::default()
                };
                let display = DisplayState::default();
                display.midi_notes.store(1, Ordering::Relaxed);
                let note_rate: f32 = if enabled { 110.0 } else { 220.0 };
                display
                    .midi_rate
                    .store(note_rate.to_bits(), Ordering::Relaxed);
                let ctx = egui::Context::default();
                let host = TestHost::default();
                let setter = ParamSetter::new(&host);
                let pos = Pos2::new(161.0, 105.0);
                let octave_label = if enabled { "OCT −1" } else { "OCT 0" };
                let frequency_label = match (trigger_mode, enabled) {
                    (1, true) => "110.0 Hz",
                    (1, false) => "220.0 Hz",
                    (_, true) => "1.0 Hz",
                    (_, false) => "2.0 Hz",
                };
                for pressed in [None, Some(true), Some(false)] {
                    let mut events = vec![egui::Event::PointerMoved(pos)];
                    if let Some(pressed) = pressed {
                        events.push(egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        });
                    }
                    let output = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                Pos2::ZERO,
                                Vec2::new(1440., 980.),
                            )),
                            max_texture_side: Some(4096),
                            events,
                            ..Default::default()
                        },
                        |ctx| draw_panel(ctx, &mut state, &controls, &display, Some(&setter), None),
                    );
                    let labels: Vec<_> = output
                        .shapes
                        .iter()
                        .filter_map(|shape| match &shape.shape {
                            egui::Shape::Text(text) => Some(text.galley.text()),
                            _ => None,
                        })
                        .collect();
                    assert!(labels.contains(&rate_label));
                    assert!(labels.contains(&octave_label));
                    assert!(labels.contains(&frequency_label));
                    assert_eq!(labels.contains(&"VOICES: 16"), trigger_mode != 0);
                }
                assert!(!state.trigger_changed);
                assert_eq!(
                    *host.0.lock().unwrap(),
                    vec![(0, 0.0), (1, if enabled { 0.0 } else { 1.0 }), (2, 0.0)]
                );
            }
        }
    }

    #[test]
    fn ultra_palette_toggle_shows_state_and_sends_host_gesture() {
        for enabled in [false, true] {
            let controls = Controls {
                palette21: BoolParam::new("21 Colors", enabled),
                ..Controls::default()
            };
            let display = DisplayState::default();
            let mut state = UiState {
                ultra: true,
                encoding: ColorEncoding::Icosik,
                ..UiState::default()
            };
            state.snapshot.palette21 = enabled;
            state.snapshot.colors = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
            let ctx = egui::Context::default();
            let host = TestHost::default();
            let setter = ParamSetter::new(&host);
            let pos = Pos2::new(203.0, 645.0);
            let label = if enabled { "ON" } else { "OFF" };
            for pressed in [None, Some(true), Some(false)] {
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440., 980.))),
                        max_texture_side: Some(4096),
                        events,
                        ..Default::default()
                    },
                    |ctx| draw_panel(ctx, &mut state, &controls, &display, Some(&setter), None),
                );
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some(text.galley.text()),
                        _ => None,
                    })
                    .collect();
                assert!(labels.contains(&"21 COLORS"));
                assert!(output.shapes.iter().any(|shape| match &shape.shape {
                    egui::Shape::Text(text) => {
                        let center = text.pos + text.galley.size() * 0.5;
                        text.galley.text() == label && center.distance(pos) < 1.0
                    }
                    _ => false,
                }));
                assert!(labels.iter().any(|label| label.starts_with("INPUT ICO ")));
                assert!(labels.contains(&if enabled {
                    "#000000"
                } else {
                    "ICO 000/000/000"
                }));
                assert!(labels.contains(&if enabled {
                    "#FFFFFF"
                } else {
                    "ICO 255/255/255"
                }));
            }
            assert_eq!(
                *host.0.lock().unwrap(),
                vec![(0, 0.0), (1, if enabled { 0.0 } else { 1.0 }), (2, 0.0)]
            );
        }
    }

    #[test]
    fn midi_rate_mode_is_automatable_and_displays_keyboard_bounds() {
        for enabled in [false, true] {
            let controls = Controls {
                midi_trigger: BoolParam::new("MIDI triggered circuit", enabled),
                ..Controls::default()
            };
            let display = DisplayState::default();
            display.midi_max_note.store(95, Ordering::Relaxed);
            let mut state = UiState::default();
            let ctx = egui::Context::default();
            let host = TestHost::default();
            let setter = ParamSetter::new(&host);
            for (tick, pressed) in [None, Some(true), Some(false)].into_iter().enumerate() {
                let pos = egui::pos2(160.0, 506.0);
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
                let output = ctx.run(
                    egui::RawInput {
                        time: Some(tick as f64 / 60.0),
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1000.0, 740.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| draw_panel(ctx, &mut state, &controls, &display, Some(&setter), None),
                );
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some(text.galley.text()),
                        _ => None,
                    })
                    .collect();
                assert!(labels.contains(&if enabled { "RATE: MIDI" } else { "RATE: FREE" }));
                if enabled {
                    assert!(labels.contains(&"C-1–B6 · 0 VOICES"));
                    assert!(labels.contains(&"WAITING FOR NOTE"));
                }
            }
            assert_eq!(
                *host.0.lock().unwrap(),
                vec![(0, 0.0), (1, if enabled { 0.0 } else { 1.0 }), (2, 0.0)]
            );
        }
    }

    #[test]
    fn color_toggle_has_host_gestures_in_both_engines_and_shows_ico_values() {
        for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
            for enabled in [false, true] {
                let controls = Controls {
                    mode: EnumParam::new("Engine", mode),
                    icosik: BoolParam::new("Icosik color encoding", enabled),
                    ..Controls::default()
                };
                let mut state = UiState {
                    mode,
                    encoding: controls.color_encoding(),
                    ..UiState::default()
                };
                state.snapshot.colors = [100.0 / 255.0; 6];
                state.snapshot.input_code = 0x00a0a0;
                let ctx = egui::Context::default();
                let host = TestHost::default();
                let setter = ParamSetter::new(&host);
                for (tick, pressed) in [None, Some(true), Some(false)].into_iter().enumerate() {
                    let pos = egui::pos2(603.0, 133.0);
                    let mut events = vec![egui::Event::PointerMoved(pos)];
                    if let Some(pressed) = pressed {
                        events.push(egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        });
                    }
                    let output = ctx.run(
                        egui::RawInput {
                            time: Some(tick as f64 / 60.0),
                            screen_rect: Some(Rect::from_min_size(
                                Pos2::ZERO,
                                Vec2::new(1000.0, 740.0),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            draw_panel(
                                ctx,
                                &mut state,
                                &controls,
                                &DisplayState::default(),
                                Some(&setter),
                                None,
                            )
                        },
                    );
                    let labels: Vec<_> = output
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            egui::Shape::Text(t) => Some(t.galley.text()),
                            _ => None,
                        })
                        .collect();
                    assert!(labels.contains(&if enabled {
                        "COLOR: ICOSIK"
                    } else {
                        "COLOR: RGB"
                    }));
                    if enabled {
                        assert!(labels.contains(&"INPUT ICO 000/100/100"));
                        assert!(labels.contains(&"ICO 100/100/100"));
                    }
                }
                assert_eq!(
                    *host.0.lock().unwrap(),
                    vec![(0, 0.0), (1, if enabled { 0.0 } else { 1.0 }), (2, 0.0)]
                );
            }
        }
    }

    #[test]
    fn mode_button_uses_host_gestures_and_su3_has_correct_controls_and_state_labels() {
        for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
            let controls = Controls {
                mode: EnumParam::new("Engine", mode),
                ..Controls::default()
            };
            let mut state = UiState {
                mode,
                ..UiState::default()
            };
            let ctx = egui::Context::default();
            let host = TestHost::default();
            let setter = ParamSetter::new(&host);
            for (tick, pressed) in [None, Some(true), Some(false)].into_iter().enumerate() {
                let pos = egui::pos2(397.0, 133.0);
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
                let output = ctx.run(
                    egui::RawInput {
                        time: Some(tick as f64 / 60.0),
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1000.0, 740.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        draw_panel(
                            ctx,
                            &mut state,
                            &controls,
                            &DisplayState::default(),
                            Some(&setter),
                            None,
                        )
                    },
                );
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some(t.galley.text()),
                        _ => None,
                    })
                    .collect();
                if mode == SynthesisMode::Su3 {
                    for label in [
                        "ENGINE: SU(3)",
                        "MIXING",
                        "PHASE TWIST",
                        "INPUT INFLUENCE",
                        "FIELD / SU(3) QUTRIT",
                        "R",
                        "G",
                        "B",
                    ] {
                        assert!(labels.contains(&label), "missing {label}");
                    }
                    assert!(!labels.contains(&"CNOT"));
                } else {
                    assert!(labels.contains(&"CNOT"));
                }
            }
            assert_eq!(
                *host.0.lock().unwrap(),
                vec![
                    (0, 0.0),
                    (
                        1,
                        if mode == SynthesisMode::Original {
                            1.0
                        } else {
                            0.0
                        }
                    ),
                    (2, 0.0)
                ]
            );
        }
    }

    #[test]
    fn ribbon_motion_is_refresh_independent_and_rate_responsive() {
        for rate in [2.0, 220.0, 4000.0] {
            let expected = ColorRibbon::target_speed(rate) * 0.5;
            for hz in [30, 60, 120, 240] {
                let mut ribbon = ColorRibbon::default();
                ribbon.reset([0.5; 6], rate);
                for _ in 0..hz / 2 {
                    ribbon.advance([0.5; 6], rate, 1.0 / hz as f64);
                }
                assert!((ribbon.phase - expected.fract()).abs() < 1e-9);
                assert_eq!(ribbon.colors.len(), RIBBON_COLOR_POINTS);
            }
        }
        assert_eq!(
            ColorRibbon::target_speed(1.0) * 2.0,
            ColorRibbon::target_speed(2.0)
        );
        assert!(ColorRibbon::target_speed(4000.0) > ColorRibbon::target_speed(2.0));
        assert!(ColorRibbon::target_speed(4000.0) <= 3.36 + 1e-12);
        assert!(VISIBLE_COLOR_INTERVALS / ColorRibbon::target_speed(4000.0) > 0.37);
    }
    #[test]
    fn ribbon_gradients_are_broad_and_do_not_jump_at_history_rollover() {
        let mut ribbon = ColorRibbon::default();
        ribbon.reset([0.0; 6], 2.0);
        for (i, color) in ribbon.colors.iter_mut().enumerate() {
            *color = [if i % 2 == 0 { 0.0 } else { 1.0 }; 6];
        }
        // Halfway across a magnified interval, black/white becomes a gradient.
        assert!((ribbon.color_at(0.5 / VISIBLE_COLOR_INTERVALS)[0] - 0.5).abs() < 1e-9);
        ribbon.phase = 1.0 - 1e-8;
        let before = ribbon.color_at(0.42);
        ribbon.advance([0.3; 6], 2.0, 2e-8 / ribbon.speed);
        let after = ribbon.color_at(0.42);
        assert!((before[0] - after[0]).abs() < 1e-6);
    }

    #[test]
    fn palette_lens_uses_the_current_color_tip_without_restarting_history() {
        let mut state = UiState {
            ultra: true,
            ..UiState::default()
        };
        let original = [0.25; 6];
        let first_quantized = [0.5; 6];
        let later_quantized = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        state.snapshot.colors = original;
        state.animate_ribbon(0.0, 2.0);
        state.animate_ribbon(0.1, 2.0);
        let phase = state.ribbon.phase;

        state.snapshot.palette21 = true;
        state.snapshot.colors = first_quantized;
        state.animate_ribbon(0.11, 2.0);
        assert!(state.ribbon.phase > phase);
        assert_eq!(state.ribbon.colors.front(), Some(&original));
        assert_eq!(state.ribbon.colors.back(), Some(&first_quantized));
        state.animate_ribbon(0.17, 2.0);
        assert!(state.palette_refresh_until.is_none());

        state.snapshot.colors = later_quantized;
        state.animate_ribbon(0.18, 2.0);
        assert_eq!(state.ribbon.colors.back(), Some(&first_quantized));
        assert_eq!(
            state
                .ribbon
                .lens_color_at(0.97, Some(state.snapshot.colors)),
            later_quantized
        );
        assert_eq!(
            state.ribbon.lens_color_at(0.5, Some(state.snapshot.colors)),
            state.ribbon.color_at(0.5)
        );
        assert_eq!(
            state.ribbon.lens_color_at(0.97, None),
            state.ribbon.color_at(0.97)
        );

        state.snapshot.palette21 = false;
        state.snapshot.colors = original;
        state.animate_ribbon(0.19, 2.0);
        assert_eq!(state.ribbon.colors.back(), Some(&original));
    }

    #[test]
    fn both_lens_bands_fade_through_note_rewinds_and_palette_changes() {
        let mut state = UiState {
            ultra: true,
            ..UiState::default()
        };
        state.snapshot.frames = 40000;
        state.snapshot.colors = [0.0; 6];
        state.animate_ribbon(0.0, 4000.0);

        state.snapshot.frames = 32;
        state.snapshot.palette21 = true;
        state.snapshot.colors = [1.0, 0.0, 0.0, 0.0, 1.0, 1.0];
        // Even if the editor stalled here, the new note should not jump to
        // full intensity anywhere on either band.
        state.animate_ribbon(20.0, 4000.0);
        for segment in 0..=LENS_SEGMENTS {
            let a = state.ribbon.displayed_color(segment, 0);
            let b = state.ribbon.displayed_color(segment, 3);
            assert!((1..=20).contains(&a.r()));
            assert_eq!(a, Color32::from_rgb(a.r(), 0, 0));
            assert_eq!(b, Color32::from_rgb(0, a.r(), a.r()));
        }
        for tick in 1..=180 {
            state.animate_ribbon(20.0 + tick as f64 / 60.0, 4000.0);
        }
        assert_eq!(
            state.ribbon.displayed_color(LENS_SEGMENTS, 0),
            Color32::RED
        );
        assert_eq!(
            state.ribbon.displayed_color(LENS_SEGMENTS, 3),
            Color32::from_rgb(0, 255, 255)
        );
    }

    #[test]
    fn rapid_high_contrast_notes_do_not_turn_into_full_band_flashes() {
        use egui::ecolor::linear_f32_from_gamma_u8;

        for [low, high] in [[[0.0; 3], [1.0; 3]], [[0.0; 3], [1.0, 0.0, 0.0]]] {
            for hz in [30, 60, 144] {
                for reversals_per_second in [7, 8, 16, 24] {
                    let mut state = UiState {
                        ultra: true,
                        ..UiState::default()
                    };
                    let mut minimum = [[1.0f32; 6]; LENS_SEGMENTS + 1];
                    let mut maximum = [[0.0f32; 6]; LENS_SEGMENTS + 1];
                    for tick in 0..6 * hz {
                        let high_note = (tick * reversals_per_second / hz) % 2 == 0;
                        let [a, b] = if high_note { [high, low] } else { [low, high] };
                        // Model high-contrast voice changes and the 21 Colors
                        // live tip, which has no delay from ribbon scrolling.
                        state.snapshot.frames = if high_note { 32 } else { 40000 };
                        state.snapshot.palette21 = true;
                        state.snapshot.colors = [a[0], a[1], a[2], b[0], b[1], b[2]];
                        state.animate_ribbon(tick as f64 / hz as f64, 4000.0);
                        if tick < 3 * hz {
                            continue;
                        }
                        for segment in 0..=LENS_SEGMENTS {
                            for offset in [0, 3] {
                                let [r, g, b, _] =
                                    state.ribbon.displayed_color(segment, offset).to_array();
                                for (channel, value) in [r, g, b].into_iter().enumerate() {
                                    let value = linear_f32_from_gamma_u8(value);
                                    let index = offset + channel;
                                    minimum[segment][index] = minimum[segment][index].min(value);
                                    maximum[segment][index] = maximum[segment][index].max(value);
                                }
                            }
                        }
                    }
                    for segment in 0..=LENS_SEGMENTS {
                        for channel in 0..6 {
                            let span = maximum[segment][channel] - minimum[segment][channel];
                            assert!(
                                span < 0.10,
                                "color swing {span:.3} at segment {segment}, channel {channel}, +                                 {hz} FPS and {reversals_per_second} transitions/s"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn visual_animation_never_modifies_the_audio_snapshot() {
        let mut state = UiState::default();
        let original = state.snapshot;
        for tick in 0..600 {
            state.animate_ribbon(tick as f64 / 60.0, 4000.0);
        }
        assert_eq!(state.snapshot, original);
        assert!(state.ribbon.phase > 0.0);
    }

    #[test]
    fn animated_editor_requests_immediate_frames_without_mouse_events() {
        let ctx = egui::Context::default();
        let mut state = UiState::default();
        let controls = Controls::default();
        let display = DisplayState::default();
        for tick in 0..12 {
            state.snapshot.frames = tick * 720;
            let output = ctx.run(
                egui::RawInput {
                    time: Some(tick as f64 * 0.015),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 740.0))),
                    ..Default::default()
                },
                |ctx| draw_panel(ctx, &mut state, &controls, &display, None, None),
            );
            assert!(
                output.viewport_output[&egui::ViewportId::ROOT]
                    .repaint_delay
                    .is_zero(),
                "frame {tick} must not be postponed by the window backend"
            );
            assert!(!output.shapes.is_empty());
        }
    }
}
