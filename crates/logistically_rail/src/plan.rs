//! When a train would be where: a run worked out in advance, without moving anything.
//!
//! The plan is made by running a train that is not there: the same search for a route, the
//! same physics, speed limits and conditions, and the same choice of phases
//! (`crate::phase`) as the real movement, but with the line to itself. So it agrees with
//! what a lone train then does, as long as the conditions, the track and the load stay as
//! they were when it was planned. It knows nothing of other trains, or of standing wagons
//! beyond steering round them where it can: whoever books track with it settles that.
//!
//! Turning a train round takes no time here because it takes none in the real movement.
use crate::extent::{Extent, Piece};
use crate::interlock::trail_on;
use crate::movement::find_way;
use crate::network::{Dir, DirEdge, EPS, EdgeId, TrackPos};
use crate::phase::{self, Motion, Phase};
use crate::physics::{self, Consist};
use crate::railway::{Destination, RailError, Railway};
use crate::route::{Router, Start, Step};
use logistically_core::{Span, TrainId};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Somewhere a planned train is to stop, and how long it stands there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Call {
    pub to: Destination,
    pub stand: Span,
}

/// A train's time on one edge, in seconds after it sets out.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct EdgePass {
    pub edge: EdgeId,
    /// Which way it ran on to it.
    pub dir: Dir,
    /// When its head came on to the edge; zero if it began there.
    pub enter: f64,
    /// When its tail left; none if it is still there at the end of the plan.
    pub clear: Option<f64>,
}

/// A stop, in seconds after the train sets out.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CallTimes {
    pub arrive: f64,
    pub depart: f64,
    /// Where its head stands.
    pub head: TrackPos,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RunPlan {
    /// Every edge the train was on, in the order it came to them. An edge it left and came
    /// back to is there twice; one it turned round on without leaving is there once.
    pub passes: Vec<EdgePass>,
    /// One for each call asked for.
    pub calls: Vec<CallTimes>,
}

