//! Starried 1.5's Starlit Depths faceplate and live graph layout.
use super::{format_value, graphics::*, StarriedPanel};
use starried_dsp::params::*;
fn level(e: f32) -> f64 {
    ((e.max(0.) as f64 * 8000.).ln_1p() / 5.).clamp(0., 1.)
}
impl StarriedPanel {
    fn draw_s(&self, canvas: &Canvas, s: &starried_dsp::Telemetry) {
        let c = accent(3);
        let values = self.controls.values();
        let centers = [(190., 300.), (360., 300.), (530., 300.), (700., 300.)];
        let coupling = plain(&values, SCoupling);
        for i in 0..4 {
            for j in i + 1..4 {
                canvas.line(
                    centers[i],
                    centers[j],
                    alpha(c, 0.08 + coupling * 0.25),
                    0.7,
                );
            }
        }
        for (i, center) in centers.into_iter().enumerate() {
            canvas.arc(center, 43., 0., 360., alpha(c, 0.2), 1.);
            canvas.arc(center, 35., -90., -90. + 360. * level(s.activity[i]), c, 2.);
            canvas.text(
                &format!("{}", i + 1),
                center.0 - 25.,
                center.1 - 12.,
                50.,
                20.,
                c,
                true,
                false,
            );
            canvas.text(
                &format!(
                    "{:.1} ms",
                    plain(&values, SLength1 + i) + plain(&values, SLeftDelay)
                ),
                center.0 - 65.,
                center.1 + 58.,
                130.,
                11.,
                MUTED,
                true,
                true,
            );
        }
        canvas.text(
            "FOUR RESONATORS / DISPERSION / COUPLED RETURNS",
            120.,
            399.,
            650.,
            9.,
            MUTED,
            true,
            true,
        );
    }

