//! Behavioral checks for the Ultra composition, included as a child of `ultra`.
use super::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static COUNT_ALLOCATIONS: Cell<bool> = const { Cell::new(false) };
    static ALLOCATION_COUNT: Cell<usize> = const { Cell::new(0) };
}

struct TestAllocator;
#[global_allocator]
static TEST_ALLOCATOR: TestAllocator = TestAllocator;

fn count_allocation() {
    let _ = COUNT_ALLOCATIONS.try_with(|enabled| {
        if enabled.get() {
            let _ = ALLOCATION_COUNT.try_with(|count| count.set(count.get() + 1));
        }
    });
}

unsafe impl GlobalAlloc for TestAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        System.alloc_zeroed(layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count_allocation();
        System.realloc(ptr, layout, size)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

fn no_allocations(action: impl FnOnce()) {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            COUNT_ALLOCATIONS.with(|enabled| enabled.set(false));
        }
    }
    ALLOCATION_COUNT.with(|count| count.set(0));
    COUNT_ALLOCATIONS.with(|enabled| enabled.set(true));
    let guard = Guard;
    action();
    drop(guard);
    assert_eq!(
        ALLOCATION_COUNT.with(Cell::get),
        0,
        "Heap allocation on render/reset path"
    );
}

fn f(name: &str, value: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, value, FloatRange::Linear { min, max })
}
fn note_on(note: u8) -> NoteEvent<()> {
    NoteEvent::NoteOn {
        timing: 0,
        voice_id: None,
        channel: 0,
        note,
        velocity: 0.8,
    }
}
fn note_off(note: u8) -> NoteEvent<()> {
    NoteEvent::NoteOff {
        timing: 0,
        voice_id: None,
        channel: 0,
        note,
        velocity: 0.0,
    }
}
fn bank(mode: SynthesisMode, rate: f32) -> Controls {
    Controls {
        mode: EnumParam::new("Engine", mode),
        rate: f("Rate", rate, 2.0, 4000.0),
        su3_rate: f("Rate", rate, 2.0, 2000.0),
        gain: f("Output", 0.13, 0.0, 0.35),
        su3_level: f("Output", 0.09, 0.0, 0.3),
        feedback: f("Feedback", 0.37, 0.0, 1.0),
        su3_feedback: f("Feedback", 0.31, 0.0, 1.0),
        wet: f("Wet", 1.0, 0.0, 1.0),
        su3_wet: f("Wet", 1.0, 0.0, 1.0),
        ..Controls::default()
    }
}
fn controls(mode: SynthesisMode, trigger: i32, three: bool) -> UltraControls {
    let mut c = UltraControls::default();
    for (i, oscillator) in c.oscillators.iter_mut().enumerate() {
        oscillator.enabled = BoolParam::new("On", three || i == 0);
        oscillator.trigger = IntParam::new("Trigger", trigger, IntRange::Linear { min: 0, max: 2 });
        oscillator.engine = Arc::new(bank(mode, 137.0 + i as f32 * 83.0));
    }
    c
}
fn input(n: usize) -> [f32; 2] {
    [
        (n as f32 * 0.031).sin() * 0.17,
        (n as f32 * 0.019).cos() * 0.11,
    ]
}

