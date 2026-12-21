//! Live physical displays. Geometry is rebuilt from the worker's published View;
//! there is deliberately no animation clock or independent simulation here.
use egui_baseview::egui::{self, Color32, Painter, Pos2, Rect, Shape, Vec2};
use hyacinth_dsp::engines::{Engine, View};
use std::f32::consts::TAU;
type V = [f32; 3];
const IVORY: Color32 = Color32::from_rgb(228, 210, 181);
const JADE: Color32 = Color32::from_rgb(129, 186, 174);
const COPPER: Color32 = Color32::from_rgb(173, 111, 76);
const LAVENDER: Color32 = Color32::from_rgb(174, 152, 200);
const GOLD: Color32 = Color32::from_rgb(239, 183, 91);
fn add(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn mul(a: V, b: f32) -> V {
    a.map(|x| x * b)
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V) -> V {
    mul(
        a,
        1. / a.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6),
    )
}
fn sample(a: &[f64], i: usize) -> f32 {
    a.get(i).copied().filter(|x| x.is_finite()).unwrap_or(0.) as f32
}
fn bounded(a: &[f64], i: usize) -> f32 {
    sample(a, i).clamp(-1., 1.)
}
fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0., 1.);
    Color32::from_rgb(
        (a.r() as f32 * (1. - t) + b.r() as f32 * t) as u8,
        (a.g() as f32 * (1. - t) + b.g() as f32 * t) as u8,
        (a.b() as f32 * (1. - t) + b.b() as f32 * t) as u8,
    )
}
#[derive(Default)]
struct Scene {
    faces: Vec<([V; 3], Color32)>,
}
impl Scene {
    fn tri(&mut self, a: V, b: V, c: V, color: Color32) {
        self.faces.push(([a, b, c], color));
    }
    fn quad(&mut self, a: V, b: V, c: V, d: V, color: Color32) {
        self.tri(a, b, c, color);
        self.tri(a, c, d, color);
    }
    fn rod(&mut self, a: V, b: V, r: f32, color: Color32) {
        let axis = unit(sub(b, a));
        let u = mul(
            unit(cross(
                axis,
                if axis[2].abs() < 0.9 {
                    [0., 0., 1.]
                } else {
                    [0., 1., 0.]
                },
            )),
            r,
        );
        let v = cross(axis, u);
        for i in 0..8 {
            let ring = |j| {
                let t = TAU * j as f32 / 8.;
                add(mul(u, t.cos()), mul(v, t.sin()))
            };
            let x = ring(i);
            let y = ring(i + 1);
            self.quad(add(a, x), add(a, y), add(b, y), add(b, x), color);
            self.tri(a, add(a, y), add(a, x), color);
            self.tri(b, add(b, x), add(b, y), color);
        }
    }
    fn ball(&mut self, c: V, r: f32, color: Color32) {
        for j in 0..6 {
            for i in 0..12 {
                let point = |i, j| {
                    let a = TAU * i as f32 / 12.;
                    let b = std::f32::consts::PI * j as f32 / 6.;
                    add(
                        c,
                        [r * b.sin() * a.cos(), r * b.sin() * a.sin(), r * b.cos()],
                    )
                };
                self.quad(
                    point(i, j),
                    point(i + 1, j),
                    point(i + 1, j + 1),
                    point(i, j + 1),
                    color,
                );
            }
        }
    }
    fn soft_body(&mut self,c:V,r:f32,strain:f32,angle:f32,color:Color32){
        if strain==0. {self.ball(c,r,color);return;}
        let start=self.faces.len();self.ball([0.;3],r,color);
        for (face,_) in &mut self.faces[start..] {for v in face {let x=v[0]*(1.-strain);let y=v[1]*(1.-0.35*strain);*v=add(c,[x*angle.cos()-y*angle.sin(),x*angle.sin()+y*angle.cos(),v[2]]);}}
    }
    fn ring(&mut self, c: V, rx: f32, ry: f32, r: f32, color: Color32) {
        for i in 0..40 {
            for j in 0..6 {
                let point = |i, j| {
                    let a = TAU * i as f32 / 40.;
                    let b = TAU * j as f32 / 6.;
                    add(
                        c,
                        [
                            (rx + r * b.cos()) * a.cos(),
                            (ry + r * b.cos()) * a.sin(),
                            r * b.sin(),
                        ],
                    )
                };
                self.quad(
                    point(i, j),
                    point(i + 1, j),
                    point(i + 1, j + 1),
                    point(i, j + 1),
                    color,
                );
            }
        }
    }
    fn block(&mut self, c: V, size: V, color: Color32) {
        let p = |x, y, z| add(c, [size[0] * x / 2., size[1] * y / 2., size[2] * z / 2.]);
        self.quad(
            p(-1., -1., 1.),
            p(1., -1., 1.),
            p(1., 1., 1.),
            p(-1., 1., 1.),
            color,
        );
        self.quad(
            p(-1., -1., -1.),
            p(-1., -1., 1.),
            p(-1., 1., 1.),
            p(-1., 1., -1.),
            color,
        );
        self.quad(
            p(1., 1., -1.),
            p(1., 1., 1.),
            p(1., -1., 1.),
            p(1., -1., -1.),
            color,
        );
        self.quad(
            p(-1., -1., -1.),
            p(1., -1., -1.),
            p(1., -1., 1.),
            p(-1., -1., 1.),
            color,
        );
        self.quad(
            p(-1., 1., 1.),
            p(1., 1., 1.),
            p(1., 1., -1.),
            p(-1., 1., -1.),
            color,
        );
    }
    fn draw(mut self, p: &Painter, r: Rect) {
        // Fixed near-front camera, matching the enclosure. Back-to-front faces,
        // per-face diffuse lighting and a warm key light give actual 3D depth.
        let depth = |v: V| v[1] * 0.48 + v[2] * 0.88;
        self.faces.sort_by(|a, b| {
            let z = |t: &([V; 3], Color32)| t.0.iter().map(|&v| depth(v)).sum::<f32>();
            z(a).total_cmp(&z(b))
        });
        let project = |v: V| {
            Pos2::new(
                r.center().x + v[0] * r.width() / 9.6,
                r.center().y - (v[1] * 0.88 - v[2] * 0.48) * r.height() / 2.6,
            )
        };
        let light = unit([-0.4, -0.3, 1.]);
        let mut mesh = egui::Mesh::default();
        for (t, c) in self.faces {
            let n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
            let diffuse = n.iter().zip(light).map(|(a, b)| a * b).sum::<f32>().abs();
            let gain = 0.48 + 0.52 * diffuse;
            let color = Color32::from_rgb(
                (c.r() as f32 * gain) as u8,
                (c.g() as f32 * gain) as u8,
                (c.b() as f32 * gain) as u8,
            );
            let start = mesh.vertices.len() as u32;
            for v in t {
                mesh.colored_vertex(project(v), color);
            }
            mesh.add_triangle(start, start + 1, start + 2);
        }
        p.add(Shape::mesh(mesh));
    }
}
fn scene(e: Engine, v: &View) -> Scene {
    let mut s = Scene::default();
    let energy = if v.scope.is_empty() {
        0.
    } else {
        (v.scope.iter().map(|x| x * x).sum::<f32>() / v.scope.len() as f32)
            .sqrt()
            .clamp(0., 1.)
    };
    match e {
        Engine::Kick => {
            s.ring([0., 0., 0.12], 1.03, 0.94, 0.065, COPPER);
            for j in 0..8 {
                for i in 0..48 {
                    let pt = |i, j| {
                        let a = TAU * i as f32 / 48.;
                        let r = j as f32 / 8.;
                        [r * a.cos(), r * a.sin(), 0.15 + energy * 0.7 * (1. - r * r)]
                    };
                    s.quad(
                        pt(i, j),
                        pt(i + 1, j),
                        pt(i + 1, j + 1),
                        pt(i, j + 1),
                        IVORY,
                    );
                }
            }
            for i in 0..12 {
                let a = TAU * i as f32 / 12.;
                s.ball([1.1 * a.cos(), a.sin(), 0.18], 0.055, LAVENDER);
            }
            s.rod([2., 0.6, 0.2], [0.45, 0., 0.35 + energy], 0.045, COPPER);
            s.ball([0.45, 0., 0.35 + energy], 0.18, LAVENDER);
            for i in 0..12 {
                let value = bounded(&v.a, i * v.a.len() / 12);
                s.block(
                    [-3.9 + i as f32 * 0.14, 0., 0.15 + value.abs() * 0.2],
                    [0.085, 0.8 + value.abs() * 0.7, 0.12],
                    JADE,
                );
            }
        }
        Engine::Chain => {
            let pt = |i| [-3.5 + i as f32 * 1.4, 0., 0.3];
            for edge in &v.lines {
                let a = edge[0] as usize;
                let b = edge[1] as usize;
                if a < 6 && b < 6 {
                    s.rod(
                        pt(a),
                        pt(b),
                        0.018 + edge[2].abs().min(1.) as f32 * 0.05,
                        COPPER,
                    );
                }
            }
            for i in 0..6 {
                let x = pt(i);
                s.ring(x, 0.42, 0.42, 0.025, IVORY);
                let levels = (v.a.len() / 6).max(1);
                let pops = &v.a[(i * levels).min(v.a.len())..];
                let mean = (0..levels)
                    .map(|j| sample(pops, j) * (j as f32 / (levels - 1).max(1) as f32 - 0.5))
                    .sum::<f32>();
                s.ball(
                    add(x, [0., 0., 0.12 + mean * 0.15]),
                    0.23,
                    blend(JADE, GOLD, sample(pops, 2)),
                );
                for j in 0..levels {
                    let a = TAU * j as f32 / levels as f32;
                    let h = sample(pops, j).clamp(0., 1.);
                    s.rod(
                        add(x, [a.cos() * 0.33, a.sin() * 0.33, 0.]),
                        add(x, [a.cos() * 0.33, a.sin() * 0.33, 0.1 + h * 0.45]),
                        0.025,
                        LAVENDER,
                    );
                }
            }
        }
        Engine::Airtrace => {
            for i in 0..5 {
                let x = -3.6 + i as f32 * 1.8;
                let a = bounded(&v.a, i * 19);
                s.block([x, -0.3, 0.08], [0.45, 0.3, 0.15], COPPER);
                s.rod([x, -0.3, 0.1], [x, 0.25, 0.4], 0.035, COPPER);
                s.ring(
                    [x, 0.25, 0.4 + a * 0.12],
                    0.30,
                    0.30,
                    0.03,
                    blend(JADE, GOLD, a.abs()),
                );
            }
            for i in 0..96 {
                let h = sample(&v.a, i).abs().min(1.);
                s.block(
                    [-4. + i as f32 * 8. / 95., -0.78, 0.04 + h * 0.4],
                    [0.05, 0.15, 0.06 + h * 0.8],
                    blend(LAVENDER, GOLD, h),
                );
            }
            let x = -4. + sample(&v.b, 0).clamp(0., 1.) * 8.;
            s.rod([x, -0.95, 0.1], [x, 0.85, 0.1], 0.016, GOLD);
        }
        Engine::Egress => {
            for y in [-0.92, 0.92] {
                s.block([0., y, 0.12], [8.5, 0.12, 0.25], IVORY);
            }
            for a in &v.lines {
                s.soft_body(
                    [(a[0] as f32 - 0.5) * 8., (0.5 - a[1] as f32) * 1.5, 0.12],
                    0.065,
                    a[2] as f32, -(a[3] as f32), JADE,
                );
            }
            for y in [-0.65, 0.65] {
                s.block([2.4, y, 0.2], [0.16, 0.7, 0.4], COPPER);
            }
        }
        Engine::Snow => {
            let angle=v.b.first().copied().unwrap_or(17.).to_radians() as f32;
            s.rod([-angle.cos()*1.12,angle.sin()*0.9,0.2],[angle.cos()*1.12,-angle.sin()*0.9,0.2],0.008,JADE);
            for l in &v.lines {
                s.rod(
                    [l[0] as f32 * 1.05, l[1] as f32 * 0.85, 0.15],
                    [l[2] as f32 * 1.05, l[3] as f32 * 0.85, 0.15],
                    0.016 + energy * 0.02,
                    blend(LAVENDER, IVORY, energy),
                );
            }
            for i in 0..v.a.len().min(96) {
                let h = bounded(&v.a, i * v.a.len() / 96);
                s.rod(
                    [-3.8 + i as f32 * 0.02, -0.5, 0.1],
                    [-3.8 + i as f32 * 0.02, -0.5 + h * 0.6, 0.1],
                    0.007,
                    JADE,
                );
            }
        }
        Engine::Tube => {
            for i in 0..48 {
                let x = -4. + i as f32 * 8. / 47.;
                let pressure = (0..v.a.len())
                    .map(|j| {
                        bounded(&v.a, j)
                            * (std::f32::consts::PI * (j + 1) as f32 * i as f32 / 47.).sin()
                    })
                    .sum::<f32>()
                    .tanh();
                s.ring(
                    [x, 0., 0.25 + pressure * 0.18],
                    0.018,
                    0.44 + pressure * 0.1,
                    0.02,
                    blend(JADE, GOLD, (pressure + 1.) * 0.5),
                );
            }
            for y in [-0.5, 0.5] {
                s.rod([-4., y, 0.2], [4., y, 0.2], 0.028, IVORY);
            }
        }
        Engine::Excitable | Engine::Soliton => {
            let n = if e == Engine::Excitable { 32 } else { 24 };
            let pt = |i| {
                let a = TAU * (i % n) as f32 / n as f32;
                let q = bounded(&v.a, i % n);
                let r = if e == Engine::Soliton {
                    1. + q * 0.22
                } else {
                    1.
                };
                [
                    3.7 * a.cos() * r,
                    0.72 * a.sin() * r,
                    0.12 + if e == Engine::Excitable {
                        q.max(0.) * 0.35
                    } else {
                        0.
                    },
                ]
            };
            for i in 0..n {
                s.rod(pt(i), pt(i + 1), 0.02, COPPER);
                s.ball(pt(i), 0.09, blend(JADE, GOLD, bounded(&v.a, i).max(0.)));
                s.rod(
                    pt(i),
                    add(pt(i), [0., 0., bounded(&v.b, i) * 0.3]),
                    0.016,
                    LAVENDER,
                );
            }
        }
        Engine::Omni => {
            for i in 0..24 {
                let level =
                    v.a.iter()
                        .enumerate()
                        .filter(|(_, n)| (**n as usize) % 24 == i)
                        .map(|(j, _)| sample(&v.b, j))
                        .fold(0., f32::max);
                let x = -4. + i as f32 * 8. / 23.;
                let displacement = v
                    .scope
                    .get(i * v.scope.len() / 24)
                    .copied()
                    .filter(|x| x.is_finite())
                    .unwrap_or(0.)
                    .clamp(-1., 1.)
                    * level
                    * 0.18;
                let h = 0.35 + (i % 6) as f32 * 0.12;
                s.block(
                    [x, 0.1, 0.12 + level * 0.15 + displacement],
                    [0.23, h, 0.2],
                    blend(IVORY, GOLD, level),
                );
                s.block(
                    [x, -h * 0.15, 0.23 + level * 0.15 + displacement],
                    [0.12, 0.055, 0.04],
                    COPPER,
                );
            }
        }
        Engine::Piano => {
            for i in 0..88 {
                let e = sample(&v.a, i).sqrt().min(1.);
                let x = -4.2 + i as f32 * 8.4 / 87.;
                let sharp = matches!((i + 9) % 12, 1 | 3 | 6 | 8 | 10);
                s.block(
                    [x, -0.15, 0.12 - e * 0.09],
                    [0.085, if sharp { 0.7 } else { 1.2 }, 0.12],
                    if sharp {
                        LAVENDER
                    } else {
                        blend(IVORY, GOLD, e)
                    },
                );
                s.rod(
                    [x, 0.45, 0.14],
                    [x + bounded(&v.b, i) * 0.015, 0.95, 0.14 + e * 0.3],
                    0.008,
                    COPPER,
                );
            }
        }
        Engine::Ember => {
            for i in 0..32 {
                let x = -3.6 + (i % 8) as f32 * 1.03;
                let y = -0.72 + (i / 8) as f32 * 0.48;
                let heat = (sample(&v.a, i * 7) / 2.4).clamp(0., 1.);
                let fuel = sample(&v.a, i * 7 + 1).clamp(0., 1.);
                let flash = sample(&v.a, i * 7 + 6).clamp(0., 1.);
                s.block([x, y, 0.04], [0.9, 0.38, 0.1], LAVENDER);
                s.ball(
                    [x, y, 0.12 + heat * 0.14],
                    0.065 + fuel * 0.095,
                    blend(COPPER, GOLD, (heat + flash).min(1.)),
                );
            }
        }
        Engine::Learning => {
            for ch in 0..2 {
                let cx = if ch == 0 { -2.25 } else { 2.25 };
                s.ring([cx, 0., 0.16], 1.18, 0.75, 0.04, COPPER);
                for i in 0..64 {
                    let angle = TAU * i as f32 / 64.;
                    let raw = bounded(&v.a, 18 + ch * 512 + i * 8);
                    let radius = 1. + raw * 0.17;
                    let p = [
                        cx + 1.05 * angle.cos() * radius,
                        0.66 * angle.sin() * radius,
                        0.18 + raw * 0.15,
                    ];
                    s.ball(p, 0.033, blend(JADE, LAVENDER, (raw + 1.) * 0.5));
                }
                let a = sample(&v.a, 5) * TAU;
                s.rod(
                    [cx, 0., 0.16],
                    [cx + a.cos(), a.sin() * 0.65, 0.2 + bounded(&v.a, 4) * 0.1],
                    0.025,
                    IVORY,
                );
            }
            for i in 0..6 {
                let h = sample(&v.a, 6 + i).clamp(0., 1.);
                s.block(
                    [-0.55 + i as f32 * 0.22, 0., 0.1 + h * 0.2],
                    [0.12, 0.35, 0.1 + h * 0.4],
                    GOLD,
                );
            }
        }
        Engine::Contact => {
            let depth = sample(&v.a, 0).clamp(0., 1.);
            let charge = sample(&v.a, 2).clamp(0., 1.);
            let flash = sample(&v.a, 3).clamp(0., 1.);
            s.block([2., 0., 0.1], [2.8, 1.4, 0.2], IVORY);
            let tip = -0.8 + depth * 1.9;
            s.block([tip - 1.4, 0., 0.2], [1.4, 1.25, 0.32], LAVENDER);
            for y in [-0.35, 0.35] {
                s.block([1.8, y, 0.22], [1.9, 0.17, 0.12], COPPER);
                s.rod(
                    [tip - 0.8, y, 0.4],
                    [tip, y, 0.4],
                    0.06,
                    blend(COPPER, GOLD, charge),
                );
                if flash > 0.01 {
                    for i in 0..10 {
                        let p = |j| {
                            let f = j as f32 / 10.;
                            [
                                tip + (0.85 - tip) * f,
                                y + ((j * 7) as f32).sin() * 0.1 * flash,
                                0.4,
                            ]
                        };
                        s.rod(p(i), p(i + 1), 0.008 + flash * 0.02, GOLD);
                    }
                }
            }
        }
        Engine::Garden => {
            for i in 0..6 {
                let x = -3.5 + i as f32 * 1.4;
                s.ring([x, 0., 0.1], 0.48, 0.5, 0.03, IVORY);
                for ch in 0..2 {
                    let a = bounded(&v.a, i + ch * 6);
                    let b = bounded(&v.b, i + ch * 6);
                    let pt = [x + a * 0.34, b * 0.34, 0.2 + (a * a + b * b).sqrt() * 0.13];
                    s.rod([x, 0., 0.14], pt, 0.025, COPPER);
                    s.ball(pt, 0.11, if ch == 0 { JADE } else { LAVENDER });
                }
                if i < 5 {
                    s.rod([x + 0.5, 0., 0.08], [x + 0.9, 0., 0.08], 0.04, COPPER);
                }
            }
        }
        Engine::Prism => {
            for h in 0..4 {
                let cx = -3. + h as f32 * 2.;
                for ch in 0..2 {
                    for i in 0..32 {
                        let value = sample(&v.a, (ch * 4 + h) * 32 + i).clamp(0., 1.);
                        s.block(
                            [
                                cx - 0.7 + i as f32 * 1.4 / 31.,
                                -0.45 + ch as f32 * 0.8,
                                0.05 + value * 0.7,
                            ],
                            [0.03, 0.28, 0.04 + value * 1.4],
                            if ch == 0 { JADE } else { LAVENDER },
                        );
                    }
                }
                let top = [cx, 0., 0.85];
                for i in 0..6 {
                    let p = |j| {
                        let a = TAU * j as f32 / 6.;
                        [cx + 0.5 * a.cos(), 0.5 * a.sin(), 0.12]
                    };
                    s.tri(
                        p(i),
                        p(i + 1),
                        top,
                        blend(IVORY, JADE, sample(&v.a, h * 32 + i)),
                    );
                }
            }
        }
        Engine::Loom => {
            for y in [-0.85, 0.85] {
                s.rod([-4., y, 0.05], [4., y, 0.05], 0.065, IVORY);
            }
            let depth = (sample(&v.a, 4) as usize).min(8);
            for i in 0..32 {
                let x = -3.9 + i as f32 * 7.8 / 31.;
                let value = bounded(&v.a, 9 + i);
                s.rod(
                    [x, -0.8, 0.1],
                    [x, 0.8, 0.1 + value * 0.2],
                    0.016,
                    blend(JADE, LAVENDER, (value + 1.) * 0.5),
                );
            }
            for row in 0..=depth {
                for i in 0..31 {
                    let p = |j| {
                        let value = bounded(&v.a, 9 + row * 68 + j);
                        [
                            -3.9 + j as f32 * 7.8 / 31.,
                            -0.65 + row as f32 * 1.3 / (depth + 1) as f32,
                            0.13 + value * 0.28,
                        ]
                    };
                    s.rod(
                        p(i),
                        p(i + 1),
                        0.014,
                        if row % 2 == 0 { COPPER } else { IVORY },
                    );
                }
            }
        }
        Engine::Percolation => {
            for row in 0..32 {for col in 0..24 {
                let bit=1u32<<(23-col);
                let occupied=sample(&v.a,12+row) as u32&bit!=0;
                let burning=sample(&v.a,44+row) as u32&bit!=0;
                let burned=sample(&v.a,76+row) as u32&bit!=0;
                let (color,height)=if burning {(GOLD,0.09)}else if burned {(Color32::from_rgb(72,81,87),0.02)}else if occupied {(JADE,0.055)}else{(Color32::from_rgb(43,49,58),0.01)};
                s.block([-4.15+col as f32*0.132,-0.9+row as f32*0.058,height/2.],[0.117,0.046,height],color);
            }}
            let selected=sample(&v.a,0) as i32;
            if (0..32).contains(&selected) {let y=-0.9+selected as f32*0.058;for dy in [-0.035,0.035] {s.rod([-4.23,y+dy,0.105],[-0.99,y+dy,0.105],0.008,IVORY);}
                for x in [-4.23,-0.99] {s.rod([x,y-0.035,0.105],[x,y+0.035,0.105],0.008,IVORY);}}
            let n=v.b.len();
            for i in 1..n {let point=|j|[-0.5+4.45*j as f32/n.max(1) as f32,0.62*bounded(&v.b,j),0.15];s.rod(point(i-1),point(i),0.009,JADE);}
            let phase=sample(&v.a,3).clamp(0.,1.);let x=-0.5+4.45*phase;s.rod([x,-0.75,0.16],[x,0.75,0.16],0.01,GOLD);
        }
        Engine::Ubiquitin => {
            let mut center=[0f32;3];
            for i in 0..76 {for k in 0..3 {center[k]+=sample(&v.a,6+i*3+k)/76.;}}
            let mut extent=0.1f32;let mut dmax=0f32;
            for i in 0..76 {let p:V=std::array::from_fn(|k|sample(&v.a,6+i*3+k)-center[k]);let d:V=std::array::from_fn(|k|sample(&v.a,234+i*3+k));extent=extent.max(p.iter().map(|x|x*x).sum::<f32>().sqrt());dmax=dmax.max(d.iter().map(|x|x*x).sum::<f32>().sqrt());}
            let gain=if dmax>0. {(0.12*extent/dmax).min(1e6)}else{0.};
            let angle=sample(&v.a,462)*0.08;let ca=angle.cos();let sa=angle.sin();let mut previous=None;
            for i in 0..76 {let raw:V=std::array::from_fn(|k|(sample(&v.a,6+i*3+k)-center[k]+sample(&v.a,234+i*3+k)*gain)/extent);let rotated=[ca*raw[0]+sa*raw[2],raw[1]*0.48f32.cos()-(ca*raw[2]-sa*raw[0])*0.48f32.sin(),raw[1]*0.48f32.sin()+(ca*raw[2]-sa*raw[0])*0.48f32.cos()];let point=[-2.5+rotated[0]*1.45,rotated[1]*0.95,0.2+rotated[2]*0.4];let color=blend(JADE,LAVENDER,i as f32/75.);if let Some(old)=previous{s.rod(old,point,0.019,color);}s.ball(point,0.033,if i%8==0{IVORY}else{color});previous=Some(point);}
            for i in 1..v.scope.len() {let pt=|j:usize|[0.05+4.*j as f32/v.scope.len().max(1) as f32,0.3+v.scope[j].clamp(-1.,1.)*1.5,0.15];s.rod(pt(i-1),pt(i),0.009,LAVENDER);}
        }
        Engine::Quadrature => {
            let theta=sample(&v.a,0);let gamma=sample(&v.a,1);let center=[-1.7,0.,0.25];
            for i in 0..48 {let a=i as f32*TAU/48.;let b=(i+1)as f32*TAU/48.;s.rod(add(center,[a.cos()*1.7,a.sin(),0.]),add(center,[b.cos()*1.7,b.sin(),0.]),0.028,COPPER);}
            s.block([-1.7,0.,0.02],[0.46,0.46,0.25],IVORY);
            for(angle,color,length)in [(0.,LAVENDER,1.),(gamma,JADE,1.),(theta,GOLD,0.85),(theta+TAU/4.,IVORY,0.7)] {
                let end=add(center,[angle.cos()*1.7*length,angle.sin()*length,0.12]);
                s.rod(add(center,[0.,0.,0.12]),end,0.036,color);s.ball(end,0.08,color);
            }
            for i in 1..v.b.len(){let point=|j:usize|[0.5+3.3*j as f32/v.b.len().max(1)as f32,0.45+v.b[j].clamp(-1.,1.)as f32*0.5,0.2];s.rod(point(i-1),point(i),0.009,LAVENDER);}
            for i in 1..v.scope.len(){let point=|j:usize|[0.5+3.3*j as f32/v.scope.len().max(1)as f32,-0.5+v.scope[j].clamp(-1.,1.)*0.5,0.2];s.rod(point(i-1),point(i),0.009,JADE);}
        }
        Engine::Pneuma => {
            for (side,values) in [&v.a,&v.b].iter().enumerate(){
                let y=if side==0{-0.7}else{0.7};let color=if side==0{JADE}else{LAVENDER};
                let speed=sample(values,0).max(0.);let displacement=sample(values,4).clamp(-2.,2.);
                s.block([-3.,y,0.1],[0.35,0.65,0.4],IVORY);
                s.rod([-2.7,y,0.15],[1.7,y+displacement*0.2,0.15],0.03+speed.min(40.)*0.001,color);
                s.block([1.9,y,0.2],[0.08,0.55,0.4],color);
                s.ball([2.7,y,0.2],0.08+sample(values,2).abs().min(50.)*0.003,color);
            }
        }
        Engine::Moonshine => {for side in 0..2 {let values=if side==0 {&v.a}else{&v.b};for (h,&amp) in values.iter().take(48).enumerate(){let height=(amp.max(0.).sqrt() as f32*1.7).min(2.);s.block([-4.+h as f32*0.17,-0.5+side as f32*0.65,height/2.],[0.12,0.3,height.max(0.005)],if side==0 {LAVENDER}else{JADE});}}}
        Engine::Elasticized => {
            let shape=sample(&v.b,7)as usize;let movement=(sample(&v.b,4)*80.).clamp(-0.12,0.12);let radius=if shape==1{0.14}else if shape==3{0.09}else{0.045};s.rod([-3.7,-0.35+movement,0.1],[3.7,-0.35+movement,0.1],radius,IVORY);if shape==0||shape==2{for offset in [-0.12,0.12]{s.rod([-3.7,-0.35+offset+movement,0.1],[3.7,-0.35+offset+movement,0.1],0.024,IVORY);}}
            let compression=sample(&v.b,8).clamp(-0.05,0.55);let contact=sample(&v.b,9).clamp(0.,1.);for side in 0..2{let x=if side==0{-0.9}else{0.9};let extension=(sample(&v.a,side*7)*100.).clamp(-0.45,0.45);let stuck=sample(&v.a,side*7+5)>0.5;let had=sample(&v.a,side*7+6)>0.5;let y=0.35+(1.-contact)*0.4-compression*0.25;let color=if !had{Color32::from_rgb(82,91,75)}else if stuck{JADE}else{COPPER};s.block([x+extension,y,0.15],[0.65,0.6-compression*0.3,0.4],color);s.rod([x-0.3,0.95,0.18],[x+extension-0.3,y+0.25,0.18],0.02,LAVENDER);s.rod([x+0.3,0.95,0.18],[x+extension+0.3,y+0.25,0.18],0.02,LAVENDER);}
        }
        Engine::Glasswork => {
            for (index,line) in v.lines.iter().enumerate(){let damage=if index<v.a.len(){sample(&v.a,index)}else{sample(&v.b,index-v.a.len())}.clamp(0.,1.);let a=[-4.15+line[0]as f32*8.3,-0.85+line[1]as f32*1.7,0.1];let b=[-4.15+line[2]as f32*8.3,-0.85+line[3]as f32*1.7,0.1];if damage>0.2{let mid=[(a[0]+b[0])*0.5,(a[1]+b[1])*0.5,0.13];let perp=[-(b[1]-a[1])*0.34,(b[0]-a[0])*0.34,0.];s.rod(add(mid,perp),[mid[0]-perp[0],mid[1]-perp[1],mid[2]],0.009+0.014*damage,blend(JADE,COPPER,damage));}else{s.rod(a,b,0.007,Color32::from_rgb(95,126,145));}}
            for side in 0..2{let x=-4.15+side as f32*4.565;for y in [-0.92,0.92]{s.rod([x,y,0.],[x+3.735,y,0.],0.02,IVORY);}for xx in [x,x+3.735]{s.rod([xx,-0.92,0.],[xx,0.92,0.],0.02,IVORY);}}
            // Empty snapshots still identify the two plate windows.
            if v.lines.is_empty(){let d=sample(&v.a,0);s.ball([0.,0.,0.2],0.025+d*0.08,GOLD);}
        }
        Engine::Soda => {
            s.rod([-3.8,0.,-0.1],[-0.25,0.,-0.1],0.025,JADE);s.rod([0.25,0.,-0.1],[3.8,0.,-0.1],0.025,LAVENDER);
            for i in 0..8 {let group=sample(&v.a,i*6) as usize;let radius=sample(&v.a,i*6+1);let active=sample(&v.a,i*6+2)>0.5;let vapor=sample(&v.a,i*6+3)>0.5;let fade=sample(&v.a,i*6+4);if !active&&fade<0.01{continue;}let slot=i%4;let x=if group==0{-2.3}else{2.3}+(slot%2) as f32*0.85-0.425;let y=if slot<2{-0.55}else{0.55};let color=blend(Color32::from_rgb(50,42,62),if vapor{COPPER}else{JADE},fade.clamp(0.,1.));s.ball([x,y,0.2],(radius*0.026).clamp(0.035,0.54),color);}
            let phase=sample(&v.b,0)*TAU;let width=sample(&v.b,7).clamp(0.,1.);s.rod([-0.25,0.,0.1],[0.25,0.,0.1],0.015+width*0.025,GOLD);s.ball([0.,phase.sin()*0.3,0.25],0.06,GOLD);
        }
        Engine::Katana => {
            let phase=sample(&v.a,0)*TAU;let motion=sample(&v.a,2)+sample(&v.a,3)*phase.cos();
            for side in 0..2 {let sign=if side==0{1.}else{-1.};let y=sign*(0.25-motion.clamp(-1.,1.)*0.2);let shape=sample(&v.a,4+side) as usize;let color=if side==0{IVORY}else{COPPER};
                let a=[-3.2,y-sign*0.75,0.1];let b=[3.2,y+sign*0.75,0.25];
                s.rod(a,b,if shape==1{0.13}else if shape==3{0.08}else{0.055},color);
                if shape==0{for offset in [-0.12,0.12]{s.rod(add(a,[0.,offset,0.]),b,0.028,color);}s.rod(add(a,[0.5,-0.4,0.]),add(a,[0.5,0.4,0.]),0.07,GOLD);}
            }
            let pressure=(sample(&v.a,1).max(0.)/4000.).sqrt().min(0.25);s.ball([0.,0.,0.3],0.03+pressure,GOLD);
        }
        Engine::Memory => {}
    }
    s
}
pub(super) fn draw(p: &Painter, r: Rect, e: Engine, v: &View) {
    let p = p.with_clip_rect(r);
    // Opaque recess replaces the still mechanism while preserving its bezel.
    for i in 0..32 {
        let t = i as f32 / 31.;
        let band = Rect::from_min_max(
            Pos2::new(r.left(), r.top() + r.height() * i as f32 / 32.),
            Pos2::new(r.right(), r.top() + r.height() * (i + 1) as f32 / 32.),
        );
        p.rect_filled(
            band,
            0.,
            blend(
                Color32::from_rgb(65, 54, 72),
                Color32::from_rgb(39, 32, 48),
                t,
            ),
        );
    }
    scene(e, v).draw(&p, r.shrink2(Vec2::new(10., 20.)));
    if e==Engine::Ubiquitin {let n=v.b.len()/3;for i in 0..n {let color=Color32::from_rgb(v.b[i*3] as u8,v.b[i*3+1] as u8,v.b[i*3+2] as u8);p.rect_filled(Rect::from_min_size(Pos2::new(r.left()+r.width()*(0.54+0.41*i as f32/n.max(1) as f32),r.top()+r.height()*0.75),Vec2::new(r.width()*0.41/n.max(1) as f32+0.5,r.height()*0.08)),0.,color);}}

}

