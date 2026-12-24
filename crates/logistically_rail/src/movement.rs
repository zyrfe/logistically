//! Moving trains through time.
//!
//! Stepping is event-driven. Each train's motion is a run of *phases* of constant
//! acceleration, and the train is looked at again only when its phase ends: when it
//! reaches the end of an edge, a braking point, a speed limit, the point where it must
//! ask for more track, or after a capped time (longer when cruising, shorter while the
//! tractive force is changing with speed). Standing trains cost nothing until a timer or
//! a released piece of track wakes them. One queue orders all wake-ups by time, so
//! `advance` can cover hours of game time in one call and the result does not depend on
//! how the calls are sliced. Positions between wake-ups follow exactly from the phase.
use crate::extent::{Extent, Piece};
use crate::network::{DirEdge, EPS};
use crate::physics::{self, Track};
use crate::railway::{Destination, Event, LegEnd, Railway, Train, TrainStatus, Wake};
use crate::route::{Start, Step};
use logistically_core::{GameTime, TrainId};

impl Train {
    /// Odometer and speed at time `t`, following the current phase.
    pub(crate) fn state_at(&self, t: f64) -> (f64, f64) {
        let mut dt = (t - self.t0).max(0.0).min((self.t1 - self.t0).max(0.0));
        if self.a < 0.0 {
            dt = dt.min(self.v / -self.a);
        }
        let odo = (self.odo + self.v * dt + 0.5 * self.a * dt * dt).min(self.limit.max(self.odo));
        let v = (self.v + self.a * dt).max(0.0);
        (odo, v)
    }
}

impl Railway {
    /// Runs the railway up to `now`. Any amount of game time may pass per call.
    pub fn advance(&mut self, now: GameTime) {
        self.advance_to(now.0 as f64);
    }

    /// Runs the railway up to a time in game seconds, fractions included, so that
    /// trains drawn every frame move smoothly at slow game speeds.
    pub fn advance_to(&mut self, end: f64) {
        while let Some(&w) = self.queue.peek() {
            let time = w.time();
            if time > end {
                break;
            }
            self.queue.pop();
            let id = TrainId(w.train());
            match self.trains.get(id.index()).and_then(Option::as_ref) {
                Some(t) if t.generation == w.generation() => {}
                _ => continue,
            }
            self.now = self.now.max(time);
            self.update(id, time);
        }
        self.now = self.now.max(end);
        // So that signals can be shown without changing anything.
        self.ensure_units();
        self.ensure_blocks();
    }

    /// Asks for the train to be looked at at time `t`, replacing any earlier request.
    pub(crate) fn schedule(&mut self, id: TrainId, t: f64) {
        if let Some(Some(train)) = self.trains.get_mut(id.index()) {
            train.generation = train.generation.wrapping_add(1);
            self.queue.push(Wake::new(t, id.0, train.generation));
        }
    }

    pub(crate) fn extent_now(&self, id: TrainId) -> Option<Extent> {
        let t = self.trains.get(id.index())?.as_ref()?;
        let (odo, _) = t.state_at(self.now);
        Some(self.extent_at(t, odo))
    }

    fn extent_at(&self, t: &Train, odo: f64) -> Extent {
        let mut edges: Vec<(DirEdge, f64)> = t.trail.iter().rev().copied().collect();
        let mut j = t.route_idx;
        while let Some(&(de, s)) = edges.last() {
            let len = self.net.length(de);
            if odo <= s + len + EPS {
                break;
            }
            j += 1;
            match t.route.get(j) {
                Some(Step::Edge(n)) => edges.push((*n, s + len)),
                _ => break,
            }
        }
        let tail = odo - t.consist.length;
        let mut pieces = Vec::with_capacity(edges.len());
        for (de, s) in edges {
            let len = self.net.length(de);
            let from = (tail - s).max(0.0);
            let to = (odo - s).min(len);
            if to - from > EPS {
                pieces.push(Piece { de, from, to });
            }
        }
        Extent { pieces }
    }

