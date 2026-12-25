//! The interlocking: who holds which piece of track, and the rules for taking more.
//!
//! Track is divided into units: every node, and every edge segment between signals. A
//! train holds the units it stands on plus those reserved ahead of it, and may only move
//! within them. Standing cuts are listed on the units they lie on.
//!
//! **Guarantees.**
//! 1. *No collisions.* A unit is held by at most one train; a train's head never passes
//!    its limit, which lies inside units it holds and short of any standing cut in them
//!    (unless it was sent to couple to that cut, when it stops `couple_gap` short); a
//!    unit is let go only once the tail has wholly left it. So no two trains, and no
//!    train and cut, ever share track. This holds for any network, signalled or not.
//! 2. *No reservation deadlock.* A train takes track ahead all at once or not at all,
//!    from where it stands to the next place it may wait, so it never holds half a route
//!    while waiting for the rest.
//! 3. *No junction blocking.* A train is only ever made to wait at a signal with room
//!    behind it for its whole length clear of the last switch; if a signal has no such
//!    room the reservation runs on to the next one. A held train therefore never fouls
//!    a junction other routes need, and a train too long for a passing loop runs
//!    through it rather than stopping half in it.
//! 4. *Unsignalled track is safe.* With no signal ahead, a reservation runs to the end
//!    of the route, so a whole unsignalled section behaves as one block per train.
//!
//! **Signals.** A path signal clears when the train's own route through the next
//! section can be reserved, so trains on routes that do not share a unit pass a
//! junction together. A block signal is stricter: it also wants the whole block beyond
//! (every unit reachable without passing another signal) empty.
//!
//! **Not guaranteed.** Gridlock from demand can still happen: two trains each sent to
//! where the other stands on single track, or more trains heading into a stretch than
//! it has places to wait (every loop track taken by trains bound the same way). A held
//! train waits, retries when the track it wants is let go, and after
//! `Rules::replan_after` looks for a route round what blocks it; `Event::Held` reports
//! who it is waiting for, which is enough for the game to show and for a later
//! dispatcher to resolve.
use crate::extent::Extent;
use crate::network::{DirEdge, EPS, Network, SignalId, SignalKind, UnitId, UnitKind};
use crate::railway::{Aspect, CutId, Destination, Held, Holder, LegEnd, Railway, TrainStatus};
use crate::route::Step;
use logistically_core::TrainId;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct UnitState {
    pub train: Option<TrainId>,
    pub cuts: Vec<CutId>,
    /// Trains to wake when this unit is let go.
    pub waiters: Vec<TrainId>,
    /// The waiter held longest when the unit was last let go, and when: at that moment
    /// it has first claim, so that trains looked at in a fixed order do not always beat
    /// it to track it has waited for.
    pub promised: Option<(TrainId, f64)>,
}

/// Blocks: groups of units not separated by any signal.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Blocks {
    revision: u64,
    built: bool,
    of_unit: Vec<u32>,
    members: Vec<Vec<UnitId>>,
}

/// Where a reservation walk stands; advanced as it goes and kept only on success.
pub(crate) struct Cursor<'a> {
    pub j: &'a mut usize,
    pub pos: &'a mut f64,
    pub odo: &'a mut f64,
    pub switch: &'a mut f64,
}

/// Why a reservation was refused.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Refusal {
    pub signal: Option<SignalId>,
    pub by: Holder,
    /// When the blocking train's tail is expected to clear, if known.
    pub retry: Option<f64>,
}

impl Railway {
    pub(crate) fn ensure_units(&mut self) {
        let n = self.net.unit_count();
        if self.units.len() < n {
            self.units.resize_with(n, UnitState::default);
        }
    }