    pub(super) fn draw_faceplate(&self, canvas: &Canvas, ctx: &egui_baseview::egui::Context) {
        let f = self.display.frame(self.selected);
        let s = &f.telemetry;
        let c = accent(self.selected);
        let v = |id| {
            (self.controls.value(id)
                + f64::from(
                    mirror_rack_modulation::ui::display_offset(ctx, id as u32 + 1)
                        .unwrap_or_default(),
                ))
            .clamp(0., 1.)
        };
        let order = self.order();
        let active = (0..4).filter(|i| v(branch_id(*i)) > 0.5).count();
        canvas.text("STARRIED", 88., 68., 380., 33., INK, false, false);
        canvas.text(
            "REVERBERATION / FOUR REALMS",
            91.,
            116.,
            345.,
            9.3,
            MUTED,
            false,
            true,
        );
        let name = &self.preset_name;
        canvas.text(
            &format!("{}{}", name, if self.preset_modified() { " *" } else { "" }),
            90.,
            146.,
            235.,
            10.,
            INK,
            false,
            true,
        );
        canvas.star((331., 153.), 1.1, MUTED);
        canvas.star((340., 153.), 0.6, MUTED);
        for (slot, e) in order.iter().copied().enumerate() {
            let y = 76.
                - if self.dragged_slot() == Some(slot) {
                    4.
                } else {
                    0.
                };
            let center = (554. + 110. * slot as f64 + 31., y + 24.);
            let col = if v(branch_id(e)) > 0.5 {
                accent(e)
            } else {
                alpha(MUTED, 0.42)
            };
            canvas.arc(
                center,
                30.,
                -80.,
                225.,
                alpha(col, if self.selected == e { 0.95 } else { 0.22 }),
                if self.selected == e { 1.1 } else { 0.6 },
            );
            canvas.text(
                ["Q", "R", "T", "S"][e],
                center.0 - 24.,
                center.1 - 13.,
                48.,
                24.,
                col,
                true,
                false,
            );
            if self.selected == e {
                canvas.star((center.0 + 30., center.1), 1.5, col)
            }
            let p = (554. + 110. * slot as f64 + 83., center.1);
            canvas.arc(p, 7., -55., 235., col, 1.);
            canvas.line((p.0, p.1 - 9.), (p.0, p.1 - 1.), col, 1.);
        }
        if self.dragged_slot().is_some() {
            let x = 554. + 110. * self.chain_target as f64 - 6.;
            canvas.line((x, 76.), (x, 124.), INK, 1.5)
        }
        canvas.text(
            "LEFT TO RIGHT  /  DRAG TO REORDER  /  POWER TO BYPASS",
            552.,
            149.,
            440.,
            8.2,
            MUTED,
            true,
            true,
        );
        canvas.text(
            [
                "Q / QUANTUM WALK",
                "R / COMPLEX INTERFERENCE",
                "T / THERMAL MOTION",
                "S / RESONATOR",
            ][self.selected],
            88.,
            190.,
            420.,
            9.8,
            c,
            false,
            true,
        );
        if v(branch_id(self.selected)) < 0.5 {
            canvas.text("STAGE BYPASSED", 650., 190., 150., 9., MUTED, true, true)
        }
        match self.selected {
            0 => self.draw_q(canvas, s),
            1 => self.draw_r(canvas, s),
            2 => self.draw_t(canvas, s),
            _ => self.draw_s(canvas, s),
        }
        canvas.text("OUTPUT", 826., 190., 150., 10., MUTED, false, true);
        let db = if f.peak > 1e-8 {
            20. * (f.peak as f64).log10()
        } else {
            -100.
        };
        canvas.text(
            &if db > -100. {
                format!("{db:.1} dB")
            } else {
                "SILENT".into()
            },
            825.,
            215.,
            170.,
            18.,
            INK,
            false,
            true,
        );
        let lit = (((db + 60.) / 60.).clamp(0., 1.) * 27.).ceil() as usize;
        for on in [false, true] {
            let mut d = Vec::new();
            for i in 0..27 {
                if (i < lit) == on {
                    for j in 0..3 {
                        d.push((827. + i as f64 * 4., 249. + j as f64 * 2., 0.55));
                    }
                }
            }
            canvas.dots(&d, if on { c } else { alpha(MUTED, 0.26) });
        }
        if self.selected != 2 {
            canvas.text(
                if self.selected == 0 {
                    "8 JUNCTIONS"
                } else if self.selected == 3 {
                    "4 COUPLED RESONATORS"
                } else {
                    "4 COMPLEX PATHS"
                },
                826.,
                291.,
                180.,
                9.8,
                c,
                false,
                true,
            );
            canvas.text(
                if self.selected == 0 {
                    "16 PASSAGES"
                } else if self.selected == 3 {
                    match plain(&self.controls.values(), SMode) as usize {
                        1 => "DUAL",
                        2 => "PING-PONG",
                        _ => "SINGLE",
                    }
                } else {
                    "ROTATION + CNOT"
                },
                826.,
                316.,
                180.,
                9.2,
                MUTED,
                false,
                true,
            );
            if self.selected == 0 {
                canvas.text(
                    "32 TRAVELING PATHS",
                    826.,
                    341.,
                    180.,
                    9.2,
                    MUTED,
                    false,
                    true,
                )
            }
        }
        if f.limiter < 0.99 {
            canvas.text(
                &format!(
                    "LIMIT {:.1} dB",
                    -20. * (f.limiter.max(0.00001) as f64).log10()
                ),
                826.,
                405.,
                180.,
                9.5,
                AMBER,
                false,
                true,
            )
        } else {
            canvas.text("NO LIMITING", 826., 405., 180., 9.2, MUTED, false, true)
        }
        if !self.display.supported() {
            canvas.text(
                "SAMPLE RATE UNSUPPORTED",
                826.,
                420.,
                185.,
                8.5,
                AMBER,
                false,
                false,
            );
        } else if s.faults != 0 {
            canvas.text("STATE RESET", 826., 420., 160., 8.5, AMBER, false, false)
        }
        self.button(canvas, "BYPASS", 28., 90., v(Bypass) > 0.5);
        self.button(canvas, "CLEAR TAIL", 125., 100., false);
        if self.selected == 1 {
            self.button(canvas, "CNOT", 232., 92., v(CCnot) > 0.5)
        } else if self.selected != 3 {
            self.button(canvas, "NEW PATTERN", 232., 110., false)
        }
        if self.selected == 2 {
            self.button(canvas, "DUMP HEAT", 349., 96., false);
            self.button(canvas, "HOLD ROUTING", 452., 119., v(THold) > 0.5);
            self.button(canvas, &format_value(TMode, v(TMode)), 578., 91., true);
            self.button(canvas, "MAIN", 676., 75., !self.advanced);
            self.button(canvas, "MOTION / MIX", 758., 123., self.advanced);
        } else if self.selected == 3 {
            for (i, (name, x)) in [("SOUND", 232.), ("TIMING", 349.), ("ROUTING", 466.)]
                .into_iter()
                .enumerate()
            {
                self.button(canvas, name, x, 110., self.s_page == i);
            }
        } else {
            canvas.text(
                "DRAG TO ADJUST / DOUBLE-CLICK TO TYPE",
                372.,
                447.,
                505.,
                8.7,
                MUTED,
                true,
                true,
            )
        }
        self.button(canvas, "TEST BURST", 898., 114., false);
        let ids = self.ids();
        let slot = 944. / ids.len() as f64;
        for (i, id) in ids.iter().copied().enumerate() {
            let x = 48. + i as f64 * slot;
            canvas.text(
                definition(id).unwrap().label,
                x,
                483.,
                slot,
                10.8,
                MUTED,
                true,
                true,
            );
            canvas.orbit((x + slot / 2., 544.), 30., c, v(id));
            canvas.text(
                &format_value(id, v(id)),
                x,
                586.,
                slot,
                13.5,
                INK,
                true,
                true,
            );
            if self.focused == Some(id) {
                canvas.arc((x + slot / 2., 544.), 39., 25., 115., alpha(c, 0.65), 0.7)
            }
        }
        canvas.text(
            &if active > 0 {
                format!("AUDIO CHAIN / {active} ACTIVE / LEFT TO RIGHT")
            } else {
                "DIRECT / ALL STAGES BYPASSED".into()
            },
            88.,
            636.,
            600.,
            8.,
            MUTED,
            false,
            true,
        );
        canvas.text(
            "STARLIT DEPTHS / 1.5.0",
            805.,
            636.,
            195.,
            8.,
            MUTED,
            true,
            true,
        );
    }
    fn button(&self, canvas: &Canvas, s: &str, x: f64, w: f64, active: bool) {
        let col = if active { accent(self.selected) } else { MUTED };
        canvas.text(s, x, 444., w, 9.5, col, true, true);
        canvas.star(
            (x + 4., 451.),
            if active { 1.25 } else { 0.75 },
            alpha(col, 0.65),
        );
        canvas.star(
            (x + w - 4., 451.),
            if active { 1.25 } else { 0.75 },
            alpha(col, 0.65),
        );
    }
    fn draw_q(&self, canvas: &Canvas, s: &starried_dsp::Telemetry) {
        let center = (421., 299.);
        let mut p = [(0., 0.); 8];
        for i in 0..8 {
            let a = i as f64 * std::f64::consts::TAU / 8. - std::f64::consts::FRAC_PI_2;
            p[i] = (center.0 + 111. * a.cos(), center.1 + 111. * a.sin())
        }
        for offset in 1..=2 {
            for i in 0..8 {
                let e = (offset - 1) * 8 + i;
                let col = alpha(
                    if offset == 1 { MINT } else { VIOLET },
                    0.18 + 0.82 * level(s.activity[e]),
                );
                if offset == 1 {
                    canvas.line(p[i], p[(i + offset) % 8], col, 1.)
                } else {
                    canvas.curve(p[i], center, p[(i + offset) % 8], col, 0.85)
                }
            }
        }
        canvas.text("BRANCH", 357., 277., 128., 13., INK, true, false);
        canvas.text(
            "TRAVEL / INTERFERE",
            335.,
            302.,
            172.,
            9.2,
            MUTED,
            true,
            true,
        );
        for i in 0..8 {
            canvas.cluster(p[i], 5.7, alpha(MINT, 0.65 + 0.35 * level(s.activity[i])));
            let a = i as f64 * std::f64::consts::TAU / 8. - std::f64::consts::FRAC_PI_2;
            canvas.text(
                &(i + 1).to_string(),
                p[i].0 + a.cos() * 15. - 9.,
                p[i].1 + a.sin() * 15. - 5.,
                18.,
                8.1,
                INK,
                true,
                true,
            );
        }
    }
    fn draw_r(&self, canvas: &Canvas, s: &starried_dsp::Telemetry) {
        let p = [(260., 242.), (580., 242.), (260., 366.), (580., 366.)];
        canvas.curve(p[0], (420., 177.), p[1], alpha(VIOLET, 0.65), 1.1);
        canvas.curve(p[0], (420., 303.), p[1], alpha(MINT, 0.3), 0.7);
        canvas.curve(
            p[2],
            (420., 304.),
            p[3],
            alpha(
                VIOLET,
                if self.controls.value(CCnot) > 0.5 {
                    0.8
                } else {
                    0.2
                },
            ),
            1.1,
        );
        canvas.curve(p[2], (420., 421.), p[3], alpha(MINT, 0.3), 0.7);
        canvas.curve(p[0], (185., 304.), p[2], alpha(VIOLET, 0.55), 1.);
        canvas.curve(p[1], (655., 304.), p[3], alpha(VIOLET, 0.55), 1.);
        canvas.text("ROTATION / CNOT", 310., 294., 220., 12.5, INK, true, false);
        canvas.text(
            "FOUR COMPLEX AMPLITUDES",
            290.,
            321.,
            260.,
            9.,
            MUTED,
            true,
            true,
        );
        for i in 0..4 {
            canvas.cluster(p[i], 12., alpha(VIOLET, 0.5 + 0.5 * level(s.activity[i])));
            canvas.arc(p[i], 20., -40., 285., alpha(MINT, 0.28), 0.7);
            let a = (s.imag[i] as f64).atan2(s.real[i] as f64);
            let m = (p[i].0 + 17. * a.cos(), p[i].1 + 17. * a.sin());
            canvas.halo(m, 5., alpha(VIOLET, 0.5));
            canvas.star(m, 1.45, INK);
            canvas.text(
                &format!("{}{}", i / 2, i % 2),
                p[i].0 - 20.,
                p[i].1 + 25.,
                40.,
                9.,
                MUTED,
                true,
                true,
            );
        }
    }
    fn draw_t(&self, canvas: &Canvas, s: &starried_dsp::Telemetry) {
        let center = (421., 264.);
        canvas.text("8-PATH MIXER", 338., 199., 166., 11.5, INK, true, false);
        for i in 0..8 {
            let a = i as f64 * std::f64::consts::TAU / 8. - std::f64::consts::FRAC_PI_2;
            let p = (421. + 76. * a.cos(), 264. + 43. * a.sin());
            let col = if i % 3 != 0 { MINT } else { AMBER };
            canvas.curve(
                p,
                (
                    421. + s.position[i % 6] as f64 * 5.,
                    246. + 5. * (i % 3) as f64,
                ),
                center,
                alpha(col, 0.25 + 0.75 * level(s.activity[i])),
                0.8,
            );
            canvas.star(p, 1.2, alpha(col, 0.8));
        }
        canvas.cluster(center, 3.5, AMBER);
        canvas.text(
            "SIX ENERGY STORES",
            321.,
            324.,
            200.,
            9.2,
            MUTED,
            true,
            true,
        );
        let mut total = 0.;
        for i in 0..6 {
            let x = 244. + i as f64 * 70.;
            let e = (s.energy[i] as f64).clamp(0., 1.);
            total += e;
            let col = if i < 3 { MINT } else { AMBER };
            canvas.arc((x, 378.), 13., 0., 180., alpha(col, 0.15), 0.65);
            let mut d = Vec::new();
            for j in 0..35 {
                let a = j as f64 * 2.3999632297;
                let r = 10. * ((j as f64 + 0.5) / 35.).sqrt();
                d.push((
                    x + r * a.cos(),
                    376. - e * 27. * (j as f64 + 0.5) / 35. + r * a.sin() * 0.18,
                    0.45 + 0.30 * e,
                ));
            }
            canvas.dots(&d, alpha(col, 0.10 + 0.90 * e));
            let pos = (s.position[i] as f64 / 5. + 0.5).clamp(0., 1.);
            canvas.star((x - 12. + pos * 24., 387.), 1.05, col);
            canvas.text(
                ["L LOW", "L MID", "L HIGH", "R LOW", "R MID", "R HIGH"][i],
                x - 30.,
                397.,
                60.,
                7.8,
                MUTED,
                true,
                true,
            );
        }
        canvas.text("STORED ENERGY", 826., 289., 175., 9., MUTED, false, true);
        canvas.text(
            &format!("{:.0}%", total / 6. * 100.),
            826.,
            311.,
            175.,
            23.,
            AMBER,
            false,
            true,
        );
        canvas.text(
            if total < 0.0001 {
                "COLD"
            } else if s.heat_in > s.heat_out {
                "CHARGING"
            } else {
                "COOLING"
            },
            826.,
            344.,
            175.,
            9.5,
            MINT,
            false,
            true,
        );
        canvas.text(
            if self.controls.value(THold) > 0.5 {
                "ROUTING HELD"
            } else {
                "ROUTING LIVE"
            },
            826.,
            365.,
            175.,
            8.6,
            MUTED,
            false,
            true,
        );
        canvas.text(
            &format!(
                "COOLING {}",
                format_value(TCooling, self.controls.value(TCooling))
            ),
            826.,
            384.,
            175.,
            8.2,
            MUTED,
            false,
            true,
        );
    }
}
