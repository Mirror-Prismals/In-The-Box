use std::sync::Mutex;

pub type Dimensions = (u32, u32);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResizeIntent {
    FitRack,
    Manual,
}

pub struct EditorSize(Mutex<Geometry>);

struct Geometry {
    current: Dimensions,
    pending: Option<(Dimensions, ResizeIntent)>,
    manually_resized: bool,
}

impl EditorSize {
    pub fn new(initial: Dimensions) -> Self {
        Self(Mutex::new(Geometry {
            current: Self::constrain(initial),
            pending: None,
            manually_resized: false,
        }))
    }

    pub fn constrain((width, height): Dimensions) -> Dimensions {
        (width.clamp(720, 2100), height.clamp(340, 1800))
    }

    pub fn current(&self) -> Dimensions {
        self.0.lock().unwrap().current
    }

    pub fn requested(&self) -> Dimensions {
        let geometry = self.0.lock().unwrap();
        geometry.pending.map_or(geometry.current, |(size, _)| size)
    }

    pub fn propose(&self, size: Dimensions, intent: ResizeIntent) -> bool {
        let mut geometry = self.0.lock().unwrap();
        let manual_pending = geometry
            .pending
            .is_some_and(|(_, intent)| intent == ResizeIntent::Manual);
        if (intent == ResizeIntent::FitRack && (geometry.manually_resized || manual_pending))
            || geometry.pending == Some((size, intent))
        {
            return false;
        }
        geometry.pending = (geometry.current != size).then_some((size, intent));
        geometry.pending.is_some()
    }

    pub fn cancel(&self, size: Dimensions) {
        let mut geometry = self.0.lock().unwrap();
        if geometry.pending.is_some_and(|(pending, _)| pending == size) {
            geometry.pending = None;
        }
    }

    pub fn commit(&self, size: Dimensions) {
        let mut geometry = self.0.lock().unwrap();
        // A native DAW resize also arrives here, with no matching Fit Rack request.
        geometry.manually_resized |= geometry.pending != Some((size, ResizeIntent::FitRack));
        geometry.current = size;
        geometry.pending = None;
    }

    pub fn clear_request(&self) {
        self.0.lock().unwrap().pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_waits_for_host_approval_and_preserves_custom_dimensions() {
        let geometry = EditorSize::new((1040, 749));
        assert!(geometry.propose((1040, 890), ResizeIntent::FitRack));
        assert_eq!(geometry.current(), (1040, 749));
        assert_eq!(geometry.requested(), (1040, 890));
        geometry.cancel((1040, 890));
        assert_eq!(geometry.requested(), (1040, 749));

        assert!(geometry.propose((1040, 453), ResizeIntent::FitRack));
        geometry.commit((1040, 453));
        assert!(geometry.propose((1040, 749), ResizeIntent::FitRack));
        geometry.commit((1040, 749));

        let size = EditorSize::constrain((100, u32::MAX));
        assert_eq!(size, (720, 1800));
        assert!(geometry.propose(size, ResizeIntent::Manual));
        geometry.commit(size);
        assert!(!geometry.propose((1040, 453), ResizeIntent::FitRack));
        assert_eq!(geometry.current(), size);
    }

    #[test]
    fn native_host_resize_preserves_custom_dimensions() {
        let geometry = EditorSize::new((1040, 749));
        geometry.commit((900, 900));
        assert!(!geometry.propose((1040, 453), ResizeIntent::FitRack));
        assert_eq!(geometry.current(), (900, 900));
    }
}
