//! The diagrams read the same snapshots that feed the native phone panel.
use egui_baseview::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use hyacinth_dsp::engines::{Engine, View};
const LEFT: Color32 = Color32::from_rgb(133, 242, 197);
const RIGHT: Color32 = Color32::from_rgb(216, 161, 252);
const GOLD: Color32 = Color32::from_rgb(242, 195, 124);
const GRID: Color32 = Color32::from_rgb(53, 70, 74);
fn xy(rect: Rect, x: f32, y: f32) -> Pos2 {
    rect.min + Vec2::new(x * rect.width(), y * rect.height())
}
fn region(r: Rect, l: f32, t: f32, right: f32, b: f32) -> Rect {
    Rect::from_min_max(xy(r, l, t), xy(r, right, b))
}
fn label(p: &Painter, at: Pos2, s: &str, color: Color32) {
    p.text(at, Align2::CENTER_CENTER, s, FontId::monospace(11.), color);
}
fn line(p: &Painter, points: Vec<Pos2>, color: Color32, width: f32) {
    if points.len() > 1 {
        p.add(Shape::line(points, Stroke::new(width, color)));
    }
}
fn plot(p: &Painter, r: Rect, values: &[f64], scale: f32, c: Color32) {
    let n = values.len().saturating_sub(1).max(1) as f32;
    line(
        p,
        values
            .iter()
            .enumerate()
            .map(|(i, &v)| xy(r, i as f32 / n, 0.5 - v as f32 * scale))
            .collect(),
        c,
        1.4,
    );
}
fn swatches(p: &Painter, r: Rect, words: &[f64], running: bool) {
    let words = if running { words } else { &[] };
    for (i, label_text) in ["L", "R"].iter().enumerate() {
        let w = words.get(i).copied().unwrap_or(8388608.) as u32;
        let pos = xy(r, 0.20 + i as f32 * 0.45, 0.1);
        let color = Color32::from_rgb((w >> 16) as u8, (w >> 8) as u8, w as u8);
        p.rect_filled(Rect::from_center_size(pos, Vec2::new(34., 22.)), 4., color);
        label(
            p,
            pos + Vec2::new(62., 0.),
            &format!("{label_text} #{w:06X}"),
            Color32::WHITE,
        );
    }
}
fn stereo(p: &Painter, r: Rect, v: &View) {
    for (k, c) in [(1, LEFT), (3, RIGHT)] {
        line(
            p,
            v.lines
                .iter()
                .map(|l| xy(r, l[0] as f32, 0.5 - l[k] as f32 * 3.3))
                .collect(),
            c,
            1.4,
        );
    }
}
pub(crate) fn draw(p: &Painter, r: Rect, e: Engine, v: &View, running: bool) {
    match e {
        Engine::Omni => {
            let wave: Vec<f64> = v.scope.iter().map(|&x| x as f64).collect();
            plot(p, region(r, 0.03, 0.08, 0.97, 0.64), &wave, 0.8, LEFT);
            for (i, (&n, &level)) in v.a.iter().zip(&v.b).enumerate() {
                let pos = xy(r, (i as f32 + 0.5) / 8., 0.84);
                label(
                    p,
                    pos,
                    &format!("{} {:.0}%", note_name(n as u8), level * 100.),
                    GOLD,
                );
            }
        }
        Engine::Piano => {
            let grid = region(r, 0.025, 0.09, 0.975, 0.87);
            for i in 0..88 {
                let col = region(grid, i as f32 / 88., 0., (i + 1) as f32 / 88., 1.).shrink(0.6);
                p.rect_filled(col, 0., GRID);
                let h = (v.a.get(i).copied().unwrap_or(0.).sqrt() * 1.4).clamp(0., 1.) as f32;
                let hot = v.b.get(i).copied().unwrap_or(0.) > 0.2;
                p.rect_filled(
                    region(col, 0., 1. - h, 1., 1.),
                    0.,
                    if hot { GOLD } else { LEFT },
                );
            }
            label(p, xy(r, 0.035, 0.94), "A0", LEFT);
            label(p, xy(r, 0.965, 0.94), "C8", LEFT);
        }
        Engine::Ember => {
            for (i, c) in v.a.chunks_exact(7).take(32).enumerate() {
                let x = (i % 8) as f32;
                let y = (i / 8) as f32;
                let cell = region(r, x / 8., y / 4., (x + 1.) / 8., (y + 1.) / 4.).shrink(4.);
                let hot = (c[0] / 1.5).min(1.);
                let alive = 0.3 + 0.7 * c[1];
                p.rect_filled(
                    cell,
                    0.,
                    Color32::from_rgb(
                        ((58. + 190. * hot) * alive).round() as u8,
                        ((30. + 85. * hot) * alive).round() as u8,
                        (25. + 20. * hot).round() as u8,
                    ),
                );
                p.rect_filled(
                    region(cell, 0., 0.94, c[2].clamp(0., 1.) as f32, 1.),
                    0.,
                    Color32::LIGHT_BLUE,
                );
                for n in 1..4 {
                    let y = n as f32 / 4.;
                    p.line_segment(
                        [
                            xy(cell, 0., y),
                            xy(cell, 1., y) + Vec2::new(0., ((i + n) as f32).sin() * 3.),
                        ],
                        Stroke::new(1., Color32::BLACK.gamma_multiply(0.55)),
                    );
                }
                if c[4] > 0.12 {
                    line(
                        p,
                        vec![xy(cell, 0.35, 0.), xy(cell, 0.6, 0.4), xy(cell, 0.4, 1.)],
                        GOLD.gamma_multiply(c[4].min(0.85) as f32),
                        1.,
                    );
                }
                let radius = 3f32.max(cell.width().min(cell.height()) * 0.27);
                line(
                    p,
                    (0..=32)
                        .map(|j| {
                            let a = -std::f32::consts::FRAC_PI_2
                                + c[3].clamp(0., 1.) as f32 * std::f32::consts::TAU * j as f32
                                    / 32.;
                            cell.center() + Vec2::angled(a) * radius
                        })
                        .collect(),
                    GOLD,
                    2.,
                );
                if c[6] > 0.1 {
                    p.rect_filled(cell, 0., Color32::from_white_alpha((c[6] * 150.) as u8));
                }
            }
        }
        Engine::Learning => {
            swatches(p, r, &v.a, running);
            if v.a.len() < 1042 {
                return;
            }
            let l = &v.a[18..530];
            let right = &v.a[530..1042];
            let graph = region(r, 0.025, 0.23, 0.52, 0.78);
            plot(p, graph, l, 0.43, LEFT);
            plot(p, graph, right, 0.43, RIGHT);
            let orbit = region(r, 0.59, 0.22, 0.97, 0.79);
            let phase = v.a[5];
            for block in 0..16 {
                let points = (block * 32..=block * 32 + 32)
                    .map(|i| {
                        let f = (i as f64 + phase * 512.).rem_euclid(512.);
                        let j = f.floor() as usize;
                        let y = right[j] + (right[(j + 1) & 511] - right[j]) * f.fract();
                        xy(orbit, 0.5 + l[i & 511] as f32 * 0.46, 0.5 - y as f32 * 0.46)
                    })
                    .collect();
                let w = ((l[block * 32] * 0.8 * 8388608. + 0.5).floor() + 8388608.) as u32;
                line(
                    p,
                    points,
                    Color32::from_rgb((w >> 16) as u8, (w >> 8) as u8, w as u8),
                    1.5,
                );
            }
            for (i, name) in ["Pitch", "Pull", "Mass", "Goals", "RGB", "Echo"]
                .iter()
                .enumerate()
            {
                let x = i as f32 / 6.;
                let b = region(r, x + 0.008, 0.87, x + 0.157, 0.89);
                p.rect_filled(b, 0., GRID);
                p.rect_filled(region(b, 0., 0., v.a[6 + i] as f32, 1.), 0., LEFT);
                label(p, xy(b, 0.5, 0.5) + Vec2::new(0., 15.), name, LEFT);
            }
        }
        Engine::Contact => {
            let v0 = |i: usize| v.a.get(i).copied().unwrap_or(0.) as f32;
            let depth = v0(0);
            let face = 0.59;
            let tip = 0.42 + 0.46 * depth;
            let body = tip - 0.29;
            p.rect_filled(region(r, face, 0.18, 0.91, 0.77), 3., GRID);
            for y in [0.36, 0.56] {
                p.rect_filled(
                    region(r, face, y - 0.055, 0.84, y + 0.055),
                    1.,
                    Color32::BLACK,
                );
                p.rect_filled(
                    region(r, face + 0.015, y - 0.042, 0.78, y - 0.026),
                    0.,
                    LEFT.gamma_multiply(0.55),
                );
                p.rect_filled(region(r, body, y - 0.022, tip, y + 0.022), 0., GOLD);
                if v0(3) > 0.1 && v0(4) > 0. {
                    let end = (face + 0.02).max(tip + 0.005);
                    line(
                        p,
                        (0..9)
                            .map(|i| {
                                xy(
                                    r,
                                    tip + (end - tip) * i as f32 / 8.,
                                    y + (i as f32 * 2.).sin() * 0.045 * (1. - i as f32 / 9.),
                                )
                            })
                            .collect(),
                        GOLD.gamma_multiply(v0(3)),
                        1.5,
                    );
                }
            }
            p.rect_filled(
                region(r, body - 0.12, 0.24, body, 0.68),
                3.,
                Color32::DARK_GRAY,
            );
            p.line_segment(
                [xy(r, 0., 0.46), xy(r, body - 0.12, 0.46)],
                Stroke::new(7., GRID),
            );
            label(p, xy(r, body - 0.06, 0.15), "PLUG", LEFT);
            label(p, xy(r, 0.75, 0.10), "SOCKET", LEFT);
            p.rect_filled(region(r, face, 0.81, face + 0.29 * v0(1), 0.83), 0., LEFT);
            let wave = v.scope.iter().map(|&x| x as f64).collect::<Vec<_>>();
            plot(p, region(r, 0., 0.82, 1., 1.), &wave, 0.46, LEFT);
        }
        Engine::Garden => {
            swatches(p, r, v.b.get(12..14).unwrap_or(&[]), running);
            let grid = region(r, 0.025, 0.23, 0.49, 0.94);
            let rad = (grid.width() / 3.).min(grid.height() / 2.) * 0.34;
            for j in 0..6 {
                let center = xy(
                    grid,
                    ((j % 3) as f32 + 0.5) / 3.,
                    ((j / 3) as f32 + 0.5) / 2.,
                );
                p.circle_stroke(center, rad, Stroke::new(1., GRID));
                for ch in 0..2 {
                    let i = j + ch * 6;
                    if let (Some(&x), Some(&y)) = (v.a.get(i), v.b.get(i)) {
                        let to = center + Vec2::new(x as f32, -y as f32) * rad * 1.8;
                        let color = if ch == 0 { LEFT } else { RIGHT };
                        p.line_segment([center, to], Stroke::new(1.4, color));
                        p.circle_filled(to, 2.5, color);
                    }
                }
            }
            stereo(p, region(r, 0.52, 0.23, 0.97, 0.94), v);
        }
        Engine::Prism => {
            swatches(p, r, &v.b, running);
            let grid = region(r, 0.025, 0.24, 0.52, 0.93);
            for head in 0..4 {
                for ch in 0..2 {
                    for j in 0..32 {
                        let w = v.a.get((ch * 4 + head) * 32 + j).copied().unwrap_or(0.);
                        let alpha = (0.07 + 0.93 * (w * 6.).clamp(0., 1.).powf(0.6)) as f32;
                        let t = (head as f32 + ch as f32 * 0.37 + 0.10) / 4.;
                        p.rect_filled(
                            region(
                                grid,
                                j as f32 / 32.,
                                t,
                                (j + 1) as f32 / 32. - 0.002,
                                t + 0.075,
                            ),
                            0.,
                            if ch == 0 { RIGHT } else { GOLD }.gamma_multiply(alpha),
                        );
                    }
                }
            }
            stereo(p, region(r, 0.55, 0.24, 0.98, 0.93), v);
        }
        Engine::Loom => {
            swatches(p, r, &v.a, running);
            if v.a.len() < 5 {
                return;
            }
            let depth = v.a[4] as usize;
            if !(3..=6).contains(&depth) {
                return;
            }
            let grid = region(r, 0.015, 0.2, 0.59, 0.97);
            let h = 1. / (depth + 1) as f32;
            for (i, level) in v.a[5..].chunks_exact(68).take(depth + 1).enumerate() {
                let y = (i as f32 + 0.5) * h;
                if i < depth {
                    let c = Color32::from_rgb(level[1] as u8, level[2] as u8, level[3] as u8)
                        .gamma_multiply(0.18 + 0.82 * level[0] as f32);
                    p.line_segment(
                        [xy(grid, 0.33, y), xy(grid, 0.66, y)],
                        Stroke::new(1. + 3. * level[0] as f32, c),
                    );
                }
                for (x, trace, col) in [(0.17, &level[4..36], GOLD), (0.83, &level[36..68], LEFT)] {
                    let row = region(grid, x - 0.16, y - h * 0.39, x + 0.16, y + h * 0.39);
                    p.rect_filled(row, 2., GRID);
                    plot(p, row, trace, 0.43, col);
                }
                label(p, xy(grid, 0.5, y), &(512 >> i).to_string(), Color32::WHITE);
            }
            if v.b.len() >= 512 {
                let sc = region(r, 0.64, 0.22, 0.98, 0.95);
                plot(p, sc, &v.b[..256], 3.3, GOLD);
                plot(p, sc, &v.b[256..512], 3.3, LEFT);
            }
        }
        _ => {}
    }
}
pub(super) fn note_name(n: u8) -> String {
    format!(
        "{}{}",
        ["C", "D♭", "D", "E♭", "E", "F", "G♭", "G", "A♭", "A", "B♭", "B"][(n % 12) as usize],
        n as i32 / 12 - 1
    )
}

