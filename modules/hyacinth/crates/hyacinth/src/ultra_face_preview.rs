//! Test-only exports of the actual egui engine faces, without a window or audio device.
//! The rasterizer consumes egui's tessellated meshes and texture uploads; it does
//! not redraw or approximate the instrument layout. Representative signal data
//! is a fixture, not a claim of live engine audio or native-device verification.
use super::*;
use crate::worker;
use egui_baseview::egui::{epaint, Pos2, Rect, TextureId};
use hyacinth_dsp::engines::View;
use std::{collections::HashMap, path::Path};

#[derive(Clone)]
struct Texture {
    size: [usize; 2],
    pixels: Vec<[f32; 4]>,
}
impl Texture {
    fn from_image(image: &egui::ColorImage) -> Self {
        Self {
            size: image.size,
            pixels: image
                .pixels
                .iter()
                .map(|c| c.to_array().map(|v| v as f32 / 255.))
                .collect(),
        }
    }
    fn sample(&self, uv: Pos2) -> [f32; 4] {
        let x = uv.x * self.size[0] as f32 - 0.5;
        let y = uv.y * self.size[1] as f32 - 0.5;
        let lo_x = x.floor() as isize;
        let lo_y = y.floor() as isize;
        let fx = x - lo_x as f32;
        let fy = y - lo_y as f32;
        let pixel = |x: isize, y: isize| {
            self.pixels[y.clamp(0, self.size[1] as isize - 1) as usize * self.size[0]
                + x.clamp(0, self.size[0] as isize - 1) as usize]
        };
        let a = pixel(lo_x, lo_y);
        let b = pixel(lo_x + 1, lo_y);
        let c = pixel(lo_x, lo_y + 1);
        let d = pixel(lo_x + 1, lo_y + 1);
        std::array::from_fn(|i| {
            let top = a[i] + (b[i] - a[i]) * fx;
            let bottom = c[i] + (d[i] - c[i]) * fx;
            top + (bottom - top) * fy
        })
    }
}
fn upload(textures: &mut HashMap<TextureId, Texture>, delta: &epaint::textures::TexturesDelta) {
    for (id, delta) in &delta.set {
        let epaint::ImageData::Color(image) = &delta.image;
        let image = Texture::from_image(image);
        if let Some([x, y]) = delta.pos {
            let target = textures
                .get_mut(id)
                .expect("partial texture upload has a base");
            assert!(x + image.size[0] <= target.size[0]);
            assert!(y + image.size[1] <= target.size[1]);
            for row in 0..image.size[1] {
                let to = (y + row) * target.size[0] + x;
                let from = row * image.size[0];
                target.pixels[to..to + image.size[0]]
                    .copy_from_slice(&image.pixels[from..from + image.size[0]]);
            }
        } else {
            textures.insert(*id, image);
        }
    }
}
fn cross(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}
fn raster(
    primitives: &[epaint::ClippedPrimitive],
    textures: &HashMap<TextureId, Texture>,
    width: u32,
    height: u32,
) -> image::RgbaImage {
    let mut pixels = vec![[0.06, 0.06, 0.07, 1.]; (width * height) as usize];
    for primitive in primitives {
        let epaint::Primitive::Mesh(mesh) = &primitive.primitive else {
            panic!("native callback drawing is not supported by the preview exporter");
        };
        let texture = textures
            .get(&mesh.texture_id)
            .expect("mesh texture uploaded");
        for triangle in mesh.indices.chunks_exact(3) {
            let vertices = triangle.map_indices(&mesh.vertices);
            let [a, b, c] = vertices.map(|v| v.pos);
            let area = cross(a, b, c);
            if area.abs() < 1e-7 {
                continue;
            }
            let min_x =
                a.x.min(b.x)
                    .min(c.x)
                    .max(primitive.clip_rect.left())
                    .max(0.)
                    .floor() as u32;
            let min_y =
                a.y.min(b.y)
                    .min(c.y)
                    .max(primitive.clip_rect.top())
                    .max(0.)
                    .floor() as u32;
            let max_x =
                a.x.max(b.x)
                    .max(c.x)
                    .min(primitive.clip_rect.right())
                    .min(width as f32)
                    .ceil() as u32;
            let max_y =
                a.y.max(b.y)
                    .max(c.y)
                    .min(primitive.clip_rect.bottom())
                    .min(height as f32)
                    .ceil() as u32;
            for y in min_y..max_y {
                for x in min_x..max_x {
                    let at = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                    if !primitive.clip_rect.contains(at) {
                        continue;
                    }
                    let weights = [
                        cross(b, c, at) / area,
                        cross(c, a, at) / area,
                        cross(a, b, at) / area,
                    ];
                    if weights.iter().any(|w| *w < -0.00001) {
                        continue;
                    }
                    let uv = Pos2::new(
                        (0..3).map(|i| vertices[i].uv.x * weights[i]).sum(),
                        (0..3).map(|i| vertices[i].uv.y * weights[i]).sum(),
                    );
                    let sampled = texture.sample(uv);
                    let vertex: [f32; 4] = std::array::from_fn(|channel| {
                        (0..3)
                            .map(|i| {
                                vertices[i].color.to_array()[channel] as f32 / 255. * weights[i]
                            })
                            .sum()
                    });
                    let source: [f32; 4] = std::array::from_fn(|i| sampled[i] * vertex[i]);
                    let target = &mut pixels[(y * width + x) as usize];
                    for i in 0..4 {
                        target[i] = source[i] + target[i] * (1. - source[3]);
                    }
                }
            }
        }
    }
    image::RgbaImage::from_fn(width, height, |x, y| {
        let p = pixels[(y * width + x) as usize];
        image::Rgba(std::array::from_fn(|i| {
            (p[i].clamp(0., 1.) * 255.).round() as u8
        }))
    })
}
// Keep triangle indexing explicit while avoiding temporary vertex allocations.
trait TriangleVertices {
    fn map_indices<'a>(&self, vertices: &'a [epaint::Vertex]) -> [&'a epaint::Vertex; 3];
}
impl TriangleVertices for [u32] {
    fn map_indices<'a>(&self, vertices: &'a [epaint::Vertex]) -> [&'a epaint::Vertex; 3] {
        [
            &vertices[self[0] as usize],
            &vertices[self[1] as usize],
            &vertices[self[2] as usize],
        ]
    }
}

