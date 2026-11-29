use super::*;
use crate::ultra_controls::engine_target;
use nih_plug::prelude::*;

fn set<P: Param>(parameter: &P, value: P::Plain) {
    unsafe {
        parameter
            .as_ptr()
            .set_normalized_value(parameter.preview_normalized(value));
    }
}

fn rack(controls: Arc<HyacinthUltraControls>) -> EmbeddedHyacinthUltra {
    EmbeddedHyacinthUltra::new(
        controls,
        std::array::from_fn(|_| Arc::default()),
        48_000.,
        true,
        128,
    )
    .unwrap()
}

fn event(frame: usize, rack: &mut EmbeddedHyacinthUltra) {
    if frame % 128 == 0 {
        rack.begin_block(120.);
    }
    if frame == 2048 {
        rack.event(NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 69,
            velocity: 0.8,
        });
    }
    if frame == 10_000 {
        rack.event(NoteEvent::NoteOff {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 69,
            velocity: 0.,
        });
    }
}

#[test]
fn empty_cross_module_offsets_are_audio_exact_and_signals_follow_audio_clock() {
    let controls = Arc::<HyacinthUltraControls>::default();
    let mut original = rack(controls.clone());
    let mut connected = rack(controls);
    let empty = Offsets::default();
    let delay = connected.latency_samples() as usize;
    let mut sounded = false;
    for frame in 0..16_000 {
        event(frame, &mut original);
        event(frame, &mut connected);
        let expected = original.frame();
        let actual = connected.frame_with_modulation(&empty);
        assert_eq!(actual, expected, "empty offsets changed frame {frame}");
        let signals = connected.rack_signals();
        assert_eq!(signals[OUTPUT_AUDIO], (actual[0] + actual[1]) * 0.5);
        assert!(signals.iter().all(|value| value.is_finite()));
        if frame < 2048 + delay {
            assert_eq!(signals[0], 0.0, "envelope led the audio");
        }
        sounded |= actual[0].abs() > 1e-5;
    }
    assert!(sounded);
    connected.reset();
    assert!(connected.rack_signals().iter().all(|value| *value == 0.));
}

#[test]
fn external_master_offset_changes_audio_without_editing_the_parameter() {
    let controls = Arc::<HyacinthUltraControls>::default();
    set(&controls.master, 0.3);
    let mut reference = rack(controls.clone());
    let mut connected = rack(controls.clone());
    let mut offsets = Offsets::default();
    offsets.add(MASTER_TARGET as u32, 0.2);
    let mut checked = 0;
    for frame in 0..9_000 {
        event(frame, &mut reference);
        event(frame, &mut connected);
        let expected = reference.frame();
        let actual = connected.frame_with_modulation(&offsets);
        if expected[0].abs() > 1e-5 {
            assert!((actual[0] / expected[0] - 5. / 3.).abs() < 0.00002);
            checked += 1;
        }
    }
    assert!(checked > 1000);
    assert!((controls.master.value() - 0.3).abs() < 1e-6);
    for frame in 9000..10_000 {
        event(frame, &mut reference);
        event(frame, &mut connected);
        assert_eq!(
            connected.frame(),
            reference.frame(),
            "removed offset stayed latched"
        );
    }
}

#[test]
fn direct_phase_input_is_audible_and_bounded() {
    let controls = Arc::<HyacinthUltraControls>::default();
    let mut reference = rack(controls.clone());
    let mut connected = rack(controls);
    let mut difference = 0.;
    for frame in 0..9_000 {
        event(frame, &mut reference);
        event(frame, &mut connected);
        let expected = reference.frame();
        let mut offsets = Offsets::default();
        offsets.add(FM_INPUT_BASE, (frame as f32 * 0.025).sin() * 0.3);
        let actual = connected.frame_with_modulation(&offsets);
        assert!(actual.iter().all(|x| x.is_finite() && x.abs() < 32.));
        difference += (actual[0] - expected[0]).abs();
    }
    assert!(
        difference > 1.,
        "external phase input made no audible change"
    );
}

#[test]
fn engine_identity_prevents_old_cables_from_modulating_a_replacement() {
    let controls = Arc::<HyacinthUltraControls>::default();
    let mut connected = rack(controls.clone());
    connected.begin_block(120.);
    let parameter = 3;
    let target = ENGINE_TARGET_BASE + engine_target(0, Engine::Learning, parameter).unwrap() as u32;
    let mut offsets = Offsets::default();
    offsets.add(target, 0.25);
    connected.modulate_engines(&[0.; 8], &offsets);
    assert_eq!(connected.engine_modulation_masks[0], 1 << parameter);
    set(&controls.engine(0).engine, Engine::Prism as i32);
    connected.begin_block(120.);
    connected.modulate_engines(&[0.; 8], &offsets);
    assert_eq!(connected.engine_modulation_masks[0], 0);
    let targets = controls.rack_targets();
    assert!(!targets.iter().any(|(id, _)| *id == target));
    assert!(targets
        .iter()
        .any(|(id, name)| *id == FM_INPUT_BASE && name.contains("Oscillator A")));
    let mut ids: Vec<_> = targets.iter().map(|(id, _)| *id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), targets.len());
}