    fn update(&mut self, id: TrainId, t: f64) {
        let train = self.trains[id.index()].as_mut().expect("checked live");
        let (odo, v) = train.state_at(t);
        train.odo = odo;
        train.v = if v < 1e-6 { 0.0 } else { v };
        train.a = 0.0;
        train.t0 = t;
        train.t1 = f64::INFINITY;
        self.cross_edges(id);
        self.release_behind(id);
        if self.trains[id.index()].as_ref().expect("live").mass_dirty {
            self.refresh_consist(id);
        }
        if self.trains[id.index()].as_ref().expect("live").needs_plan {
            // Out of the way of others: it stays there until they have gone by.
            if self.keeping_refuge(id, t) {
                return;
            }
            self.start_order(id, t);
        }
        let train = self.trains[id.index()].as_mut().expect("live");
        match train.status {
            TrainStatus::Idle | TrainStatus::WaitingForRelease => {}
            TrainStatus::Waiting => {
                if t >= train.wait_until - 1e-9 {
                    train.order_idx += 1;
                    train.needs_plan = true;
                    self.schedule(id, t);
                } else {
                    let until = train.wait_until;
                    self.schedule(id, until);
                }
            }
            TrainStatus::NoRoute => {
                train.needs_plan = true;
                let next = t + self.rules.replan_after;
                self.schedule(id, next);
            }
            TrainStatus::Stalled | TrainStatus::Running | TrainStatus::Held => self.drive(id, t),
        }
    }

    /// Moves the head onto the next route edge as it passes the end of one, and drops
    /// edges the tail has left.
    fn cross_edges(&mut self, id: TrainId) {
        let net = &self.net;
        let train = self.trains[id.index()].as_mut().expect("live");
        while let Some(&(de, s)) = train.trail.front() {
            let len = net.length(de);
            if train.odo <= s + len + EPS {
                break;
            }
            match train.route.get(train.route_idx + 1) {
                Some(&Step::Edge(n)) => {
                    train.trail.push_front((n, s + len));
                    train.route_idx += 1;
                }
                _ => break,
            }
        }
        let tail = train.odo - train.consist.length;
        while train.trail.len() > 1 {
            let &(de, s) = train.trail.back().expect("non-empty");
            if s + net.length(de) <= tail + EPS {
                train.trail.pop_back();
            } else {
                break;
            }
        }
    }

    /// Starts the train's current order, skipping past orders that are already done.
    fn start_order(&mut self, id: TrainId, t: f64) {
        if self.trains[id.index()].as_ref().expect("live").v > 0.0 {
            self.start_order_moving(id);
            return;
        }
        if let Some(dest) = self.trains[id.index()].as_ref().expect("live").detour {
            let train = self.trains[id.index()].as_mut().expect("live");
            train.needs_plan = false;
            train.reported = false;
            match self.plan(id, dest, false, false) {
                Some(false) => {
                    let train = self.trains[id.index()].as_mut().expect("live");
                    train.status = TrainStatus::Running;
                    train.at_location = None;
                    return;
                }
                // Already there, or it cannot get there after all: on with the orders.
                _ => self.trains[id.index()].as_mut().expect("live").detour = None,
            }
        }
        let n = self.trains[id.index()].as_ref().expect("live").orders.len();
        for _ in 0..=n {
            let train = self.trains[id.index()].as_mut().expect("live");
            train.needs_plan = false;
            train.reported = false;
            if train.order_idx >= train.orders.len() {
                if train.repeat && !train.orders.is_empty() {
                    train.order_idx = 0;
                } else {
                    train.status = TrainStatus::Idle;
                    train.destination = None;
                    return;
                }
            }
            match train.orders[train.order_idx] {
                crate::Order::Wait(span) => {
                    train.status = TrainStatus::Waiting;
                    train.wait_until = t + span.0 as f64;
                    return;
                }
                crate::Order::WaitForRelease => {
                    train.status = TrainStatus::WaitingForRelease;
                    return;
                }
                crate::Order::GoTo(dest) => {
                    train.destination = Some(dest);
                    if let Destination::Couple(cut) = dest
                        && self.couple(id, cut).is_ok()
                    {
                        // Already within reach: `couple` moved on to the next order.
                        self.trains[id.index()].as_mut().expect("live").needs_plan = false;
                        continue;
                    }
                    match self.plan(id, dest, false, false) {
                        Some(true) => {
                            self.arrive(id, dest);
                            continue;
                        }
                        Some(false) => {
                            let train = self.trains[id.index()].as_mut().expect("live");
                            train.status = TrainStatus::Running;
                            train.at_location = None;
                            return;
                        }
                        None => {
                            let train = self.trains[id.index()].as_mut().expect("live");
                            train.status = TrainStatus::NoRoute;
                            self.push_event(Event::NoRoute { train: id, destination: dest });
                            return;
                        }
                    }
                }
            }
        }
    }