#[test]
fn midi_pitch_drives_feedback_and_tracks_the_latest_voice_and_bend() {
    let mut c = controls(SynthesisMode::Original, 1, true);
    c.oscillators[1].trigger = IntParam::new("Trigger", 2, IntRange::Linear { min: 0, max: 2 });
    c.oscillators[2].trigger = IntParam::new("Trigger", 0, IntRange::Linear { min: 0, max: 2 });
    let route = &c.routes[0];
    unsafe {
        route.midi_pitch_source.as_ptr().set_normalized_value(route.midi_pitch_source.preview_normalized(1));
        route.target.as_ptr().set_normalized_value(route.target.preview_normalized(2));
        route.amount.as_ptr().set_normalized_value(route.amount.preview_normalized(0.5));
    }
    let mut runtime = Runtime::new(48000., &c);
    let display = UltraDisplay::default();
    display.engines[0].open.store(true, Ordering::Relaxed);
    let settings = runtime.begin_span(&c, &display);
    let base = c.oscillators[0].engine.feedback.value();
    for note in [36, 69, 81] {
        runtime.handle(note_on(note), &c);
        runtime.frame_prepared([0.; 2], &c, &settings, 120.);
        runtime.publish(&c, &display);
        let expected = note as f32 / 127.;
        let pitch = runtime.sources[MIDI_PITCH_START - 1];
        assert!((pitch - expected).abs() < 1e-6);
        assert_eq!(runtime.rack_signals[RACK_MIDI_PITCH], pitch);
        assert_eq!(runtime.sources[MIDI_PITCH_START..], [0.; 2]);
        let feedback = display.engines[0].live_feedback().unwrap();
        assert!((feedback - (base + 0.5 * expected).min(1.)).abs() < 1e-6);
        assert_eq!(c.oscillators[0].engine.feedback.value(), base);
    }
    runtime.handle(NoteEvent::MidiPitchBend { timing: 0, channel: 0, value: 1. }, &c);
    runtime.frame_prepared([0.; 2], &c, &settings, 120.);
    assert!((runtime.sources[MIDI_PITCH_START - 1] - 83. / 127.).abs() < 1e-6);
    runtime.reset(&c);
    runtime.frame_prepared([0.; 2], &c, &settings, 120.);
    assert_eq!(runtime.sources[MIDI_PITCH_START - 1], 0.);
}

#[test]
fn pitch_bend_is_independent_of_the_saved_rate_in_each_trigger_mode() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        for trigger in 0..=2 {
            let c = controls(mode, trigger, true);
            let mut runtime = Runtime::new(48000., &c);
            for (i, steps) in [-12.0, 7.5, 12.0].into_iter().enumerate() {
                let param = &c.oscillators[i].engine.transpose;
                unsafe {
                    param
                        .as_ptr()
                        .set_normalized_value(param.preview_normalized(steps));
                }
            }
            let settings = runtime.prepare_span(&c);
            for (i, steps) in [-12.0, 7.5, 12.0].into_iter().enumerate() {
                let engine = &c.oscillators[i].engine;
                let ratio = (f64::from(steps) / 12.).exp2();
                assert_eq!(settings.engines[i].pitch_scale, ratio);
                assert_eq!(
                    settings.engines[i].original.rate,
                    f64::from(engine.rate.value())
                );
                assert_eq!(
                    settings.engines[i].su3.rate,
                    f64::from(engine.su3_rate.value())
                );
            }
            if trigger == 1 {
                runtime.handle(note_on(69), &c);
                for (i, steps) in [-12.0, 7.5, 12.0].into_iter().enumerate() {
                    let actual = runtime.lanes[i]
                        .midi
                        .latest_rate(&c.oscillators[i].engine)
                        .unwrap();
                    let expected = 440. * (steps as f32 / 12.).exp2();
                    assert!((actual - expected).abs() < 0.001);
                }
            }
        }
    }
}

#[test]
fn envelope_pitch_bend_matches_manual_pitch_in_all_trigger_modes() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        for trigger in 0..=2 {
            let mut mapped = controls(mode, trigger, false);
            let manual = controls(mode, trigger, false);
            let route = &mut mapped.routes[0];
            unsafe {
                route.source.as_ptr().set_normalized_value(route.source.preview_normalized(1));
                route.pitch_bend_target.as_ptr().set_normalized_value(route.pitch_bend_target.preview_normalized(1));
                route.amount.as_ptr().set_normalized_value(route.amount.preview_normalized(0.25));
            }
            let mut a = Runtime::new(48000., &mapped);
            let mut b = Runtime::new(48000., &manual);
            a.handle(note_on(69), &mapped);
            b.handle(note_on(69), &manual);
            let settings = a.prepare_span(&mapped);
            let mut reference = b.prepare_span(&manual);
            let display = UltraDisplay::default();
            display.engines[0].open.store(true, Ordering::Relaxed);
            for n in 0..500 {
                let x = input(n);
                let output = a.frame_prepared(x, &mapped, &settings, 120.);
                let semitones = a.sources[0] * 12.;
                // The manual dial rounds to cents. Use the exact envelope value
                // for the reference processor to isolate the pitch ratio.
                reference.engines[0].pitch_scale = pitch_ratio(semitones);
                assert_eq!(output, b.frame_prepared(x, &manual, &reference, 120.));
            }
            a.publish(&mapped, &display);
            let bend = a.sources[0] * 12.;
            assert_eq!(display.engines[0].live_pitch(), Some(bend));
            assert!(bend > 11.9);
            assert_eq!(mapped.oscillators[0].engine.transpose.value(), 0.);
            if trigger == 1 {
                let hz = f32::from_bits(display.engines[0].midi_rate.load(Ordering::Relaxed));
                assert!((hz - 440. * pitch_ratio(bend) as f32).abs() < 0.001);
            }
        }
    }
}

