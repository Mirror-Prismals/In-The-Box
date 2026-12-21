//! Portable drawing primitives for Starried's original stippled faceplate.
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use egui_baseview::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, Vec2};
use std::{cell::RefCell, collections::VecDeque};

pub(super) type Color = [f64; 4];
type Point = (f64, f64);
pub(super) const INK: Color = [0.80, 0.94, 1., 1.];
pub(super) const MUTED: Color = [0.46, 0.69, 0.79, 1.];
pub(super) const MINT: Color = [0.38, 0.90, 0.82, 1.];
pub(super) const VIOLET: Color = [0.69, 0.58, 0.93, 1.];
pub(super) const AMBER: Color = [0.97, 0.73, 0.43, 1.];
pub(super) const WIDTH: f32 = 1040.;
pub(super) const HEIGHT: f32 = 660.;
const UV: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));

pub(super) fn alpha(mut color: Color, opacity: f64) -> Color {
    color[3] = opacity;
    color
}

pub(super) fn accent(engine: usize) -> Color {
    [MINT, VIOLET, AMBER, [0.42, 0.75, 1., 1.]][engine.min(3)]
}

fn rgba(color: Color) -> Color32 {
    let [r, g, b, a] = color.map(|value| (value.clamp(0., 1.) * 255.).round() as u8);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn noise(mut seed: u32) -> f64 {
    seed ^= seed >> 16;
    seed = seed.wrapping_mul(0x7feb352d);
    seed ^= seed >> 15;
    seed = seed.wrapping_mul(0x846ca68b);
    seed ^= seed >> 16;
    (seed & 0xffffff) as f64 / 16777215.
}

#[derive(Default)]
pub(super) struct Art {
    background: Option<egui::TextureHandle>,
    glow: Option<egui::TextureHandle>,
    lettering: RefCell<VecDeque<(TextKey, egui::TextureHandle)>>,
}

impl Art {
    pub(super) fn prepare(&mut self, ctx: &egui::Context) {
        if self.background.is_none() {
            let pixels =
                image::load_from_memory(include_bytes!("../../assets/StarriedBackground.png"))
                    .expect("Starried's bundled faceplate should be a valid PNG");
            let max_side = ctx.input(|input| input.max_texture_side) as u32;
            let pixels = if pixels.width().max(pixels.height()) > max_side {
                pixels.resize(max_side, max_side, image::imageops::FilterType::Triangle)
            } else {
                pixels
            }
            .into_rgba8();
            self.background = Some(ctx.load_texture(
                "Starried background",
                egui::ColorImage::from_rgba_unmultiplied(
                    [pixels.width() as usize, pixels.height() as usize],
                    pixels.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            ));
        }
        if self.glow.is_none() {
            let side = 96;
            let mut bytes = Vec::with_capacity(side * side * 4);
            for y in 0..side {
                for x in 0..side {
                    let radius = 2.
                        * ((x as f64 + 0.5) / side as f64 - 0.5)
                            .hypot((y as f64 + 0.5) / side as f64 - 0.5);
                    let brightness =
                        255. * (-7. * radius * radius).exp() * ((1. - radius) * 5.).clamp(0., 1.);
                    bytes.extend_from_slice(&[255, 255, 255, brightness.round() as u8]);
                }
            }
            self.glow = Some(ctx.load_texture(
                "Starried glow",
                egui::ColorImage::from_rgba_unmultiplied([side, side], &bytes),
                egui::TextureOptions::LINEAR,
            ));
        }
    }
}

#[derive(PartialEq)]
struct TextKey {
    text: String,
    width: f64,
    size: f64,
    centered: bool,
    mono: bool,
}

pub(super) struct Canvas<'a> {
    painter: Painter,
    origin: Pos2,
    art: &'a Art,
}

impl<'a> Canvas<'a> {
    pub(super) fn new(painter: Painter, origin: Pos2, art: &'a Art) -> Self {
        Self {
            painter,
            origin,
            art,
        }
    }

    fn point(&self, (x, y): Point) -> Pos2 {
        self.origin + vec2(x as f32, y as f32)
    }

    pub(super) fn background(&self) {
        if let Some(background) = &self.art.background {
            self.painter.image(
                background.id(),
                Rect::from_min_size(self.origin, vec2(WIDTH, HEIGHT)),
                UV,
                Color32::WHITE,
            );
        }
    }

    pub(super) fn line(&self, a: Point, b: Point, color: Color, width: f64) {
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        let count = ((length / 2.35) as usize + 1).max(2);
        let ink = rgba(color);
        for i in 0..=count {
            let t = i as f64 / count as f64;
            let seed = (i * 71 + count * 31) as u32;
            let x = a.0 + (b.0 - a.0) * t + (noise(seed) - 0.5) * 0.75;
            let y = a.1 + (b.1 - a.1) * t + (noise(seed + 1) - 0.5) * 0.75;
            let radius = (width * 0.35).max(0.30) * (0.8 + 0.45 * noise(seed + 2));
            self.painter
                .circle_filled(self.point((x, y)), radius as f32, ink);
        }
    }

    pub(super) fn curve(&self, a: Point, control: Point, b: Point, color: Color, width: f64) {
        let length =
            (control.0 - a.0).hypot(control.1 - a.1) + (b.0 - control.0).hypot(b.1 - control.1);
        let count = ((length / 2.4) as usize).max(3);
        let ink = rgba(color);
        for i in 0..=count {
            let t = i as f64 / count as f64;
            let s = 1. - t;
            let seed = (i * 131 + count * 33) as u32;
            let x = s * s * a.0 + 2. * s * t * control.0 + t * t * b.0 + (noise(seed) - 0.5) * 0.85;
            let y =
                s * s * a.1 + 2. * s * t * control.1 + t * t * b.1 + (noise(seed + 1) - 0.5) * 0.85;
            let radius = (width * 0.35).max(0.31) * (0.8 + 0.45 * noise(seed + 2));
            self.painter
                .circle_filled(self.point((x, y)), radius as f32, ink);
        }
    }

    pub(super) fn arc(
        &self,
        center: Point,
        radius: f64,
        start: f64,
        end: f64,
        color: Color,
        width: f64,
    ) {
        if radius <= 0. || end <= start {
            return;
        }
        let count = (((end - start).to_radians() * radius / 2.1) as usize).max(2);
        let ink = rgba(color);
        for i in 0..=count {
            let a = (start + (end - start) * i as f64 / count as f64).to_radians();
            let seed = (i * 53 + count * 99) as u32;
            let r = radius + (noise(seed) - 0.5) * width.min(0.9);
            let pt = self.point((center.0 + r * a.cos(), center.1 + r * a.sin()));
            let dot = (width * 0.32).max(0.33) * (0.70 + 0.55 * noise(seed + 1));
            self.painter.circle_filled(pt, dot as f32, ink);
        }
    }

    pub(super) fn star(&self, point: Point, radius: f64, color: Color) {
        let center = self.point(point);
        self.painter
            .circle_filled(center, radius as f32, rgba(color));
        if radius > 1.6 {
            let tint = rgba(alpha(color, color[3] * 0.55));
            let length = radius as f32 * 4.;
            for size in [vec2(length, 0.5), vec2(0.5, length)] {
                self.painter
                    .rect_filled(Rect::from_center_size(center, size), 0., tint);
            }
        }
    }

    pub(super) fn halo(&self, point: Point, radius: f64, color: Color) {
        if let Some(glow) = &self.art.glow {
            let rect = Rect::from_center_size(self.point(point), Vec2::splat(radius as f32 * 2.));
            self.painter
                .image(glow.id(), rect, UV, rgba(alpha(color, color[3] * 0.24)));
        }
    }

    pub(super) fn cluster(&self, center: Point, radius: f64, color: Color) {
        self.halo(center, radius * 2.1, alpha(color, 0.15));
        let ink = rgba(color);
        for i in 0..30 {
            let a = i as f64 * 2.3999632297;
            let r = radius * ((i as f64 + 0.5) / 30.).sqrt();
            let point = self.point((center.0 + r * a.cos(), center.1 + r * a.sin()));
            self.painter
                .circle_filled(point, 0.40 + (i % 5) as f32 * 0.13, ink);
        }
        self.star(center, 1.6, INK);
    }

    pub(super) fn orbit(&self, center: Point, radius: f64, color: Color, value: f64) {
        let v = value.clamp(0., 1.);
        self.arc(
            center,
            radius + 3.,
            0.,
            360.,
            alpha(color, color[3] * 0.17),
            0.65,
        );
        self.arc(
            center,
            radius,
            135.,
            405.,
            alpha(color, color[3] * 0.25),
            1.2,
        );
        if v > 0. {
            self.arc(center, radius, 135., 135. + 270. * v, color, 1.6);
        }
        for i in 0..11 {
            let a = (135. + i as f64 * 27.).to_radians();
            self.star(
                (
                    center.0 + (radius + 7.) * a.cos(),
                    center.1 + (radius + 7.) * a.sin(),
                ),
                0.43,
                alpha(color, 0.32),
            );
        }
        let a = (135. + 270. * v).to_radians();
        let marker = (center.0 + radius * a.cos(), center.1 + radius * a.sin());
        self.halo(marker, 5., color);
        self.star(marker, 1.4, color);
    }

    pub(super) fn dots(&self, points: &[(f64, f64, f64)], color: Color) {
        let ink = rgba(color);
        for &(x, y, radius) in points {
            self.painter
                .circle_filled(self.point((x, y)), radius as f32, ink);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn text(
        &self,
        text: &str,
        x: f64,
        y: f64,
        width: f64,
        size: f64,
        color: Color,
        centered: bool,
        mono: bool,
    ) {
        if text.is_empty() {
            return;
        }
        let key = TextKey {
            text: text.to_owned(),
            width,
            size,
            centered,
            mono,
        };
        let mut cache = self.art.lettering.borrow_mut();
        let cached = cache.iter().position(|(existing, _)| &key == existing);
        let entry = if let Some(index) = cached {
            cache.remove(index).unwrap()
        } else {
            let Some(image) = rasterize_text(self.painter.ctx(), &key) else {
                return;
            };
            let texture = self.painter.ctx().load_texture(
                "Starried engraving",
                image,
                egui::TextureOptions::LINEAR,
            );
            (key, texture)
        };
        // The bitmap holds a tightly packed text line. Center it in the original layout slot.
        let [width_px, height_px] = entry.1.size();
        let raster_size = vec2(width_px as f32 / 2., height_px as f32 / 2.);
        let left = x + if centered {
            (width - raster_size.x as f64) / 2.
        } else {
            0.
        };
        self.painter.image(
            entry.1.id(),
            Rect::from_min_size(self.point((left, y)), raster_size),
            UV,
            rgba(color),
        );
        cache.push_back(entry);
        if cache.len() > 192 {
            cache.pop_front();
        }
    }
}

fn rasterize_text(ctx: &egui::Context, key: &TextKey) -> Option<egui::ColorImage> {
    let font = ctx.fonts(|fonts| {
        fonts
            .definitions()
            .font_data
            .get(if key.mono { "Hack" } else { "Ubuntu-Light" })
            .cloned()
    })?;
    let font = FontRef::try_from_slice_and_index(&font.font, font.index).ok()?;
    let scale = PxScale::from((key.size * 2.) as f32);
    let font = font.as_scaled(scale);
    let max_width = (key.width * 2.) as f32;
    let mut text = key.text.clone();
    let line_width = |text: &str| {
        let mut last = None;
        text.chars().fold(0., |width, character| {
            let glyph = font.glyph_id(character);
            let kern = last.map_or(0., |previous| font.kern(previous, glyph));
            last = Some(glyph);
            width + kern + font.h_advance(glyph)
        })
    };
    if line_width(&text) > max_width {
        let ellipsis_width = line_width("…");
        while !text.is_empty() && line_width(&text) + ellipsis_width > max_width {
            text.pop();
        }
        text.push('…');
    }
    let width = (line_width(&text).ceil() as usize + 2).max(2);
    let height = (key.size * 3.3).ceil() as usize;
    let mut bitmap = vec![0.0_f32; width * height];
    let mut cursor = 0.;
    let mut last = None;
    for character in text.chars() {
        let id = font.glyph_id(character);
        if let Some(previous) = last {
            cursor += font.kern(previous, id);
        }
        if let Some(glyph) = font.outline_glyph(
            id.with_scale_and_position(scale, ab_glyph::point(cursor, font.ascent() + 2.)),
        ) {
            let bounds = glyph.px_bounds();
            glyph.draw(|x, y, opacity| {
                let x = x as i32 + bounds.min.x as i32;
                let y = y as i32 + bounds.min.y as i32;
                if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                    bitmap[y as usize * width + x as usize] = opacity;
                }
            });
        }
        cursor += font.h_advance(id);
        last = Some(id);
    }
    // Match the original screen-print sampling density and deterministic jitter.
    let mut mask = vec![0u8; width * height * 4];
    let step = if key.size >= 20. { 2.15 } else { 1.75 };
    let mut y = 0.6;
    while y < height as f64 {
        let mut x = 0.6;
        while x < width as f64 {
            let seed = (x * 391. + y * 1277.) as u32;
            let px = x + (noise(seed) - 0.5) * 0.45;
            let py = y + (noise(seed + 1) - 0.5) * 0.45;
            let sx = (px.round() as usize).min(width - 1);
            let sy = (py.round() as usize).min(height - 1);
            let opacity = bitmap[sy * width + sx] as f64;
            if opacity >= 0.25 {
                let radius = (0.67 + 0.20 * noise(seed + 2)) * opacity.sqrt();
                let left = (px.floor() as usize).saturating_sub(1);
                let top = (py.floor() as usize).saturating_sub(1);
                for row in top..=(top + 3).min(height - 1) {
                    for col in left..=(left + 3).min(width - 1) {
                        let dist = (col as f64 + 0.5 - px).hypot(row as f64 + 0.5 - py);
                        let strength = ((radius + 0.5 - dist).clamp(0., 1.) * 255.).round() as u8;
                        let offset = (row * width + col) * 4;
                        mask[offset..offset + 3].fill(255);
                        mask[offset + 3] = mask[offset + 3].max(strength);
                    }
                }
            }
            x += step;
        }
        y += step;
    }
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [width, height],
        &mask,
    ))
}