impl RunPlan {
    /// Seconds from setting out to arriving at the last call.
    pub fn duration(&self) -> f64 {
        self.calls.last().map_or(0.0, |c| c.arrive)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PlanError {
    /// The train, or the place it starts from, is no good.
    Rail(RailError),
    /// There is no way to this call (counted from zero), or none that is open.
    NoRoute { call: usize },
    /// The train is too heavy to get over this edge: it comes to a stand there so many
    /// seconds after it sets out.
    Stalls { edge: EdgeId, at: f64 },
    /// Picking up vehicles would change the train, which a plan cannot follow.
    Couples { call: usize },
}

impl From<RailError> for PlanError {
    fn from(e: RailError) -> Self {
        PlanError::Rail(e)
    }
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for PlanError {}

/// Times a train may look for its way to one call before it is taken to be going round in
/// circles. (It looks again after every turn on the way.)
const MAX_SEARCHES: usize = 64;

/// A train that is not there.
struct Ghost {
    consist: Consist,
    trail: VecDeque<(DirEdge, f64)>,
    odo: f64,
    v: f64,
    t: f64,
    passes: Vec<EdgePass>,
    /// Which pass each edge of `trail` is.
    on: VecDeque<usize>,
}

impl Railway {
    /// Plans a run for a train of `consist` from a stand on `from`
    /// ([`Railway::standing_place`]), stopping at each call in turn. Conditions are taken as
    /// they are now, and hold for the whole run.
    pub fn plan_run(&self, consist: &Consist, from: &Extent, calls: &[Call]) -> Result<RunPlan, PlanError> {
        if from.pieces.is_empty() || (from.length() - consist.length).abs() > 1e-3 {
            return Err(RailError::DoesNotFit.into());
        }
        let trail = trail_on(&self.net, from, consist.length);
        let passes: Vec<EdgePass> =
            from.pieces.iter().map(|p| EdgePass { edge: p.de.edge, dir: p.de.dir, enter: 0.0, clear: None }).collect();
        let on = (0..passes.len()).rev().collect();
        let mut ghost = Ghost { consist: *consist, trail, odo: consist.length, v: 0.0, t: 0.0, passes, on };
        let mut router = Router::default();
        let mut times = Vec::with_capacity(calls.len());
        for (k, call) in calls.iter().enumerate() {
            if matches!(call.to, Destination::Couple(_)) {
                return Err(PlanError::Couples { call: k });
            }
            self.send(&mut ghost, &mut router, call.to, k)?;
            let &(de, s) = ghost.trail.front().expect("a train stands somewhere");
            let offset = self.net.edge(de.edge).map_or(0.0, |e| e.offset(de.dir, ghost.odo - s));
            let arrive = ghost.t;
            ghost.t += (call.stand.0 as f64).max(0.0);
            times.push(CallTimes { arrive, depart: ghost.t, head: TrackPos { edge: de.edge, offset } });
        }
        Ok(RunPlan { passes: ghost.passes, calls: times })
    }

    /// Plans a run for a train that is standing now, from where it stands.
    pub fn plan_train_run(&self, id: TrainId, calls: &[Call]) -> Result<RunPlan, PlanError> {
        let consist = self.train_consist(id).ok_or(RailError::NoSuchTrain)?;
        if self.train_speed(id).is_none_or(|v| v > 1e-6) {
            return Err(RailError::NotStopped.into());
        }
        let extent = self.train_extent(id).ok_or(RailError::NoSuchTrain)?;
        self.plan_run(&consist, &extent, calls)
    }

    /// Runs the train to one call.
    fn send(&self, g: &mut Ghost, router: &mut Router, dest: Destination, call: usize) -> Result<(), PlanError> {
        let targets = self.targets(dest);
        'search: for _ in 0..MAX_SEARCHES {
            let &(hde, hs) = g.trail.front().expect("a train stands somewhere");
            let &(tde, ts) = g.trail.back().expect("a train stands somewhere");
            let hpos = g.odo - hs;
            let tpos = (g.odo - g.consist.length - ts).max(0.0);
            if targets.iter().any(|&(de, stop)| de == hde && (stop - hpos).abs() < 0.5) {
                return Ok(());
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
            let route =
                find_way(router, &self.net, &self.rules, &self.units, &starts, &targets, &g.consist, dest, None)
                    .ok_or(PlanError::NoRoute { call })?;
            let mut idx = 0;
            if route.steps.first() == Some(&Step::Reverse) {
                self.turn(g);
                idx = 1;
            }
            // How far it runs before it stops: to the place, or to the end of the edge it
            // turns back on.
            let mut limit = g.trail.front().expect("a train stands somewhere").1;
            for (k, step) in route.steps.iter().enumerate().skip(idx) {
                let Step::Edge(de) = step else {
                    self.run(g, &route.steps, idx, limit)?;
                    self.turn(g);
                    // As the real train does, look for the way on from here afresh.
                    continue 'search;
                };
                limit += if k + 1 == route.steps.len() { route.stop } else { self.net.length(*de) };
            }
            return self.run(g, &route.steps, idx, limit.max(g.odo));
        }
        Err(PlanError::NoRoute { call })
    }

    /// Runs the train along `route` from step `idx`, where its head is, to a stand at
    /// odometer reading `limit`.
    fn run(&self, g: &mut Ghost, route: &[Step], mut idx: usize, limit: f64) -> Result<(), PlanError> {
        while g.v > 0.0 || g.odo < limit - 1e-3 {
            let motion = Motion {
                net: &self.net,
                rules: &self.rules,
                consist: &g.consist,
                trail: &g.trail,
                route,
                route_idx: idx,
                odo: g.odo,
                v: g.v,
                limit,
            };
            let Phase::Run { v, a, dt } = motion.next_phase(false, f64::INFINITY) else {
                let edge = g.trail.front().expect("a train stands somewhere").0.edge;
                return Err(PlanError::Stalls { edge, at: g.t });
            };
            let (odo, end_v) = phase::glide(g.odo, v, a, limit, dt);
            // When, in this phase, the head has covered so many metres.
            let when = |mark: f64| g.t + physics::time_to_cover(mark - g.odo, v, a).min(dt);
            while let Some(&(de, s)) = g.trail.front() {
                let end = s + self.net.length(de);
                let Some(&Step::Edge(next)) = route.get(idx + 1) else { break };
                if odo <= end + EPS {
                    break;
                }
                idx += 1;
                g.trail.push_front((next, end));
                g.on.push_front(g.passes.len());
                g.passes.push(EdgePass { edge: next.edge, dir: next.dir, enter: when(end), clear: None });
            }
            while g.trail.len() > 1 {
                let &(de, s) = g.trail.back().expect("not empty");
                let end = s + self.net.length(de);
                if end > odo - g.consist.length + EPS {
                    break;
                }
                g.trail.pop_back();
                let pass = g.on.pop_back().expect("one for each edge of the trail");
                g.passes[pass].clear = Some(when(end + g.consist.length));
            }
            g.t += dt;
            g.odo = odo;
            g.v = if end_v < 1e-6 { 0.0 } else { end_v };
        }
        Ok(())
    }

    /// Turns the standing train round in place.
    fn turn(&self, g: &mut Ghost) {
        let tail = g.odo - g.consist.length;
        let pieces = g
            .trail
            .iter()
            .rev()
            .map(|&(de, s)| Piece { de, from: (tail - s).max(0.0), to: (g.odo - s).min(self.net.length(de)) })
            .collect();
        g.trail = trail_on(&self.net, &Extent { pieces }.reversed(&self.net), g.odo);
        g.on = std::mem::take(&mut g.on).into_iter().rev().collect();
    }
}
