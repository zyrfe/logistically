//! The dispatcher: who waits where when trains want the same single track.
//!
//! The interlocking keeps trains apart and never lets one onto a stretch unless it has
//! somewhere to stand at the far end. What it cannot see is a train taking the last
//! place another train needs to get by: two trains bound one way filling both tracks of
//! a loop while a third waits beyond it to come the other way, for instance. Each step
//! is safe; together they wedge. The dispatcher works in two ways.
//!
//! **Prevention.** Before a train is given track up to a signal it would stand at, the
//! dispatcher looks one step further: the track it would need next (its next leg, up
//! to the next place it could stand). If any of that is held by other trains, it asks
//! of each whether that train could ever get on without the track this one would be
//! standing on, directly or through other trains that themselves wait for it, trying a
//! way round where there is one (the other track of a loop). If not, granting would
//! leave this train waiting for trains waiting for it, so it is refused and stays where
//! it is, which keeps the place it would have taken free for the others to pass. Trains
//! standing at their destinations count by the route their next order would take them,
//! and a leg that ends at a train's destination counts together with the leg it would
//! set off on from there, for the train asking and for trains standing at a call alike:
//! reaching the end of a terminal line frees nothing if the train cannot come back out.
//! A leg that stops at a signal with only plain track (no switch, no reversal) between
//! it and the destination runs on to the destination, since a train cannot be passed
//! there anyway. A leg that ends at, or sets off past, a block signal takes in the
//! whole block beyond, which the interlocking needs empty before it clears. Where a
//! train would only be in another's way for a moment, it is let go: only track standing
//! trains wait on counts against it.
//!
//! **Fair turns.** When track is let go, the train that has waited for it longest has
//! first claim at that moment (see `UnitState::promised`), so trains looked at in a
//! fixed order cannot keep beating one train to the same stretch.
//!
//! **Untangling.** A train held long enough (`Rules::gridlock_after`) follows the chain
//! of who holds it up. If the chain comes back to it, the trains in it are stuck. The
//! dispatcher then looks for one of them that can get out of the others' way: a place
//! it can reach over free track, off the routes and next legs of the rest, where it
//! fits (a loop track, a siding, the end of a line, a platform). The way there steers
//! round block signals whose block beyond is occupied, since the interlocking would
//! never clear them. The train with the quickest way there is sent there first;
//! `Event::GivingWay` says so. It then keeps to its refuge (`Train::yielding`) until
//! each train it gave way to has gone by: got somewhere, been given new orders, stopped
//! running, or no longer needs track the waiting train would take. Only then does it
//! carry on with its orders. A train is not sent to give way again to the same trains
//! until one of them has got somewhere (`Train::gave_way_to`, `Train::progress`), so
//! the same jam cannot make it set back over and over: one note per real event. If a
//! jam forms again with a train still on its way to a refuge, that train is first given
//! `gridlock_after` to get there, then called back to its orders; one already in its
//! refuge and caught in a jam after all goes back to its orders at once. If none of them can
//! get out of the way, the layout or the orders make it impossible, and
//! `Event::Gridlock` names the trains and the track, once, until one of them moves.
//!
//! **Guarantees.** Prevention never makes anything less safe: refusing track only ever
//! leaves a train standing where it is allowed to stand. It never refuses a train whose
//! next leg (and, at its destination, the way on from there) is clear. What it does not
//! guarantee: it looks one leg ahead (two at a destination) and only at trains that hold
//! track now, so a jam that forms from trains still on their way, or only shows later,
//! is left to untangling; it judges trains by their current route and next order, so it
//! cannot foresee orders changed later; it gives up after `BUDGET` trains and then
//! assumes the best; and untangling moves one train at a time and will not send the
//! same train for the same trains twice running, so a jam that needs several trains to
//! set back at once, or the same one again, is reported rather than solved. In seeded
//! runs, two to four trains shuttling over lines with a loop fewer than trains never
//! jammed; five trains on such lines jammed or left one train waiting in about one run
//! in ten.
use crate::extent::Extent;
use crate::interlock::Refusal;
use crate::network::{Dir, DirEdge, EPS, EdgeId, End, Side, SignalKind, TrackPos, UnitId, UnitKind};
use crate::railway::{Destination, Event, Held, Holder, LegEnd, Railway, TrainStatus};
use crate::route::{Start, Step};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use logistically_core::TrainId;

/// What a train needs next, as far as the dispatcher can tell.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) enum Need {
    /// The units of its next leg, from where it stands (or will) to the next place it
    /// could stand.
    Units(Arc<[UnitId]>),
    /// It has all it needs for now, or nothing can be said: taken to be able to go on.
    Nothing,
    /// It will not move of its own accord.
    Never,
}

/// A need worked out earlier, and what it was worked out from: while none of that
/// changes (the track, where a standing train stands, its route and orders), neither
/// does the need, and the route searches behind it need not be run again.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct CachedNeed {
    key: NeedKey,
    need: Need,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
struct NeedKey {
    revision: u64,
    status: TrainStatus,
    standing_at: u64,
    route: (usize, u64, usize),
    walk: (usize, u64, u64),
    plan: (bool, Option<LegEnd>, bool),
    orders: (usize, usize, bool),
}