#[cfg(test)]
mod tests {
    use super::*;
    use hyacinth_dsp::engines::{Action, Patch, Rack};
    #[test]
    fn all_live_scenes_handle_empty_snapshots_and_follow_model_data() {
        for i in 1..hyacinth_dsp::engines::ENGINE_COUNT {
            let e = Engine::from_index(i);
            let empty = scene(e, &View::default());
            assert!(empty.faces.iter().all(|(t,_)|t.iter().flatten().all(|x|x.is_finite())));
            let a = View {
                a: vec![0.1; 1200],
                b: vec![0.1; 600],
                lines: vec![[0., 1., 0.1, 0.2]],
                scope: vec![0.1; 256],
                ..Default::default()
            };
            let b = View {
                a: vec![0.6; 1200],
                b: vec![0.6; 600],
                lines: vec![[0.2, 0.8, 0.6, 0.8]],
                scope: vec![0.6; 256],
                ..Default::default()
            };
            let sa = scene(e, &a);
            let sb = scene(e, &b);
            assert!(!sa.faces.is_empty(), "{} has no geometry", e.name());
            assert!(sa.faces != sb.faces, "{} ignores live state", e.name());
            for (face, _) in sa.faces.iter().chain(&sb.faces) {
                assert!(face.iter().flatten().all(|x| x.is_finite()));
            }
        }
    }
    #[test]
    fn render_original_simulation_animation_frames() {
        let Some(folder) = std::env::var_os("HYACINTH_ANIMATION_FRAMES") else {
            return;
        };
        std::fs::create_dir_all(&folder).unwrap();
        let ctx = egui::Context::default();
        let mut stationary = Vec::new();
        for index in 1..hyacinth_dsp::engines::ENGINE_COUNT {
            let e = Engine::from_index(index);
            let mut rack = Rack::new(48000.);
            let mut patch=Patch::new(e);
            if e==Engine::Percolation {patch.values[0]=2.;}
            rack.configure(e, patch, true);
            rack.action(Action::Reset);
            rack.action(Action::Trigger(1.));
            rack.action(Action::Note(if e==Engine::Percolation {48}else{60}, true, 0.85));
            let mut first_frame = None;
            let mut moved = false;
            let mut render_time = std::time::Duration::ZERO;
            for frame in 0..16 {
                let mut audio = [[0.; 2]; 2400];
                rack.render(&mut audio);
                let v = rack.view();
                let started = std::time::Instant::now();
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(984., 234.))),
                        ..Default::default()
                    },
                    |ctx| {
                        let p = ctx.layer_painter(egui::LayerId::background());
                        draw(
                            &p,
                            Rect::from_min_size(Pos2::ZERO, Vec2::new(984., 234.)),
                            e,
                            &v,
                        );
                    },
                );
                render_time += started.elapsed();
                let mut out = String::from("[");
                let mut first = true;
                for shape in output.shapes {
                    if let Shape::Mesh(mesh) = shape.shape {
                        for indices in mesh.indices.chunks_exact(3) {
                            if !first {
                                out.push(',');
                            }
                            first = false;
                            let v = indices
                                .iter()
                                .map(|i| mesh.vertices[*i as usize])
                                .collect::<Vec<_>>();
                            out.push_str(&format!(
                                "[{},{},{},{},{},{},{},{},{}]",
                                v[0].pos.x,
                                v[0].pos.y,
                                v[1].pos.x,
                                v[1].pos.y,
                                v[2].pos.x,
                                v[2].pos.y,
                                v[0].color.r(),
                                v[0].color.g(),
                                v[0].color.b()
                            ));
                        }
                    }
                }
                out.push(']');
                if let Some(first) = &first_frame {
                    moved |= first != &out;
                } else {
                    first_frame = Some(out.clone());
                }
                let path =
                    std::path::Path::new(&folder).join(format!("{index:02}-{frame:02}.json"));
                std::fs::write(path, out).unwrap();
            }
            if !moved {
                stationary.push(e.name());
            }
            eprintln!(
                "{}: {:.2} ms/frame",
                e.name(),
                render_time.as_secs_f64() * 1000. / 16.
            );
        }
        assert!(
            stationary.is_empty(),
            "Stationary live scenes: {:?}",
            stationary
        );
    }
}
