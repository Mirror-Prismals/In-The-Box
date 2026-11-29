//! Controller-only values awaiting their sample-timed processor update.
//!
//! A VST3 controller must return a new value immediately after setParamNormalized,
//! even while its processor still waits for the corresponding automation point.
//! These shadows never modify a DSP parameter. Once the processor applies an
//! event, its parameter is authoritative again, unless a newer controller write
//! arrived concurrently. A generation protects even repeated identical writes.

use std::sync::atomic::{AtomicU64, Ordering};

const PENDING: u64 = 1 << 63;
const GENERATION: u64 = 0x7fff_ffff_0000_0000;

pub(crate) struct ControllerValue {
    state: AtomicU64,
}

impl ControllerValue {
    pub fn new() -> Self {
        Self {
            state: AtomicU64::new(0),
        }
    }

    pub fn request(&self, value: f32) {
        debug_assert!(value.is_finite() && (0.0..=1.0).contains(&value));
        let _ = self
            .state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                Some(
                    ((old.wrapping_add(1 << 32)) & GENERATION)
                        | PENDING
                        | u64::from(value.to_bits()),
                )
            });
    }

    pub fn pending(&self) -> Option<f32> {
        let state = self.state.load(Ordering::Acquire);
        (state & PENDING != 0).then(|| f32::from_bits(state as u32))
    }

    pub fn before_processor_update(&self) -> u64 {
        self.state.load(Ordering::Acquire)
    }

    pub fn processor_updated(&self, observed: u64) {
        // Do not erase a controller write that raced this processor update.
        let _ = self.state.compare_exchange(
            observed,
            observed & !PENDING,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }

    pub fn clear(&self) {
        let _ = self
            .state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                Some((old.wrapping_add(1 << 32)) & GENERATION)
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_read_changes_before_processor_parameter() {
        let value = ControllerValue::new();
        let mut processor = 0.0;
        value.request(1.0);
        assert_eq!(value.pending().unwrap_or(processor), 1.0);
        assert_eq!(
            processor, 0.0,
            "A controller write must not retime DSP automation"
        );
        let observed = value.before_processor_update();
        processor = 1.0;
        value.processor_updated(observed);
        assert_eq!(value.pending(), None);
        assert_eq!(value.pending().unwrap_or(processor), 1.0);
        processor = 0.4; // Later live automation without a controller call.
        assert_eq!(value.pending().unwrap_or(processor), 0.4);
    }

    #[test]
    fn newer_controller_write_survives_an_older_audio_update() {
        let value = ControllerValue::new();
        value.request(0.2);
        let observed = value.before_processor_update();
        value.request(0.8);
        value.processor_updated(observed);
        assert_eq!(value.pending(), Some(0.8));
    }

    #[test]
    fn repeated_identical_write_also_has_a_distinct_generation() {
        let value = ControllerValue::new();
        value.request(0.8);
        let observed = value.before_processor_update();
        value.request(0.8);
        value.processor_updated(observed);
        assert_eq!(value.pending(), Some(0.8));
        value.processor_updated(value.before_processor_update());
        assert_eq!(value.pending(), None);
    }

    #[test]
    fn loading_state_discards_pending_controller_values() {
        let value = ControllerValue::new();
        value.request(1.0);
        let observed = value.before_processor_update();
        value.clear();
        value.processor_updated(observed);
        assert_eq!(value.pending(), None);
        value.request(0.3);
        assert_eq!(value.pending(), Some(0.3));
    }
}