/// A route found for a dispatcher question, with where along it the train starts.
struct Leg {
    route: Vec<Step>,
    stop: f64,
    j: usize,
    pos: f64,
    room: f64,
}

/// Whether a train could get on, once the asking train stood where it would stop.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Fate {
    Go,
    /// It could not; `by_t` if that is down to the asking train (it would get on were
    /// the asking train not standing there).
    Stuck { by_t: bool },
}

/// One question: would train `t`, standing where it would stop, leave itself or others
/// unable to get on?
struct Ask {
    t: TrainId,
    /// Units `t` would hold, standing where it would stop.
    after: Vec<UnitId>,
    memo: Vec<(TrainId, Fate)>,
    path: Vec<TrainId>,
    /// Trains still to be looked at before giving up and assuming the best.
    budget: usize,
}

/// Units a leg collects before the dispatcher stops looking, so a loop in a route can
/// never keep it going.
const MAX_LEG: usize = 4096;

/// Trains looked at in one question before assuming the rest can go on.
const BUDGET: usize = 24;

/// Block signals a refuge search steers round before giving up.
const MAX_SHUT: usize = 8;

impl Railway {
    /// The units a train of `length` would run over from step `j`, `pos` metres along
    /// it, with `room` metres of clear running behind it since the last switch, up to the
    /// next place it could stand: the rule the interlocking uses, taken without regard to
    /// who holds what.
    fn leg_units(&self, route: &[Step], stop: f64, j: usize, pos: f64, room: f64, length: f64) -> Vec<UnitId> {
        let mut out = Vec::new();
        self.visit_leg(route, stop, j, pos, room, length, |u| out.push(u));
        out
    }

    /// Calls `visit` with each unit of the leg `leg_units` describes, in order, without
    /// collecting them. Past a block signal (the one it stands at included) the leg also
    /// takes in the whole block beyond, which the interlocking wants empty.
    #[allow(clippy::too_many_arguments)]
    fn visit_leg(
        &self,
        route: &[Step],
        stop: f64,
        mut j: usize,
        mut pos: f64,
        mut room: f64,
        length: f64,
        mut visit: impl FnMut(UnitId),
    ) {
        let mut count = 0;
        if let Some(Step::Edge(de)) = route.get(j).copied() {
            count += self.visit_block_beyond(de, pos, &mut visit);
        }
        // Past the last switch before the end of the route: a signal from there on is no
        // place to wait, since nothing can get by a train standing at it.
        let mut through = false;
        while count < MAX_LEG {
            let Some(Step::Edge(de)) = route.get(j).copied() else { break };
            let Some(edge) = self.net.edge(de.edge) else { break };
            let len = edge.length();
            let last = j + 1 == route.len();
            while pos < len - EPS {
                let (unit, seg_end) = edge.segment_ahead(de.dir, pos);
                visit(unit);
                count += 1;
                if last && stop <= seg_end + EPS {
                    return;
                }
                room += seg_end - pos;
                pos = seg_end;
                if pos < len - EPS && self.net.facing_signal_at(de, pos).is_some() {
                    if !through && room >= length - EPS {
                        if !self.plain_to_end(route, j) {
                            return;
                        }
                        through = true;
                    }
                    count += self.visit_block_beyond(de, pos, &mut visit);
                }
            }
            if last || matches!(route.get(j + 1), Some(Step::Reverse)) {
                break;
            }
            let (Some(node), _) = self.net.next(de) else { break };
            let n = self.net.node(node).expect("live node");
            visit(n.unit);
            count += 1;
            if n.is_switch(Side::A) || n.is_switch(Side::B) {
                room = 0.0;
            }
            j += 1;
            pos = 0.0;
        }
    }

    /// Calls `visit` with each unit of the block beyond a block signal facing a train at
    /// `pos` along `de`, if one stands there; returns how many.
    fn visit_block_beyond(&self, de: DirEdge, pos: f64, visit: &mut impl FnMut(UnitId)) -> usize {
        let Some(sig) = self.net.facing_signal_at(de, pos) else { return 0 };
        if self.net.signal(sig).is_none_or(|s| s.kind != SignalKind::Block) {
            return 0;
        }
        let Some(edge) = self.net.edge(de.edge) else { return 0 };
        let members = self.block_members(edge.segment_ahead(de.dir, pos).0);
        members.iter().for_each(|&u| visit(u));
        members.len()
    }

    /// Whether the rest of `route` from step `j` on runs to its end without passing a
    /// switch or turning back.
    fn plain_to_end(&self, route: &[Step], j: usize) -> bool {
        for k in j..route.len().saturating_sub(1) {
            let (Step::Edge(de), Step::Edge(_)) = (route[k], route[k + 1]) else { return false };
            let (Some(node), _) = self.net.next(de) else { return false };
            let n = self.net.node(node).expect("live node");
            if n.is_switch(Side::A) || n.is_switch(Side::B) {
                return false;
            }
        }
        true
    }