    pub(crate) fn ensure_blocks(&mut self) {
        if self.blocks.built && self.blocks.revision == self.net.revision {
            return;
        }
        let n = self.net.unit_count();
        let mut parent: Vec<u32> = (0..n as u32).collect();
        fn find(p: &mut [u32], mut x: u32) -> u32 {
            while p[x as usize] != x {
                p[x as usize] = p[p[x as usize] as usize];
                x = p[x as usize];
            }
            x
        }
        for (_, node) in self.net.nodes() {
            for side in [crate::Side::A, crate::Side::B] {
                for &(e, end) in node.side(side) {
                    let edge = self.net.edge(e).expect("nodes list live edges");
                    let seg = match end {
                        crate::End::Start => edge.segs[0],
                        crate::End::End => *edge.segs.last().expect("an edge has a segment"),
                    };
                    let (a, b) = (find(&mut parent, node.unit.0), find(&mut parent, seg.0));
                    parent[a as usize] = b;
                }
            }
        }
        let mut of_unit = vec![u32::MAX; n];
        let mut members: Vec<Vec<UnitId>> = Vec::new();
        let mut root_block = vec![u32::MAX; n];
        for u in 0..n {
            if self.net.units[u] == UnitKind::Retired {
                continue;
            }
            let r = find(&mut parent, u as u32) as usize;
            if root_block[r] == u32::MAX {
                root_block[r] = members.len() as u32;
                members.push(Vec::new());
            }
            of_unit[u] = root_block[r];
            members[root_block[r] as usize].push(UnitId(u as u32));
        }
        self.blocks = Blocks { revision: self.net.revision, built: true, of_unit, members };
    }

    /// The first holder other than `me` found anywhere in the block containing `unit`.
    pub(crate) fn block_holder(&mut self, unit: UnitId, me: TrainId, target: Option<CutId>) -> Option<Holder> {
        self.ensure_blocks();
        let b = self.blocks.of_unit[unit.index()];
        if b == u32::MAX {
            return None;
        }
        for u in &self.blocks.members[b as usize] {
            let s = &self.units[u.index()];
            if let Some(t) = s.train
                && t != me
            {
                return Some(Holder::Train(t));
            }
            if let Some(&c) = s.cuts.iter().find(|&&c| Some(c) != target) {
                return Some(Holder::Cut(c));
            }
        }
        None
    }

    pub(crate) fn wake_waiters(&mut self, unit: UnitId) {
        let waiters = std::mem::take(&mut self.units[unit.index()].waiters);
        let now = self.now;
        let mut first: Option<(TrainId, f64)> = None;
        for t in waiters {
            if let Some(Some(train)) = self.trains.get(t.index()) {
                if train.status == TrainStatus::Held && first.is_none_or(|(_, since)| train.held_since < since) {
                    first = Some((t, train.held_since));
                }
                self.schedule(t, now);
            }
        }
        self.units[unit.index()].promised = first.map(|(t, _)| (t, now));
    }

    /// Refuses a free unit to `me` while another has first claim on it.
    fn first_claim(&mut self, unit: UnitId, me: TrainId) -> Result<(), Refusal> {
        if self.units[unit.index()].train == Some(me) {
            return Ok(());
        }
        let Some(w) = self.promised_to_other(unit, me) else { return Ok(()) };
        self.wait_on(unit, me);
        Err(Refusal { signal: None, by: Holder::Train(w), retry: Some(self.now + 1.0) })
    }

    /// Whether another train has first claim on a free unit, having waited longer for it
    /// when it was let go at this very moment.
    fn promised_to_other(&self, unit: UnitId, me: TrainId) -> Option<TrainId> {
        let (w, at) = self.units[unit.index()].promised?;
        if w == me || at < self.now - EPS {
            return None;
        }
        let theirs = self.trains.get(w.index())?.as_ref()?;
        if theirs.status != TrainStatus::Held {
            return None;
        }
        let mine = self.trains[me.index()].as_ref()?;
        let waited_longer = mine.status != TrainStatus::Held || theirs.held_since < mine.held_since;
        waited_longer.then_some(w)
    }

    fn let_go(&mut self, id: TrainId, unit: UnitId) {
        let s = &mut self.units[unit.index()];
        if s.train == Some(id) {
            s.train = None;
            self.wake_waiters(unit);
        }
    }

