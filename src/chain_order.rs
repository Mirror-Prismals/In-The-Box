use crate::rack::SLOT_COUNT;

pub(crate) type Order = [usize; SLOT_COUNT];
pub(crate) const DEFAULT_ORDER: Order = [0, 1, 2, 3, 4];
pub(crate) const LAST_ORDER: i32 = 119; // 5! - 1

// A single parameter stores the permutation, so the audio thread sees a
// complete order even while a host snapshot or an editor gesture is applied.
pub(crate) fn encode(order: Order) -> i32 {
    let mut rank = 0;
    for (index, &slot) in order.iter().enumerate() {
        let smaller = order[index + 1..]
            .iter()
            .filter(|&&other| other < slot)
            .count();
        rank = rank * (SLOT_COUNT - index) + smaller;
    }
    rank as i32
}

pub(crate) fn decode(rank: i32) -> Order {
    let mut rank = rank.clamp(0, LAST_ORDER) as usize;
    let mut digits = [0; SLOT_COUNT];
    for radix in 1..=SLOT_COUNT {
        digits[SLOT_COUNT - radix] = rank % radix;
        rank /= radix;
    }
    let mut remaining = DEFAULT_ORDER;
    std::array::from_fn(|index| {
        let digit = digits[index];
        let slot = remaining[digit];
        remaining.copy_within(digit + 1..SLOT_COUNT - index, digit);
        slot
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pickable_order_round_trips() {
        for rank in 0..=LAST_ORDER {
            let order = decode(rank);
            let mut sorted = order;
            sorted.sort_unstable();
            assert_eq!(sorted, DEFAULT_ORDER);
            assert_eq!(encode(order), rank);
        }
    }
}