    /// Whether a train may be given track up to a signal it would stand at: refused if
    /// standing there would leave it waiting on trains that can only get on through the
    /// track it would stand on. `new` and `limit` are the reservation it would get, and
    /// `cursor` and `switch` where its walk would then stand.
    pub(crate) fn safe_to_stand(
        &mut self,
        id: TrainId,
        new: &[Held],
        limit: f64,
        cursor: (usize, f64, f64),
        switch: f64,
    ) -> Result<(), Refusal> {
        self.ensure_blocks();
        let train = self.trains[id.index()].as_ref().expect("live");
        let length = train.consist.length;
        let (j, pos, odo) = cursor;
        // Most of the time nobody else holds any of it: find that out without collecting
        // the leg.
        let mut others: Vec<TrainId> = Vec::new();
        self.visit_leg(&train.route, train.route_stop, j, pos, odo - switch, length, |u| {
            if let Some(o) = self.units[u.index()].train
                && o != id
                && !others.contains(&o)
            {
                others.push(o);
            }
        });
        if others.is_empty() {
            return Ok(());
        }
        let leg = self.leg_units(&train.route, train.route_stop, j, pos, odo - switch, length);
        let tail = limit - length;
        let train = self.trains[id.index()].as_ref().expect("live");
        let after: Vec<UnitId> = train
            .held
            .iter()
            .chain(new)
            .filter(|h| {
                if h.end - h.start <= EPS {
                    h.start > tail + EPS && h.start < limit - EPS
                } else {
                    h.start < limit - EPS && h.end > tail + EPS
                }
            })
            .map(|h| h.unit)
            .collect();
        let mut ask = Ask { t: id, after, memo: Vec::new(), path: vec![id], budget: BUDGET };
        let fate = self.fate_of_units(&mut ask, id, &leg);
        let Fate::Stuck { by_t: true, .. } = fate else {
            return Ok(());
        };
        // Perhaps it could go another way from there, round the trains that wait for it.
        let route = self.trains[id.index()].as_ref().expect("live").route.clone();
        if let Some(Step::Edge(de)) = route.get(j).copied() {
            let stuck = self.stuck_among(&mut ask, id, &leg);
            let forbid = self.edges_in_the_way(&ask, &leg, &stuck);
            let dest = self.trains[id.index()].as_ref().expect("live").destination;
            if let Some(dest) = dest
                && let Some(alt) = self.route_from(id, dest, &[Start { de, pos, cost: 0.0, reversed: false }], &forbid)
            {
                let leg = self.leg_units(&alt.route, alt.stop, alt.j, alt.pos, odo - switch, length);
                if !matches!(self.fate_of_units(&mut ask, id, &leg), Fate::Stuck { by_t: true, .. }) {
                    return Ok(());
                }
            }
        }
        let first = others[0];
        // Look again when the track it wants next is let go.
        for u in leg {
            if self.units[u.index()].train.is_some_and(|o| o != id) {
                let w = &mut self.units[u.index()].waiters;
                if !w.contains(&id) {
                    w.push(id);
                }
            }
        }
        Err(Refusal { signal: None, by: Holder::Train(first), retry: None })
    }

    /// Whether train `x` could get over `units`, judging every other train holding any of
    /// them.
    fn fate_of_units(&mut self, ask: &mut Ask, x: TrainId, units: &[UnitId]) -> Fate {
        let blockers = self.blockers(ask, x, units);
        let mut fate = Fate::Go;
        for b in blockers {
            match self.fate(ask, b) {
                Fate::Go => {}
                // Waiting on the asking train somewhere along the chain: say so, even
                // if something else stands in the way too, since that something may be
                // a train found waiting in a ring still being worked out.
                Fate::Stuck { by_t: true } => return Fate::Stuck { by_t: true },
                Fate::Stuck { by_t: false } => fate = Fate::Stuck { by_t: false },
            }
        }
        fate
    }

    /// The trains holding any of `units` that cannot get on.
    fn stuck_among(&mut self, ask: &mut Ask, x: TrainId, units: &[UnitId]) -> Vec<TrainId> {
        let blockers = self.blockers(ask, x, units);
        blockers.into_iter().filter(|&b| self.fate(ask, b) != Fate::Go).collect()
    }

    /// Trains other than `x` that would hold any of `units` once the asking train stood
    /// where it would stop. Track the asking train holds now but would leave counts as
    /// free.
    fn blockers(&self, ask: &Ask, x: TrainId, units: &[UnitId]) -> Vec<TrainId> {
        let mut out = Vec::new();
        for u in units {
            let holder = if ask.after.contains(u) {
                Some(ask.t)
            } else {
                self.units[u.index()].train.filter(|&h| h != ask.t)
            };
            if let Some(h) = holder
                && h != x
                && !out.contains(&h)
            {
                out.push(h);
            }
        }
        out
    }