    /// A moving train given new orders. If they send it on ahead and it can have track
    /// at least as far as it would need to stop, it runs straight on; otherwise (they
    /// turn it back, stop it, or the way on is taken) it brakes to a stand within the
    /// track it already holds, and takes them from there. A train is never stopped
    /// dead or turned round at speed.
    fn start_order_moving(&mut self, id: TrainId) {
        let train = self.trains[id.index()].as_mut().expect("live");
        train.needs_plan = false;
        train.reported = false;
        if train.order_idx >= train.orders.len() && train.repeat {
            train.order_idx = 0;
        }
        let dest = match (train.detour, train.orders.get(train.order_idx)) {
            (Some(detour), _) => Some(detour),
            (None, Some(crate::Order::GoTo(dest))) => Some(*dest),
            _ => None,
        };
        if let Some(dest) = dest
            && self.plan_on_the_move(id, dest)
        {
            let train = self.trains[id.index()].as_mut().expect("live");
            train.status = TrainStatus::Running;
            train.at_location = None;
            return;
        }
        self.stop_then_replan(id);
    }

    /// Where a moving train would come to a stand braking normally from now, as an
    /// odometer reading, never beyond its limit.
    fn stopping_point(&self, id: TrainId) -> f64 {
        let train = self.trains[id.index()].as_ref().expect("live");
        let b = physics::braking(&self.track_under(train), &self.rules);
        (train.odo + physics::braking_distance(train.v, b)).min(train.limit)
    }

    /// Sets a new route for a moving train and takes track along it as far as the train
    /// would need to stop. If that cannot be had, puts everything back as it was and
    /// returns false.
    fn plan_on_the_move(&mut self, id: TrainId, dest: Destination) -> bool {
        let stop = self.stopping_point(id);
        let train = self.trains[id.index()].as_ref().expect("live");
        let before = Reservation {
            held: train.held.clone(),
            limit: train.limit,
            route: train.route.clone(),
            route_idx: train.route_idx,
            route_stop: train.route_stop,
            destination: train.destination,
            walk: train.walk,
            walk_switch: train.walk_switch,
            walk_done: train.walk_done,
        };
        if self.plan(id, dest, false, true) != Some(false) {
            // Nothing was changed.
            return false;
        }
        for _ in 0..64 {
            let train = self.trains[id.index()].as_ref().expect("live");
            if train.limit >= stop - EPS {
                return true;
            }
            if train.walk_done.is_some() || self.try_extend(id).is_err() {
                break;
            }
        }
        // Let go of what the new route took, and take back the old reservation. Nothing
        // else has run meanwhile, so it is all still free.
        self.release_ahead(id);
        for h in &before.held {
            let state = &mut self.units[h.unit.index()];
            debug_assert!(state.train.is_none_or(|t| t == id));
            state.train = Some(id);
        }
        let train = self.trains[id.index()].as_mut().expect("live");
        train.held = before.held;
        train.limit = before.limit;
        train.route = before.route;
        train.route_idx = before.route_idx;
        train.route_stop = before.route_stop;
        train.destination = before.destination;
        train.walk = before.walk;
        train.walk_switch = before.walk_switch;
        train.walk_done = before.walk_done;
        false
    }

    /// Has a moving train brake to a stand where it normally would, letting go of the
    /// track beyond, and look at its orders again once it stands.
    fn stop_then_replan(&mut self, id: TrainId) {
        let stop = self.stopping_point(id);
        self.release_beyond(id, stop);
        let train = self.trains[id.index()].as_mut().expect("live");
        train.walk_done = Some(LegEnd::Stop);
        train.status = TrainStatus::Running;
        train.at_location = None;
    }

