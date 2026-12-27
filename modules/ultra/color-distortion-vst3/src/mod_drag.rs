//! Routes a dragged modulation source through the existing host parameters.
use crate::{
    ultra_params::{
        rack_source_id, ModRoute, SOURCE_LABELS, FILTER_TARGET_START, FM_TARGET_START,
        MIXER_LEVEL_TARGET_START, PITCH_BEND_START, FILTER_WET_START,
    },
    UltraControls,
};
use egui_baseview::egui::{self, Color32, Sense, Stroke, Vec2};
use nih_plug::prelude::{FloatParam, Param, ParamSetter};
use std::time::Duration;

pub(crate) fn initial_depth(source: usize) -> f32 {
    // Key tracking adds to the base setting. Leave room for higher notes.
    if source >= crate::ultra_params::MIDI_PITCH_START {
        0.25
    } else {
        1.0
    }
}
const GLOW: Color32 = Color32::from_rgb(255, 191, 81);
pub(crate) const RANGE_COLOR: Color32 = Color32::from_rgb(84, 211, 207);

#[derive(Clone, Copy)]
pub(crate) struct KnobRange {
    target: usize,
    offsets: [f32; 2],
}

impl KnobRange {
    // The DSP applies rate and cutoff in octaves, and bipolar knobs in
    // half-range units. Other local destinations use normalized offsets.
    pub(crate) fn endpoints(self, param: &FloatParam, base: f32) -> [f32; 2] {
        let octaves = match self.target {
            1 | 9 | 17 => 8.,
            FILTER_TARGET_START | 27 => 10.,
            _ => 0.,
        };
        let half = (FM_TARGET_START..MIXER_LEVEL_TARGET_START).contains(&self.target)
            || (PITCH_BEND_START..FILTER_WET_START).contains(&self.target);
        self.offsets.map(|offset| {
            if octaves != 0. {
                param.preview_normalized(param.preview_plain(base) * (offset * octaves).exp2())
            } else {
                base + offset * if half { 0.5 } else { 1. }
            }.clamp(0., 1.)
        })
    }

    pub(crate) fn draw(self, ui: &egui::Ui, response: &egui::Response, param: &FloatParam, base: f32) {
        let [lo, hi] = self.endpoints(param, base);
        let center = response.rect.center();
        let scale = response.rect.width() / 116.;
        let radius = 48. * scale;
        let direction = |value: f32| Vec2::angled((135. + 270. * value).to_radians());
        let stroke = Stroke::new((3. * scale).max(1.5), RANGE_COLOR);
        if hi > lo {
            let count = ((hi - lo) * 72.).ceil() as usize;
            let arc = (0..=count).map(|i| {
                let value = lo + (hi - lo) * i as f32 / count as f32;
                center + direction(value) * radius
            }).collect();
            ui.painter().add(egui::Shape::line(arc, stroke));
        }
        // A clipped range still has a visible endpoint at the limit.
        for value in [lo, hi] {
            let dir = direction(value);
            ui.painter().line_segment([center + dir * (radius - 3. * scale), center + dir * (radius + 3. * scale)], stroke);
        }
    }
}

struct Source {
    owner: egui::Id,
    index: usize,
}

#[derive(Clone)]
struct Feedback {
    message: String,
    expires: f64,
}

#[derive(Clone, Copy)]
struct PendingRoute {
    row: usize,
    source: usize,
    target: usize,
    expires: f64,
}

pub(crate) struct Routing<'a> {
    controls: &'a UltraControls,
    pub(crate) display: &'a crate::ultra::UltraDisplay,
    setter: Option<&'a ParamSetter<'a>>,
    owner: egui::Id,
}

impl<'a> Routing<'a> {
    /// Use the assigned route depths, never a sampled audio value. A source
    /// shared by multiple rows contributes once with its combined depth.
    pub(crate) fn knob_range(&self, target: usize) -> Option<KnobRange> {
        let mut depths = [0.; SOURCE_LABELS.len()];
        for route in &self.controls.routes {
            if route.target_index() == target {
                depths[route.source_index()] += route.amount.value();
            }
        }
        let mut offsets = [0.; 2];
        for (source, depth) in depths.into_iter().enumerate().skip(1) {
            if (5..=8).contains(&source) {
                offsets[0] -= depth.abs();
                offsets[1] += depth.abs();
            } else {
                offsets[0] += depth.min(0.);
                offsets[1] += depth.max(0.);
            }
        }
        (offsets != [0.; 2]).then_some(KnobRange { target, offsets })
    }