// Signal-first instruments keep their source's two-dimensional data views on
// the faceplate. The data comes from the audio worker; there is no UI oscillator.
const BLUE: Color32 = Color32::from_rgb(99, 205, 255);
const PINK: Color32 = Color32::from_rgb(255, 139, 203);
pub(super) fn primary_2d(e: Engine) -> bool {
    matches!(
        e,
        Engine::Learning | Engine::Garden | Engine::Prism | Engine::Loom | Engine::Moonshine
    )
}
fn sample_rgb(x: f64, gain: f64) -> Color32 {
    let x = if x.is_finite() { x } else { 0. };
    let word = ((x * gain * 8388608. + 0.5)
        .floor()
        .clamp(-8388608., 8388607.)
        + 8388608.) as u32;
    Color32::from_rgb((word >> 16) as u8, (word >> 8) as u8, word as u8)
}
fn signal_frame(p: &Painter, r: Rect, title: &str) -> Rect {
    p.rect_filled(r, 4., Color32::from_rgb(15, 20, 29));
    p.rect_stroke(
        r,
        4.,
        Stroke::new(1., GRID),
        egui_baseview::egui::StrokeKind::Inside,
    );
    label(p, xy(r, 0.5, 0.07), title, Color32::from_rgb(192, 199, 217));
    let plot = region(r, 0.035, 0.18, 0.965, 0.90);
    for i in 1..4 {
        let t = i as f32 / 4.;
        p.line_segment(
            [xy(plot, t, 0.), xy(plot, t, 1.)],
            Stroke::new(0.5, GRID.gamma_multiply(0.45)),
        );
        p.line_segment(
            [xy(plot, 0., t), xy(plot, 1., t)],
            Stroke::new(0.5, GRID.gamma_multiply(0.45)),
        );
    }
    plot
}
fn wave_pair(p: &Painter, r: Rect, l: &[f64], right: &[f64], scale: f32) {
    let plot_rect = signal_frame(p, r, "STEREO WAVEFORM");
    let clipped = p.with_clip_rect(plot_rect);
    plot(&clipped, plot_rect, l, scale, BLUE);
    plot(&clipped, plot_rect, right, scale, PINK);
    label(p, xy(r, 0.18, 0.95), "LEFT", BLUE);
    label(p, xy(r, 0.82, 0.95), "RIGHT", PINK);
}
fn phase_pair(p: &Painter, r: Rect, l: &[f64], right: &[f64], phase: f64, scale: f32, gain: f64) {
    let plot_rect = signal_frame(p, r, "RGB PHASE PORTRAIT");
    let side = plot_rect.width().min(plot_rect.height());
    let orbit = Rect::from_center_size(plot_rect.center(), Vec2::splat(side));
    let n = l.len().min(right.len());
    if n < 2 {
        return;
    }
    let sample = |i: usize| {
        let f = (i as f64 + phase * n as f64).rem_euclid(n as f64);
        let j = f.floor() as usize;
        let y = right[j] + (right[(j + 1) % n] - right[j]) * f.fract();
        xy(orbit, 0.5 + l[i % n] as f32 * scale, 0.5 - y as f32 * scale)
    };
    let clipped = p.with_clip_rect(plot_rect);
    for i in 0..n {
        clipped.line_segment(
            [sample(i), sample((i + 1) % n)],
            Stroke::new(1.65, sample_rgb(l[i], gain)),
        );
    }
}
pub(super) fn draw_primary(p: &Painter, r: Rect, e: Engine, v: &View) {
    let p = p.with_clip_rect(r);
    p.rect_filled(r, 0., Color32::from_rgb(28, 25, 36));
    // Leave the original mechanism caption at the top of the recessed display.
    let area = region(r, 0.012, 0.115, 0.988, 0.965);
    if e == Engine::Moonshine {
        let bars = signal_frame(
            &p,
            region(area, 0., 0., 1., 0.59),
            "MOONSHINE / 48 HARMONIC GRADES",
        );
        let peak = v.a.iter().chain(&v.b).copied().fold(0.001f64, f64::max);
        for (side, values) in [&v.a, &v.b].into_iter().enumerate() {
            for (h, &amp) in values.iter().take(48).enumerate() {
                let height = (amp.max(0.) / peak).sqrt() as f32;
                p.rect_filled(
                    region(
                        bars,
                        (h as f32 + side as f32 * 0.46) / 48.,
                        1. - height,
                        (h as f32 + side as f32 * 0.46 + 0.4) / 48.,
                        1.,
                    ),
                    0.,
                    if side == 0 { RIGHT } else { BLUE },
                );
            }
        }
        let left: Vec<_> = v.lines.iter().map(|x| x[1]).collect();
        let right: Vec<_> = v.lines.iter().map(|x| x[3]).collect();
        wave_pair(&p, region(area, 0., 0.61, 1., 1.), &left, &right, 0.55);
        return;
    }
    if e == Engine::Learning {
        let (l, right) = if v.a.len() >= 1042 {
            (&v.a[18..530], &v.a[530..1042])
        } else {
            (&[][..], &[][..])
        };
        wave_pair(&p, region(area, 0., 0., 0.57, 0.85), l, right, 0.43);
        phase_pair(
            &p,
            region(area, 0.585, 0., 1., 0.85),
            l,
            right,
            v.a.get(5).copied().unwrap_or(0.),
            0.46,
            0.8,
        );
        for (i, name) in ["Pitch", "Pull", "Mass", "Goals", "RGB", "Echo"]
            .iter()
            .enumerate()
        {
            let x = i as f32 / 6.;
            let bar = region(area, x + 0.01, 0.90, x + 0.155, 0.925);
            p.rect_filled(bar, 1., GRID);
            let strength = v.a.get(6 + i).copied().unwrap_or(0.).clamp(0., 1.) as f32;
            p.rect_filled(region(bar, 0., 0., strength, 1.), 1., BLUE);
            label(
                &p,
                xy(area, x + 0.0825, 0.976),
                name,
                Color32::from_gray(190),
            );
        }
        return;
    }
    let detail = signal_frame(
        &p,
        region(area, 0., 0., 0.30, 1.),
        match e {
            Engine::Garden => "COMPLEX STATES",
            Engine::Prism => "ATTENTION WEIGHTS",
            Engine::Loom => "ENCODE / RECONSTRUCT",
            _ => "",
        },
    );
    match e {
        Engine::Garden => {
            let radius = (detail.width() / 3.).min(detail.height() / 2.) * 0.34;
            for j in 0..6 {
                let center = xy(
                    detail,
                    ((j % 3) as f32 + 0.5) / 3.,
                    ((j / 3) as f32 + 0.5) / 2.,
                );
                p.circle_stroke(center, radius, Stroke::new(1., GRID));
                for ch in 0..2 {
                    let i = j + ch * 6;
                    if let (Some(&x), Some(&y)) = (v.a.get(i), v.b.get(i)) {
                        let to = center + Vec2::new(x as f32, -y as f32) * radius * 1.8;
                        let color = if ch == 0 { BLUE } else { PINK };
                        p.line_segment([center, to], Stroke::new(1.4, color));
                        p.circle_filled(to, 2.5, color);
                    }
                }
            }
        }
        Engine::Prism => {
            for head in 0..4 {
                for ch in 0..2 {
                    for j in 0..32 {
                        let w = v.a.get((ch * 4 + head) * 32 + j).copied().unwrap_or(0.);
                        let alpha = (0.07 + 0.93 * (w * 6.).clamp(0., 1.).powf(0.6)) as f32;
                        let y = (head as f32 + ch as f32 * 0.37 + 0.1) / 4.;
                        p.rect_filled(
                            region(
                                detail,
                                j as f32 / 32.,
                                y,
                                (j + 1) as f32 / 32. - 0.002,
                                y + 0.075,
                            ),
                            0.,
                            if ch == 0 { BLUE } else { PINK }.gamma_multiply(alpha),
                        );
                    }
                }
            }
        }
        Engine::Loom => {
            let depth = v.a.get(4).copied().unwrap_or(0.) as usize;
            if (3..=6).contains(&depth) {
                let h = 1. / (depth + 1) as f32;
                for (i, level) in
                    v.a.get(5..)
                        .unwrap_or(&[])
                        .chunks_exact(68)
                        .take(depth + 1)
                        .enumerate()
                {
                    let y = (i as f32 + 0.5) * h;
                    if i < depth {
                        p.line_segment(
                            [xy(detail, 0.35, y), xy(detail, 0.65, y)],
                            Stroke::new(
                                1. + 2. * level[0] as f32,
                                Color32::from_rgb(level[1] as u8, level[2] as u8, level[3] as u8),
                            ),
                        );
                    }
                    plot(
                        &p,
                        region(detail, 0., y - h * 0.38, 0.35, y + h * 0.38),
                        &level[4..36],
                        0.43,
                        BLUE,
                    );
                    plot(
                        &p,
                        region(detail, 0.65, y - h * 0.38, 1., y + h * 0.38),
                        &level[36..68],
                        0.43,
                        PINK,
                    );
                }
            }
        }
        _ => {}
    }
    let (l, right): (Vec<f64>, Vec<f64>) = if e == Engine::Loom {
        (
            v.b.get(..256).unwrap_or(&[]).to_vec(),
            v.b.get(256..512).unwrap_or(&[]).to_vec(),
        )
    } else {
        (
            v.lines.iter().map(|x| x[1]).collect(),
            v.lines.iter().map(|x| x[3]).collect(),
        )
    };
    wave_pair(&p, region(area, 0.315, 0., 0.715, 1.), &l, &right, 3.3);
    phase_pair(&p, region(area, 0.73, 0., 1., 1.), &l, &right, 0., 3.3, 1.);
}

