use starried_dsp::{params::*, *};
#[test]
fn state_roundtrip_and_reject_corruption() {
    let v = default_values();
    assert_eq!(decode_state(&encode_state(&v)).unwrap(), v);
    let mut b = encode_state(&v);
    b[0] = 0;
    assert!(decode_state(&b).is_err());
    assert!(decode_state(&b[..8]).is_err());
    let mut b = encode_state(&v);
    b[16..24].copy_from_slice(&f64::NAN.to_le_bytes());
    assert!(decode_state(&b).is_err());
}
#[test]
fn legacy_removed_stage_stays_bypassed() {
    let mut b = Vec::new();
    for x in [0x53545244u32, 2, 1, SevenEngine as u32] {
        b.extend(x.to_le_bytes())
    }
    b.extend((5.0f64 / 6.).to_le_bytes());
    let v = decode_state(&b).unwrap();
    assert_eq!(&v[BranchEnabled0..BranchEnabled0 + 3], &[0.; 3]);
    assert_eq!(v[Engine], 0.);
}
#[test]
fn all_off_and_bypass_are_exact_delayed_dry() {
    for mode in [false, true] {
        let mut p = Processor::new(48000.).unwrap();
        if mode {
            p.set_parameter(Bypass, 1.)
        } else {
            for j in 0..3 {
                p.set_parameter(BranchEnabled0 + j, 0.)
            }
        }
        p.hard_reset();
        let n = p.latency_samples();
        for i in 0..n + 1000 {
            let input = (i as f64 * 0.17).sin() * 3.;
            let y = p.tick(input, -input);
            let expected = if i < n {
                0.
            } else {
                ((i - n) as f64 * 0.17).sin() * 3.
            };
            assert_eq!(
                y,
                Stereo {
                    l: expected,
                    r: -expected
                }
            );
        }
    }
}
#[test]
fn automation_uses_parameter_id_not_lane_index() {
    let mut p = Processor::new(48000.).unwrap();
    let mut expected = Processor::new(48000.).unwrap();
    let base = p.values()[QWet];
    let mut left = vec![0.2; 64];
    let mut right = vec![0.3; 64];
    let mut a = left.clone();
    let mut b = right.clone();
    for i in 0..64 {
        let value = base + (0.9 - base) * (i as f64 + 1.) / 64.;
        expected.set_parameter(QWet, value);
        let y = expected.tick(a[i], b[i]);
        a[i] = y.l;
        b[i] = y.r;
    }
    p.process_automated(
        &mut left,
        &mut right,
        &[ParameterLane {
            id: QWet,
            points: &[ParameterPoint {
                offset: 63,
                value: 0.9,
            }],
        }],
    );
    assert_eq!(left, a);
    assert_eq!(right, b);
    assert_eq!(p.values()[QWet], 0.9);
}
#[test]
fn rejects_invalid_rate_and_ignores_nonfinite_control() {
    assert!(Processor::new(7999.).is_err());
    assert!(Processor::new(f64::NAN).is_err());
    let mut p = Processor::new(48000.).unwrap();
    let old = p.values()[THeat];
    p.set_parameter(THeat, f64::NAN);
    assert_eq!(p.values()[THeat], old);
    for _ in 0..5000 {
        let y = p.tick(f64::NAN, f64::INFINITY);
        assert!(y.l.is_finite() && y.r.is_finite());
    }
}
