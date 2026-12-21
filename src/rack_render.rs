//! Schedule the two serial chains and their cross-modulation as one graph.
//! A node can render the entire span once its dependencies have finished.
//! Within a feedback component, consume one sample at a time in chain order.
//! Modulation always reads sample n-1, including across callback boundaries.
use super::*;
use crate::rack_modulation::MODULES;
use mirror_rack_modulation::{Signals, SOURCE_COUNT};
use vst3_host::{BLOCK, FIRST};

const CAP: usize = VISIBLE_SLOTS * 2;
type History = [Signals; MODULES];
#[derive(Default)]
struct Plan {
    nodes: [usize; CAP],
    groups: [u16; CAP],
    count: usize,
}
impl Plan {
    fn schedule(&mut self, mut needs: [u16; CAP], n: usize) {
        // Transitive closure over at most ten occupied positions. Mutual
        // reachability identifies exactly the stages that share feedback.
        for k in 0..n {
            for i in 0..n {
                if needs[i] & (1 << k) != 0 {
                    needs[i] |= needs[k];
                }
            }
        }
        self.count = 0;
        let mut pending = (1u16 << n) - 1;
        while pending != 0 {
            // A node with the fewest outstanding prerequisites belongs to
            // a source component (each mask includes the node itself).
            let mut best = pending;
            for i in 0..n {
                let deps = needs[i] & pending;
                if pending & (1 << i) != 0 && deps.count_ones() < best.count_ones() {
                    best = deps;
                }
            }
            self.groups[self.count] = best;
            self.count += 1;
            pending &= !best;
        }
    }
}
pub(super) struct Scratch {
    plan: Plan,
    history: Vec<History>,
    cc: [Vec<(usize, u32, f32)>; BLOCK],
}
impl Default for Scratch {
    fn default() -> Self {
        Self {
            plan: Plan::default(),
            history: vec![[[0.; SOURCE_COUNT]; MODULES]; BLOCK],
            cc: std::array::from_fn(|_| Vec::with_capacity(2 * crate::audiopint::MAX_TRACKS)),
        }
    }
}
impl RackAudio {
    pub(super) fn prepare_render(&mut self) {
        let plan = &mut self.scratch.plan;
        plan.count = 0;
        if !self
            .chains
            .iter()
            .any(|c| c.enabled[FIRST..].contains(&true))
        {
            return;
        }
        let mut index = [CAP; MODULES];
        let mut needs = [0u16; CAP];
        let mut n = 0;
        for (side, c) in self.chains.iter().enumerate() {
            let mut preceding = 0;
            for &slot in &c.order[..VISIBLE_SLOTS] {
                if !c.enabled[slot] {
                    continue;
                }
                let global = side * SLOT_COUNT + slot;
                plan.nodes[n] = global;
                index[global] = n;
                needs[n] = preceding | (1 << n);
                preceding = 1 << n;
                n += 1;
            }
        }
        for (src, dst) in self.links.edges() {
            if index[src] < CAP && index[dst] < CAP {
                needs[index[dst]] |= 1 << index[src];
            }
        }
        plan.schedule(needs, n);
    }

    pub fn render(&mut self, frames: &mut [[f32; 2]], bypass: bool) {
        if self.scratch.plan.count == 0 {
            for f in frames {
                *f = self.frame(*f, bypass);
            }
        } else {
            for span in frames.chunks_mut(BLOCK) {
                self.render_span(span, bypass);
            }
        }
    }

    fn render_span(&mut self, frames: &mut [[f32; 2]], bypass: bool) {
        let n = frames.len();
        let mut audio = [[[0.; 2]; BLOCK]; 2];
        for side in &mut audio {
            side[..n].copy_from_slice(frames);
        }
        let Scratch { plan, history, cc } = &mut self.scratch;
        let chains = &mut self.chains;
        for (i, controls) in cc[..n].iter_mut().enumerate() {
            controls.clear();
            for p in &mut self.pints {
                p.tick(|target, e| {
                    if target < MODULES && target % SLOT_COUNT != 14 {
                        chains[target / SLOT_COUNT].target_event(target % SLOT_COUNT, e, i as u64);
                    }
                });
                p.visit_cc(|slot, key, value| controls.push((slot, key, value)));
            }
        }
        for &mask in &plan.groups[..plan.count] {
            let first = plan.nodes[mask.trailing_zeros() as usize];
            let batch = mask.is_power_of_two() && first % SLOT_COUNT >= FIRST;
            for t in 0..n {
                let mut remaining = mask;
                while remaining != 0 {
                    let global = plan.nodes[remaining.trailing_zeros() as usize];
                    remaining &= remaining - 1;
                    let side = global / SLOT_COUNT;
                    let slot = global % SLOT_COUNT;
                    let chain = &mut chains[side];
                    let mut offsets = self
                        .links
                        .for_slot(global, t.checked_sub(1).map(|j| &history[j]));
                    for &(dest, key, value) in &cc[t] {
                        if dest == global {
                            offsets.add(key, value);
                        }
                    }
                    if is_midi(slot) {
                        while let Some(event) =
                            chain.upstream_midi[slot].take_due(chain.clock + t as u64)
                        {
                            chain.deliver(slot, event);
                        }
                    }
                    let x = audio[side][t];
                    if batch {
                        chain.guests[slot - FIRST].push(x, &offsets);
                    } else {
                        let (y, s) = chain.stage(slot, x, &offsets);
                        audio[side][t] = y;
                        history[t][global] = s.map(mirror_rack_modulation::finite);
                    }
                }
            }
            if batch {
                let side = first / SLOT_COUNT;
                let guest = &mut chains[side].guests[first % SLOT_COUNT - FIRST];
                guest.render();
                for t in 0..n {
                    let (y, s) = guest.result(t);
                    audio[side][t] = y;
                    history[t][first] = s.map(mirror_rack_modulation::finite);
                }
            }
        }
        // Only enabled stages write history. Never carry stale signals from
        // a removed source into the next span.
        let mut last = [[0.; SOURCE_COUNT]; MODULES];
        for (side, c) in chains.iter_mut().enumerate() {
            c.clock += n as u64;
            for &slot in &c.order[..VISIBLE_SLOTS] {
                if c.enabled[slot] {
                    let global = side * SLOT_COUNT + slot;
                    last[global] = history[n - 1][global];
                }
            }
        }
        self.links.publish(last);
        for (t, f) in frames.iter_mut().enumerate() {
            *f = self.mix_frame(*f, [audio[0][t], audio[1][t]], bypass);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_mutually_dependent_stages_require_sample_processing() {
        // A0 -> A1 -> A2, B0 -> B1. A1 and B0 modulate each other.
        let mut plan = Plan::default();
        plan.schedule([1, 11, 6, 10, 24, 0, 0, 0, 0, 0], 5);
        assert_eq!(plan.count, 4);
        assert_eq!(&plan.groups[..4], &[1, 10, 4, 16]);
        // A one-way B0 -> A1 link runs in batches, B0 before A1.
        plan.schedule([1, 11, 6, 8, 24, 0, 0, 0, 0, 0], 5);
        assert_eq!(&plan.groups[..plan.count], &[1, 8, 2, 4, 16]);
    }
}
