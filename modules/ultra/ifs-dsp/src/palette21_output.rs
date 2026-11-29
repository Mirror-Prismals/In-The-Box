//! Exact 8-bit nearest-neighbor RGB quantizer. Palette order breaks ties.

use crate::{color_encoding::readout_byte, PCM_SCALE};

pub const PALETTE: [u32; 21] = [
    0xFF0000, 0xFF0080, 0xFF8080, 0xFF8000, 0x00FF80, 0x80FF80, 0x00FF00, 0x00FFFF, 0x8000FF,
    0xFF80FF, 0x0000FF, 0x0080FF, 0x8080FF, 0xFF00FF, 0x80FF00, 0x80FFFF, 0xFFFF00, 0xFFFF80,
    0x000000, 0xFFFFFF, 0x808080,
];
const BLACK_INDEX: u32 = 18;
const GRAY_INDEX: u32 = 20;

const fn channel_masks() -> [[u32; 3]; 3] {
    let mut masks = [[0; 3]; 3];
    let mut index = 0;
    while index < PALETTE.len() {
        let bytes = PALETTE[index].to_be_bytes();
        let mut channel = 0;
        while channel < 3 {
            let level = match bytes[channel + 1] {
                0 => 0,
                128 => 1,
                255 => 2,
                _ => panic!("Invalid palette channel"),
            };
            masks[channel][level] |= 1 << index;
            channel += 1;
        }
        index += 1;
    }
    masks
}

const MASKS: [[u32; 3]; 3] = channel_masks();

#[inline]
fn nearer_low(value: u8, [zero, middle, _]: [u32; 3]) -> u32 {
    match value {
        0..=63 => zero,
        64 => zero | middle,
        _ => middle,
    }
}

#[inline]
fn distance_squared([r, g, b]: [i32; 3], color: u32) -> u32 {
    let [_, cr, cg, cb] = color.to_be_bytes();
    let dr = r - i32::from(cr);
    let dg = g - i32::from(cg);
    let db = b - i32::from(cb);
    (dr * dr + dg * dg + db * db) as u32
}

#[inline]
fn nearest(rgb: [u8; 3]) -> u32 {
    let [r, g, b] = rgb;
    let [red, green, blue] = MASKS;
    let low_r = nearer_low(r, red);
    let low_g = nearer_low(g, green);
    let low_b = nearer_low(b, blue);
    let any_b = if b < 192 { low_b } else { blue[2] };

    // Four Cartesian groups cover the hues and white. A color is nearest in its
    // group exactly when each component is nearest among that group's levels.
    // Intersect those per-axis masks and pick the earliest index in a tie.
    // Black and gray share a separate diagonal with a midpoint at (64,64,64).
    let rgb = rgb.map(i32::from);
    let neutral = if rgb[0] + rgb[1] + rgb[2] <= 192 {
        BLACK_INDEX
    } else {
        GRAY_INDEX
    };
    let groups = [
        low_r & low_g & blue[2],
        low_r & green[2] & any_b,
        red[2] & low_g & any_b,
        red[2] & green[2] & any_b,
        1 << neutral,
    ];
    let [a, b, c, d, e] = groups.map(|candidates| {
        let index = candidates.trailing_zeros();
        // The lower five bits preserve ordered ties between the four groups.
        (distance_squared(rgb, PALETTE[index as usize]) << 5) | index
    });
    PALETTE[(a.min(b).min(c).min(d).min(e) & 31) as usize]
}

#[inline]
fn nearest_heads(colors: [f64; 6]) -> [u32; 2] {
    let [r1, g1, b1, r2, g2, b2] = colors.map(readout_byte);
    [nearest([r1, g1, b1]), nearest([r2, g2, b2])]
}

#[inline]
fn readout([a, b]: [u32; 2]) -> [f64; 6] {
    let [_, r1, g1, b1] = a.to_be_bytes();
    let [_, r2, g2, b2] = b.to_be_bytes();
    [r1, g1, b1, r2, g2, b2].map(|value| f64::from(value) / 255.0)
}

/// Quantize each of the two heads to its nearest palette entry. The displayed
/// colors and wet PCM use the same exact 24-bit codes.
#[inline]
pub fn quantize(colors: [f64; 6]) -> ([f64; 6], [f64; 2]) {
    let packed = nearest_heads(colors);
    (
        readout(packed),
        packed.map(|color| (f64::from(color) - PCM_SCALE) / PCM_SCALE),
    )
}