    /// Lets go of every unit the train holds.
    pub(crate) fn release_all(&mut self, id: TrainId) {
        let held = std::mem::take(&mut self.trains[id.index()].as_mut().expect("live").held);
        for h in held {
            self.let_go(id, h.unit);
        }
    }

    /// Lets go of units wholly behind the tail.
    pub(crate) fn release_behind(&mut self, id: TrainId) {
        let train = self.trains[id.index()].as_ref().expect("live");
        let tail = train.odo - train.consist.length;
        self.release_to(id, tail);
    }

    /// Lets go of units wholly behind odometer reading `tail`.
    fn release_to(&mut self, id: TrainId, tail: f64) {
        loop {
            let train = self.trains[id.index()].as_mut().expect("live");
            match train.held.front() {
                Some(h) if h.end <= tail + EPS && train.held.len() > 1 => {
                    let unit = h.unit;
                    train.held.pop_front();
                    // A unit can appear twice when a route loops back on itself.
                    if !train.held.iter().any(|x| x.unit == unit) {
                        self.let_go(id, unit);
                    }
                }
                _ => break,
            }
        }
    }

    /// Lets go of units wholly ahead of the head, ending the reservation at the head.
    pub(crate) fn release_ahead(&mut self, id: TrainId) {
        let odo = self.trains[id.index()].as_ref().expect("live").odo;
        self.release_beyond(id, odo);
    }

    /// Lets go of units wholly beyond odometer reading `mark`, ending the reservation
    /// there.
    pub(crate) fn release_beyond(&mut self, id: TrainId, mark: f64) {
        loop {
            let train = self.trains[id.index()].as_mut().expect("live");
            match train.held.back() {
                Some(h) if h.start >= mark - EPS && train.held.len() > 1 => {
                    let unit = h.unit;
                    train.held.pop_back();
                    if !train.held.iter().any(|x| x.unit == unit) {
                        self.let_go(id, unit);
                    }
                }
                _ => break,
            }
        }
        let train = self.trains[id.index()].as_mut().expect("live");
        train.limit = mark;
        train.walk_done = None;
    }

    /// Puts a train on `extent` with its head at odometer `head_odo`, taking the units it
    /// stands on. Fails, changing nothing, if another train holds any of them.
    pub(crate) fn place(&mut self, id: TrainId, extent: &Extent, head_odo: f64) -> Result<(), Holder> {
        self.ensure_units();
        let starts = entries(&self.net, extent, head_odo);
        let mut held = std::collections::VecDeque::new();
        let mut buf = Vec::new();
        for (i, p) in extent.pieces.iter().enumerate() {
            if i > 0 {
                let (node, _) = self.net.next(extent.pieces[i - 1].de);
                if let Some(node) = node {
                    let unit = self.net.node(node).expect("live node").unit;
                    held.push_back(Held { unit, start: starts[i], end: starts[i] });
                }
            }
            let e = self.net.edge(p.de.edge).expect("live edge");
            let a = e.offset(p.de.dir, p.from);
            let b = e.offset(p.de.dir, p.to);
            buf.clear();
            e.segments_in(a.min(b), a.max(b), &mut buf);
            let mut segs: Vec<Held> = buf
                .iter()
                .map(|&(u, lo, hi)| {
                    let (x, y) = (e.offset(p.de.dir, lo), e.offset(p.de.dir, hi));
                    Held { unit: u, start: starts[i] + x.min(y), end: starts[i] + x.max(y) }
                })
                .collect();
            segs.sort_by(|a, b| a.start.total_cmp(&b.start));
            held.extend(segs);
        }
        for h in &held {
            if let Some(t) = self.units[h.unit.index()].train
                && t != id
            {
                return Err(Holder::Train(t));
            }
        }
        for h in &held {
            self.units[h.unit.index()].train = Some(id);
        }
        let trail = trail_on(&self.net, extent, head_odo);
        let now = self.now;
        let train = self.trains[id.index()].as_mut().expect("live");
        train.held = held;
        train.trail = trail;
        train.odo = head_odo;
        train.v = 0.0;
        train.a = 0.0;
        train.t0 = now;
        train.t1 = now;
        train.limit = head_odo;
        train.walk_done = None;
        train.route.clear();
        train.route_idx = 0;
        Ok(())
    }