#[test]
fn all_pass_dry_wet_blends_a_single_oscillator_without_a_second_send() {
    let render = |wet: f32| {
        let c = controls(SynthesisMode::Original, 0, false);
        let route = &c.oscillators[0].route;
        let filter = &c.filters[0];
        unsafe {
            route.as_ptr().set_normalized_value(route.preview_normalized(1));
            filter.enabled.as_ptr().set_normalized_value(1.);
            filter.all_pass.as_ptr().set_normalized_value(1.);
            filter.wet.as_ptr().set_normalized_value(wet);
        }
        let mut runtime = Runtime::new(48000., &c);
        let settings = runtime.prepare_span(&c);
        (0..2048)
            .map(|n| runtime.frame_prepared(input(n), &c, &settings, 120.))
            .collect::<Vec<_>>()
    };
    let [dry, half, wet] = [0., 0.5, 1.].map(render);
    assert_ne!(wet, dry);
    for i in 0..dry.len() {
        for ch in 0..2 {
            assert!((half[i][ch] - (dry[i][ch] + wet[i][ch]) * 0.5).abs() < 1e-6);
        }
    }
}

#[test]
fn cnot_changes_partial_blends_but_not_full_su3() {
    for blend in [0.5, 1.] {
        let mut c = controls(SynthesisMode::Su3, 0, false);
        let engine = Arc::get_mut(&mut c.oscillators[0].engine).unwrap();
        engine.engine_blend = f("Blend", blend, 0., 1.);
        let mut on = Runtime::new(48000., &c);
        let on_settings = on.prepare_span(&c);
        unsafe { c.oscillators[0].engine.cnot.as_ptr().set_normalized_value(0.); }
        let mut off = Runtime::new(48000., &c);
        let off_settings = off.prepare_span(&c);
        let mut differs = false;
        for n in 0..2048 {
            let a = on.frame_prepared(input(n), &c, &on_settings, 120.);
            let b = off.frame_prepared(input(n), &c, &off_settings, 120.);
            differs |= a != b;
        }
        assert_eq!(differs, blend < 1.);
    }
}

#[test]
fn original_and_su3_are_sample_exact_without_ultra_processing() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        for sample_rate in [44100.0, 48000.0, 96000.0] {
            let c = controls(mode, 0, false);
            let mut runtime = Runtime::new(sample_rate, &c);
            let mut original = ColorEngine::new(sample_rate, &c.oscillators[0].engine);
            for n in 0..4096 {
                let x = input(n);
                assert_eq!(
                    runtime.frame(x, &c, 120.0),
                    original.frame(x[0], x[1], &c.oscillators[0].engine),
                    "{mode:?}, {sample_rate}, sample {n}"
                );
            }
        }
    }
}

