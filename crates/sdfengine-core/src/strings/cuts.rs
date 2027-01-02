//! What weapons do to threads, and how they snap. A clean cut turns one section into two with loose ends. Anything wider
//! takes away the whole stretch that it covers.

use super::{ABYSS, Holder, Node, Section, Strings};
use crate::{
    physics::{Body, World},
    piece::Bounds,
};
use glam::Vec3;

/// Ends of sections that are shorter than this vanish, in metres, and so do loose bits up to the other length.
const STUB: f32 = 0.04;
const CRUMB: f32 = 0.12;
/// At most so many sections snap in one step, so that a net tears thread by thread.
const SNAPS_AT_ONCE: usize = 4;
/// How close together the places along a thread are that are tested against a cut, in metres.
const STEP: f32 = 0.02;

impl Strings {
    /// Lets go of what isn't there any more. Returns whether there was anything.
    pub(super) fn let_go(&mut self, bodies: &[Body]) -> bool {
        let mut any = false;
        for node in &mut self.nodes {
            if let Some(hold) = node.held
                && let Holder::Body(id) = hold.by
                && !bodies.iter().any(|b| b.id == id)
            {
                node.held = None;
                any = true;
            }
        }
        any |= self.forget_bonds(bodies);
        if any {
            self.weigh();
            self.wake();
        }
        any
    }

    /// Snaps the sections that are stretched the furthest, if that is too far. Returns whether there were any.
    pub(super) fn snap(&mut self) -> bool {
        if self.asleep {
            return false;
        }
        let stretched = self.sections.iter().enumerate().filter_map(|(n, section)| {
            let [a, b] = self.places(section);
            let stretch = a.distance(b) / section.rest;
            // How far that is beyond what it can take.
            let beyond = stretch / self.silks[section.silk].tears_at;
            (beyond > 1.0).then_some((n, beyond))
        });
        let mut stretched: Vec<(usize, f32)> = stretched.collect();
        if stretched.is_empty() {
            return false;
        }
        stretched.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut snaps: Vec<usize> = Vec::new();
        for (n, _) in stretched {
            // Once one snaps, what was pulled by it may be fine.
            let ends = self.sections[n].ends;
            let near = |&other: &usize| {
                let other = self.sections[other].ends;
                other.iter().any(|end| ends.contains(end))
            };
            if !snaps.iter().any(near) {
                snaps.push(n);
            }
            if snaps.len() == SNAPS_AT_ONCE {
                break;
            }
        }
        let mut gaps: Vec<(usize, Vec<[f32; 2]>)> =
            snaps.into_iter().map(|n| (n, vec![[0.5, 0.5]])).collect();
        gaps.sort_by_key(|(n, _)| *n);
        self.part(gaps);
        true
    }

    /// Cuts everything where `cut` is negative, which is given a place and how thick the thread is there. All of that has
    /// to lie in `area`. Returns whether there was anything.
    pub fn cut(&mut self, area: Bounds, cut: impl Fn(Vec3, f32) -> f32) -> bool {
        let mut gaps: Vec<(usize, Vec<[f32; 2]>)> = Vec::new();
        for (n, section) in self.sections.iter().enumerate() {
            let [a, b] = self.places(section);
            let margin = section.radius;
            if (a.min(b) - margin).cmpgt(area.1).any() || (a.max(b) + margin).cmplt(area.0).any() {
                continue;
            }
            let count = (a.distance(b) / STEP).ceil().clamp(1.0, 200.0) as u32;
            let mut found: Vec<[f32; 2]> = Vec::new();
            for k in 0..=count {
                let share = k as f32 / count as f32;
                if cut(a.lerp(b, share), 2.0 * section.radius) >= 0.0 {
                    continue;
                }
                let half = 0.5 / count as f32;
                let (from, to) = ((share - half).max(0.0), (share + half).min(1.0));
                match found.last_mut() {
                    Some(last) if last[1] >= from - 1e-4 => last[1] = to,
                    _ => found.push([from, to]),
                }
            }
            if !found.is_empty() {
                gaps.push((n, found));
            }
        }
        if gaps.is_empty() {
            return false;
        }
        self.part(gaps);
        true
    }