    /// Odometer reading of the last switch under the train, or of its tail if none: a
    /// stop is clear of junctions if the tail is ahead of this.
    pub(crate) fn last_switch_under(&self, id: TrainId) -> f64 {
        let train = self.trains[id.index()].as_ref().expect("live");
        for (i, &(_, s)) in train.trail.iter().enumerate() {
            // The node at the start of each edge except the tail's lies under the train.
            if i + 1 == train.trail.len() {
                break;
            }
            let (prev, _) = train.trail[i + 1];
            if let (Some(node), _) = self.net.next(prev)
                && let Some(n) = self.net.node(node)
                && (n.is_switch(crate::Side::A) || n.is_switch(crate::Side::B))
            {
                return s;
            }
        }
        train.odo - train.consist.length
    }

    /// Takes the next stretch of the train's route, up to the next place it could safely
    /// stand: a signal with room behind it for the whole train clear of any junction, a
    /// reversal, or the destination. All or nothing.
    pub(crate) fn try_extend(&mut self, id: TrainId) -> Result<(), Refusal> {
        self.ensure_units();
        let train = self.trains[id.index()].as_ref().expect("live");
        if train.walk_done.is_some() {
            return Ok(());
        }
        let length = train.consist.length;
        let target = match train.destination {
            Some(Destination::Couple(c)) => Some(c),
            _ => None,
        };
        let gap = self.rules.couple_gap;
        let (mut j, mut pos, mut odo) = train.walk;
        let mut switch = train.walk_switch;
        let route = std::mem::take(&mut self.trains[id.index()].as_mut().expect("live").route);
        let cursor = Cursor { j: &mut j, pos: &mut pos, odo: &mut odo, switch: &mut switch };
        let result = self.walk(id, &route, cursor, length, target, gap);
        let train = self.trains[id.index()].as_mut().expect("live");
        train.route = route;
        let (new, limit, done) = result?;
        if done.is_none() {
            // It would stand at a signal: not if that would leave it waiting for trains
            // that are waiting for it.
            self.safe_to_stand(id, &new, limit, (j, pos, odo), switch)?;
        }
        for h in &new {
            self.units[h.unit.index()].train = Some(id);
        }
        let train = self.trains[id.index()].as_mut().expect("live");
        train.held.extend(new);
        train.limit = limit;
        train.walk = (j, pos, odo);
        train.walk_switch = switch;
        train.walk_done = done;
        Ok(())
    }