    fn arrive(&mut self, id: TrainId, dest: Destination) {
        let train = self.trains[id.index()].as_mut().expect("live");
        if train.detour == Some(dest) {
            // Out of the way: on with its orders from here, once those it made way for
            // have gone by (`yielding`, kept).
            train.detour = None;
            train.route.clear();
            train.route_idx = 0;
            train.walk_done = None;
            return;
        }
        train.at_location = match dest {
            Destination::Location(l) => Some(l),
            _ => None,
        };
        train.order_idx += 1;
        train.progress = train.progress.wrapping_add(1);
        train.route.clear();
        train.route_idx = 0;
        train.walk_done = None;
        self.push_event(Event::Arrived { train: id, destination: dest });
    }

    /// Where a destination can be reached: (directed edge, stop position) pairs.
    pub(crate) fn targets(&self, dest: Destination) -> Vec<(DirEdge, f64)> {
        let mut out = Vec::new();
        match dest {
            Destination::Location(l) => {
                if let Some(loc) = self.net.location(l) {
                    // A stretch that runs to the end of its edge and is carried on by
                    // another stretch beyond a plain node is one stretch with it, so a
                    // train stops at the far end of both (as after an edge is split).
                    let continued = |de: DirEdge| -> bool {
                        let (_, next) = self.net.next(de);
                        let next: Vec<DirEdge> = next.collect();
                        let [n] = next.as_slice() else { return false };
                        n.edge != de.edge
                            && loc.stretches.iter().any(|&(e, a, b)| {
                                e == n.edge
                                    && match n.dir {
                                        crate::Dir::Forward => a <= EPS,
                                        crate::Dir::Backward => b >= self.net.length(*n) - EPS,
                                    }
                            })
                    };
                    for skip in [true, false] {
                        for &(e, a, b) in &loc.stretches {
                            let len = self.net.edge(e).map_or(0.0, |e| e.length());
                            let forward = DirEdge::new(e, crate::Dir::Forward);
                            let backward = DirEdge::new(e, crate::Dir::Backward);
                            if !(skip && b >= len - EPS && continued(forward)) {
                                out.push((forward, b));
                            }
                            if !(skip && a <= EPS && continued(backward)) {
                                out.push((backward, len - a));
                            }
                        }
                        // A location that runs all the way round a circuit has no far end;
                        // then every stretch end will do.
                        if !out.is_empty() {
                            break;
                        }
                    }
                }
            }
            Destination::Track(p) => {
                if let Some(e) = self.net.edge(p.edge) {
                    out.push((DirEdge::new(p.edge, crate::Dir::Forward), p.offset));
                    out.push((DirEdge::new(p.edge, crate::Dir::Backward), e.length() - p.offset));
                }
            }
            Destination::Couple(c) => {
                if let Some(cut) = self.cut(c) {
                    if let Some((de, pos)) = cut.extent.tail() {
                        out.push((de, pos));
                    }
                    if let Some((de, pos)) = cut.extent.head() {
                        out.push((de.reverse(), self.net.length(de) - pos));
                    }
                }
            }
        }
        out
    }