#[test]
fn midi_path_is_sample_exact_against_the_existing_voice_engine() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        let c = controls(mode, 1, false);
        let mut runtime = Runtime::new(48000.0, &c);
        let mut original = midi::MidiEngine::new(48000.0, &c.oscillators[0].engine);
        for n in 0..4096 {
            let event = match n {
                0 => Some(note_on(48)),
                300 => Some(note_on(55)),
                1100 => Some(note_off(48)),
                1400 => Some(note_off(55)),
                _ => None,
            };
            if let Some(event) = event {
                runtime.handle(event, &c);
                original.handle(event, &c.oscillators[0].engine);
            }
            let x = input(n);
            assert_eq!(
                runtime.frame(x, &c, 120.0),
                original.frame(x[0], x[1], &c.oscillators[0].engine),
                "{mode:?}, sample {n}"
            );
        }
    }
}

#[test]
fn lock_accepts_every_midi_key_and_ignores_key_tuning_and_bend() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        let c = controls(mode, 2, false);
        let mut keys = midi::MidiEngine::new(48000.0, &c.oscillators[0].engine);
        keys.locked = true;
        for note in 0..128 {
            keys.reset(&c.oscillators[0].engine);
            keys.handle(note_on(note), &c.oscillators[0].engine);
            assert_eq!(keys.active_notes(), 1, "{mode:?}, key {note}");
        }
        let mut low = Runtime::new(48000.0, &c);
        let mut high = Runtime::new(48000.0, &c);
        low.handle(note_on(0), &c);
        high.handle(note_on(127), &c);
        high.handle(
            NoteEvent::MidiPitchBend {
                timing: 0,
                channel: 0,
                value: 1.0,
            },
            &c,
        );
        high.handle(
            NoteEvent::PolyTuning {
                timing: 0,
                voice_id: None,
                channel: 0,
                note: 127,
                tuning: 11.0,
            },
            &c,
        );
        for n in 0..4096 {
            assert_eq!(
                low.frame(input(n), &c, 120.0),
                high.frame(input(n), &c, 120.0),
                "Locked {mode:?} pitch changed at {n}"
            );
        }
    }
}

#[test]
fn sine_fm_changes_only_the_destination_and_does_not_need_a_source_oscillator() {
    for mode in [SynthesisMode::Original, SynthesisMode::Su3] {
        let clean = controls(mode, 0, false);
        let mut driven = controls(mode, 0, false);
        driven.oscillators[0].fm_amount = f("Amount", 80., 0., 4000.);
        let mut reference = Runtime::new(48000., &clean);
        let mut target = Runtime::new(48000., &driven);
        let mut changed = false;
        for n in 0..4096 {
            reference.frame(input(n), &clean, 120.);
            target.frame(input(n), &driven, 120.);
            changed |= target.previous[0] != reference.previous[0];
            assert_eq!(target.previous[1..], reference.previous[1..]);
        }
        assert!(changed);
        assert_eq!(target.fm, [0.; 6]);
    }
}

#[test]
fn dual_fm_preserves_the_sum_of_the_original_two_connections() {
    let mut c = controls(SynthesisMode::Original, 0, true);
    c.oscillators[1].fm_source = IntParam::new("Both", 0, IntRange::Linear { min: 0, max: 3 });
    c.fm[0].depth = f("A to B", 400., -4000., 4000.);
    c.fm[5].depth = f("C to B", -230., -4000., 4000.);
    let mut runtime = Runtime::new(48000., &c);
    for n in 0..2048 {
        let previous = runtime.previous;
        runtime.frame(input(n), &c, 120.);
        let expected = (previous[0][0] + previous[0][1]) * 0.5 * runtime.fm[0]
            + (previous[2][0] + previous[2][1]) * 0.5 * runtime.fm[5];
        assert_eq!(runtime.lanes[1].free.modulation.fm_hz, expected);
    }
    assert!(runtime.fm[0] > 390. && runtime.fm[5] < -220.);
}

