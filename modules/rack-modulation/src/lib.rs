//! Bounded sample-local signals and offsets shared by embedded instruments.
//! This layer does not own, write, or serialize any plug-in parameter.
pub mod ui;

pub const SOURCE_COUNT: usize = 64;
pub const MAX_OFFSETS: usize = 32;
pub const ENV: usize = 0;
pub const LFO: usize = 4;
pub const HEAD_COLOR: usize = 8; // A/B for oscillator A, then B and C.
pub const HEAD_RGB: usize = 14; // six heads, three channels per head.
pub const OSC_AUDIO: usize = 32;
pub const OUTPUT_AUDIO: usize = 35;
pub const INPUT_AMPLITUDE: usize = 36;
pub const INPUT_PITCH: usize = 37;
pub const ACTIVITY: usize = 38;
pub const MACRO:usize=48;
pub const SEQ:usize=52;
pub const ENGINE_TARGET_BASE: u32 = 0x10000;
pub const FM_INPUT_BASE: u32 = 0xff00;

pub type Signals = [f32; SOURCE_COUNT];

#[derive(Clone, Copy, Debug, Default)]
pub struct Offset {
    pub target: u32,
    pub amount: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Offsets {
    entries: [Offset; MAX_OFFSETS],
    len: usize,
}

impl Default for Offsets {
    fn default() -> Self {
        Self {
            entries: [Offset::default(); MAX_OFFSETS],
            len: 0,
        }
    }
}

impl Offsets {
    pub fn add(&mut self, target: u32, amount: f32) {
        if !amount.is_finite() || amount == 0. {
            return;
        }
        if let Some(entry) = self.entries[..self.len]
            .iter_mut()
            .find(|entry| entry.target == target)
        {
            entry.amount = (entry.amount + amount).clamp(-4., 4.);
        } else if self.len < MAX_OFFSETS {
            self.entries[self.len] = Offset {
                target,
                amount: amount.clamp(-4., 4.),
            };
            self.len += 1;
        }
    }
    pub fn get(&self, target: u32) -> f32 {
        self.iter()
            .find(|entry| entry.target == target)
            .map_or(0., |entry| entry.amount)
    }
    pub fn iter(&self) -> impl Iterator<Item = &Offset> {
        self.entries[..self.len].iter()
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

pub fn finite(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums_offsets_with_fixed_capacity_and_rejects_nonfinite_inputs() {
        let mut offsets = Offsets::default();
        offsets.add(1, 0.2);
        offsets.add(1, 0.3);
        offsets.add(2, f32::NAN);
        assert_eq!(offsets.get(1), 0.5);
        assert_eq!(offsets.get(2), 0.);
        for target in 3..100 {
            offsets.add(target, 1.);
        }
        assert_eq!(offsets.iter().count(), MAX_OFFSETS);
    }
}
