//! Routes a dragged modulation source through the existing host parameters.
use crate::{
    ultra_params::{rack_source_id, ModRoute, SOURCE_LABELS, TARGET_LABELS},
    UltraControls,
};
use egui_baseview::egui::{self, Color32, Sense, Stroke, Vec2};
use nih_plug::prelude::{Param, ParamSetter};
use std::time::Duration;

const START_DEPTH: f32 = 1.0;
const GLOW: Color32 = Color32::from_rgb(255, 191, 81);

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
    setter: Option<&'a ParamSetter<'a>>,
    owner: egui::Id,
}

impl<'a> Routing<'a> {
    pub(crate) fn new(controls: &'a UltraControls, setter: Option<&'a ParamSetter<'a>>) -> Self {
        Self {
            controls,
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
                SOURCE_LABELS[source], TARGET_LABELS[target]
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
        let spectral=if target>=crate::ultra_params::SPECTRAL_TARGET_START {(target-crate::ultra_params::SPECTRAL_TARGET_START+1)as i32}else{0};if route.spectral_target.value()!=spectral{set(setter,&route.spectral_target,spectral);}
            if legacy != 0 {
                set(setter, &route.target, legacy);
            } else {
                set(setter, &route.extended_target, extended);
            }
            set(setter, &route.amount, START_DEPTH);
            // Install the source last so the route only becomes active once configured.
            let (legacy_source, extended_source) = ModRoute::source_values(source);
            let motion=source.saturating_sub(34) as i32;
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
                "{} → {} · Row {:02} · +100%",
                SOURCE_LABELS[source],
                TARGET_LABELS[target],
                row + 1,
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