    /// Whether train `x` could get on once the asking train stood where it would stop,
    /// and if not, whether that is down to the asking train.
    fn fate(&mut self, ask: &mut Ask, x: TrainId) -> Fate {
        if x == ask.t {
            return Fate::Stuck { by_t: true };
        }
        if let Some(&(_, known)) = ask.memo.iter().find(|(t, _)| *t == x) {
            return known;
        }
        if ask.path.contains(&x) {
            // Trains waiting for each other, the asking train not among them.
            return Fate::Stuck { by_t: false };
        }
        if ask.budget == 0 {
            return Fate::Go;
        }
        ask.budget -= 1;
        ask.path.push(x);
        let result = match self.need_of(x, &[]) {
            Need::Nothing => Fate::Go,
            Need::Never => Fate::Stuck { by_t: false },
            Need::Units(units) => match self.fate_of_units(ask, x, &units) {
                Fate::Go => Fate::Go,
                first => {
                    // Is there another way for it, clear of the trains in its way?
                    let stuck = self.stuck_among(ask, x, &units);
                    let forbid = self.edges_in_the_way(ask, &units, &stuck);
                    let other = match self.need_of(x, &forbid) {
                        Need::Units(alt) if alt != units => self.fate_of_units(ask, x, &alt),
                        Need::Nothing => Fate::Go,
                        _ => first,
                    };
                    match (first, other) {
                        (_, Fate::Go) => Fate::Go,
                        (Fate::Stuck { by_t: a }, Fate::Stuck { by_t: b }) => Fate::Stuck { by_t: a || b },
                        (Fate::Go, _) => Fate::Go,
                    }
                }
            },
        };
        ask.path.pop();
        ask.memo.push((x, result));
        result
    }

    /// The edges of those of `units` that one of `trains` holds (or the asking train
    /// would hold, standing where it would stop): the track to find a way round. Only
    /// these, not everything those trains hold: a train running on ahead over a stretch
    /// will be gone from it, and need not shut every other way.
    fn edges_in_the_way(&self, ask: &Ask, units: &[UnitId], trains: &[TrainId]) -> Vec<EdgeId> {
        let mut out = Vec::new();
        for u in units {
            let holder = if ask.after.contains(u) { Some(ask.t) } else { self.units[u.index()].train };
            if holder.is_some_and(|h| trains.contains(&h))
                && let Some(UnitKind::Segment(e)) = self.net.units.get(u.index())
                && !out.contains(e)
            {
                out.push(*e);
            }
        }
        out
    }

    /// What a train needs next. With `forbid`, the way it would take keeping off those
    /// edges, if it has a choice (a standing train may choose afresh); with no way
    /// round, it is taken to need nothing it could have.
    fn need_of(&mut self, x: TrainId, forbid: &[EdgeId]) -> Need {
        self.ensure_blocks();
        if !forbid.is_empty() {
            return self.work_out_need(x, forbid);
        }
        let Some(Some(train)) = self.trains.get(x.index()) else { return Need::Nothing };
        let standing = matches!(train.status, TrainStatus::Waiting | TrainStatus::WaitingForRelease);
        // A train with its way to its destination reserved needs what its next order
        // needs, however far along it has got.
        let arriving = train.walk_done == Some(LegEnd::Arrive);
        let key = NeedKey {
            revision: self.net.revision,
            status: train.status,
            standing_at: if standing { train.odo.to_bits() } else { 0 },
            route: (train.route.len(), train.route_stop.to_bits(), if arriving { 0 } else { train.route_idx }),
            walk: if arriving {
                (0, 0, 0)
            } else {
                (train.walk.0, train.walk.1.to_bits(), train.walk_switch.to_bits())
            },
            plan: (train.needs_plan, train.walk_done, train.detour.is_some()),
            orders: (train.orders.len(), train.order_idx, train.repeat),
        };
        if let Some(Some(cached)) = self.needs.get(x.index())
            && cached.key == key
        {
            return cached.need.clone();
        }
        let need = self.work_out_need(x, forbid);
        if self.needs.len() <= x.index() {
            self.needs.resize(x.index() + 1, None);
        }
        self.needs[x.index()] = Some(CachedNeed { key, need: need.clone() });
        need
    }

    fn work_out_need(&mut self, x: TrainId, forbid: &[EdgeId]) -> Need {
        let Some(Some(train)) = self.trains.get(x.index()) else { return Need::Nothing };
        let length = train.consist.length;
        match train.status {
            TrainStatus::Idle | TrainStatus::NoRoute | TrainStatus::Stalled => Need::Never,
            TrainStatus::Running | TrainStatus::Held => {
                if train.walk_done == Some(LegEnd::Arrive) && !train.route.is_empty() && !train.needs_plan {
                    // It has its way to its destination; what matters is where its next
                    // order takes it from there (back the way it came, from a terminal).
                    let Some(dest) = next_goto(train) else { return Need::Never };
                    let Some(starts) = self.arrival_starts(x) else { return Need::Nothing };
                    return match self.route_from(x, dest, &starts, forbid) {
                        Some(leg) => Need::Units(self.leg_units(&leg.route, leg.stop, leg.j, leg.pos, 0.0, length).into()),
                        None => Need::Never,
                    };
                }
                if train.walk_done.is_some() || train.needs_plan || train.route.is_empty() {
                    return Need::Nothing;
                }
                if forbid.is_empty() || train.status == TrainStatus::Running {
                    let (j, pos, odo) = train.walk;
                    let room = odo - train.walk_switch;
                    let leg = self.leg_units(&train.route, train.route_stop, j, pos, room, length);
                    return Need::Units(self.with_onward(x, leg, forbid).into());
                }
                let Some(dest) = train.destination else { return Need::Nothing };
                match self.standing_leg(x, dest, None, forbid) {
                    Some(units) => Need::Units(units.into()),
                    None => Need::Never,
                }
            }
            TrainStatus::Waiting | TrainStatus::WaitingForRelease => {
                let Some(dest) = next_goto(train) else { return Need::Never };
                let onward = if train.detour.is_some() { None } else { goto_after(train, 1) };
                match self.standing_leg(x, dest, onward, forbid) {
                    Some(units) => Need::Units(units.into()),
                    None => Need::Never,
                }
            }
        }
    }