    fn walk(
        &mut self,
        id: TrainId,
        route: &[Step],
        cursor: Cursor<'_>,
        length: f64,
        target: Option<CutId>,
        gap: f64,
    ) -> Result<(Vec<Held>, f64, Option<LegEnd>), Refusal> {
        let Cursor { j, pos, odo, switch } = cursor;
        let me = Holder::Train(id);
        let stop = self.trains[id.index()].as_ref().expect("live").route_stop;
        let Some(Step::Edge(first)) = route.get(*j).copied() else {
            return Err(Refusal { signal: None, by: me, retry: None });
        };
        // The signal the train stands at, if any: a block signal also wants the whole
        // block beyond it empty.
        let mut gate = self.net.facing_signal_at(first, *pos);
        let mut new: Vec<Held> = Vec::new();
        let mut first_unit = true;
        loop {
            let Some(Step::Edge(de)) = route.get(*j).copied() else {
                return Err(Refusal { signal: gate, by: me, retry: None });
            };
            let edge = self.net.edge(de.edge).ok_or(Refusal { signal: gate, by: me, retry: None })?;
            let len = edge.length();
            let ahead = edge.segment_ahead(de.dir, *pos);
            let final_step = *j + 1 == route.len();
            let next_reverse = matches!(route.get(*j + 1), Some(Step::Reverse));
            if *pos < len - EPS {
                let (unit, seg_end) = ahead;
                if let Some(sig) = gate.take()
                    && self.net.signal(sig).is_some_and(|s| s.kind == SignalKind::Block)
                    && let Some(by) = self.block_holder(unit, id, target)
                {
                    self.add_waiter_for(by, unit, id);
                    return Err(Refusal { signal: Some(sig), by, retry: None });
                }
                let holder = self.held_by_other(unit, id);
                if let Err(r) = holder {
                    return Err(Refusal { signal: gate, ..r });
                }
                let holder = self.units[unit.index()].train;
                let cuts = self.units[unit.index()].cuts.clone();
                match holder {
                    Some(_) if !first_unit && !new.iter().any(|h| h.unit == unit) => {
                        // Our own tail is still on track the route comes back to.
                        self.wait_on(unit, id);
                        return Err(Refusal { signal: gate, by: me, retry: None });
                    }
                    _ => {}
                }
                // Standing cuts ahead in this segment are buffer stops.
                let mut obstacle: Option<(f64, CutId)> = None;
                for &c in &cuts {
                    let ext = &self.cuts[c.index()].as_ref().expect("live cut").extent;
                    if let Some(p) = ext.first_point_on(&self.net, de, *pos, seg_end)
                        && obstacle.is_none_or(|(q, _)| p < q)
                    {
                        obstacle = Some((p, c));
                    }
                }
                // Even a unit the train already holds (the one its head stands in, when a
                // new reservation starts) gets an entry for this stretch of it, so the
                // train keeps it until its tail has run right through. Without one, the
                // old entry, which ends where the head stood, lets the unit go while the
                // train is still on it.
                let entry = Held { unit, start: *odo, end: *odo + (seg_end - *pos) };
                if let Some((p, c)) = obstacle {
                    if Some(c) != target {
                        self.wait_on(unit, id);
                        return Err(Refusal { signal: gate, by: Holder::Cut(c), retry: None });
                    }
                    new.push(entry);
                    let limit = (*odo + (p - *pos) - gap).max(*odo);
                    return Ok((new, limit, Some(LegEnd::Couple(c))));
                }
                new.push(entry);
                first_unit = false;
                if final_step && stop <= seg_end + EPS {
                    let limit = *odo + (stop - *pos).max(0.0);
                    return Ok((new, limit, Some(LegEnd::Arrive)));
                }
                *odo += seg_end - *pos;
                *pos = seg_end;
                if *pos < len - EPS {
                    // An interior boundary: a signal stands here, though perhaps
                    // facing the other way.
                    if let Some(sig) = self.net.facing_signal_at(de, *pos) {
                        if *odo - *switch >= length - EPS {
                            return Ok((new, *odo, None));
                        }
                        gate = Some(sig);
                    }
                    continue;
                }
            }
            // At the far end of the edge.
            if next_reverse {
                return Ok((new, *odo, Some(LegEnd::Reverse)));
            }
            if final_step {
                return Ok((new, *odo, Some(LegEnd::Arrive)));
            }
            // No further than this while the line ahead is closed. The train that would
            // run on it is named as its own obstacle; it is woken when the line opens.
            if matches!(route.get(*j + 1), Some(Step::Edge(n)) if self.net.fast(n.edge).closed) {
                return Err(Refusal { signal: gate, by: me, retry: None });
            }
            let (node, _) = self.net.next(de);
            let node = node.ok_or(Refusal { signal: gate, by: me, retry: None })?;
            let unit = self.net.node(node).expect("live node").unit;
            if let Err(r) = self.held_by_other(unit, id) {
                return Err(Refusal { signal: gate, ..r });
            }
            let holder = self.units[unit.index()].train;
            let first_cut = self.units[unit.index()].cuts.first().copied();
            // A node we already hold lies behind us: the route loops back onto track
            // our own tail is still on, so wait for it to clear.
            if let Some(t) = holder {
                self.wait_on(unit, id);
                return Err(Refusal { signal: gate, by: Holder::Train(t), retry: None });
            }
            if let Some(c) = first_cut {
                if Some(c) == target {
                    return Ok((new, (*odo - gap).max(*odo - *pos), Some(LegEnd::Couple(c))));
                }
                self.wait_on(unit, id);
                return Err(Refusal { signal: gate, by: Holder::Cut(c), retry: None });
            }
            new.push(Held { unit, start: *odo, end: *odo });
            first_unit = false;
            let n = self.net.node(node).expect("live node");
            if n.is_switch(crate::Side::A) || n.is_switch(crate::Side::B) {
                *switch = *odo;
            }
            *j += 1;
            *pos = 0.0;
        }
    }

