//! Routes drag-and-drop gestures through Hyacinth Ultra's existing modulation matrix.
use crate::{
    ultra_controls::{
        decode_engine_target, engine_target_is_output, HyacinthUltraControls, MASTER_TARGET,
        SOURCE_LABELS,
    },
    ultra_editor::Destination,
};
use egui_baseview::egui::{self, Color32, Sense, Stroke, Vec2};
use nih_plug::prelude::{Param, ParamSetter};
use std::time::Duration;

const START_DEPTH: f32 = 0.25;
const GLOW: Color32 = Color32::from_rgb(255, 191, 81);

pub(crate) fn initial_depth(source: usize, destination: Destination) -> f32 {
    // An envelope dropped on an amplitude control should act as an amp
    // envelope immediately, rather than leave 75% of the sound unshaped.
    let amplitude = match destination {
        Destination::Rack(1 | 3 | 5 | MASTER_TARGET) => true,
        Destination::Engine(id) => decode_engine_target(id)
            .is_some_and(|(_, engine, parameter)| engine_target_is_output(engine, parameter)),
        _ => false,
    };
    if (1..=4).contains(&source) && amplitude {
        1.0
    } else {
        START_DEPTH
    }
}

struct DragSource {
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
    target: Destination,
    expires: f64,
}

pub(crate) struct Routing<'a> {
    controls: &'a HyacinthUltraControls,
    setter: Option<&'a ParamSetter<'a>>,
    owner: egui::Id,
}

impl<'a> Routing<'a> {
    pub(crate) fn new(
        controls: &'a HyacinthUltraControls,
        setter: Option<&'a ParamSetter<'a>>,
    ) -> Self {
        Self {
            controls,
            setter,
            owner: egui::Id::new((
                "hyacinth-ultra-mod-drag",
                std::ptr::from_ref(controls) as usize,
            )),
        }
    }

    pub(crate) fn source(&self, ui: &mut egui::Ui, source: usize) -> egui::Response {
        let enabled = self.setter.is_some() && ui.is_enabled();
        let sense = if enabled {
            Sense::drag()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.), sense);
        let center = rect.center();
        if (1..SOURCE_LABELS.len()).contains(&source) {
            mirror_rack_modulation::ui::source(
                ui,
                &response,
                (source - 1) as u32,
                SOURCE_LABELS[source],
            );
        }
        #[cfg(test)]
        record_position("hyacinth-test-mod-source", source, &response);

        if enabled && response.drag_started_by(egui::PointerButton::Primary) {
            egui::DragAndDrop::set_payload(
                ui.ctx(),
                DragSource {
                    owner: self.owner,
                    index: source,
                },
            );
            ui.ctx().request_repaint();
        }

        let color = if response.dragged() || response.hovered() {
            GLOW
        } else {
            Color32::from_rgb(223, 195, 168)
        };
        let stroke = Stroke::new(1.15, color);
        for direction in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            let perpendicular = direction.rot90() * 2.2;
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

    pub(crate) fn destination(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        target: Destination,
    ) {
        self.draw_destination(ui, response, target, false);
    }

    pub(crate) fn knob_destination(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        target: Destination,
    ) {
        self.draw_destination(ui, response, target, true);
    }

    fn draw_destination(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        target: Destination,
        knob: bool,
    ) {
        #[cfg(test)]
        record_position("hyacinth-test-mod-destination", target, response);

        let external_target = match target {
            Destination::Rack(target) => target as u32,
            Destination::Engine(target) => {
                mirror_rack_modulation::ENGINE_TARGET_BASE + target as u32
            }
        };
        if external_target != 0 {
            mirror_rack_modulation::ui::destination(ui, response, external_target);
        }

        let Some(setter) = self.setter else { return };
        let Some(source) = egui::DragAndDrop::payload::<DragSource>(ui.ctx()) else {
            return;
        };
        if source.owner != self.owner || !response.enabled() || target == Destination::Rack(0) {
            return;
        }

        let over_target = response.contains_pointer();
        let rect = response.rect;
        let halo = Stroke::new(
            if over_target { 6. } else { 4. },
            GLOW.gamma_multiply(if over_target { 0.38 } else { 0.18 }),
        );
        let border = if over_target {
            Stroke::new(2., GLOW)
        } else {
            Stroke::new(1.2, GLOW.gamma_multiply(0.72))
        };
        if knob {
            let radius = rect.width().min(rect.height()) / 2.;
            ui.painter().circle_stroke(rect.center(), radius, halo);
            ui.painter().circle_stroke(rect.center(), radius, border);
        } else {
            let rect = rect.expand(1.);
            ui.painter()
                .rect_stroke(rect, 3., halo, egui::StrokeKind::Middle);
            ui.painter()
                .rect_stroke(rect, 3., border, egui::StrokeKind::Middle);
        }

        if over_target && ui.input(|input| input.pointer.primary_released()) {
            egui::DragAndDrop::clear_payload(ui.ctx());
            self.add_route(ui.ctx(), setter, source.index, target);
        }
    }

