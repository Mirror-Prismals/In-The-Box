//! Blender objects inside Original Hyacinth's original center panel. The faceplate
//! variants retain the original scene's geometry, camera and metal lighting.
use super::*;
use egui_baseview::egui::{Align2, FontId, Painter, Rect};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Art {
    textures: HashMap<&'static str, egui::TextureHandle>,
}
impl Art {
    fn texture(&mut self, ctx: &egui::Context, key: &'static str, bytes: &[u8]) -> egui::TextureId {
        self.textures
            .entry(key)
            .or_insert_with(|| crate::ui::artwork_texture(ctx, key, bytes))
            .id()
    }
}

pub(crate) fn themed(engine: Engine) -> bool {
    matches!(
        engine,
        Engine::Soda | Engine::Moonshine | Engine::Snow | Engine::Katana
    )
}

#[cfg(feature = "embedded")]
fn cached(ctx: &egui::Context, key: &'static str, bytes: &[u8]) -> egui::TextureHandle {
    let id = egui::Id::new(key);
    if let Some(texture) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return texture;
    }
    let texture = crate::ui::artwork_texture(ctx, key, bytes);
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

#[cfg(feature = "embedded")]
pub(crate) fn ultra_faceplate(ctx: &egui::Context, engine: Engine) -> Option<egui::TextureHandle> {
    let (key, bytes): (&str, &[u8]) = match engine {
        Engine::Soda => (
            "ultra-soda-metal",
            include_bytes!("../assets/engine_faces/ultra-soda.png"),
        ),
        Engine::Moonshine => (
            "ultra-moonshine-metal",
            include_bytes!("../assets/engine_faces/ultra-moonshine.png"),
        ),
        Engine::Snow => (
            "ultra-snow-metal",
            include_bytes!("../assets/engine_faces/ultra-snow.png"),
        ),
        Engine::Katana => (
            "ultra-katana-metal",
            include_bytes!("../assets/engine_faces/ultra-katana.png"),
        ),
        _ => return None,
    };
    Some(cached(ctx, key, bytes))
}

#[cfg(feature = "embedded")]
pub(crate) fn ultra_knob(ctx: &egui::Context, engine: Engine) -> egui::TextureHandle {
    let (key, bytes): (&str, &[u8]) = match engine {
        Engine::Soda => (
            "ultra-soda-knob",
            include_bytes!("../assets/engine_faces/ultra-knob-soda.png"),
        ),
        Engine::Moonshine => (
            "ultra-moonshine-knob",
            include_bytes!("../assets/engine_faces/ultra-knob-moonshine.png"),
        ),
        Engine::Snow => (
            "ultra-snow-knob",
            include_bytes!("../assets/engine_faces/ultra-knob-snow.png"),
        ),
        Engine::Katana => (
            "ultra-katana-knob",
            include_bytes!("../assets/engine_faces/ultra-knob-katana.png"),
        ),
        _ => return crate::ui::ultra_ceramic_knob(ctx),
    };
    cached(ctx, key, bytes)
}

