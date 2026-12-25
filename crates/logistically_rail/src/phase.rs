//! Choosing how a train runs next: one phase of constant acceleration, ended where
//! something changes.
//!
//! Nothing here moves a train or touches the interlocking. It is told where the train is,
//! its route and how far it may go, and answers with the next phase. The real movement
//! (`crate::movement`) and the planner (`crate::plan`) both ask it, which is why a plan
//! and the run it describes agree.
//!
//! There are two ways of choosing. The first version looks at a train as seldom as it can,
//! and lets edges go by within a phase: up to two minutes' running on a hill before the
//! hill is felt. Close running (`Rules::close_running`, or any `EdgeCondition` in force)
//! ends a phase wherever the track under the train has changed enough to matter.
use crate::Rules;
use crate::network::{DirEdge, EPS, EdgeFast, Network};
use crate::physics::{self, Consist, Track};
use crate::route::Step;
use std::collections::VecDeque;

/// A train on its way, as far as choosing its next phase goes.
pub(crate) struct Motion<'a> {
    pub net: &'a Network,
    pub rules: &'a Rules,
    pub consist: &'a Consist,
    /// Edges under the train, head first, with the odometer reading at the start of each.
    pub trail: &'a VecDeque<(DirEdge, f64)>,
    pub route: &'a [Step],
    /// The route step the head is on.
    pub route_idx: usize,
    pub odo: f64,
    pub v: f64,
    /// Odometer reading the head may not pass.
    pub limit: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Phase {
    /// It cannot move, or cannot keep moving, here.
    Stalled,
    /// Run from speed `v` at constant acceleration `a` for `dt` seconds.
    Run { v: f64, a: f64, dt: f64 },
}

/// Odometer reading and speed `dt` seconds into a phase.
pub(crate) fn glide(odo: f64, v: f64, a: f64, limit: f64, mut dt: f64) -> (f64, f64) {
    if a < 0.0 {
        dt = dt.min(v / -a);
    }
    ((odo + v * dt + 0.5 * a * dt * dt).min(limit.max(odo)), (v + a * dt).max(0.0))
}

/// What a train followed closely has to reckon with ahead of it.
struct Outlook {
    /// The fastest it may go now.
    vlim: f64,
    /// The rate it can count on braking at: the least anywhere under it or as far ahead
    /// as it looks.
    b: f64,
    /// Slower stretches ahead, each slower than the one before: distance, speed, and the
    /// braking rate to count on up to there.
    slower: [(f64, f64, f64); MAX_TARGETS],
    n_slower: usize,
    /// Distance to the first edge ahead on which it could not keep up `vlim`.
    steep_at: f64,
}