    pub(crate) fn audio_feed(&self, bank: usize) -> &nih_plug::prelude::IntParam {
        &self.controls.oscillators[bank].audio_feed
    }

    pub(crate) fn new(
        controls: &'a UltraControls,
        display: &'a crate::ultra::UltraDisplay,
        setter: Option<&'a ParamSetter<'a>>,
    ) -> Self {
        Self {
            controls,
            display,
            setter,
            owner: egui::Id::new(("ultra-mod-drag", std::ptr::from_ref(controls) as usize)),
        }
    }

    pub(crate) fn clear_instance(&self,ctx:&egui::Context){ctx.data_mut(|data|{data.remove::<Vec<PendingRoute>>(self.owner.with("pending"));data.remove::<Feedback>(self.owner.with("feedback"));});}

    pub(crate) fn source(&self, ui: &mut egui::Ui, source: usize) -> egui::Response {
        let enabled = self.setter.is_some() && ui.is_enabled();
        let sense = if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.), sense);
        let center = rect.center();

        #[cfg(test)]
        {
            let center = ui
                .ctx()
                .layer_transform_to_global(response.layer_id)
                .map_or(center, |transform| transform * center);
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::new(("mod-drag-test-source", source)), center);
            });
        }

        if enabled && response.drag_started_by(egui::PointerButton::Primary) {
            egui::DragAndDrop::set_payload(
                ui.ctx(),
                Source {
                    owner: self.owner,
                    index: source,
                },
            );
            ui.ctx().request_repaint();
        }
        if enabled {
            if let Some(id) = rack_source_id(source) {
                mirror_rack_modulation::ui::source(ui, &response, id, SOURCE_LABELS[source]);
            }
        }
        let color = if response.dragged() || response.hovered() {
            GLOW
        } else {
            Color32::from_rgb(194, 162, 112)
        };
        let stroke = Stroke::new(1.15, color);
        for direction in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            let perpendicular = Vec2::new(-direction.y, direction.x) * 2.2;
            let tip = center + direction * 6.;
            let base = center + direction * 3.8;
            ui.painter().line_segment([center, tip], stroke);
            ui.painter()
                .line_segment([base - perpendicular, tip], stroke);
            ui.painter()
                .line_segment([base + perpendicular, tip], stroke);
        }

        if enabled {
            response
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text(format!(
                    "Drag {} to a control to modulate it",
                    SOURCE_LABELS[source]
                ))
        } else {
            response
        }
    }

    pub(crate) fn destination(&self, ui: &egui::Ui, response: &egui::Response, target: usize) {
        self.draw_destination(ui, response, target, false);
    }

    pub(crate) fn knob_destination(&self, ui: &egui::Ui, response: &egui::Response, target: usize) {
        self.draw_destination(ui, response, target, true);
    }

    fn draw_destination(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        target: usize,
        knob: bool,
    ) {
        if self.setter.is_some() && target != 0 {
            mirror_rack_modulation::ui::destination(ui, response, target as u32);
        }
        let Some(setter) = self.setter else { return };
        let Some(source) = egui::DragAndDrop::payload::<Source>(ui.ctx()) else {
            return;
        };
        if source.owner != self.owner || !response.enabled() || target == 0 {
            return;
        }
        let over_target = response.contains_pointer();
        let rect = response.rect;
        let painter = ui.painter();
        let halo = Stroke::new(
            if over_target { 6. } else { 4. },
            GLOW.gamma_multiply(if over_target { 0.38 } else { 0.18 }),
        );
        let border = Stroke::new(
            if over_target { 2. } else { 1.2 },
            if over_target {
                GLOW
            } else {
                GLOW.gamma_multiply(0.72)
            },
        );
        if knob {
            let radius = rect.width().min(rect.height()) / 2.;
            painter.circle_stroke(rect.center(), radius, halo);
            painter.circle_stroke(rect.center(), radius, border);
        } else {
            let rect = rect.expand(1.);
            painter.rect_stroke(rect, 3., halo, egui::StrokeKind::Middle);
            painter.rect_stroke(rect, 3., border, egui::StrokeKind::Middle);
        }

        if over_target && ui.input(|input| input.pointer.primary_released()) {
            egui::DragAndDrop::clear_payload(ui.ctx());
            self.add_route(ui.ctx(), setter, source.index, target);
        }
    }

    pub(crate) fn feedback(&self, ctx: &egui::Context) -> Option<String> {
        let feedback = ctx.data(|data| data.get_temp::<Feedback>(self.owner.with("feedback")))?;
        let remaining = feedback.expires - ctx.input(|input| input.time);
        if remaining > 0. {
            ctx.request_repaint_after(Duration::from_secs_f64(remaining));
            Some(feedback.message)
        } else {
            None
        }
    }

    fn add_route(&self, ctx: &egui::Context, setter: &ParamSetter, source: usize, target: usize) {
        let now = ctx.input(|input| input.time);
        let pending_id = self.owner.with("pending");
        let mut pending = ctx
            .data(|data| data.get_temp::<Vec<PendingRoute>>(pending_id))
            .unwrap_or_default();
        // VST3 can defer parameter writes to the next audio callback.
        pending.retain(|route| route.expires > now && self.controls.routes[route.row].is_empty());

        let duplicate =
            self.controls.routes.iter().any(|route| {
                route.source_index() == source && route.target_index() == target
            }) || pending
                .iter()
                .any(|route| route.source == source && route.target == target);

        let message = if duplicate {
            format!(
                "{} already modulates {}",
                SOURCE_LABELS[source], crate::circuit_params::target_label(target)
            )
        } else if let Some((row, route)) =
            self.controls
                .routes
                .iter()
                .enumerate()
                .find(|(row, route)| {
                    route.is_empty() && !pending.iter().any(|pending| pending.row == *row)
                })
        {
            let (legacy, extended) = ModRoute::target_values(target);
            let sine = crate::ultra_params::fm_sine_target_value(target);
            if sine != 0 {
                set(setter, &route.fm_sine_target, sine);
            }
            let wet = crate::ultra_params::filter_wet_target_value(target);
            if wet != 0 {
                set(setter, &route.filter_wet_target, wet);
            }
            let pitch = crate::ultra_params::pitch_bend_target_value(target);
            if pitch != 0 {
                set(setter, &route.pitch_bend_target, pitch);
            }
            let ring_rate = crate::ultra_params::ring_rate_target_value(target);
            if ring_rate != 0 {
                set(setter, &route.ring_rate_target, ring_rate);
            }
            let spectral = crate::ultra_params::spectral_target_value(target);
            if route.spectral_target.value() != spectral {
                set(setter, &route.spectral_target, spectral);
            }
            let circuit = crate::circuit_params::target_value(target);
            if route.circuit_target.value() != circuit {
                set(setter, &route.circuit_target, circuit);
            }
            if legacy != 0 {
                set(setter, &route.target, legacy);
            } else {
                set(setter, &route.extended_target, extended);
            }
            let depth = initial_depth(source);
            set(setter, &route.amount, depth);
            // Install the source last so the route only becomes active once configured.
            let (legacy_source, extended_source, motion, midi_pitch) = ModRoute::source_values(source);
            if route.midi_pitch_source.value() != midi_pitch {
                set(setter, &route.midi_pitch_source, midi_pitch);
            }
            if route.motion_source.value()!=motion {set(setter, &route.motion_source, motion);}
            if route.extended_source.value() != extended_source {
                set(setter, &route.extended_source, extended_source);
            }
            if route.source.value() != legacy_source {
                set(setter, &route.source, legacy_source);
            }
            pending.push(PendingRoute {
                row,
                source,
                target,
                expires: now + 10.,
            });
            format!(
                "{} → {} · Row {:02} · {:+.0}%",
                SOURCE_LABELS[source],
                crate::circuit_params::target_label(target),
                row + 1,
                depth * 100.,
            )
        } else {
            "No empty row. Clear a row in Modulation.".to_owned()
        };
        ctx.data_mut(|data| {
            data.insert_temp(pending_id, pending);
            data.insert_temp(
                self.owner.with("feedback"),
                Feedback {
                    message,
                    expires: now + 4.,
                },
            );
        });
        ctx.request_repaint();
    }
}

fn set<P: Param>(setter: &ParamSetter, parameter: &P, value: P::Plain) {
    setter.begin_set_parameter(parameter);
    setter.set_parameter(parameter, value);
    setter.end_set_parameter(parameter);
}