    /// Finds and sets a route from where the train stands. `Some(true)` if it is already
    /// there; `None` if there is no way. Neither changes anything. With `avoid`, track
    /// others hold costs extra. A `moving` train may not turn back where it is.
    fn plan(&mut self, id: TrainId, dest: Destination, avoid: bool, moving: bool) -> Option<bool> {
        let targets = self.targets(dest);
        if targets.is_empty() {
            return None;
        }
        let train = self.trains[id.index()].as_ref().expect("live");
        let &(hde, hs) = train.trail.front()?;
        let &(tde, ts) = train.trail.back()?;
        let hpos = train.odo - hs;
        let tpos = (train.odo - train.consist.length - ts).max(0.0);
        if !moving
            && !matches!(dest, Destination::Couple(_))
            && targets.iter().any(|&(de, stop)| de == hde && (stop - hpos).abs() < 0.5)
        {
            return Some(true);
        }
        let starts = [
            Start { de: hde, pos: hpos, cost: 0.0, reversed: false },
            Start {
                de: tde.reverse(),
                pos: self.net.length(tde) - tpos,
                cost: self.rules.reversal_cost,
                reversed: true,
            },
        ];
        let starts = if moving { &starts[..1] } else { &starts[..] };
        let (length, vmax) = (train.consist.length, train.consist.max_speed);
        let Railway { router, net, units, rules, .. } = self;
        // Standing cuts always count against a route (they rarely move); other trains
        // only when looking for a way round them.
        let target_cut = match dest {
            Destination::Couple(c) => Some(c),
            _ => None,
        };
        let extra = |de: DirEdge| -> f64 {
            let Some(e) = net.edge(de.edge) else { return 0.0 };
            let taken = e.segs.iter().any(|u| {
                units.get(u.index()).is_some_and(|s| {
                    (avoid && s.train.is_some_and(|t| t != id))
                        || s.cuts.iter().any(|&c| Some(c) != target_cut)
                })
            });
            if taken { rules.blocked_cost } else { 0.0 }
        };
        let route = router.find(net, rules, starts, &targets, length, vmax, &extra)?;
        self.release_ahead(id);
        let switch = self.last_switch_under(id);
        let train = self.trains[id.index()].as_mut().expect("live");
        let odo = train.odo;
        train.route = route.steps;
        train.route_idx = 0;
        train.route_stop = route.stop;
        train.destination = Some(dest);
        train.walk = (0, hpos, odo);
        train.walk_switch = switch;
        train.walk_done = None;
        train.limit = odo;
        Some(false)
    }

    /// Turns the standing train round in place: its tail becomes its head.
    fn reverse(&mut self, id: TrainId) {
        self.release_ahead(id);
        let Some(ext) = self.extent_now(id) else { return };
        let ext = ext.reversed(&self.net);
        let train = self.trains[id.index()].as_ref().expect("live");
        let (route, idx, stop, dest, odo) =
            (train.route.clone(), train.route_idx, train.route_stop, train.destination, train.odo);
        self.release_all(id);
        self.place(id, &ext, odo).expect("a train can always retake its own track");
        let switch = self.last_switch_under(id);
        let train = self.trains[id.index()].as_mut().expect("live");
        // Vehicles are listed from the head, and the head is now the other end: without
        // this the engine would jump from one end of the train to the other.
        train.vehicles.reverse();
        train.walk_switch = switch;
        train.route = route;
        train.route_idx = idx + 1;
        train.route_stop = stop;
        train.destination = dest;
        let head = train.trail.front().copied();
        match (head, train.route.get(train.route_idx)) {
            (Some((de, s)), Some(&Step::Edge(r))) if r == de => {
                train.walk = (train.route_idx, odo - s, odo);
            }
            _ => train.needs_plan = true,
        }
    }

    fn track_under(&self, train: &Train) -> Track {
        let tail = train.odo - train.consist.length;
        let mut grade = 0.0;
        let mut curve = 0.0;
        let mut limit = f64::INFINITY;
        let mut total = 0.0;
        for &(de, s) in &train.trail {
            let e = self.net.fast(de.edge);
            let w = ((train.odo - s).min(e.length) - (tail - s).max(0.0)).max(0.0);
            grade += e.grade(de.dir) * w;
            curve += self.rules.curve_coefficient * e.curvature * w;
            limit = limit.min(e.speed_limit);
            total += w;
        }
        if total > EPS {
            grade /= total;
            curve /= total;
        }
        Track { grade, curve, speed_limit: limit }
    }