impl Motion<'_> {
    fn close(&self) -> bool {
        self.rules.close_running || self.net.has_conditions()
    }

    /// The next phase. `open` if more track may be had beyond the limit, which the train
    /// then asks for in good time; `retry_in` is when to look again in any case.
    pub fn next_phase(&self, open: bool, retry_in: f64) -> Phase {
        let track = self.track();
        if self.close() { self.close_phase(&track, open, retry_in) } else { self.coarse_phase(&track, open, retry_in) }
    }

    /// The fastest the train may go now, and the rate it can count on braking at.
    pub fn pace(&self) -> (f64, f64) {
        if self.close() {
            let o = self.outlook();
            return (o.vlim, o.b);
        }
        let track = self.track();
        (track.speed_limit.min(self.consist.max_speed), physics::train_braking(self.consist, &track, self.rules))
    }

    /// The track under the train, taken together.
    fn track(&self) -> Track {
        let tail = self.odo - self.consist.length;
        let mut t = Track { speed_limit: f64::INFINITY, adhesion: f64::INFINITY, resistance: 0.0, ..Track::default() };
        let mut total = 0.0;
        for &(de, s) in self.trail {
            let e = self.net.fast(de.edge);
            let w = ((self.odo - s).min(e.length) - (tail - s).max(0.0)).max(0.0);
            t.grade += e.grade(de.dir) * w;
            t.curve += self.rules.curve_coefficient * e.curvature * w;
            t.speed_limit = t.speed_limit.min(e.speed_limit);
            t.adhesion = t.adhesion.min(e.adhesion);
            t.resistance += (e.resistance - 1.0) * w;
            total += w;
        }
        if total > EPS {
            t.grade /= total;
            t.curve /= total;
            t.resistance /= total;
        }
        // Summed as the difference from usual, so that usual comes out as exactly one.
        t.resistance += 1.0;
        t
    }

    /// One edge on its own, as if the whole train were on it.
    fn track_of(&self, de: DirEdge, e: &EdgeFast) -> Track {
        Track {
            grade: e.grade(de.dir),
            curve: self.rules.curve_coefficient * e.curvature,
            speed_limit: e.speed_limit,
            adhesion: e.adhesion,
            resistance: e.resistance,
        }
    }

    /// Whether the train could keep up speed `v` with all of it on this track.
    fn holds(&self, track: &Track, v: f64) -> bool {
        physics::acceleration(self.consist, track, v, self.rules) >= 0.0
    }

    fn outlook(&self) -> Outlook {
        let (c, rules) = (self.consist, self.rules);
        let mut o = Outlook {
            vlim: f64::INFINITY,
            b: f64::INFINITY,
            slower: [(0.0, 0.0, 0.0); MAX_TARGETS],
            n_slower: 0,
            steep_at: f64::INFINITY,
        };
        // Speed is held to the lowest limit, and braking to the steepest fall, under any
        // part of the train.
        for &(de, _) in self.trail {
            let track = self.track_of(de, &self.net.fast(de.edge));
            o.vlim = o.vlim.min(physics::line_speed(c, &track, rules));
            o.b = o.b.min(physics::train_braking(c, &track, rules));
        }
        let mut slowest = o.vlim;
        let fastest = o.vlim.max(self.v);
        let &(front, fs) = self.trail.front().expect("a placed train has a trail");
        let mut s = fs + self.net.length(front) - self.odo;
        for step in self.route.iter().skip(self.route_idx + 1) {
            let Step::Edge(de) = step else { break };
            // As far as a phase could take it, and to stop from there.
            if s > fastest * rules.cruise_step + physics::braking_distance(fastest, o.b) + rules.sighting {
                break;
            }
            let e = self.net.fast(de.edge);
            let track = self.track_of(*de, &e);
            let lim = physics::line_speed(c, &track, rules);
            if lim < slowest {
                slowest = lim;
                if o.n_slower < MAX_TARGETS {
                    o.slower[o.n_slower] = (s, lim, o.b);
                    o.n_slower += 1;
                } else {
                    // No room: be down to this speed early, at the last place kept.
                    o.slower[MAX_TARGETS - 1].1 = lim;
                }
            }
            if o.steep_at.is_infinite() && !self.holds(&track, o.vlim) {
                o.steep_at = s;
            }
            o.b = o.b.min(physics::train_braking(c, &track, rules));
            s += e.length;
        }
        o
    }

    /// The rate the train can count on braking at to stop at its limit: the least under it
    /// or on the way there.
    fn braking_to_limit(&self) -> f64 {
        let rate = |de: DirEdge| {
            physics::train_braking(self.consist, &self.track_of(de, &self.net.fast(de.edge)), self.rules)
        };
        let mut b = self.trail.iter().map(|&(de, _)| rate(de)).fold(f64::INFINITY, f64::min);
        let &(front, fs) = self.trail.front().expect("a placed train has a trail");
        let mut s = fs + self.net.length(front);
        for step in self.route.iter().skip(self.route_idx + 1) {
            let Step::Edge(de) = step else { break };
            if s >= self.limit {
                break;
            }
            b = b.min(rate(*de));
            s += self.net.length(*de);
        }
        b
    }

    fn close_phase(&self, track: &Track, open: bool, retry_in: f64) -> Phase {
        let (c, rules, v) = (self.consist, self.rules, self.v);
        let o = self.outlook();
        let vlim = o.vlim;
        let stop = (self.limit - self.odo, 0.0, self.braking_to_limit());
        let slower = &o.slower[..o.n_slower];

        // Brake, if the time has come to for anything ahead: hardest need first.
        let mut brake: Option<(f64, f64)> = None;
        for &(d, vt, b) in slower.iter().chain([&stop]) {
            if v > vt + 1e-6 {
                let mut need = (v * v - vt * vt) / (2.0 * d.max(1e-3));
                if need < b * 0.98 {
                    continue;
                }
                if vt > 0.0 {
                    // A restriction put on close ahead of a train is run into a little
                    // fast: brakes do no better for being wanted sooner.
                    need = need.min(b);
                }
                if brake.is_none_or(|(n, _)| need > n) {
                    brake = Some((need, vt));
                }
            }
        }
        if let Some((need, vt)) = brake {
            let dt = ((v - vt) / need).min(rules.cruise_step).max(rules.min_step);
            return Phase::Run { v, a: -need, dt };
        }
        if v > vlim + 0.01 {
            let dt = ((v - vlim) / o.b).min(rules.cruise_step).max(rules.min_step);
            return Phase::Run { v, a: -o.b, dt };
        }

        // Effort and resistance change with speed, so take the mean of the acceleration
        // now and at the speed a full speed step later (Heun's method).
        let a_now = physics::acceleration(c, track, v, rules);
        let mut a = a_now;
        if a_now.abs() > 1e-9 {
            let step = (rules.speed_step / a_now.abs()).min(rules.cruise_step);
            let v_next = (v + a_now * step).clamp(0.0, vlim);
            let mean = 0.5 * (a_now + physics::acceleration(c, track, v_next, rules));
            if mean * a_now > 0.0 {
                a = mean;
            }
        }
        let mut v_set = v;
        let cruising = v >= vlim - 0.01 && a >= 0.0;
        if cruising {
            a = 0.0;
            v_set = vlim;
        }
        if v_set <= rules.standstill && (a <= 0.0 || physics::cannot_start(c, track, rules)) {
            return Phase::Stalled;
        }
        let mut dt = if a == 0.0 { rules.cruise_step } else { (rules.speed_step / a.abs()).min(rules.cruise_step) };
        if a > 0.0 {
            dt = dt.min((vlim - v_set) / a);
        } else if a < 0.0 {
            dt = dt.min(v_set / -a);
        }
        dt = dt.min(retry_in);

        // Where the track under the train will have changed enough to look again.
        let &(front, fs) = self.trail.front().expect("a placed train has a trail");
        let &(back, bs) = self.trail.back().expect("a placed train has a trail");
        let fronts = self.track_of(front, &self.net.fast(front.edge));
        let backs = self.track_of(back, &self.net.fast(back.edge));
        let tail_clears = bs + self.net.length(back) - (self.odo - c.length);
        let mut change = f64::INFINITY;
        let held_everywhere =
            || self.trail.iter().all(|&(de, _)| self.holds(&self.track_of(de, &self.net.fast(de.edge)), vlim));
        if cruising && held_everywhere() {
            // It can keep this speed up over all it stands on: only a hill it cannot
            // take at speed matters.
            change = o.steep_at;
        } else {
            change = change.min(fs + self.net.length(front) - self.odo);
            if self.trail.len() > 1 {
                change = change.min(tail_clears);
                let rate = (fronts.grade + fronts.curve - backs.grade - backs.curve).abs() / c.length;
                change = change.min(rules.grade_step / rate);
            }
        }
        if self.trail.len() > 1 && vlim < c.max_speed && physics::line_speed(c, &backs, rules) <= vlim + 1e-9 {
            // The tail is what holds it to this speed.
            change = change.min(tail_clears);
        }
        // Just over the line, so that the train is seen to have crossed it.
        dt = dt.min(physics::time_to_cover(change + 2.0 * EPS, v_set, a));

        if open {
            // Ask for more track while there is still room to run at speed.
            let ask = self.limit - self.odo - physics::braking_distance(vlim, o.b) - rules.sighting;
            if ask > 0.0 {
                dt = dt.min(physics::time_to_cover(ask, v_set, a));
            }
        }
        for &(d, vt, b) in slower.iter().chain([&stop]) {
            dt = dt.min(time_to_braking_point(d, vt, v_set, a, b));
        }
        Phase::Run { v: v_set, a, dt: if dt.is_finite() { dt.max(rules.min_step) } else { rules.cruise_step } }
    }

    /// The first version's choice, kept as it was.
    fn coarse_phase(&self, track: &Track, open: bool, retry_in: f64) -> Phase {
        let (net, rules) = (self.net, self.rules);
        let c = *self.consist;
        let v = self.v;
        let odo = self.odo;
        let b = physics::train_braking(&c, track, rules);
        let vlim = track.speed_limit.min(c.max_speed);
        let look = physics::braking_distance(v.max(vlim), b) + rules.sighting;
        // Places ahead where the speed must be down to something: the limit of
        // authority (zero), and the start of slower edges.
        // A cruising phase runs at most this far.
        let horizon = look.max(vlim * rules.cruise_step);
        let mut targets = [(0.0, 0.0); MAX_TARGETS];
        targets[0] = (self.limit - odo, 0.0);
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
        let &(fde, fs) = self.trail.front().expect("a placed train has a trail");
        let mut s = fs + net.length(fde);
        for step in self.route.iter().skip(self.route_idx + 1) {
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
            let a_now = physics::acceleration(&c, track, v, rules);
            let acc = if a_now.abs() > 1e-9 {
                let step = (rules.speed_step / a_now.abs()).min(rules.cruise_step);
                let v_next = (v + a_now * step).clamp(0.0, vlim);
                0.5 * (a_now + physics::acceleration(&c, track, v_next, rules))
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
            if v_set <= rules.standstill && (a <= 0.0 || physics::cannot_start(&c, track, rules)) {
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
            if self.trail.len() > 1 {
                let &(tde, ts) = self.trail.back().expect("non-empty");
                let e = net.fast(tde.edge);
                if e.speed_limit < c.max_speed && e.speed_limit <= track.speed_limit + 1e-9 {
                    best = best.min(physics::time_to_cover(ts + e.length - tail, v_set, a));
                }
            }
            best = best.min(retry_in);
            if open {
                // Ask for more track while there is still room to run at speed.
                let ask = self.limit - odo - physics::braking_distance(vlim, b) - rules.sighting;
                if ask > 0.0 {
                    best = best.min(physics::time_to_cover(ask, v_set, a));
                }
            }
            for &(d, vt) in targets {
                best = best.min(time_to_braking_point(d, vt, v_set, a, b));
            }
            dt = best;
        }
        if stalled {
            return Phase::Stalled;
        }
        Phase::Run { v: v_set, a, dt: if dt.is_finite() { dt.max(rules.min_step) } else { rules.cruise_step } }
    }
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