    /// A leg that ends where the train is going, with the leg it would set off on from
    /// there added: a train that can reach its destination (the end of a terminal line,
    /// say) but never leave it again frees nothing, so getting there is not getting on.
    fn with_onward(&mut self, x: TrainId, mut units: Vec<UnitId>, forbid: &[EdgeId]) -> Vec<UnitId> {
        let train = self.trains[x.index()].as_ref().expect("live");
        let Some(&Step::Edge(last)) = train.route.last() else { return units };
        let Some(edge) = self.net.edge(last.edge) else { return units };
        let (end_unit, _) = edge.segment_ahead(last.dir, (train.route_stop - 1e-3).max(0.0));
        if units.last() != Some(&end_unit) {
            return units;
        }
        let length = train.consist.length;
        let Some(dest) = next_goto(train) else { return units };
        let Some(starts) = self.arrival_starts(x) else { return units };
        if let Some(leg) = self.route_from(x, dest, &starts, forbid) {
            units.extend(self.leg_units(&leg.route, leg.stop, leg.j, leg.pos, 0.0, length));
        }
        units
    }

    /// The first leg a standing train would take to `dest`, keeping off `forbid`; if
    /// that takes it all the way there, with the leg it would set off on from there to
    /// `onward` added, as for a train on its way (see `with_onward`).
    fn standing_leg(
        &mut self,
        x: TrainId,
        dest: Destination,
        onward: Option<Destination>,
        forbid: &[EdgeId],
    ) -> Option<Vec<UnitId>> {
        let starts = self.standing_starts(x)?;
        let leg = self.route_from(x, dest, &starts, forbid)?;
        let length = self.trains[x.index()].as_ref().expect("live").consist.length;
        let mut units = self.leg_units(&leg.route, leg.stop, leg.j, leg.pos, leg.room, length);
        if let Some(next) = onward
            && let Some(&Step::Edge(last)) = leg.route.last()
            && let Some(edge) = self.net.edge(last.edge)
            && units.last() == Some(&edge.segment_ahead(last.dir, (leg.stop - 1e-3).max(0.0)).0)
            && let Some(starts) = self.arrival_starts_on(&leg.route, leg.stop, length)
            && let Some(on) = self.route_from(x, next, &starts, forbid)
        {
            units.extend(self.leg_units(&on.route, on.stop, on.j, on.pos, 0.0, length));
        }
        Some(units)
    }

    /// Where a standing train may set off from: its head, or its tail if it turns back.
    fn standing_starts(&self, x: TrainId) -> Option<[Start; 2]> {
        let train = self.trains[x.index()].as_ref()?;
        let &(hde, hs) = train.trail.front()?;
        let &(tde, ts) = train.trail.back()?;
        let hpos = train.odo - hs;
        let tpos = (train.odo - train.consist.length - ts).max(0.0);
        Some([
            Start { de: hde, pos: hpos, cost: 0.0, reversed: false },
            Start { de: tde.reverse(), pos: self.net.length(tde) - tpos, cost: self.rules.reversal_cost, reversed: true },
        ])
    }

    /// Where a train on its way to its destination will be able to set off from once it
    /// has arrived: its head at the end of its route, or its tail turned round.
    fn arrival_starts(&self, x: TrainId) -> Option<[Start; 2]> {
        let train = self.trains[x.index()].as_ref()?;
        self.arrival_starts_on(&train.route, train.route_stop, train.consist.length)
    }

    /// Where a train `length` long will be able to set off from once it has run along
    /// `route` and stopped `stop` along its last edge.
    fn arrival_starts_on(&self, route: &[Step], stop: f64, length: f64) -> Option<[Start; 2]> {
        let Some(&Step::Edge(head)) = route.last() else { return None };
        let mut k = route.len() - 1;
        let mut de = head;
        let mut pos = stop;
        let mut back = length;
        while back > pos + EPS && k > 0 {
            back -= pos;
            k -= 1;
            match route[k] {
                Step::Edge(prev) => {
                    de = prev;
                    pos = self.net.length(prev);
                }
                Step::Reverse => return None,
            }
        }
        let tail = (pos - back).max(0.0);
        Some([
            Start { de: head, pos: stop, cost: 0.0, reversed: false },
            Start { de: de.reverse(), pos: self.net.length(de) - tail, cost: self.rules.reversal_cost, reversed: true },
        ])
    }