#[cfg(test)]
mod primary_tests {
    use super::*;
    use egui_baseview::egui;
    use hyacinth_dsp::engines::{Action, Patch, Rack};
    fn geometry(shapes: &[egui::epaint::ClippedShape]) -> Vec<serde_json::Value> {
        use egui::Shape;
        use serde_json::json;
        let color = |c: Color32| [c.r(), c.g(), c.b(), c.a()];
        shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r) => Some(json!([
                    "rect",
                    r.rect.min.x,
                    r.rect.min.y,
                    r.rect.max.x,
                    r.rect.max.y,
                    color(r.fill)
                ])),
                Shape::LineSegment { points, stroke } => Some(json!([
                    "line",
                    points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                    color(stroke.color),
                    stroke.width
                ])),
                Shape::Path(path) => {
                    let egui::epaint::ColorMode::Solid(c) = path.stroke.color else {
                        return None;
                    };
                    Some(json!([
                        "line",
                        path.points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(),
                        color(c),
                        path.stroke.width
                    ]))
                }
                Shape::Circle(c) => Some(json!([
                    "circle",
                    c.center.x,
                    c.center.y,
                    c.radius,
                    color(c.fill),
                    color(c.stroke.color),
                    c.stroke.width
                ])),
                Shape::Text(t) => Some(json!([
                    "text",
                    t.pos.x,
                    t.pos.y,
                    t.galley.text(),
                    color(t.override_text_color.unwrap_or(t.fallback_color))
                ])),
                _ => None,
            })
            .collect()
    }
    #[test]
    fn signal_panels_use_live_data_and_keep_memory_material_in_3d() {
        assert!(!primary_2d(Engine::Memory));
        assert!(!primary_2d(Engine::Tube));
        let ctx = egui::Context::default();
        let folder = std::env::var_os("HYACINTH_SIGNAL_FRAMES");
        if let Some(folder) = &folder {
            std::fs::create_dir_all(folder).unwrap();
        }
        for engine in [
            Engine::Learning,
            Engine::Garden,
            Engine::Prism,
            Engine::Loom,
        ] {
            assert!(primary_2d(engine));
            let mut rack = Rack::new(48000.);
            let mut patch = Patch::new(engine);
            if engine == Engine::Learning {
                patch.values[3] = 0.55;
            }
            rack.configure(engine, patch, true);
            rack.action(Action::Note(60, true, 0.8));
            let mut first = None;
            let mut moved = false;
            for frame in 0..20 {
                rack.render(&mut [[0.; 2]; 2400]);
                let view = rack.view();
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(984., 234.))),
                        ..Default::default()
                    },
                    |ctx| {
                        let p = ctx.layer_painter(egui::LayerId::background());
                        draw_primary(
                            &p,
                            Rect::from_min_size(Pos2::ZERO, Vec2::new(984., 234.)),
                            engine,
                            &view,
                        );
                    },
                );
                let labels: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| {
                        if let egui::Shape::Text(t) = &s.shape {
                            Some(t.galley.text())
                        } else {
                            None
                        }
                    })
                    .collect();
                assert!(labels.contains(&"STEREO WAVEFORM"));
                assert!(labels.contains(&"RGB PHASE PORTRAIT"));
                assert!(out
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Path(p) if p.points.len()>100)));
                let data = geometry(&out.shapes);
                let encoded = serde_json::to_string(&data).unwrap();
                if let Some(first) = &first {
                    moved |= first != &encoded;
                } else {
                    first = Some(encoded.clone());
                }
                if let Some(folder) = &folder {
                    std::fs::write(
                        std::path::Path::new(folder)
                            .join(format!("{}-{frame:02}.json", engine as usize)),
                        encoded,
                    )
                    .unwrap();
                }
            }
            assert!(moved, "{} ignored live data", engine.name());
        }
    }
    #[test]
    fn moonshine_preserves_all_harmonics_and_original_visualizer_colors() {
        let ctx = egui::Context::default();
        let v = View {
            a: vec![0.25; 48],
            b: vec![0.5; 48],
            lines: (0..128)
                .map(|i| {
                    [
                        i as f64 / 127.,
                        (i as f64 * 0.1).sin() * 0.2,
                        0.,
                        (i as f64 * 0.13).cos() * 0.2,
                    ]
                })
                .collect(),
            ..View::default()
        };
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(984., 234.))),
                ..Default::default()
            },
            |ctx| {
                draw_primary(
                    &ctx.layer_painter(egui::LayerId::background()),
                    Rect::from_min_size(Pos2::ZERO, Vec2::new(984., 234.)),
                    Engine::Moonshine,
                    &v,
                );
            },
        );
        let bars = out
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.fill==RIGHT||r.fill==BLUE))
            .count();
        assert_eq!(bars, 96, "Both channels retain every harmonic grade");
        let waves: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Path(path) if path.points.len() == 128 => Some(path),
                _ => None,
            })
            .collect();
        assert_eq!(waves.len(), 2);
        for (path, color) in waves.iter().zip([BLUE, PINK]) {
            assert!(matches!(path.stroke.color,egui::epaint::ColorMode::Solid(c)if c==color));
            assert!(path
                .points
                .iter()
                .all(|p| p.x.is_finite() && p.y.is_finite()));
        }
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    Some(t.galley.text())
                } else {
                    None
                }
            })
            .collect();
        for name in [
            "MOONSHINE / 48 HARMONIC GRADES",
            "STEREO WAVEFORM",
            "LEFT",
            "RIGHT",
        ] {
            assert!(labels.contains(&name));
        }
    }
}
