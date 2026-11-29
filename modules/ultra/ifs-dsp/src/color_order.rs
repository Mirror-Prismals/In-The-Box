//! Readout channel order for the two RGB heads. Circuit state is independent
//! of this transformation unless the user patches the output into feedback.

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ColorOrder {
    #[default]
    Rgb,
    Bgr,
    Gbr,
    Grb,
    Rbg,
    Brg,
}

impl ColorOrder {
    pub const LABELS: [&str; 6] = ["RGB", "BGR", "GBR", "GRB", "RBG", "BRG"];

    pub const fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Bgr,
            2 => Self::Gbr,
            3 => Self::Grb,
            4 => Self::Rbg,
            5 => Self::Brg,
            _ => Self::Rgb,
        }
    }

    const fn indices(self) -> [usize; 3] {
        match self {
            Self::Rgb => [0, 1, 2],
            Self::Bgr => [2, 1, 0],
            Self::Gbr => [1, 2, 0],
            Self::Grb => [1, 0, 2],
            Self::Rbg => [0, 2, 1],
            Self::Brg => [2, 0, 1],
        }
    }

    /// Reorder the RGB positions independently in head A and head B.
    #[inline]
    pub fn apply<T: Copy>(self, colors: [T; 6]) -> [T; 6] {
        if self == Self::Rgb {
            return colors;
        }
        let [first, second, third] = self.indices();
        [
            colors[first],
            colors[second],
            colors[third],
            colors[3 + first],
            colors[3 + second],
            colors[3 + third],
        ]
    }
}

/// Slides between two channel orders over 20 ms. The source weights represent
/// the current mapping on a mid-fade retarget, keeping rapid edits continuous.
#[derive(Clone, Copy, Debug)]
pub struct ColorOrderFade {
    target: ColorOrder,
    start_weights: [[f64; 3]; 3],
    progress: f64,
}

impl Default for ColorOrderFade {
    fn default() -> Self {
        Self {
            target: ColorOrder::Rgb,
            start_weights: [[0.0; 3]; 3],
            progress: 1.0,
        }
    }
}

impl ColorOrderFade {
    pub fn set_order(&mut self, order: ColorOrder) {
        if order == self.target {
            return;
        }
        for (weights, target) in self.start_weights.iter_mut().zip(self.target.indices()) {
            for (source, weight) in weights.iter_mut().enumerate() {
                let end = f64::from(source == target);
                *weight = if self.progress == 1.0 {
                    end
                } else {
                    *weight + (end - *weight) * self.progress
                };
            }
        }
        self.target = order;
        self.progress = 0.0;
    }

    pub fn reset_order(&mut self, order: ColorOrder) {
        self.target = order;
        self.progress = 1.0;
    }

    #[inline]
    pub fn next_colors(&mut self, colors: [f64; 6], sample_rate: f64) -> [f64; 6] {
        self.advance(sample_rate);
        self.colors(colors)
    }

    #[inline]
    pub fn advance(&mut self, sample_rate: f64) {
        if self.progress < 1.0 {
            self.progress = (self.progress + 1.0 / (0.02 * sample_rate)).min(1.0);
        }
    }

    #[inline]
    pub fn colors(&self, colors: [f64; 6]) -> [f64; 6] {
        let target = self.target.apply(colors);
        if self.progress == 1.0 {
            return target;
        }
        std::array::from_fn(|i| {
            let [r, g, b] = self.start_weights[i % 3];
            let start = if i < 3 { 0 } else { 3 };
            let from = r * colors[start] + g * colors[start + 1] + b * colors[start + 2];
            from + (target[i] - from) * self.progress
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_orders_keep_their_saved_indices_and_both_heads() {
        let input = [1, 2, 3, 4, 5, 6];
        let expected = [
            [1, 2, 3, 4, 5, 6],
            [3, 2, 1, 6, 5, 4],
            [2, 3, 1, 5, 6, 4],
            [2, 1, 3, 5, 4, 6],
            [1, 3, 2, 4, 6, 5],
            [3, 1, 2, 6, 4, 5],
        ];
        assert_eq!(ColorOrder::LABELS, ["RGB", "BGR", "GBR", "GRB", "RBG", "BRG"]);
        for (index, colors) in expected.into_iter().enumerate() {
            assert_eq!(ColorOrder::from_index(index as i32).apply(input), colors);
        }
        assert_eq!(ColorOrder::from_index(-1), ColorOrder::Rgb);
        assert_eq!(ColorOrder::from_index(6), ColorOrder::Rgb);
    }

    #[test]
    fn transition_retargets_from_the_current_mapping_and_finishes_exactly() {
        let input = [0.0, 0.125, 0.75, 0.5, 0.375, 1.0];
        let mut fade = ColorOrderFade::default();
        assert_eq!(fade.colors(input), input);
        fade.set_order(ColorOrder::Bgr);
        assert_eq!(fade.colors(input), input);
        let mut halfway = input;
        for _ in 0..10 {
            halfway = fade.next_colors(input, 1000.0);
        }
        assert!((halfway[0] - 0.375).abs() < 1e-12);
        fade.set_order(ColorOrder::Gbr);
        for (before, after) in halfway.into_iter().zip(fade.colors(input)) {
            assert!((before - after).abs() < 1e-12);
        }
        for _ in 0..20 {
            // Reapplying the destination each sample must not restart the fade.
            fade.set_order(ColorOrder::Gbr);
            fade.next_colors(input, 1000.0);
        }
        assert_eq!(fade.colors(input), ColorOrder::Gbr.apply(input));
        fade.reset_order(ColorOrder::Brg);
        assert_eq!(fade.colors(input), ColorOrder::Brg.apply(input));
    }
}