    /// A route for train `x` from any of `starts` to `dest` over no edge in `forbid`.
    fn route_from(&mut self, x: TrainId, dest: Destination, starts: &[Start], forbid: &[EdgeId]) -> Option<Leg> {
        let targets = self.targets(dest);
        let train = self.trains[x.index()].as_ref()?;
        let (length, vmax) = (train.consist.length, train.consist.max_speed);
        let room_ahead = train.odo - self.last_switch_under(x);
        let Railway { router, net, units, rules, .. } = self;
        let extra = |de: DirEdge| -> f64 {
            if forbid.contains(&de.edge) {
                return f64::INFINITY;
            }
            let Some(e) = net.edge(de.edge) else { return 0.0 };
            let cut = e.segs.iter().any(|u| units.get(u.index()).is_some_and(|s| !s.cuts.is_empty()));
            if cut { rules.blocked_cost } else { 0.0 }
        };
        let route = router.find(net, rules, starts, &targets, length, vmax, &extra)?;
        if !route.cost.is_finite() {
            return None;
        }
        let (j, pos, room) = match route.steps.first() {
            Some(Step::Reverse) => {
                let s = starts.iter().find(|s| s.reversed)?;
                (1, s.pos, 0.0)
            }
            Some(Step::Edge(de)) => {
                let s = starts.iter().find(|s| !s.reversed && s.de == *de)?;
                (0, s.pos, room_ahead)
            }
            None => return None,
        };
        Some(Leg { route: route.steps, stop: route.stop, j, pos, room })
    }

    /// Looks for a jam a held train is part of, and gets someone out of the way, or
    /// says it cannot be done.
    pub(crate) fn untangle(&mut self, id: TrainId, t: f64) {
        let after = self.rules.gridlock_after;
        let mut chain = vec![id];
        let mut cur = id;
        let cycle = loop {
            let train = self.trains[cur.index()].as_ref().expect("live");
            if train.status != TrainStatus::Held || t - train.held_since < after / 2.0 {
                return;
            }
            let Some(Holder::Train(next)) = train.blocked_by else { return };
            if next == cur || self.trains.get(next.index()).is_none_or(Option::is_none) {
                return;
            }
            if let Some(k) = chain.iter().position(|&c| c == next) {
                break chain.split_off(k);
            }
            chain.push(next);
            if chain.len() > BUDGET {
                return;
            }
            cur = next;
        };
        if !cycle.contains(&id) {
            return;
        }
        for &c in &cycle {
            self.trains[c.index()].as_mut().expect("live").last_untangle = t;
        }
        // One of them is already getting out of the way: leave it to, while it is on its
        // way. One that has been held on its way to a refuge as long as it takes a jam to
        // be looked at cannot get there, and one already there is in someone's way after
        // all: either goes on with its orders, and is not sent for these trains again
        // until one of them has got somewhere.
        let mut released = false;
        for &c in &cycle {
            let train = self.trains[c.index()].as_mut().expect("live");
            if train.yielding.is_empty() {
                continue;
            }
            if train.detour.is_some() && t - train.held_since < after {
                return;
            }
            released |= train.detour.is_none();
            train.detour = None;
            train.yielding.clear();
            train.needs_plan = true;
            self.schedule(c, t);
        }
        if released {
            return;
        }
        let mut best: Option<(f64, TrainId, TrackPos)> = None;
        for &v in &cycle {
            if self.gave_way_already(v, &cycle) {
                continue;
            }
            if let Some((cost, to)) = self.refuge(v, &cycle)
                && best.is_none_or(|b| cost < b.0)
            {
                best = Some((cost, v, to));
            }
        }
        if let Some((_, v, to)) = best {
            let others: Vec<TrainId> = cycle.iter().copied().filter(|&o| o != v).collect();
            let marks: Vec<(TrainId, u32)> =
                others.iter().map(|&o| (o, self.trains[o.index()].as_ref().expect("live").progress)).collect();
            let train = self.trains[v.index()].as_mut().expect("live");
            train.detour = Some(Destination::Track(to));
            train.needs_plan = true;
            train.yielding = others;
            train.gave_way_to = marks;
            self.push_event(Event::GivingWay { train: v, to });
            self.schedule(v, t);
            return;
        }
        if cycle.iter().all(|c| self.trains[c.index()].as_ref().expect("live").gridlock_reported) {
            return;
        }
        let mut stretch = Vec::new();
        for &c in &cycle {
            let train = self.trains[c.index()].as_mut().expect("live");
            train.gridlock_reported = true;
            for h in &train.held {
                if let Some(UnitKind::Segment(e)) = self.net.units.get(h.unit.index())
                    && !stretch.contains(e)
                {
                    stretch.push(*e);
                }
            }
        }
        for &c in &cycle {
            if let Need::Units(units) = self.need_of(c, &[]) {
                for &u in units.iter() {
                    if let Some(UnitKind::Segment(e)) = self.net.units.get(u.index())
                        && !stretch.contains(e)
                    {
                        stretch.push(*e);
                    }
                }
            }
        }
        stretch.sort();
        self.push_event(Event::Gridlock { trains: cycle, stretch });
    }

