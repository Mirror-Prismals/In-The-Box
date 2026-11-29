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

pub fn set_generations(ctx: &Context, generations: [u32; 5]) {
    ctx.data_mut(|data| {
        data.insert_temp(generations_id(), generations);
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
    ctx.data(|data| data.get_temp::<[u32; 5]>(generations_id()))
        .unwrap_or([0; 5])[slot]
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

pub fn destination(ui: &Ui, response: &Response, target: u32) {
    let Some(slot) = ui.ctx().data(|data| data.get_temp::<usize>(scope_id())) else {
        return;
    };
    remember(ui, response, false, slot, target);
    let Some(drag) = ui.ctx().data(|data| data.get_temp::<Drag>(drag_id())) else {
        return;
    };
    if slot == drag.slot || !response.enabled() {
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
