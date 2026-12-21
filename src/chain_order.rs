use crate::rack::{SLOT_COUNT,VISIBLE_SLOTS};
pub(crate) type Order=[usize;SLOT_COUNT];
pub(crate) const DEFAULT_ORDER:Order=[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19];
// Only the five visible positions need storage. Keeping this below 2^24 also
// keeps every order exact through the host's normalized f32 parameter API.
pub(crate) const LAST_ORDER:i32=3199999; // 20^5 - 1
pub(crate) fn encode(order:Order)->i32{order[..VISIBLE_SLOTS].iter().fold(0,|rank,&slot|rank*SLOT_COUNT as i32+slot as i32)}
pub(crate) fn decode(rank:i32)->Order{
 let mut rank=rank.clamp(0,LAST_ORDER) as usize;let mut digits=[0;VISIBLE_SLOTS];for i in (0..VISIBLE_SLOTS).rev(){digits[i]=rank%SLOT_COUNT;rank/=SLOT_COUNT;}
 let mut order=DEFAULT_ORDER;let mut used=[false;SLOT_COUNT];let mut n=0;
 for slot in digits {let slot=if used[slot]{(0..SLOT_COUNT).find(|&i|!used[i]).unwrap()}else{slot};order[n]=slot;used[slot]=true;n+=1;}
 for i in 0..SLOT_COUNT {if !used[i]{order[n]=i;n+=1;}}order
}
pub(crate) fn migrate_fifteen(rank:i32)->i32 {
    let mut digits=DEFAULT_ORDER;
    let mut n=rank.clamp(0,759374) as usize;
    for i in (0..VISIBLE_SLOTS).rev(){digits[i]=n%15;n/=15;}
    encode(digits)
}
pub(crate) fn migrate_twelve(mut rank:i32)->i32{rank=rank.clamp(0,248831);let mut digits=[0;5];for i in (0..5).rev(){digits[i]=rank as usize%12;rank/=12;}let mut order=DEFAULT_ORDER;let mut used=[false;SLOT_COUNT];let mut n=0;for i in digits{let i=if used[i]{(0..12).find(|&i|!used[i]).unwrap()}else{i};order[n]=i;used[i]=true;n+=1;}for i in 0..SLOT_COUNT{if !used[i]{order[n]=i;n+=1;}}encode(order)}
pub(crate) fn migrate_fourteen(rank:i32)->i32{let mut rank=rank.clamp(0,537823)as usize;let mut digits=[0;5];for i in (0..5).rev(){digits[i]=rank%14;rank/=14;}let mut order=DEFAULT_ORDER;let mut used=[false;SLOT_COUNT];let mut n=0;for i in digits{let i=if used[i]{(0..14).find(|&j|!used[j]).unwrap()}else{i};order[n]=i;used[i]=true;n+=1;}for i in 0..SLOT_COUNT{if !used[i]{order[n]=i;n+=1;}}encode(order)}
fn migrate(rank:i32,count:usize,max:i32)->i32{
 let mut rank=rank.clamp(0,max) as usize;let mut digits=vec![0;count];for radix in 1..=count{digits[count-radix]=rank%radix;rank/=radix;}
 let mut remaining:Vec<_>=(0..count).collect();let mut order=DEFAULT_ORDER;for i in 0..count{order[i]=remaining.remove(digits[i]);}encode(order)
}
pub(crate) fn migrate_seven(rank:i32)->i32{migrate(rank,7,5039)}
pub(crate) fn migrate_legacy(rank:i32)->i32{migrate(rank,5,119)}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn every_pickable_order_round_trips(){let mut valid=0;for rank in 0..=LAST_ORDER{let order=decode(rank);let mut sorted=order;sorted.sort_unstable();assert_eq!(sorted,DEFAULT_ORDER);if encode(order)==rank{valid+=1;assert_eq!(decode(encode(order)),order);}}assert_eq!(valid,20*19*18*17*16);}
 #[test]fn legacy_five_module_orders_keep_their_audible_order(){for rank in 0..120{let migrated=decode(migrate_legacy(rank));let mut first=migrated[..5].to_vec();first.sort_unstable();assert_eq!(first,[0,1,2,3,4]);}assert_eq!(decode(migrate_legacy(0)),DEFAULT_ORDER);}
 #[test]fn legacy_seven_orders_keep_their_first_five_positions(){for rank in 0..5040{let migrated=decode(migrate_seven(rank));assert!(migrated[..5].iter().all(|&i|i<7));assert_eq!(decode(encode(migrated)),migrated);}}
}