    fn prune_pending(&self, ctx: &egui::Context, now: f64) {
        ctx.data_mut(|data| {
            let pending =
                data.get_temp_mut_or_default::<Vec<PendingRoute>>(self.owner.with("pending"));
            // The host may defer writes until its next audio callback. Keep a
            // reservation through partial writes until both route registers match.
            pending.retain(|pending| {
                let route = &self.controls.routes[pending.row];
                pending.expires > now
                    && (route.source.value() != pending.source as i32
                        || Destination::from_route(route) != pending.target)
            });
        });
    }

    pub(crate) fn feedback(&self, ctx: &egui::Context) -> Option<String> {
        let now = ctx.input(|input| input.time);
        self.prune_pending(ctx, now);
        let feedback = ctx.data(|data| data.get_temp::<Feedback>(self.owner.with("feedback")))?;
        let remaining = feedback.expires - now;
        if remaining > 0. {
            ctx.request_repaint_after(Duration::from_secs_f64(remaining));
            Some(feedback.message)
        } else {
            None
        }
    }

    fn add_route(
        &self,
        ctx: &egui::Context,
        setter: &ParamSetter<'_>,
        source: usize,
        target: Destination,
    ) {
        let now = ctx.input(|input| input.time);
        self.prune_pending(ctx, now);
        let pending_id = self.owner.with("pending");
        let mut pending = ctx
            .data(|data| data.get_temp::<Vec<PendingRoute>>(pending_id))
            .unwrap_or_default();
        let duplicate = self.controls.routes.iter().any(|route| {
            route.source.value() == source as i32 && Destination::from_route(route) == target
        }) || pending
            .iter()
            .any(|route| route.source == source && route.target == target);
        let source_name = SOURCE_LABELS[source];
        let target_name = target.label();
        let message = if duplicate {
            format!("{source_name} already modulates {target_name}")
        } else if let Some((row, route)) =
            self.controls
                .routes
                .iter()
                .enumerate()
                .find(|(row, route)| {
                    route.is_empty() && !pending.iter().any(|pending| pending.row == *row)
                })
        {
            pending.push(PendingRoute {
                row,
                source,
                target,
                expires: now + 10.,
            });
            target.write(Some(setter), route);
            let depth = initial_depth(source, target);
            set(setter, &route.amount, depth);
            // Set the source last so only a completely configured route can go live.
            set(setter, &route.source, source as i32);
            format!(
                "{source_name} → {target_name} · Row {:02} · +{:.0}%",
                row + 1,
                depth * 100.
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

fn set<P: Param>(setter: &ParamSetter<'_>, parameter: &P, value: P::Plain) {
    setter.begin_set_parameter(parameter);
    setter.set_parameter(parameter, value);
    setter.end_set_parameter(parameter);
}

#[cfg(test)]
fn record_position(key: &str, value: impl std::hash::Hash, response: &egui::Response) {
    let id = egui::Id::new((key, value));
    let center = response.rect.center();
    let ctx = &response.ctx;
    if response.interact_rect.contains(center) {
        let center = ctx
            .layer_transform_to_global(response.layer_id)
            .map_or(center, |transform| transform * center);
        ctx.data_mut(|data| data.insert_temp(id, center));
    } else {
        ctx.data_mut(|data| data.remove::<egui::Pos2>(id));
    }
}

#[cfg(test)]
pub(crate) fn source_position(ctx: &egui::Context, source: usize) -> Option<egui::Pos2> {
    ctx.data(|data| data.get_temp(egui::Id::new(("hyacinth-test-mod-source", source))))
}

#[cfg(test)]
pub(crate) fn destination_position(ctx: &egui::Context, target: Destination) -> Option<egui::Pos2> {
    ctx.data(|data| data.get_temp(egui::Id::new(("hyacinth-test-mod-destination", target))))
}