    fn drive(&mut self, id: TrainId, t: f64) {
        for _ in 0..4 {
            let train = self.trains[id.index()].as_mut().expect("live");
            if train.needs_plan {
                self.schedule(id, t);
                return;
            }
            if train.route.is_empty() {
                train.needs_plan = true;
                self.schedule(id, t);
                return;
            }
            if matches!(train.route.get(train.route_idx), Some(Step::Reverse)) {
                self.reverse(id);
                continue;
            }
            let train = self.trains[id.index()].as_ref().expect("live");
            let track = self.track_under(train);
            let b = physics::braking(&track, &self.rules);
            // Keep enough track reserved to run a whole cruising phase at line speed and
            // still stop: then a phase never has to end just to ask for more.
            let vlim = track.speed_limit.min(train.consist.max_speed);
            let reach = physics::braking_distance(vlim, b)
                + self.rules.sighting
                + vlim * self.rules.cruise_step;
            let mut refusal = None;
            for _ in 0..64 {
                let train = self.trains[id.index()].as_ref().expect("live");
                if train.walk_done.is_some() || train.limit - train.odo > reach {
                    break;
                }
                if let Err(r) = self.try_extend(id) {
                    refusal = Some(r);
                    break;
                }
            }
            let train = self.trains[id.index()].as_mut().expect("live");
            train.retry_at = refusal.and_then(|r| r.retry).unwrap_or(f64::INFINITY);
            let train = self.trains[id.index()].as_mut().expect("live");
            let at_limit = train.v <= 0.0 && train.odo >= train.limit - 1e-3;
            if at_limit {
                match train.walk_done {
                    Some(LegEnd::Arrive) => {
                        let dest = train.destination.expect("a route has a destination");
                        self.arrive(id, dest);
                        self.trains[id.index()].as_mut().expect("live").needs_plan = true;
                        self.schedule(id, t);
                        return;
                    }
                    Some(LegEnd::Reverse) => {
                        self.reverse(id);
                        continue;
                    }
                    Some(LegEnd::Stop) => {
                        self.trains[id.index()].as_mut().expect("live").needs_plan = true;
                        self.schedule(id, t);
                        return;
                    }
                    Some(LegEnd::Couple(c)) => {
                        if self.couple(id, c).is_err() {
                            let train = self.trains[id.index()].as_mut().expect("live");
                            train.needs_plan = true;
                            let next = t + self.rules.signal_retry;
                            self.schedule(id, next);
                        }
                        return;
                    }
                    None => {
                        self.hold(id, t, refusal);
                        return;
                    }
                }
            }
            let train = self.trains[id.index()].as_mut().expect("live");
            if train.status == TrainStatus::Held {
                train.status = TrainStatus::Running;
                train.reported = false;
            }
            train.blocked_by = None;
            train.gridlock_reported = false;
            self.set_phase(id, t, track);
            return;
        }
        self.schedule(id, t + self.rules.min_step);
    }

    /// The train stands at the end of its reservation and could not get more.
    fn hold(&mut self, id: TrainId, t: f64, refusal: Option<crate::interlock::Refusal>) {
        let train = self.trains[id.index()].as_mut().expect("live");
        if train.status != TrainStatus::Held {
            train.status = TrainStatus::Held;
            train.held_since = t;
            train.reported = false;
        }
        if let Some(r) = refusal {
            train.blocked_by = Some(r.by);
        }
        if !train.reported
            && let Some(r) = refusal
        {
            train.reported = true;
            let by = r.by;
            let signal = r.signal;
            self.push_event(Event::Held { train: id, signal, blocked_by: by });
        }
        let train = self.trains[id.index()].as_ref().expect("live");
        let waited = t - train.held_since;
        if waited >= self.rules.replan_after
            && t - train.last_replan >= self.rules.replan_after
            && let Some(dest) = train.destination
        {
            self.trains[id.index()].as_mut().expect("live").last_replan = t;
            if self.plan(id, dest, true, false) == Some(false) && self.try_extend(id).is_ok() {
                let train = self.trains[id.index()].as_mut().expect("live");
                train.status = TrainStatus::Running;
                self.schedule(id, t);
                return;
            }
        }
        let train = self.trains[id.index()].as_ref().expect("live");
        if waited >= self.rules.gridlock_after && t - train.last_untangle >= self.rules.gridlock_after {
            self.trains[id.index()].as_mut().expect("live").last_untangle = t;
            self.untangle(id, t);
            if self.trains[id.index()].as_ref().expect("live").needs_plan {
                return;
            }
        }
        let train = self.trains[id.index()].as_ref().expect("live");
        let mut next = t + self.rules.signal_retry;
        if train.retry_at > t {
            next = next.min(train.retry_at);
        }
        self.schedule(id, next);
    }

