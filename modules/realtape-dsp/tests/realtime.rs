use realtape_dsp::{Processor, Tape};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
struct Count;
static TRACK: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACK.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        System.dealloc(p, layout)
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, n: usize) -> *mut u8 {
        if TRACK.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, layout, n)
    }
}
#[global_allocator]
static ALLOCATOR: Count = Count;
#[test]
fn rendering_allocates_nothing_and_silence_sleep_wakes() {
    let mut p = Processor::new(48000.).unwrap();
    let input = [0.1; 128];
    let mut left = [0.; 128];
    let mut right = [0.; 128];
    ALLOCATIONS.store(0, Ordering::Relaxed);
    TRACK.store(true, Ordering::Relaxed);
    for _ in 0..64 {
        p.process_stereo(&input, &input, &mut left, &mut right)
            .unwrap();
    }
    TRACK.store(false, Ordering::Relaxed);
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0);
    let mut tape = Tape::new(48000.);
    tape.enable_silence_sleep(true);
    for _ in 0..144001 {
        tape.process(0., 0.47, 1., 293.15, 1., true, 0.);
    }
    assert!(tape.is_sleeping());
    assert_eq!(tape.process(0., 0.47, 1., 293.15, 1., true, 0.), 0.);
    tape.process(0.1, 0.47, 1., 293.15, 1., true, 0.1);
    assert!(!tape.is_sleeping());
}
