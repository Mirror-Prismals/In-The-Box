//! Cross-module drag registration. Standalone editors simply have no scope.
use egui::{Color32, Context, Id, Pos2, Response, Stroke, StrokeKind, Ui};

#[derive(Clone, Debug)]
pub struct ConnectionRequest {
    pub source_slot: usize,
    pub source: u32,
    pub target_slot: usize,
    pub target: u32,
    pub source_generation: u32,
    pub target_generation: u32,
}

#[derive(Clone, Debug)]
struct Drag {
    slot: usize,
    source: u32,
    generation: u32,
    label: String,
    origin: Pos2,
}

fn scope_id() -> Id {
    Id::new("mirror-rack-modulation-scope")
}
fn drag_id() -> Id {
    Id::new("mirror-rack-modulation-drag")
}
fn requests_id() -> Id {
    Id::new("mirror-rack-modulation-requests")
}
fn generations_id() -> Id {
    Id::new("mirror-rack-modulation-generations")
}
fn replacements_id() -> Id {
    Id::new("mirror-rack-modulation-replacements")
}
pub fn active_source(ctx: &Context) -> Option<(usize, u32)> {
    ctx.data(|data| data.get_temp::<Drag>(drag_id()))
        .map(|drag| (drag.slot, drag.source))
}
fn positions_id() -> Id {
    Id::new("mirror-rack-modulation-positions")
}

pub fn set_generations<const N:usize>(ctx: &Context, generations: [u32; N]) {
    ctx.data_mut(|data| {
        data.insert_temp(generations_id(), generations.to_vec());
        data.get_temp_mut_or_default::<Vec<(bool, usize, u32, Pos2)>>(positions_id())
            .clear();
    });
}

fn remember(ui: &Ui, response: &Response, is_source: bool, slot: usize, key: u32) {
    if !ui.clip_rect().contains(response.rect.center()) {
        return;
    }
    let point = ui
        .ctx()
        .layer_transform_to_global(response.layer_id)
        .map_or(response.rect.center(), |t| t * response.rect.center());
    ui.ctx().data_mut(|data| {
        data.get_temp_mut_or_default::<Vec<(bool, usize, u32, Pos2)>>(positions_id())
            .push((is_source, slot, key, point));
    });
}

/// Positions of visible widgets, also used by interaction/accessibility probes.
pub fn widget_position(ctx: &Context, source: bool, slot: usize, key: u32) -> Option<Pos2> {
    ctx.data(|data| data.get_temp::<Vec<(bool, usize, u32, Pos2)>>(positions_id()))?
        .into_iter()
        .rev()
        .find(|p| p.0 == source && p.1 == slot && p.2 == key)
        .map(|p| p.3)
}
fn generation(ctx: &Context, slot: usize) -> u32 {
    ctx.data(|data| data.get_temp::<Vec<u32>>(generations_id()))
        .and_then(|v|v.get(slot).copied()).unwrap_or(0)
}
pub fn module_replaced(ctx: &Context) {
    if let Some(slot) = ctx.data(|data| data.get_temp::<usize>(scope_id())) {
        ctx.data_mut(|data| {
            let mut replacements = data
                .get_temp::<Vec<usize>>(replacements_id())
                .unwrap_or_default();
            if !replacements.contains(&slot) {
                replacements.push(slot);
            }
            data.insert_temp(replacements_id(), replacements);
            data.remove::<Drag>(drag_id());
        });
    }
}
pub fn take_replacements(ctx: &Context) -> Vec<usize> {
    ctx.data_mut(|data| {
        data.remove_temp::<Vec<usize>>(replacements_id())
            .unwrap_or_default()
    })
}

pub fn set_module(ctx: &Context, slot: Option<usize>) {
    ctx.data_mut(|data| {
        if let Some(slot) = slot {
            data.insert_temp(scope_id(), slot);
        } else {
            data.remove::<usize>(scope_id());
        }
    });
}

pub fn source(ui: &Ui, response: &Response, source: u32, label: &str) {
    let Some(slot) = ui.ctx().data(|data| data.get_temp::<usize>(scope_id())) else {
        return;
    };
    remember(ui, response, true, slot, source);
    if response.drag_started() {
        let generation = generation(ui.ctx(), slot);
        let origin = ui
            .ctx()
            .layer_transform_to_global(response.layer_id)
            .map_or(response.rect.center(), |transform| {
                transform * response.rect.center()
            });
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                drag_id(),
                Drag {
                    slot,
                    source,
                    generation,
                    label: label.into(),
                    origin,
                },
            )
        });
    }
}