    /// Registers a train to be woken when the holder blocking a block lets go. Holders
    /// let go unit by unit, so it waits on the first unit that holder has in the block.
    fn add_waiter_for(&mut self, by: Holder, near: UnitId, me: TrainId) {
        let b = self.blocks.of_unit[near.index()];
        let unit = self.blocks.members[b as usize]
            .iter()
            .copied()
            .find(|u| {
                let s = &self.units[u.index()];
                match by {
                    Holder::Train(t) => s.train == Some(t),
                    Holder::Cut(c) => s.cuts.contains(&c),
                }
            })
            .unwrap_or(near);
        self.wait_on(unit, me);
    }

    /// Registers `me` to be woken when `unit` is let go.
    fn wait_on(&mut self, unit: UnitId, me: TrainId) {
        let state = &mut self.units[unit.index()];
        if !state.waiters.contains(&me) {
            state.waiters.push(me);
        }
    }

    /// Checks whether another train holds `unit`. A moving train lets go of track only
    /// when it is next looked at, so first let go on its behalf of whatever its tail has
    /// already left; if the unit is still held, say when it should clear.
    fn held_by_other(&mut self, unit: UnitId, me: TrainId) -> Result<(), Refusal> {
        let Some(other) = self.units[unit.index()].train.filter(|&t| t != me) else {
            return self.first_claim(unit, me);
        };
        let train = self.trains[other.index()].as_ref().expect("holders are live");
        let (odo, _) = train.state_at(self.now);
        let length = train.consist.length;
        self.release_to(other, odo - length);
        if self.units[unit.index()].train != Some(other) {
            return self.first_claim(unit, me);
        }
        self.wait_on(unit, me);
        let train = self.trains[other.index()].as_ref().expect("live");
        let retry = train.held.iter().find(|h| h.unit == unit).and_then(|h| {
            if train.t1.is_infinite() {
                return None;
            }
            let needed = h.end + length - train.odo;
            let dt = crate::physics::time_to_cover(needed, train.v, train.a);
            Some((train.t0 + dt).min(train.t1))
        });
        Err(Refusal { signal: None, by: Holder::Train(other), retry })
    }

    /// What a signal shows: clear when a train's reservation runs through it, or (for a
    /// block signal with no train approaching) when the block beyond is empty. Until the
    /// railway next runs after the track changes, a block signal shows clear only for a
    /// train reserved through it.
    pub fn aspect(&self, signal: SignalId) -> Option<Aspect> {
        let s = self.net.signal(signal)?;
        let edge = self.net.edge(s.edge)?;
        let de = DirEdge::new(s.edge, s.facing);
        let pos = edge.offset(s.facing, s.offset);
        let (beyond, _) = edge.segment_ahead(de.dir, pos);
        let (behind, _) = edge.segment_ahead(de.dir.reverse(), edge.length() - pos);
        let train = |u: UnitId| self.units.get(u.index()).and_then(|s| s.train);
        let tb = train(beyond);
        if tb.is_some() && tb == train(behind) {
            return Some(Aspect::Clear);
        }
        if s.kind == SignalKind::Block && tb.is_none() && self.block_is_empty(beyond) {
            return Some(Aspect::Clear);
        }
        Some(Aspect::Danger)
    }

    /// Every unit of the block containing `unit`; nothing if the blocks have not been
    /// worked out since the track last changed (`ensure_blocks`).
    pub(crate) fn block_members(&self, unit: UnitId) -> &[UnitId] {
        if !self.blocks.built || self.blocks.revision != self.net.revision {
            return &[];
        }
        match self.blocks.of_unit.get(unit.index()) {
            Some(&b) if b != u32::MAX => &self.blocks.members[b as usize],
            _ => &[],
        }
    }