    /// Chooses the next phase of constant acceleration and schedules its end.
    fn set_phase(&mut self, id: TrainId, t: f64, track: Track) {
        let rules = &self.rules;
        let net = &self.net;
        let train = self.trains[id.index()].as_ref().expect("live");
        let c = train.consist;
        let v = train.v;
        let odo = train.odo;
        let b = physics::braking(&track, rules);
        let vlim = track.speed_limit.min(c.max_speed);
        let look = physics::braking_distance(v.max(vlim), b) + rules.sighting;
        // Places ahead where the speed must be down to something: the limit of
        // authority (zero), and the start of slower edges.
        // A cruising phase runs at most this far.
        let horizon = look.max(vlim * rules.cruise_step);
        let mut targets = [(0.0, 0.0); MAX_TARGETS];
        targets[0] = (train.limit - odo, 0.0);
        let mut n_targets = 1;
        // Distance to the first edge ahead too steep to hold line speed on: where grade
        // plus curve resistance exceeds what the spare effort at line speed can lift.
        let mut steep_at = f64::INFINITY;
        let spare = if c.mass > 0.0 {
            (physics::effort(&c, vlim) - rules.air_drag * vlim * vlim) / (c.mass * rules.gravity)
                - rules.rolling_coefficient
        } else {
            f64::INFINITY
        };
        let &(fde, fs) = train.trail.front().expect("a placed train has a trail");
        let mut s = fs + net.length(fde);
        for step in train.route.iter().skip(train.route_idx + 1) {
            let Step::Edge(de) = step else { break };
            if s - odo > horizon {
                break;
            }
            let e = net.fast(de.edge);
            let lim = e.speed_limit.min(c.max_speed);
            if lim < vlim && s - odo <= look && n_targets < MAX_TARGETS {
                targets[n_targets] = (s - odo, lim);
                n_targets += 1;
            }
            if steep_at.is_infinite() && e.grade(de.dir) + rules.curve_coefficient * e.curvature > spare {
                steep_at = s - odo;
            }
            s += e.length;
        }
        let targets = &targets[..n_targets];
        let mut brake: Option<(f64, f64)> = None;
        for &(d, vt) in targets {
            if v > vt + 1e-6 {
                let need = (v * v - vt * vt) / (2.0 * d.max(1e-3));
                if need >= b * 0.98 && brake.is_none_or(|(n, _)| need > n) {
                    brake = Some((need, vt));
                }
            }
        }
        let (mut a, mut v_set, dt);
        v_set = v;
        let mut stalled = false;
        if let Some((need, vt)) = brake {
            a = -need;
            dt = ((v - vt) / need).min(rules.cruise_step);
        } else if v > vlim + 0.01 {
            a = -b;
            dt = ((v - vlim) / b).min(rules.cruise_step);
        } else {
            // Effort and resistance change with speed, so take the mean of the
            // acceleration now and at the speed a full speed step later (Heun's method).
            let a_now = physics::acceleration(&c, &track, v, rules);
            let acc = if a_now.abs() > 1e-9 {
                let step = (rules.speed_step / a_now.abs()).min(rules.cruise_step);
                let v_next = (v + a_now * step).clamp(0.0, vlim);
                0.5 * (a_now + physics::acceleration(&c, &track, v_next, rules))
            } else {
                a_now
            };
            let acc = if acc * a_now <= 0.0 { a_now } else { acc };
            if v >= vlim - 0.01 {
                if acc >= 0.0 {
                    a = 0.0;
                    v_set = vlim;
                } else {
                    a = acc;
                }
            } else {
                a = acc;
            }
            if v_set <= rules.standstill && (a <= 0.0 || physics::cannot_start(&c, &track, rules)) {
                stalled = true;
                a = 0.0;
                v_set = 0.0;
            }
            let mut best = if a == 0.0 {
                rules.cruise_step
            } else {
                (rules.speed_step / a.abs()).min(rules.cruise_step)
            };
            if a > 0.0 {
                best = best.min((vlim - v_set) / a);
            } else if a < 0.0 {
                best = best.min(v_set / -a);
            }
            // Look again where the track gets too steep to hold speed, where the tail
            // clears an edge whose lower limit holds the train back, and when the train
            // ahead should have cleared the track this one was refused. Other edge
            // boundaries pass within a phase. Track this train's tail leaves is let go
            // when it is next looked at, or earlier by a train that wants it.
            best = best.min(physics::time_to_cover(steep_at, v_set, a));
            let tail = odo - c.length;
            if train.trail.len() > 1 {
                let &(tde, ts) = train.trail.back().expect("non-empty");
                let e = net.fast(tde.edge);
                if e.speed_limit < c.max_speed && e.speed_limit <= track.speed_limit + 1e-9 {
                    best = best.min(physics::time_to_cover(ts + e.length - tail, v_set, a));
                }
            }
            if train.retry_at > t {
                best = best.min(train.retry_at - t);
            }
            if train.walk_done.is_none() {
                // Ask for more track while there is still room to run at speed.
                let ask = train.limit - odo - physics::braking_distance(vlim, b) - rules.sighting;
                if ask > 0.0 {
                    best = best.min(physics::time_to_cover(ask, v_set, a));
                }
            }
            for &(d, vt) in targets {
                best = best.min(time_to_braking_point(d, vt, v_set, a, b));
            }
            dt = best;
        }
        let dt = if dt.is_finite() { dt.max(rules.min_step) } else { rules.cruise_step };
        let stall_retry = rules.stall_retry;
        let edge = fde.edge;
        let train = self.trains[id.index()].as_mut().expect("live");
        if stalled {
            train.v = 0.0;
            train.a = 0.0;
            train.t1 = f64::INFINITY;
            if train.status != TrainStatus::Stalled || !train.reported {
                train.status = TrainStatus::Stalled;
                train.reported = true;
                self.push_event(Event::Stalled { train: id, edge });
            }
            self.schedule(id, t + stall_retry);
            return;
        }
        if train.status == TrainStatus::Stalled {
            train.status = TrainStatus::Running;
            train.reported = false;
        }
        train.v = v_set;
        train.a = a;
        train.t0 = t;
        train.t1 = t + dt;
        self.schedule(id, t + dt);
    }
}