type DisplayRoutes = std::sync::Arc<[(usize, u32, f32)]>;

pub fn set_display_routes(ctx: &Context, routes: Vec<(usize, u32, f32)>) {
    if !routes.is_empty() {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
    ctx.data_mut(|d| d.insert_temp(Id::new("rack-live-routes"), DisplayRoutes::from(routes)));
}

pub fn display_offset(ctx: &Context, target: u32) -> Option<f32> {
    ctx.data(|d| {
        let slot = d.get_temp::<usize>(scope_id())?;
        let routes = d.get_temp::<DisplayRoutes>(Id::new("rack-live-routes"))?;
        routes.iter().filter(|r| r.0 == slot && r.1 == target)
            .map(|r| r.2).reduce(|a, b| (a + b).clamp(-4., 4.))
    })
}

pub fn widget_target(ctx: &Context, response: &Response) -> Option<u32> {
    ctx.data(|d| d.get_temp::<u32>(response.id.with("rack-target")))
}

pub fn widget_offset(ctx: &Context, response: &Response) -> Option<f32> {
    let target = widget_target(ctx, response)?;
    display_offset(ctx, target)
}

pub fn destination(ui: &Ui, response: &Response, target: u32) {
    destination_with_local_routing(ui, response, target, false);
}

pub fn destination_with_local_routing(ui: &Ui, response: &Response, target: u32, allow_local: bool) {
    let Some(slot) = ui.ctx().data(|data| data.get_temp::<usize>(scope_id())) else {
        return;
    };
    remember(ui, response, false, slot, target);
    ui.ctx().data_mut(|d| d.insert_temp(response.id.with("rack-target"), target));
    if let Some(amount) = display_offset(ui.ctx(), target) {
        // Signed excursion stays visible on compact targets such as a digital readout.
        let rect = response.rect.shrink(2.);
        let x = rect.center().x + amount.clamp(-1., 1.) * rect.width() * 0.5;
        ui.painter().line_segment([egui::pos2(rect.center().x, rect.bottom()), egui::pos2(x, rect.bottom())],
            Stroke::new(2., Color32::from_rgb(69, 245, 226)));
    }
    if response.enabled() {
        let at=response.rect.right_top()+egui::vec2(-7.,7.);
        let ink=ui.visuals().text_color().gamma_multiply(0.55);
        ui.painter().text(at,egui::Align2::CENTER_CENTER,"✥",egui::FontId::proportional(10.),ink);
        response.clone().on_hover_text("Modulation target · drag a source arrow here from this rack's modules.");
    }

    let Some(drag) = ui.ctx().data(|data| data.get_temp::<Drag>(drag_id())) else {
        return;
    };
    if (slot == drag.slot && !allow_local) || !response.enabled() {
        return;
    }
    let over = response.contains_pointer();
    ui.painter().rect_stroke(
        response.rect.expand(3.),
        3.,
        Stroke::new(if over { 2.5 } else { 1. }, Color32::from_rgb(69, 245, 226)),
        StrokeKind::Outside,
    );
    if over && ui.input(|input| input.pointer.primary_released()) {
        let target_generation = generation(ui.ctx(), slot);
        ui.ctx().data_mut(|data| {
            let mut requests = data
                .get_temp::<Vec<ConnectionRequest>>(requests_id())
                .unwrap_or_default();
            requests.push(ConnectionRequest {
                source_slot: drag.slot,
                source: drag.source,
                target_slot: slot,
                target,
                source_generation: drag.generation,
                target_generation,
            });
            data.insert_temp(requests_id(), requests);
        });
    }
}

pub fn finish_frame(ctx: &Context) -> Vec<ConnectionRequest> {
    if let Some(drag) = ctx.data(|data| data.get_temp::<Drag>(drag_id())) {
        if let Some(pointer) = ctx.input(|input| input.pointer.interact_pos()) {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, drag_id()));
            painter.line_segment(
                [drag.origin, pointer],
                Stroke::new(2., Color32::from_rgb(69, 245, 226)),
            );
            painter.text(
                pointer + egui::vec2(14., 12.),
                egui::Align2::LEFT_TOP,
                drag.label,
                egui::FontId::proportional(13.),
                Color32::WHITE,
            );
        }
        if ctx.input(|input| input.pointer.primary_released() || !input.pointer.primary_down()) {
            ctx.data_mut(|data| {
                data.remove::<Drag>(drag_id());
            });
        }
    }
    ctx.data_mut(|data| {
        data.remove_temp::<Vec<ConnectionRequest>>(requests_id())
            .unwrap_or_default()
    })
}