fn fit(p: &Painter, id: egui::TextureId, r: Rect, aspect: f32, angle: f32, mirror: bool) {
    let size = if r.width() / r.height() > aspect {
        Vec2::new(r.height() * aspect, r.height())
    } else {
        Vec2::new(r.width(), r.width() / aspect)
    };
    let target = Rect::from_center_size(r.center(), size);
    let uv = if mirror {
        Rect::from_min_max(Pos2::new(1., 0.), Pos2::new(0., 1.))
    } else {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.))
    };
    let mut mesh = egui::Mesh::with_texture(id);
    mesh.add_rect_with_uv(target, uv, Color32::WHITE);
    if angle != 0. {
        let (s, c) = angle.sin_cos();
        for v in &mut mesh.vertices {
            let d = v.pos - target.center();
            v.pos = target.center() + Vec2::new(c * d.x - s * d.y, s * d.x + c * d.y);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

fn caption(p: &Painter, at: Pos2, text: &str, size: f32, color: Color32) {
    p.text(
        at,
        Align2::CENTER_CENTER,
        text,
        FontId::monospace(size),
        color,
    );
}

pub(super) fn draw_center(
    painter: &Painter,
    r: Rect,
    engine: Engine,
    view: &View,
    art: &mut Art,
    ctx: &egui::Context,
    patch: Patch,
) -> bool {
    if !matches!(engine, Engine::Soda | Engine::Snow | Engine::Katana) {
        // Moonshine retains its existing signal frame, traces and colors.
        return false;
    }
    let p = painter.with_clip_rect(r);
    let scale = (r.width() / 510.).min(r.height() / 425.);
    let white = Color32::from_rgb(228, 231, 235);
    let dim = Color32::from_rgb(157, 167, 177);
    match engine {
        Engine::Soda => {
            let id = art.texture(
                ctx,
                "hyacinth-soda-can",
                include_bytes!("../assets/engine_faces/soda.png"),
            );
            fit(
                &p,
                id,
                r.shrink2(Vec2::new(2., 26.) * scale),
                1000. / 700.,
                0.,
                false,
            );
            caption(
                &p,
                Pos2::new(r.center().x, r.top() + 13. * scale),
                "PRESSURE / CAVITATION",
                10. * scale,
                white,
            );
            caption(
                &p,
                Pos2::new(r.center().x, r.bottom() - 12. * scale),
                "DRAG THE FIELD · RATE / PRESSURE",
                10. * scale,
                dim,
            );
        }
        Engine::Snow => {
            let size = r.width().min(r.height() - 28. * scale);
            let square =
                Rect::from_center_size(r.center() - Vec2::new(0., 8. * scale), Vec2::splat(size));
            let enclosure = art.texture(
                ctx,
                "hyacinth-snow-enclosure",
                include_bytes!("../assets/engine_faces/snow_enclosure.png"),
            );
            fit(&p, enclosure, square, 1., 0., false);
            let crystal = art.texture(
                ctx,
                "hyacinth-red-crystal",
                include_bytes!("../assets/engine_faces/snowflake.png"),
            );
            let degrees = view
                .b
                .first()
                .copied()
                .filter(|x| x.is_finite())
                .unwrap_or(patch.values[1])
                .rem_euclid(360.);
            fit(
                &p,
                crystal,
                Rect::from_center_size(square.center(), Vec2::splat(size * 0.76)),
                1.,
                degrees as f32 * std::f32::consts::PI / 180.,
                false,
            );
            // The enclosure is stationary; the crystal follows the engine's
            // motor angle. Fine particles share that angle, without a scan line.
            for i in 0..28 {
                let angle = i as f32 * 2.39996 + degrees as f32 * 0.005;
                let radius = size * (0.22 + ((i * 37) % 40) as f32 * 0.0035);
                let center = square.center() + Vec2::angled(angle) * radius;
                p.circle_filled(
                    center,
                    (0.65 + (i % 3) as f32 * 0.3) * scale,
                    Color32::from_rgba_unmultiplied(242, 231, 237, 45 + ((i * 17) % 65) as u8),
                );
            }
            caption(
                &p,
                Pos2::new(r.center().x, r.bottom() - 10. * scale),
                &format!("CRYSTAL ROTATION  {:05.1}°", degrees),
                10. * scale,
                white,
            );
        }
        Engine::Katana => {
            let images = [
                art.texture(
                    ctx,
                    "hyacinth-steel-sword",
                    include_bytes!("../assets/engine_faces/katana.png"),
                ),
                art.texture(
                    ctx,
                    "hyacinth-steel-pipe",
                    include_bytes!("../assets/engine_faces/pipe.png"),
                ),
                art.texture(
                    ctx,
                    "hyacinth-steel-bar",
                    include_bytes!("../assets/engine_faces/bar.png"),
                ),
                art.texture(
                    ctx,
                    "hyacinth-steel-rod",
                    include_bytes!("../assets/engine_faces/rod.png"),
                ),
            ];
            let shapes = [
                patch.values[10].round().clamp(0., 3.) as usize,
                patch.values[12].round().clamp(0., 3.) as usize,
            ];
            let phase = view
                .a
                .first()
                .copied()
                .filter(|x| x.is_finite())
                .unwrap_or(0.);
            let depth = view
                .a
                .get(3)
                .copied()
                .filter(|x| x.is_finite())
                .unwrap_or(0.)
                .clamp(0., 1.);
            let swing = ((phase * std::f64::consts::TAU).sin() * depth * 0.10) as f32;
            let body_width = r.width().min(r.height() * 1.08) * 0.87;
            for i in 0..2 {
                let direction = if i == 0 { 1. } else { -1. };
                let at = r.center() + Vec2::new(direction * 8. * scale, -6. * scale);
                // Always two smaller, opposed bodies, even when both are swords.
                fit(
                    &p,
                    images[shapes[i]],
                    Rect::from_center_size(at, Vec2::new(body_width, body_width / (1000. / 350.))),
                    1000. / 350.,
                    direction * (0.64 + swing),
                    i == 1,
                );
            }
            caption(
                &p,
                Pos2::new(r.center().x, r.bottom() - 12. * scale),
                "STRUCTURE A / B · CONTINUOUS CONTACT",
                10. * scale,
                dim,
            );
        }
        _ => unreachable!(),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn meshes(
        ctx: &egui::Context,
        art: &mut Art,
        engine: Engine,
        view: &View,
        patch: Patch,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(510., 425.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    draw_center(
                        ui.painter(),
                        Rect::from_min_size(Pos2::ZERO, Vec2::new(510., 425.)),
                        engine,
                        view,
                        art,
                        ctx,
                        patch,
                    );
                });
            },
        )
    }
    fn vertices(out: &egui::FullOutput, id: egui::TextureId) -> Vec<Pos2> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Mesh(m) if m.texture_id == id => {
                    Some(m.vertices.iter().map(|v| v.pos))
                }
                _ => None,
            })
            .flatten()
            .collect()
    }
    #[test]
    fn snow_rotates_crystal_and_keeps_the_containment_housing_fixed() {
        let ctx = egui::Context::default();
        let mut art = Art::default();
        let mut view = View::default();
        let patch = Patch::new(Engine::Snow);
        view.b = vec![0.];
        let a = meshes(&ctx, &mut art, Engine::Snow, &view, patch);
        let flake = art.textures["hyacinth-red-crystal"].id();
        let housing = art.textures["hyacinth-snow-enclosure"].id();
        view.b = vec![90.];
        let b = meshes(&ctx, &mut art, Engine::Snow, &view, patch);
        assert_eq!(vertices(&a, housing), vertices(&b, housing));
        let center = Pos2::new(255., 204.5);
        for (a, b) in vertices(&a, flake).into_iter().zip(vertices(&b, flake)) {
            let delta = a - center;
            assert!((b - (center + Vec2::new(-delta.y, delta.x))).length() < 0.001);
        }
        view.b = vec![f64::MAX];
        let c = meshes(&ctx, &mut art, Engine::Snow, &view, patch);
        assert!(vertices(&c, flake)
            .iter()
            .all(|p| p.x.is_finite() && p.y.is_finite()));
    }
    #[test]
    fn katana_always_draws_two_crossed_bodies_and_follows_each_shape() {
        let ctx = egui::Context::default();
        let mut art = Art::default();
        let view = View::default();
        let mut patch = Patch::new(Engine::Katana);
        for (shape, key) in [
            (0, "hyacinth-steel-sword"),
            (1, "hyacinth-steel-pipe"),
            (2, "hyacinth-steel-bar"),
            (3, "hyacinth-steel-rod"),
        ] {
            patch.values[10] = shape as f64;
            patch.values[12] = shape as f64;
            let out = meshes(&ctx, &mut art, Engine::Katana, &view, patch);
            let bodies = vertices(&out, art.textures[key].id());
            assert_eq!(bodies.len(), 8, "two bodies even for identical shapes");
            assert!(bodies
                .iter()
                .all(|p| p.x > 0. && p.x < 510. && p.y > 0. && p.y < 425.));
            let slope = |p: &[Pos2]| (p[1].y - p[0].y) / (p[1].x - p[0].x);
            assert!(
                slope(&bodies[..4]) * slope(&bodies[4..]) < 0.,
                "opposite angles"
            );
        }
        patch.values[10] = 0.;
        patch.values[12] = 1.;
        let out = meshes(&ctx, &mut art, Engine::Katana, &view, patch);
        assert_eq!(
            vertices(&out, art.textures["hyacinth-steel-sword"].id()).len(),
            4
        );
        assert_eq!(
            vertices(&out, art.textures["hyacinth-steel-pipe"].id()).len(),
            4
        );
    }
}
