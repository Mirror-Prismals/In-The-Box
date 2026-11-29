use starried_dsp::*;
#[test]
fn matches_cpp_engines_8000_44100_96000() {
    let bytes = include_bytes!("cpp-oracle.bin");
    let mut at = 0;
    let mut max = [0f64; 3];
    for sr in [8000., 44100., 96000.] {
        let mut q = QEngine::new(sr);
        let mut c = CEngine::new(sr);
        let mut t = TEngine::new(sr);
        let mut qp = QParams::default();
        let mut cp = CParams::default();
        let mut tp = TParams::default();
        let mut noise = 42u32;
        for i in 0..24000 {
            if i == 0 {
                qp.wet = 0.82;
                cp.wet = 0.9;
                tp.wet = 0.91;
                tp.heat = 0.8;
                q.set_params(qp);
                c.set_params(cp);
                t.set_params(tp);
            }
            if i == 6000 {
                qp.space = 1.6;
                qp.decay = 9.;
                qp.flux = 0.83;
                qp.damping = 14000.;
                cp.size = 1.8;
                cp.cnot = false;
                cp.drive = 0.9;
                cp.motion = 8.;
                cp.character = 0.87;
                tp.size = 0.9;
                tp.mode = 2;
                tp.motion = 0.91;
                tp.predelay = 90.;
                tp.speed = 0.92;
                tp.output = -3.;
                q.set_params(qp);
                c.set_params(cp);
                t.set_params(tp);
            }
            if i == 9000 {
                q.clear();
                c.clear();
                t.clear();
                t.dump_heat();
            }
            if i == 12000 {
                q.new_pattern();
                t.new_pattern();
                tp.mode = 3;
                tp.freeze = true;
                t.set_params(tp);
            }
            if i == 15000 {
                q.hard_reset();
                c.hard_reset();
                t.hard_reset();
            }
            if i == 18000 {
                qp.space = 0.65;
                qp.wet = 1.;
                qp.flux = 1.;
                cp.cnot = true;
                cp.size = 0.35;
                cp.damping = 800.;
                tp.mode = 1;
                tp.freeze = false;
                tp.size = 0.05;
                tp.heat = 1.;
                tp.cooling = 0.15;
                q.set_params(qp);
                c.set_params(cp);
                t.set_params(tp);
            }
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let n = noise as f64 / 2147483648. - 1.;
            let mut l = 0.18 * (i as f64 * 0.047).sin() + 0.06 * n;
            let mut r = -0.13 * (i as f64 * 0.029).sin() + 0.04 * n;
            if i == 50 {
                l = 3.
            }
            if i > 21000 {
                l = 0.;
                r = 0.;
            }
            for (e, x) in [q.tick(l, r), c.tick(l, r), t.tick(l, r)]
                .iter()
                .enumerate()
            {
                if i % 17 == 0 {
                    for actual in [x.l, x.r] {
                        let expected = f64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
                        at += 8;
                        let diff = (actual - expected).abs();
                        max[e] = max[e].max(diff);
                        assert!(
                            diff < 1e-9,
                            "sr {sr} frame {i} engine {e} {actual} != {expected}; diff {diff}"
                        );
                    }
                }
            }
        }
    }
    assert_eq!(at, bytes.len());
    eprintln!("maximum absolute errors Q/R/T: {max:?}");
}
#[test]
fn matches_cpp_full_processor() {
    use starried_dsp::params::*;
    let bytes = include_bytes!("cpp-processor-oracle.bin");
    let mut at = 0;
    let mut max = 0f64;
    for sr in [8000., 48000., 96000.] {
        let mut v = default_values();
        let mut p = Processor::new(sr).unwrap();
        p.hard_reset();
        let mut noise = 120u32;
        for i in 0..18000 {
            if i == 2000 {
                v[QFlux] = 0.71;
                v[CDrive] = 0.8;
                v[THeat] = 0.9;
            }
            if i == 4000 {
                v[OrderSlot0] = 1.;
                v[OrderSlot1] = 0.;
                v[OrderSlot2] = 0.5;
            }
            if i == 6000 {
                v[BranchEnabled1] = 0.;
                v[TWet] = 0.82;
            }
            if i == 8000 {
                v[Bypass] = 1.;
            }
            if i == 10000 {
                v[Bypass] = 0.;
                for j in 0..3 {
                    v[BranchEnabled0 + j] = 0.;
                }
            }
            if i == 12000 {
                for j in 0..3 {
                    v[BranchEnabled0 + j] = 1.;
                }
            }
            if i == 14000 {
                v[QPattern] = 100000. / 4294967295.;
                v[TPattern] = 900000. / 4294967295.;
            }
            if i > 0 && i % 2000 == 0 {
                p.set_values(v).unwrap();
            }
            if i == 16000 {
                p.hard_reset();
            }
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let l = 0.3 * (i as f64 * 0.039).sin() + 0.06 * (noise as f64 / 2147483648. - 1.);
            let r = 0.4 * (i as f64 * 0.047).cos();
            let y = p.tick(l, r);
            if i % 17 == 0 {
                for actual in [y.l, y.r] {
                    let expected = f64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
                    at += 8;
                    let diff = (expected - actual).abs();
                    max = max.max(diff);
                    assert!(
                        diff < 1e-9,
                        "sr {sr} frame {i}, {actual} != {expected}, delta {diff}"
                    );
                }
            }
        }
    }
    assert_eq!(at, bytes.len());
    eprintln!("maximum processor absolute error: {max}");
}