#[derive(Default)]
struct PreviewHost;
impl GuiContext for PreviewHost {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }
    fn request_resize(&self) -> bool {
        true
    }
    unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
    unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, _: f32) {}
    unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
    fn get_state(&self) -> PluginState {
        PluginState {
            version: "preview".into(),
            params: Default::default(),
            fields: Default::default(),
        }
    }
    fn set_state(&self, _: PluginState) {}
}
fn fixture(engine: Engine) -> View {
    let mut view = View::default();
    view.scope = (0..256)
        .map(|i| ((i as f32 * 0.13).sin() + (i as f32 * 0.037).sin() * 0.25) * 0.5)
        .collect();
    view.info = match engine {
        Engine::Soda => "Two liquid jets · pressure field active",
        Engine::Snow => "Sixfold crystal · live rotation",
        Engine::Katana => "Steel · two physical bodies · continuous contact",
        Engine::Moonshine => "Monstrous Moonshine · stereo orbit interference",
        _ => "",
    }
    .into();
    if engine == Engine::Moonshine {
        view.a = (0..48)
            .map(|i| (-(i as f64) / 15.).exp() * (0.1 + (i as f64 * 0.47).sin().abs()))
            .collect();
        view.b = (0..48)
            .map(|i| (-(i as f64) / 17.).exp() * (0.15 + (i as f64 * 0.39 + 0.4).cos().abs()))
            .collect();
        view.lines = (0..256)
            .map(|i| {
                let x = i as f64 / 255.;
                [x, (x * 29.).sin() * 0.7, x, (x * 29. + 0.55).sin() * 0.6]
            })
            .collect();
    } else if engine == Engine::Snow {
        view.b = vec![24.];
    }
    view
}
fn panel(engine: Engine) -> EmbeddedHyacinthUltraPanel {
    let controls = Arc::new(HyacinthUltraControls::default());
    let parameter = &controls.engine(0).engine;
    unsafe {
        parameter
            .as_ptr()
            .set_normalized_value(parameter.preview_normalized(engine as i32));
    }
    let displays: [Arc<DisplayState>; 3] =
        std::array::from_fn(|_| Arc::new(DisplayState::default()));
    let bus = Arc::new(worker::Bus::new(128));
    *bus.view.lock().unwrap() = (engine, fixture(engine));
    *displays[0].bus.write().unwrap() = Some(bus);
    EmbeddedHyacinthUltraPanel::new(controls, displays)
}
fn frame(ctx: &egui::Context, panel: &mut EmbeddedHyacinthUltraPanel) -> egui::FullOutput {
    let host: Arc<dyn GuiContext> = Arc::new(PreviewHost);
    ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440., 980.))),
            time: Some(0.),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| panel.draw(ui, Some(&host), "h1_"));
        },
    )
}
fn export(directory: &Path, engine: Engine, name: &str) {
    let mut panel = panel(engine);
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(1.);
    let mut textures = HashMap::new();
    for pass in 0..3 {
        let output = frame(&ctx, &mut panel);
        upload(&mut textures, &output.textures_delta);
        if pass == 2 {
            let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
            raster(&primitives, &textures, 1440, 980)
                .save(directory.join(format!("{name}.png")))
                .unwrap();
        }
    }
}
#[test]
fn export_original_profile_engine_previews() {
    let Some(directory) = std::env::var_os("HYACINTH_ULTRA_PREVIEW_DIR") else {
        return;
    };
    let directory = Path::new(&directory);
    std::fs::create_dir_all(directory).unwrap();
    for (engine, name) in [
        (Engine::Memory, "memory"),
        (Engine::Soda, "soda"),
        (Engine::Snow, "snow"),
        (Engine::Katana, "katana"),
        (Engine::Moonshine, "moonshine"),
    ] {
        export(directory, engine, name);
    }
}
#[test]
fn engine_controls_remain_left_of_the_center_visualizer() {
    for engine in [
        Engine::Soda,
        Engine::Snow,
        Engine::Katana,
        Engine::Moonshine,
    ] {
        let ctx = egui::Context::default();
        let mut panel = panel(engine);
        frame(&ctx, &mut panel);
        let output = frame(&ctx, &mut panel);
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos)),
                _ => None,
            })
            .collect();
        let first = specs(engine as usize)[0].label;
        assert!(
            labels.iter().any(|(s, p)| s == first
                && p.x >= 18.
                && p.x < 442.
                && p.y >= 114.
                && p.y < 735.),
            "{} first control must stay in left column",
            engine.name()
        );
        assert!(
            labels.iter().any(|(s, p)| s == engine.name()
                && p.x >= 454.
                && p.x < 1012.
                && p.y >= 114.
                && p.y < 200.),
            "{} title must stay over center visualizer",
            engine.name()
        );
        assert!(
            labels
                .iter()
                .any(|(s, p)| s == "Envelopes" && p.x >= 1024. && p.x < 1422.),
            "right modulation bank retained"
        );
        assert!(
            !labels.iter().any(|(s, p)| s == first && p.y >= 747.),
            "engine knobs must not move to bottom routing deck"
        );
    }
}