    /// The quickest place train `v` can get to over free track and stand, off the routes
    /// of the other trains in `jam`: its cost in seconds, and where its head would stop.
    fn refuge(&mut self, v: TrainId, jam: &[TrainId]) -> Option<(f64, TrackPos)> {
        let train = self.trains[v.index()].as_ref()?;
        let length = train.consist.length;
        let vmax = train.consist.max_speed;
        let starts = self.standing_starts(v)?;
        // Edges the others stand on, are routed over, or need next (out of a terminal,
        // say): no place to stop.
        let mut theirs: HashSet<EdgeId> = HashSet::new();
        for &o in jam.iter().filter(|&&o| o != v) {
            let other = self.trains[o.index()].as_ref().expect("live");
            theirs.extend(other.trail.iter().map(|(de, _)| de.edge));
            theirs.extend(other.route.iter().skip(other.route_idx).filter_map(|s| match s {
                Step::Edge(de) => Some(de.edge),
                Step::Reverse => None,
            }));
            if let Need::Units(units) = self.need_of(o, &[]) {
                theirs.extend(units.iter().filter_map(|u| match self.net.units.get(u.index()) {
                    Some(UnitKind::Segment(e)) => Some(*e),
                    _ => None,
                }));
            }
        }
        // Edges anyone else holds or stands on: no way through.
        let blocked: HashSet<EdgeId> = self
            .net
            .edges()
            .filter(|(_, e)| {
                e.segs.iter().any(|u| {
                    self.units.get(u.index()).is_some_and(|s| s.train.is_some_and(|h| h != v) || !s.cuts.is_empty())
                })
            })
            .map(|(id, _)| id)
            .collect();
        let mut targets: Vec<(DirEdge, f64)> = Vec::new();
        let offer = |de: DirEdge, stop: f64, targets: &mut Vec<(DirEdge, f64)>| {
            if !theirs.contains(&de.edge) && !blocked.contains(&de.edge) && stop >= length - EPS {
                targets.push((de, stop));
            }
        };
        for (_, s) in self.net.signals() {
            let de = DirEdge::new(s.edge, s.facing);
            let e = self.net.edge(s.edge).expect("signals stand on live edges");
            offer(de, e.offset(s.facing, s.offset), &mut targets);
        }
        for (_, loc) in self.net.locations() {
            for &(e, a, b) in &loc.stretches {
                let len = self.net.length(DirEdge::new(e, Dir::Forward));
                offer(DirEdge::new(e, Dir::Forward), b, &mut targets);
                offer(DirEdge::new(e, Dir::Backward), len - a, &mut targets);
            }
        }
        for (id, e) in self.net.edges() {
            for (end, dir) in [(End::End, Dir::Forward), (End::Start, Dir::Backward)] {
                let (node, side) = match end {
                    End::End => e.spec.to,
                    End::Start => e.spec.from,
                };
                let dead = self.net.node(node).is_some_and(|n| n.side(side.other()).is_empty());
                if dead {
                    offer(DirEdge::new(id, dir), e.length() - self.rules.couple_reach, &mut targets);
                }
            }
        }
        if targets.is_empty() {
            return None;
        }
        // Not where it already stands.
        let here = self.extent_now(v)?;
        targets.retain(|&(de, stop)| !covers(&self.net, &here, de, stop));
        // Past a block signal whose block someone else is in the interlocking will not
        // let it go, however free the track it would run over: no way through either.
        let mut shut: Vec<DirEdge> = Vec::new();
        let route = loop {
            let Railway { router, net, rules, .. } = &mut *self;
            let extra = |de: DirEdge| {
                if blocked.contains(&de.edge) || shut.contains(&de) { f64::INFINITY } else { 0.0 }
            };
            let route = router.find(net, rules, &starts, &targets, length, vmax, &extra)?;
            if !route.cost.is_finite() {
                return None;
            }
            match self.shut_block_on(v, &route, &starts) {
                Some(de) if shut.len() < MAX_SHUT => shut.push(de),
                Some(_) => return None,
                None => break route,
            }
        };
        let Some(Step::Edge(last)) = route.steps.last().copied() else { return None };
        let e = self.net.edge(last.edge)?;
        Some((route.cost, TrackPos { edge: last.edge, offset: e.offset(last.dir, route.stop) }))
    }

    /// The first block signal `route` would take train `v` past (from `starts`, where the
    /// search began) while another train or standing wagons are in the block beyond it,
    /// as the directed edge it stands on.
    fn shut_block_on(&mut self, v: TrainId, route: &crate::Route, starts: &[Start]) -> Option<DirEdge> {
        let length = self.trains[v.index()].as_ref()?.consist.length;
        let mut from = match route.steps.first()? {
            Step::Reverse => starts.iter().find(|s| s.reversed)?.pos,
            Step::Edge(de) => starts.iter().find(|s| !s.reversed && s.de == *de)?.pos,
        };
        let mut gates: Vec<(DirEdge, UnitId)> = Vec::new();
        for (k, step) in route.steps.iter().enumerate() {
            let Step::Edge(de) = *step else {
                if k > 0 {
                    // Turned round at the end of an edge: the head is where the tail was.
                    from = length;
                }
                continue;
            };
            let e = self.net.edge(de.edge)?;
            let to = if k + 1 == route.steps.len() { route.stop } else { e.length() };
            for s in e.signals().iter().filter_map(|s| self.net.signal(*s)) {
                let p = e.offset(de.dir, s.offset);
                if s.kind == SignalKind::Block && s.facing == de.dir && p >= from.min(e.length()) - 1e-3 && p < to - 1e-3 {
                    gates.push((de, e.segment_ahead(de.dir, p).0));
                }
            }
            from = 0.0;
        }
        gates.into_iter().find(|&(_, unit)| self.block_holder(unit, v, None).is_some()).map(|(de, _)| de)
    }

