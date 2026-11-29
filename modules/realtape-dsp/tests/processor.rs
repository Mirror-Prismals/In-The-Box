use realtape_dsp::{normalize, AutomationLane, AutomationPoint, Error, Processor};
#[test]
fn state_sizes_and_atomic_rejection() {
    let mut p = Processor::new(48000.).unwrap();
    p.set_parameter(2, 0.8);
    p.set_parameter(20, 1.);
    let state = p.save_state();
    assert_eq!(state.len(), 56);
    let mut q = Processor::new(48000.).unwrap();
    q.load_state(&state).unwrap();
    assert_eq!(q.save_state(), state);
    for n in [36, 44, 48, 52, 56] {
        assert!(q.load_state(&state[..n]).is_ok());
    }
    q.load_state(&state).unwrap();
    let mut bad = state.clone();
    bad[4..8].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(q.load_state(&bad), Err(Error::InvalidState));
    assert_eq!(q.save_state(), state);
    assert_eq!(q.load_state(&state[..55]), Err(Error::InvalidState));
}
#[test]
fn linked_trim_limits_and_explicit_two_lane_automation() {
    let mut p = Processor::new(48000.).unwrap();
    p.set_parameter(20, 1.);
    p.set_parameter(0, normalize(0, 8.));
    assert_eq!(p.plain_parameter(0), Some(8.));
    assert_eq!(p.plain_parameter(1), Some(-8.));
    p.set_parameter(1, normalize(1, -10.));
    assert_eq!(p.plain_parameter(0), Some(10.));
    assert_eq!(p.plain_parameter(1), Some(-10.));
    assert_eq!(p.take_trim_feedback(), 3);
    let points_a = [AutomationPoint {
        offset: 0,
        value: normalize(0, 3.),
    }];
    let points_b = [AutomationPoint {
        offset: 0,
        value: normalize(1, 4.),
    }];
    let lanes = [
        AutomationLane {
            id: 0,
            points: &points_a,
        },
        AutomationLane {
            id: 1,
            points: &points_b,
        },
    ];
    p.process_stereo_automated(&[0.], &[0.], &mut [0.], &mut [0.], &lanes, Some(false))
        .unwrap();
    assert!((p.plain_parameter(0).unwrap() - 3.).abs() < 1e-12);
    assert!((p.plain_parameter(1).unwrap() - 4.).abs() < 1e-12);
}
#[test]
fn latency_aligned_bypass_and_delta() {
    let mut wet = Processor::new(48000.).unwrap();
    let mut delta = Processor::new(48000.).unwrap();
    delta.set_parameter(11, 1.);
    delta.activate();
    let mut bypass = Processor::new(48000.).unwrap();
    bypass.set_parameter(10, 1.);
    bypass.activate();
    let latency = wet.latency();
    for n in 0..512 {
        let input = if n == 0 { [0.5, -0.25] } else { [0., 0.] };
        let w = wet.process_sample(input);
        let d = delta.process_sample(input);
        let b = bypass.process_sample(input);
        let clean = if n == latency { [0.5, -0.25] } else { [0., 0.] };
        assert_eq!(b, clean);
        for ch in 0..2 {
            assert!((d[ch] - (w[ch] - clean[ch])).abs() < 1e-14);
        }
    }
}
#[test]
fn block_size_invariance_and_invalid_inputs() {
    let mut a = Processor::new(44100.).unwrap();
    let mut b = Processor::new(44100.).unwrap();
    let x: Vec<f32> = (0..1024).map(|i| (i as f32 * 0.13).sin() * 0.2).collect();
    let mut l = vec![0.; 1024];
    let mut r = vec![0.; 1024];
    b.process_stereo(&x, &x, &mut l, &mut r).unwrap();
    for i in 0..1024 {
        let y = a.process_sample([x[i] as f64, x[i] as f64]);
        assert_eq!(l[i], y[0] as f32);
        assert_eq!(r[i], y[1] as f32);
    }
    assert!(!a.set_parameter(2, f64::NAN));
    assert!(!a.set_parameter(99, 0.5));
    let y = a.process_sample([f64::NAN, f64::INFINITY]);
    assert!(y.iter().all(|v| v.is_finite()));
    assert!(matches!(
        Processor::new(200.),
        Err(Error::InvalidSampleRate)
    ));
}
#[test]
fn linear_automation_reaches_last_point() {
    let mut p = Processor::new(48000.).unwrap();
    let points = [AutomationPoint {
        offset: 7,
        value: 0.9,
    }];
    let lanes = [AutomationLane {
        id: 2,
        points: &points,
    }];
    p.process_stereo_automated(
        &[0.; 8],
        &[0.; 8],
        &mut [0.; 8],
        &mut [0.; 8],
        &lanes,
        Some(true),
    )
    .unwrap();
    assert_eq!(p.parameter(2), Some(0.9));
    assert!(p.meters().transport_running);
    assert!(p.meters().transport_tick > 0.);
}
