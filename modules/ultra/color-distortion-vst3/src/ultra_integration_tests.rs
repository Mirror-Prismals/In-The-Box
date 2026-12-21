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
fn every_fm_connection_changes_only_its_destination_engine() {
    let directions = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)];
    for (connection, (source, destination)) in directions.into_iter().enumerate() {
        let clean = controls(SynthesisMode::Original, 0, true);
        let mut modulated = controls(SynthesisMode::Original, 0, true);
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
        prediction_clock: Default::default(),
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