#[test]
fn every_fm_connection_changes_only_its_destination_engine() {
    let directions = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)];
    for (connection, (source, destination)) in directions.into_iter().enumerate() {
        let clean = controls(SynthesisMode::Original, 0, true);
        let mut modulated = controls(SynthesisMode::Original, 0, true);
        modulated.oscillators[destination].fm_source = IntParam::new(
            "FM", if source < destination { 2 + source as i32 } else { 1 + source as i32 },
            IntRange::Linear { min: 0, max: 3 },
        );
        modulated.fm[connection].depth = f("FM", 1800.0, -4000.0, 4000.0);
        let mut reference = Runtime::new(48000.0, &clean);
        let mut target = Runtime::new(48000.0, &modulated);
        let mut changed = false;
        for n in 0..4096 {
            reference.frame(input(n), &clean, 120.0);
            target.frame(input(n), &modulated, 120.0);
            for lane in 0..3 {
                if lane == destination {
                    changed |= target.previous[lane] != reference.previous[lane];
                } else {
                    assert_eq!(
                        target.previous[lane], reference.previous[lane],
                        "{source} -> {destination} unexpectedly changed lane {lane}"
                    );
                }
            }
        }
        assert!(
            changed,
            "{source} -> {destination} did not modulate its destination"
        );
    }
}

#[test]
fn modulation_changes_the_target_without_writing_the_saved_parameter() {
    let clean = controls(SynthesisMode::Original, 0, true);
    let mut modulated = controls(SynthesisMode::Original, 0, true);
    modulated.routes[0].source = IntParam::new("Source", 9, IntRange::Linear { min: 0, max: 10 });
    modulated.routes[0].target = IntParam::new("Target", 10, IntRange::Linear { min: 0, max: 29 });
    modulated.routes[0].amount = f("Depth", 0.7, -1.0, 1.0);
    let mut reference = Runtime::new(48000.0, &clean);
    let mut target = Runtime::new(48000.0, &modulated);
    let mut changed = false;
    for n in 0..4096 {
        reference.frame(input(n), &clean, 120.0);
        target.frame(input(n), &modulated, 120.0);
        assert_eq!(reference.previous[0], target.previous[0]);
        assert_eq!(reference.previous[2], target.previous[2]);
        changed |= reference.previous[1] != target.previous[1];
    }
    assert!(changed);
    for oscillator in &modulated.oscillators {
        assert_eq!(oscillator.engine.feedback.value(), 0.37);
    }
}

#[test]
fn automation_ids_and_parameter_storage_are_independent_for_all_three_banks() {
    let c = controls(SynthesisMode::Original, 0, true);
    let mapping = c.param_map();
    let mut ids = std::collections::HashSet::new();
    let mut pointers = std::collections::HashSet::new();
    for (id, pointer, _) in &mapping {
        assert!(ids.insert(id), "Repeated host ID {id}");
        assert!(
            pointers.insert(pointer),
            "Two host IDs share one parameter: {id}"
        );
    }
    let mut rate_groups = std::collections::HashSet::new();
    for oscillator in &c.oscillators {
        let target = oscillator.engine.rate.as_ptr();
        let matches: Vec<_> = mapping
            .iter()
            .filter(|(_, pointer, _)| *pointer == target)
            .collect();
        assert_eq!(matches.len(), 1);
        rate_groups.insert(&matches[0].2);
    }
    assert_eq!(
        rate_groups.len(),
        3,
        "Host automation groups must distinguish the oscillator banks"
    );
    assert_ne!(
        c.oscillators[0].engine.rate.value(),
        c.oscillators[1].engine.rate.value()
    );
    assert_ne!(
        c.oscillators[1].engine.rate.value(),
        c.oscillators[2].engine.rate.value()
    );
}

#[test]
fn audio_midi_and_reset_paths_do_not_allocate() {
    let c = controls(SynthesisMode::Su3, 2, true);
    let mut plugin = ColorDistortionUltra {
        transport_clock: Default::default(),
        controls: Arc::new(c),
        display: Arc::new(UltraDisplay::default()),
        runtime: Box::new(Runtime::new(
            48000.0,
            &controls(SynthesisMode::Su3, 2, true),
        )),
    };
    no_allocations(|| {
        plugin.runtime.handle(note_on(60), &plugin.controls);
        for n in 0..4096 {
            plugin.runtime.frame(input(n), &plugin.controls, 120.0);
        }
        plugin.runtime.handle(note_off(60), &plugin.controls);
        Plugin::reset(&mut plugin);
    });
}