    /// Whether nothing holds or stands on any unit of the block containing `unit`.
    fn block_is_empty(&self, unit: UnitId) -> bool {
        let empty = |u: UnitId| self.units.get(u.index()).is_none_or(|s| s.train.is_none() && s.cuts.is_empty());
        if self.blocks.built && self.blocks.revision == self.net.revision {
            let b = self.blocks.of_unit.get(unit.index()).copied().unwrap_or(u32::MAX);
            return b != u32::MAX && self.blocks.members[b as usize].iter().all(|u| empty(*u));
        }
        // The table is out of date: search the block from this unit instead. Segments of
        // an edge are parted by signals, so a block only runs on past an edge's end
        // segments, through the nodes there.
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![unit];
        while let Some(u) = stack.pop() {
            if !seen.insert(u) {
                continue;
            }
            if !empty(u) {
                return false;
            }
            match self.net.units.get(u.index()) {
                Some(UnitKind::Node(n)) => {
                    let Some(node) = self.net.node(*n) else { continue };
                    for side in [crate::Side::A, crate::Side::B] {
                        for &(e, end) in node.side(side) {
                            let Some(edge) = self.net.edge(e) else { continue };
                            stack.push(match end {
                                crate::End::Start => edge.segs[0],
                                crate::End::End => *edge.segs.last().expect("an edge has a segment"),
                            });
                        }
                    }
                }
                Some(UnitKind::Segment(e)) => {
                    let Some(edge) = self.net.edge(*e) else { continue };
                    if edge.segs.first() == Some(&u) {
                        stack.push(self.net.node(edge.spec.from.0).expect("live node").unit);
                    }
                    if edge.segs.last() == Some(&u) {
                        stack.push(self.net.node(edge.spec.to.0).expect("live node").unit);
                    }
                }
                _ => {}
            }
        }
        true
    }

    /// The train holding the track at a point, if any: standing on it, or with it
    /// reserved ahead.
    pub fn holder_at(&self, pos: crate::TrackPos) -> Option<TrainId> {
        let e = self.net.edge(pos.edge)?;
        let mut buf = Vec::new();
        e.segments_in(pos.offset, pos.offset, &mut buf);
        buf.iter().find_map(|(u, ..)| self.units.get(u.index()).and_then(|s| s.train))
    }

    /// Who holds the units a piece of track stands on, for the game to show.
    pub fn holders_of(&mut self, edge: crate::EdgeId) -> Vec<Holder> {
        self.ensure_units();
        let Some(e) = self.net.edge(edge) else { return Vec::new() };
        let mut out = Vec::new();
        for u in &e.segs {
            let s = &self.units[u.index()];
            out.extend(s.train.map(Holder::Train));
            out.extend(s.cuts.iter().map(|&c| Holder::Cut(c)));
        }
        out.dedup();
        out
    }
}

/// The odometer reading at which the head entered the edge of each piece of `extent`, for a
/// train standing on it with its head at `head_odo`.
fn entries(net: &Network, extent: &Extent, head_odo: f64) -> Vec<f64> {
    let mut starts = Vec::with_capacity(extent.pieces.len());
    let mut s = head_odo - extent.pieces.last().map_or(0.0, |p| p.to);
    for (i, p) in extent.pieces.iter().enumerate().rev() {
        if i + 1 < extent.pieces.len() {
            s -= net.length(p.de);
        }
        starts.push(s);
    }
    starts.reverse();
    starts
}

/// The edges under a train standing on `extent`, head first, each with the odometer reading
/// at which its head entered it.
pub(crate) fn trail_on(net: &Network, extent: &Extent, head_odo: f64) -> VecDeque<(DirEdge, f64)> {
    extent.pieces.iter().zip(entries(net, extent, head_odo)).rev().map(|(p, s)| (p.de, s)).collect()
}