    /// Whether train `v` has given way to one of the other trains in `jam` already, and
    /// that train has got nowhere since.
    fn gave_way_already(&self, v: TrainId, jam: &[TrainId]) -> bool {
        let train = self.trains[v.index()].as_ref().expect("live");
        train.gave_way_to.iter().any(|&(o, mark)| {
            jam.contains(&o) && self.trains.get(o.index()).and_then(Option::as_ref).is_some_and(|o| o.progress == mark)
        })
    }

    /// Keeps a train that has got out of others' way where it is until they have gone
    /// by: held, looking again every `signal_retry`. False once it may go on.
    pub(crate) fn keeping_refuge(&mut self, id: TrainId, t: f64) -> bool {
        let train = self.trains[id.index()].as_ref().expect("live");
        if train.yielding.is_empty() || train.detour.is_some() || !train.is_stopped() {
            return false;
        }
        let yielding = train.yielding.clone();
        self.ensure_blocks();
        let Some(w) = yielding.into_iter().find(|&w| !self.gone_by(id, w)) else {
            self.trains[id.index()].as_mut().expect("live").yielding.clear();
            return false;
        };
        let retry = self.rules.signal_retry;
        let train = self.trains[id.index()].as_mut().expect("live");
        if train.status != TrainStatus::Held {
            train.status = TrainStatus::Held;
            train.held_since = t;
        }
        train.blocked_by = Some(Holder::Train(w));
        self.schedule(id, t + retry);
        true
    }

    /// Whether train `w`, which train `v` got out of the way of, has gone by: it has got
    /// somewhere since, or stopped wanting to, or its way on no longer crosses the leg
    /// `v` would take next. Also when `v`, where it stands, is in `w`'s way after all.
    fn gone_by(&mut self, v: TrainId, w: TrainId) -> bool {
        let Some(Some(other)) = self.trains.get(w.index()) else { return true };
        let mine = self.trains[v.index()].as_ref().expect("live");
        if !mine.gave_way_to.contains(&(w, other.progress))
            || !matches!(other.status, TrainStatus::Running | TrainStatus::Held)
        {
            return true;
        }
        let mut theirs: Vec<EdgeId> = other.trail.iter().map(|(de, _)| de.edge).collect();
        theirs.extend(other.route.iter().skip(other.route_idx).filter_map(|s| match s {
            Step::Edge(de) => Some(de.edge),
            Step::Reverse => None,
        }));
        let Some(dest) = current_goto(mine) else { return true };
        if let Need::Units(units) = self.need_of(w, &[])
            && units.iter().any(|u| self.units.get(u.index()).is_some_and(|s| s.train == Some(v)))
        {
            return true;
        }
        let Some(next) = self.standing_leg(v, dest, None, &[]) else { return true };
        !next.iter().any(|u| matches!(self.net.units.get(u.index()), Some(UnitKind::Segment(e)) if theirs.contains(e)))
    }
}

/// Whether a point lies under a train standing on `extent`, so going there would not
/// move it out of anyone's way.
fn covers(net: &crate::Network, extent: &Extent, de: DirEdge, pos: f64) -> bool {
    let Some(edge) = net.edge(de.edge) else { return false };
    let offset = edge.offset(de.dir, pos);
    extent.intervals(net).any(|(e, lo, hi)| e == de.edge && offset >= lo - EPS && offset <= hi + EPS)
}

/// Where a train is bound now: its refuge, the destination of the order it is carrying
/// out, or else of its next order.
fn current_goto(train: &crate::railway::Train) -> Option<Destination> {
    if let Some(d) = train.detour {
        return Some(d);
    }
    let n = train.orders.len();
    let i = if train.order_idx < n { train.order_idx } else if train.repeat && n > 0 { 0 } else { return None };
    match train.orders[i] {
        crate::Order::GoTo(d) => Some(d),
        _ => next_goto(train),
    }
}

/// The destination of the next order that sends a standing train somewhere.
fn next_goto(train: &crate::railway::Train) -> Option<Destination> {
    if let Some(d) = train.detour {
        return Some(d);
    }
    goto_after(train, 0)
}

/// The destination of the order that sends a train somewhere `skip` such orders after
/// the next one, going round again if its orders repeat.
fn goto_after(train: &crate::railway::Train, mut skip: usize) -> Option<Destination> {
    let n = train.orders.len();
    for k in 1..=2 * n {
        let i = train.order_idx + k;
        if i >= n && !train.repeat {
            return None;
        }
        if let crate::Order::GoTo(d) = train.orders[i % n] {
            if skip == 0 {
                return Some(d);
            }
            skip -= 1;
        }
    }
    None
}