    /// Takes stretches out of sections, from one share of their length to another. Both lists are in order.
    fn part(&mut self, gaps: Vec<(usize, Vec<[f32; 2]>)>) {
        let mut gaps = gaps.into_iter().peekable();
        let old = std::mem::take(&mut self.sections);
        for (n, section) in old.into_iter().enumerate() {
            let Some((_, gaps)) = gaps.next_if(|(other, _)| *other == n) else {
                self.sections.push(section);
                continue;
            };
            let mut from = 0.0;
            for [start, end] in gaps.into_iter().chain([[1.0, 1.0]]) {
                if (start - from) * section.rest > STUB {
                    let left = [(from, section.ends[0]), (start, section.ends[1])];
                    let ends = left.map(|(share, end)| {
                        if share == 0.0 || share == 1.0 {
                            end
                        } else {
                            self.add_between(&section, share)
                        }
                    });
                    self.sections.push(Section {
                        ends,
                        rest: section.rest * (start - from),
                        used_to: section.used_to * (start - from),
                        // Its samples are elsewhere now. What still touches it sticks again at once.
                        stuck: Default::default(),
                        ..section
                    });
                }
                from = end;
            }
        }
        self.sweep();
        // First, as the sections have other numbers now, and what hangs on them has to look for its own again.
        self.version += 1;
        self.weigh();
        self.wake();
    }

    /// A new point on a section, which moves as that did there.
    fn add_between(&mut self, section: &Section, share: f32) -> u32 {
        let [a, b] = section.ends.map(|n| self.nodes[n as usize]);
        let at = a.at.lerp(b.at, share);
        self.nodes.push(Node {
            at,
            before: at,
            velocity: a.velocity.lerp(b.velocity, share),
            ..Default::default()
        });
        self.nodes.len() as u32 - 1
    }

    /// Takes away loose crumbs, what fell off the level, and points that no thread goes to.
    pub(super) fn sweep(&mut self) {
        let mut group: Vec<u32> = (0..self.nodes.len() as u32).collect();
        fn first(group: &mut [u32], mut n: u32) -> u32 {
            while group[n as usize] != n {
                group[n as usize] = group[group[n as usize] as usize];
                n = group[n as usize];
            }
            n
        }
        for section in &self.sections {
            let [a, b] = section.ends.map(|n| first(&mut group, n));
            group[a.max(b) as usize] = a.min(b);
        }
        let mut lengths = vec![0.0; self.nodes.len()];
        for section in &self.sections {
            lengths[first(&mut group, section.ends[0]) as usize] += section.rest;
        }
        for (n, node) in self.nodes.iter().enumerate() {
            if node.held.is_some() {
                lengths[first(&mut group, n as u32) as usize] = f32::INFINITY;
            }
        }
        let nodes = &self.nodes;
        self.sections.retain(|section| {
            let fell = section.ends.iter().any(|&n| nodes[n as usize].at.y < ABYSS);
            !fell && lengths[first(&mut group, section.ends[0]) as usize] > CRUMB
        });
        let mut numbers = vec![u32::MAX; self.nodes.len()];
        let mut kept = Vec::new();
        for n in self.sections.iter_mut().flat_map(|s| &mut s.ends) {
            let number = &mut numbers[*n as usize];
            if *number == u32::MAX {
                *number = kept.len() as u32;
                kept.push(self.nodes[*n as usize]);
            }
            *n = *number;
        }
        self.nodes = kept;
        self.reached.clear();
    }
}

impl World {
    /// Cuts the threads of all nets. See [`Strings::cut`].
    pub(crate) fn cut_strings(&mut self, area: Bounds, cut: impl Fn(Vec3, f32) -> f32) -> bool {
        let mut any = false;
        let mut nets = std::mem::take(&mut self.strings);
        for net in &mut nets {
            if net.cut(area, &cut) {
                self.wake_on(net);
                any = true;
            }
        }
        self.strings = nets;
        any
    }
}
