//! What the weather and the state of the road do to running, edge by edge: temporary speed
//! limits, closures, slippery rails, stiff going.
//!
//! The railway does not know why. Whoever does (the weather, a gang at work on the track)
//! sets an [`EdgeCondition`] on each edge that is not as usual, and changes it whenever it
//! changes. Trains already running take notice the next time the railway runs:
//!
//! - a lower speed limit is braked for at the ordinary rate, so a train already on the
//!   edge, or too close to be down to it in time, is over it for a little while;
//! - slippery rails and stiff going tell at once, and may stall a train; one that has
//!   stalled tries again as soon as they change;
//! - no route is laid over a closed edge. A running train with one ahead takes another
//!   way if there is one. If not it runs on as far as it can and stops short; one too
//!   close to stop runs through. A train that has not set out stays where it is
//!   (`TrainStatus::NoRoute`), and sets out when the line opens. A train standing on an
//!   edge when it closes may leave it.
use crate::network::{EPS, EdgeId, NetworkError};
use crate::railway::{LegEnd, RailError, Railway, TrainStatus};
use crate::route::Step;
use logistically_core::TrainId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// How running over an edge differs from usual. The default is as usual.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct EdgeCondition {
    /// m/s. A temporary limit; the edge's own still holds if it is lower.
    pub speed_limit: Option<f64>,
    /// Nothing may run on to it: drifted shut, washed out.
    pub closed: bool,
    /// Grip as a share of what it is on a dry rail. Working figures (Wellington 1887, par.
    /// 530, against one quarter dry): 0.8 for a moist or frosty rail; 0.4 where the wheels
    /// slip and go on slipping, which is the nearest he comes to ice.
    pub adhesion: f64,
    /// Rolling resistance as a multiple of the usual. Oil thickens in the cold: Wellington
    /// 1887 (par. 629) puts a loaded car at 5.5 to 6 lb a ton in winter against 4 in
    /// summer, so about 1.4.
    pub resistance: f64,
}

impl Default for EdgeCondition {
    fn default() -> Self {
        Self { speed_limit: None, closed: false, adhesion: 1.0, resistance: 1.0 }
    }
}

impl EdgeCondition {
    fn is_valid(&self) -> bool {
        let good = |x: f64| x.is_finite() && x > 0.0;
        self.speed_limit.is_none_or(good) && good(self.adhesion) && good(self.resistance)
    }
}

impl Railway {
    /// Sets how running over an edge differs from usual, replacing what was set before.
    /// `EdgeCondition::default()` puts it back as usual. Costs nothing if nothing changes.
    pub fn set_condition(&mut self, edge: EdgeId, condition: EdgeCondition) -> Result<(), RailError> {
        self.set_conditions([(edge, condition)])
    }

    /// Sets the conditions of many edges at once: cheaper than one at a time, since the
    /// trains are looked over once. If any is refused, none is set.
    pub fn set_conditions(
        &mut self,
        conditions: impl IntoIterator<Item = (EdgeId, EdgeCondition)>,
    ) -> Result<(), RailError> {
        let conditions: Vec<(EdgeId, EdgeCondition)> = conditions.into_iter().collect();
        for (edge, condition) in &conditions {
            self.net.edge(*edge).ok_or(NetworkError::NoSuchEdge)?;
            if !condition.is_valid() {
                return Err(NetworkError::BadMeasure.into());
            }
        }
        let mut changed = BTreeSet::new();
        for (edge, condition) in conditions {
            if self.net.condition(edge) != condition {
                self.net.set_condition(edge, condition);
                changed.insert(edge);
            }
        }
        if changed.is_empty() {
            return Ok(());
        }
        // Routes the dispatcher has worked out may no longer be the ones trains would take.
        self.needs.clear();
        let now = self.now;
        for i in 0..self.trains.len() {
            let Some(train) = &mut self.trains[i] else { continue };
            let ahead = |s: &Step| matches!(s, Step::Edge(de) if changed.contains(&de.edge));
            let touched = train.trail.iter().any(|(de, _)| changed.contains(&de.edge))
                || train.route.iter().skip(train.route_idx).any(ahead);
            let look = match train.status {
                TrainStatus::NoRoute => true,
                TrainStatus::Running | TrainStatus::Held | TrainStatus::Stalled => touched,
                _ => false,
            };
            if look {
                train.line_closed |= train.status != TrainStatus::NoRoute;
                self.schedule(TrainId(i as u32), now);
            }
        }
        Ok(())
    }

    /// Deals with a closed edge on the route of a train, if there is one ahead of it.
    pub(crate) fn meet_closure(&mut self, id: TrainId) {
        let train = self.trains[id.index()].as_ref().expect("live");
        if train.needs_plan || train.route.is_empty() {
            return;
        }
        // The odometer reading at which its head would enter the first closed edge. Past a
        // turn back, that is no nearer than the turn.
        let &(front, fs) = train.trail.front().expect("a placed train has a trail");
        let mut entry = fs + self.net.length(front);
        let mut turned = matches!(train.route.get(train.route_idx), Some(Step::Reverse));
        let mut shut = false;
        for step in train.route.iter().skip(train.route_idx + 1) {
            match step {
                Step::Reverse => turned = true,
                Step::Edge(de) if self.net.fast(de.edge).closed => {
                    shut = true;
                    break;
                }
                Step::Edge(de) if !turned => entry += self.net.length(*de),
                Step::Edge(_) => {}
            }
        }
        if !shut {
            return;
        }
        if train.v <= 0.0 {
            self.trains[id.index()].as_mut().expect("live").needs_plan = true;
            return;
        }
        if let Some(dest) = train.detour.or(train.destination)
            && self.plan_on_the_move(id, dest)
        {
            return;
        }
        // No other way: stop short, if there is still room to. If its reservation does not
        // reach so far, the interlocking will not let it.
        let train = self.trains[id.index()].as_ref().expect("live");
        if !turned && train.limit > entry + EPS && self.stopping_point(id) <= entry {
            self.release_beyond(id, entry);
            self.trains[id.index()].as_mut().expect("live").walk_done = Some(LegEnd::Stop);
        }
    }
}