/// A train's reservation and route, kept while a new one is tried.
struct Reservation {
    held: std::collections::VecDeque<crate::railway::Held>,
    limit: f64,
    route: Vec<Step>,
    route_idx: usize,
    route_stop: f64,
    destination: Option<Destination>,
    walk: (usize, f64, f64),
    walk_switch: f64,
    walk_done: Option<LegEnd>,
}

/// Speed targets ahead considered at once: the end of authority and the nearest
/// slower edges.
const MAX_TARGETS: usize = 8;

/// When a train at speed `v` accelerating at `a` must start braking at `b` to be down
/// to `vt` after `d` metres.
fn time_to_braking_point(d: f64, vt: f64, v: f64, a: f64, b: f64) -> f64 {
    let c = (v * v - vt * vt) / (2.0 * b) - d;
    if c >= 0.0 {
        return 0.0;
    }
    if a <= 0.0 {
        return physics::time_to_cover(-c, v, a);
    }
    // Distance covered plus braking distance afterwards equals d: a quadratic in time.
    let qa = 0.5 * a * (1.0 + a / b);
    let qb = v * (1.0 + a / b);
    (-qb + (qb * qb - 4.0 * qa * c).sqrt()) / (2.0 * qa)
}

impl Railway {
    /// A one-line dump of a train's internal state, for debugging.
    pub fn describe_train(&self, id: TrainId) -> String {
        let Some(Some(t)) = self.trains.get(id.index()) else { return String::new() };
        format!(
            "odo {} v {} a {} t0 {} t1 {} limit {} walk {:?} done {:?} route {:?} idx {} stop {} held {:?} gen {} status {:?} needs_plan {}",
            t.odo, t.v, t.a, t.t0, t.t1, t.limit, t.walk, t.walk_done, t.route, t.route_idx, t.route_stop, t.held, t.generation, t.status, t.needs_plan
        )
    }
}
