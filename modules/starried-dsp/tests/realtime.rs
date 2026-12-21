use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
thread_local! {static TRACK:Cell<bool>=const{Cell::new(false)};static ALLOCS:Cell<usize>=const{Cell::new(0)};}
struct CountAlloc;
unsafe impl GlobalAlloc for CountAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        TRACK.with(|t| {
            if t.get() {
                ALLOCS.with(|n| n.set(n.get() + 1))
            }
        });
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        TRACK.with(|t| {
            if t.get() {
                ALLOCS.with(|n| n.set(n.get() + 1))
            }
        });
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static ALLOC: CountAlloc = CountAlloc;
#[test]
fn realtime_render_rebuild_and_reset_do_not_allocate() {
    use starried_dsp::{params::*, Processor};
    let mut p = Processor::new(48000.).unwrap();
    ALLOCS.with(|n| n.set(0));
    TRACK.with(|t| t.set(true));
    for i in 0..12000 {
        if i == 3000 {
            p.set_parameter(SEnabled,1.);
            p.set_parameter(SSelected,1.);
            p.set_parameter(SMode,1.);
            p.set_parameter(SLength1,0.8);
            p.set_parameter(SRightDelay,0.6);
            p.set_parameter(QSpace, 0.8);
            p.set_parameter(CSize, 0.9);
            p.set_parameter(TSize, 0.1);
        }
        if i == 6000 {
            p.command(ClearTail);
            p.command(NewPattern);
            p.command(DumpHeat);
        }
        if i == 9000 {
            p.hard_reset();
        }
        p.tick((i as f64 * 0.1).sin() * 0.1, 0.);
    }
    TRACK.with(|t| t.set(false));
    assert_eq!(ALLOCS.with(|n| n.get()), 0);
}