/// Quantize a readout snapshot without packing PCM.
#[inline]
pub fn colors(input: [f64; 6]) -> [f64; 6] {
    readout(nearest_heads(input))
}

/// Blend the original readout with its nearest palette color. The endpoints
/// retain the exact numbers of the unmodified and quantized readouts.
#[inline]
pub fn mix_colors(input: [f64; 6], amount: f64) -> [f64; 6] {
    if amount == 0.0 {
        return input;
    }
    let quantized = colors(input);
    if amount == 1.0 {
        return quantized;
    }
    std::array::from_fn(|i| input[i] * (1.0 - amount) + quantized[i] * amount)
}

/// Blend before the existing output filter. A fully quantized signal can
/// bypass calculation of the ordinary output, as with the original switch.
#[inline]
pub fn mix_audio(input: [f64; 6], amount: f64, ordinary: impl FnOnce() -> [f64; 2]) -> [f64; 2] {
    if amount == 0.0 {
        return ordinary();
    }
    let quantized = quantize(input).1;
    if amount == 1.0 {
        return quantized;
    }
    let original = ordinary();
    std::array::from_fn(|i| original[i] * (1.0 - amount) + quantized[i] * amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brute_nearest(rgb: [u8; 3]) -> u32 {
        let rgb = rgb.map(i32::from);
        PALETTE
            .into_iter()
            .min_by_key(|&color| distance_squared(rgb, color))
            .unwrap()
    }

    #[test]
    fn exactly_matches_ordered_brute_force_everywhere_in_rgb8() {
        for r in 0..=255 {
            for g in 0..=255 {
                for b in 0..=255 {
                    let rgb = [r, g, b];
                    assert_eq!(nearest(rgb), brute_nearest(rgb), "RGB {rgb:?}");
                }
            }
        }
    }

    #[test]
    fn all_twenty_one_codes_have_distinct_pcm_and_both_heads_use_the_exact_bytes() {
        let mut seen = Vec::new();
        for (left, right) in PALETTE.into_iter().zip(PALETTE.into_iter().rev()) {
            let source = readout([left, right]);
            let (actual, samples) = quantize(source);
            assert_eq!(actual, source);
            assert_eq!(colors(source), source);
            assert_eq!(
                samples.map(|sample| (sample * PCM_SCALE + PCM_SCALE) as u32),
                [left, right]
            );
            assert!(!seen.contains(&samples[0]));
            seen.push(samples[0]);
        }
        assert_eq!(seen.len(), 21);
    }

    #[test]
    fn neutrals_keep_their_exact_codes_and_the_midpoint_chooses_black() {
        assert_eq!(nearest([0, 0, 0]), 0x000000);
        assert_eq!(nearest([255, 255, 255]), 0xFFFFFF);
        assert_eq!(nearest([128, 128, 128]), 0x808080);
        assert_eq!(nearest([64, 64, 64]), 0x000000);
    }

    #[test]
    fn readout_rounds_before_comparing_palette_distances() {
        let (result, _) = quantize([1.0, 0.0, 64.4 / 255.0, 1.0, 0.0, 64.6 / 255.0]);
        assert_eq!(result, readout([0xFF0000, 0xFF0080]));
    }

    #[test]
    fn palette_amount_blends_readout_and_samples_with_exact_endpoints() {
        let input = [0.923, 0.221, 0.015, 0.73, 0.81, 0.12];
        let ordinary = [0.63, -0.24];
        let (readout, audio) = quantize(input);
        assert_eq!(mix_colors(input, 0.0), input);
        assert_eq!(mix_colors(input, 1.0), readout);
        assert_eq!(
            mix_colors(input, 0.5),
            std::array::from_fn(|i| (input[i] + readout[i]) * 0.5)
        );
        assert_eq!(mix_audio(input, 0.0, || ordinary), ordinary);
        assert_eq!(mix_audio(input, 1.0, || unreachable!()), audio);
        assert_eq!(
            mix_audio(input, 0.5, || ordinary),
            std::array::from_fn(|i| (ordinary[i] + audio[i]) * 0.5)
        );
    }
}
