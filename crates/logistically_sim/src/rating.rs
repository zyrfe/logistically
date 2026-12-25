//! Tonnage ratings and running times: what a train's engine can take over each leg of its
//! service, and how long each leg should take it.
//!
//! An engine is rated as railways rated theirs: by the weight it can keep moving, at the
//! slow speed a loaded train climbs at, up the hardest place on the way (the ruling
//! grade), on the rails and in the cold of an ordinary winter's day. Trains are loaded to
//! the rating and no further, so that one which leaves can get there.
use serde::{Deserialize, Serialize};
use crate::trains::{Service, Stop};
use crate::{Outcome, Refusal, Simulation, TerminalId, TrainId};
use glam::DVec2;
use logistically_core::{CargoHold, CommodityId, Span};
use logistically_rail::physics::{self, Consist, Track};
use logistically_rail::{Call, Destination, Dir, EdgeId, EdgePass, Extent, KindId, TrackPos};

/// The hardest place on one leg, and what the engine can take over it.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Ruling {
    /// Rise over run, the way the train goes.
    pub grade: f64,
    pub at: DVec2,
    /// Tonnes behind the tender in ordinary winter weather: the rating.
    pub rated: f64,
    /// The same on a dry rail in summer: more than this stalls in any weather.
    pub best: f64,
}

/// How the railway says a leg would be run, with nothing else on the line.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct LegPlan {
    /// Seconds from setting out to coming to a stand.
    pub seconds: f64,
    /// Every stretch of track it is on and when, in seconds from setting out: what a
    /// booking of the line would claim.
    pub passes: Vec<EdgePass>,
    /// The track under the train when it sets out, and when it has come to a stand.
    pub starts: Vec<(EdgeId, f64, f64)>,
    pub stands: Vec<(EdgeId, f64, f64)>,
    /// Metres from its head to its tail.
    pub length: f64,
}

/// What is known of one leg of a service before it is run.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct LegWork {
    pub ruling: Option<Ruling>,
    pub plan: Option<LegPlan>,
}

/// One leg of a service as its train is rated over it.
#[derive(Clone, PartialEq, Debug)]
pub struct LegRating {
    pub from: TerminalId,
    pub to: TerminalId,
    /// The steepest pull on the way, counting curves, as rise over run; not above zero if
    /// the way is level or downhill all along.
    pub grade: f64,
    /// Tonnes the engine is rated to take behind the tender, wagons and loads together.
    pub tonnes: f64,
    /// Tonnes of that left for loads once the wagons are counted. Not above zero: it
    /// carries nothing on this leg.
    pub payload: f64,
}

/// What a train's engine can take over its service.
#[derive(Clone, PartialEq, Debug)]
pub struct RatingView {
    pub legs: Vec<LegRating>,
    /// Tonnes behind the tender now.
    pub behind: f64,
    /// Tonnes of that which are the wagons themselves.
    pub wagons: f64,
    /// "Rated at 163 t behind the tender from Thornhurst to Coldby (1.3% up): 88 t of
    /// wagons and 75 t of load."
    pub words: String,
}

impl Simulation {
    /// The weight of a train behind its tender: its wagons empty, and what they carry.
    fn behind_tender(&self, train: TrainId) -> (f64, f64) {
        let railway = &self.line.railway;
        let vehicles = railway.train_vehicles(train).unwrap_or_default();
        vehicles
            .iter()
            .filter_map(|v| railway.vehicle(*v))
            .filter_map(|v| Some((railway.kind(v.kind)?, &v.hold)))
            .filter(|(kind, _)| kind.hold.is_some())
            .fold((0.0, 0.0), |(tare, load), (kind, hold)| {
                (tare + kind.tare_tonnes, load + hold.tonnes(&self.catalog))
            })
    }

    /// A train's engine and tender alone.
    fn engine_of(&self, train: TrainId) -> Option<Consist> {
        let railway = &self.line.railway;
        let engine: Vec<(KindId, f64)> = railway
            .train_vehicles(train)?
            .iter()
            .filter_map(|v| railway.vehicle(*v))
            .filter(|v| railway.kind(v.kind).is_some_and(|k| k.hold.is_none()))
            .map(|v| (v.kind, 0.0))
            .collect();
        railway.consist(&engine).ok().filter(|c| c.max_effort > 0.0)
    }

    /// Tonnes behind the tender an engine can start, and keep moving at the speed it is
    /// rated at, up a grade.
    fn can_take(&self, engine: &Consist, grade: f64, curve: f64, adhesion: f64, resistance: f64) -> f64 {
        let rules = self.line.railway.rules();
        let track = Track { grade, curve, adhesion, resistance, ..Track::default() };
        [0.0, rules.starting_speed, self.rules.rating_speed]
            .into_iter()
            .map(|v| {
                // Resistance is so much for the train and so much for each kilogram.
                let of = |mass: f64| physics::resistance(&Consist { mass, ..*engine }, &track, v, rules);
                let (none, each) = (of(0.0), of(1.0) - of(0.0));
                if each <= 0.0 {
                    return f64::INFINITY;
                }
                ((physics::tractive_effort(engine, &track, v, rules) - none) / each - engine.mass) / 1000.0
            })
            .fold(f64::INFINITY, f64::min)
            .min(self.rules.rating_most)
    }

    /// The hardest pull between two terminals for a train's engine.
    fn ruling(&self, engine: &Consist, from: TerminalId, to: TerminalId) -> Option<Ruling> {
        let railway = &self.line.railway;
        let bends = railway.rules().curve_coefficient;
        let hard = self
            .way(from, to)?
            .iter()
            .filter_map(|s| {
                let edge = railway.network().edge(s.edge)?;
                Some((edge.grade(s.dir), bends / edge.spec.min_radius, s.edge, edge.length() / 2.0))
            })
            .max_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)))?;
        let (grade, curve, edge, middle) = hard;
        Some(Ruling {
            grade: grade + curve,
            at: self.line.point(&self.land, edge, middle)?,
            rated: self.can_take(engine, grade, curve, self.rules.rating_adhesion, self.rules.rating_resistance),
            best: self.can_take(engine, grade, curve, 1.0, 1.0),
        })
    }

    fn rulings(&self, train: TrainId, stops: &[Stop]) -> Vec<Option<Ruling>> {
        let Some(engine) = self.engine_of(train) else {
            return vec![None; stops.len()];
        };
        (0..stops.len())
            .map(|i| self.ruling(&engine, stops[i].terminal, stops[(i + 1) % stops.len()].terminal))
            .collect()
    }

    /// Whether a train could make a service, `extra` tonnes of wagons more behind it than
    /// it has now. Refuses if it could not get round empty on the best of days; else
    /// gives a warning if there is a leg it could not count on, or its load is too much
    /// for.
    pub(crate) fn check_weight(&self, train: TrainId, stops: &[Stop], extra: f64) -> Outcome<Option<String>> {
        let (wagons, load) = self.behind_tender(train);
        let wagons = wagons + extra;
        let name = format!("Train {}", train.0 + 1);
        let mut warning = None;
        let legs = self.rulings(train, stops).into_iter().enumerate();
        for (i, r) in legs.filter_map(|(i, r)| Some((i, r?))) {
            let from = &self.stations[stops[i].terminal.index()].name;
            let to = &self.stations[stops[(i + 1) % stops.len()].terminal.index()].name;
            let (up, place) = (percent(r.grade), self.beside(r.at));
            if wagons > r.best {
                return Err(Refusal::new(format!(
                    "{name} could not get from {from} to {to} even empty: up the {up} grade {place} its engine can take {:.0} t behind the tender at best, and its wagons alone weigh {wagons:.0} t. Give it fewer wagons, or lay an easier line.",
                    r.best.max(0.0)
                )));
            }
            if wagons > r.rated {
                warning.get_or_insert(format!(
                    "{name} is too long for the {up} grade {place}, on the way from {from} to {to}: its engine is rated at {:.0} t behind the tender there and its wagons alone weigh {wagons:.0} t. It will carry no freight that way, and may stall in frost or wet.",
                    r.rated.max(0.0)
                ));
            } else if wagons + load > r.rated {
                warning.get_or_insert(format!(
                    "{name} has {:.0} t behind the tender now, more than the {:.0} t its engine is rated at up the {up} grade {place}, on the way from {from} to {to}. It may stall there until it is unloaded.",
                    wagons + load,
                    r.rated
                ));
            }
        }
        Ok(warning)
    }

    /// Works out afresh what each leg of a train's service allows, and how long it
    /// should take. Called whenever the train, its stops or the track change.
    pub(crate) fn work_out_legs(&mut self, train: TrainId) {
        let Some(service) = self.services.get(&train) else {
            return;
        };
        let stops = service.stops.clone();
        let rulings = self.rulings(train, &stops);
        let mut plans = self.plan_legs(train, &stops, &rulings);
        let shut = self.line_is_shut();
        let service = self.services.get_mut(&train).expect("checked");
        // While the line is shut there is no way to plan by; the last plan still says best
        // how long the run takes once it is open.
        if service.legs.len() == plans.len() {
            for (plan, old) in plans.iter_mut().zip(&mut service.legs) {
                if plan.is_none() && shut {
                    *plan = old.plan.take();
                }
            }
        }
        service.legs = rulings.into_iter().zip(plans).map(|(ruling, plan)| LegWork { ruling, plan }).collect();
        service.planned_in_weather = self.weather.any();
    }

    pub(crate) fn work_out_all_legs(&mut self) {
        for train in self.services.keys().copied().collect::<Vec<_>>() {
            self.work_out_legs(train);
        }
    }

    /// Runs a service round on paper, each leg with the load to be expected on it: full
    /// wagons of the first thing they can take at each stop, up to the rating.
    fn plan_legs(&self, train: TrainId, stops: &[Stop], rulings: &[Option<Ruling>]) -> Vec<Option<LegPlan>> {
        let railway = &self.line.railway;
        let kinds: Vec<KindId> = railway
            .train_vehicles(train)
            .unwrap_or_default()
            .iter()
            .filter_map(|v| railway.vehicle(*v).map(|v| v.kind))
            .collect();
        let count = stops.len();
        let loads = self.expected_loads(&kinds, stops, rulings);
        let mut plans = vec![None; count];
        let mut place: Option<Extent> = None;
        // Round once and one leg more: where it stands at the first stop depends on
        // which way it came in.
        for k in 0..=count {
            let i = k % count;
            let vehicles: Vec<(KindId, f64)> = kinds.iter().copied().zip(loads[i].iter().copied()).collect();
            let Ok(consist) = railway.consist(&vehicles) else { return plans };
            let to = self.stations[stops[(i + 1) % count].terminal.index()].location;
            let from = place.take().or_else(|| self.stand_at(stops[i].terminal, consist.length));
            let call = Call { to: Destination::Location(to), stand: Span(0) };
            let under = |extent: &Extent| extent.intervals(railway.network()).collect::<Vec<_>>();
            let starts = from.as_ref().map(under).unwrap_or_default();
            let run = from.and_then(|from| railway.plan_run(&consist, &from, &[call]).ok());
            place = run.as_ref().and_then(|run| {
                let (mut head, last) = (run.calls.last()?.head, run.passes.last()?);
                // At the very end of an edge it may come out a hair past it.
                head.offset = head.offset.clamp(0.0, railway.network().edge(head.edge)?.length());
                railway
                    .standing_place(head, last.dir, consist.length)
                    .or_else(|_| railway.standing_place(head, last.dir.reverse(), consist.length))
                    .ok()
            });
            plans[i] = run.map(|run| {
                let head = run.calls.last().map(|call| (call.head.edge, call.head.offset, call.head.offset));
                let stands = place.as_ref().map_or_else(|| head.into_iter().collect(), under);
                LegPlan { seconds: run.duration(), passes: run.passes, starts, stands, length: consist.length }
            });
        }
        plans
    }

    /// Somewhere a train of this length could stand at a terminal.
    fn stand_at(&self, terminal: TerminalId, length: f64) -> Option<Extent> {
        let railway = &self.line.railway;
        let station = railway.network().location(self.stations[terminal.index()].location)?;
        station.stretches.iter().find_map(|&(edge, from, to)| {
            [(to, Dir::Forward), (from, Dir::Backward)]
                .into_iter()
                .find_map(|(offset, dir)| railway.standing_place(TrackPos { edge, offset }, dir, length).ok())
        })
    }

    /// Tonnes in each vehicle on each leg, once a service has been round and settled.
    fn expected_loads(&self, kinds: &[KindId], stops: &[Stop], rulings: &[Option<Ruling>]) -> Vec<Vec<f64>> {
        let specs: Vec<_> = kinds.iter().map(|k| self.line.railway.kind(*k)).collect();
        let tare: f64 = specs.iter().flatten().filter(|k| k.hold.is_some()).map(|k| k.tare_tonnes).sum();
        let mut aboard: Vec<Option<(CommodityId, f64)>> = vec![None; kinds.len()];
        let mut legs = vec![vec![0.0; kinds.len()]; stops.len()];
        for k in 0..2 * stops.len() {
            let i = k % stops.len();
            let station = &self.stations[stops[i].terminal.index()];
            for (vehicle, spec) in aboard.iter_mut().zip(&specs) {
                if stops[i].unload && vehicle.is_some_and(|(c, _)| station.store_for(c).is_some()) {
                    *vehicle = None;
                }
                let Some(spec) = spec.and_then(|k| k.hold.as_ref()).filter(|_| vehicle.is_none()) else { continue };
                let hold = CargoHold::new(spec.accepts, spec.max_tonnes, spec.max_cubic_metres);
                *vehicle = stops[i].load.iter().find_map(|&c| {
                    let room = hold.room_for(c, &self.catalog);
                    (room > 0.0).then(|| (c, room * self.catalog.get(c).tonnes_per_unit))
                });
            }
            // What is over the rating stays on the ground, from the last wagon forward.
            let most = rulings[i].map_or(f64::INFINITY, |r| r.rated) - tare;
            let mut over = aboard.iter().flatten().map(|l| l.1).sum::<f64>() - most.max(0.0);
            for (_, tonnes) in aboard.iter_mut().rev().flatten() {
                let cut = over.clamp(0.0, *tonnes);
                *tonnes -= cut;
                over -= cut;
            }
            legs[i] = aboard.iter().map(|l| l.map_or(0.0, |l| l.1)).collect();
        }
        legs
    }

    /// How much more may be loaded on a train at the stop it stands at, in tonnes, of
    /// something it will carry until a stop that takes it: the lowest rating on the way
    /// there, less what is behind the tender already.
    pub(crate) fn tonnage_left(&self, train: TrainId, c: CommodityId) -> f64 {
        let Some(service) = self.services.get(&train) else {
            return f64::INFINITY;
        };
        let (wagons, load) = self.behind_tender(train);
        self.lowest_rating(service, c) - wagons - load
    }

    fn lowest_rating(&self, service: &Service, c: CommodityId) -> f64 {
        let count = service.stops.len();
        let mut lowest = f64::INFINITY;
        for k in 0..count {
            let leg = (service.next + k) % count;
            if let Some(r) = service.legs.get(leg).and_then(|l| l.ruling) {
                lowest = lowest.min(r.rated);
            }
            let stop = &service.stops[(leg + 1) % count];
            if stop.unload && self.stations[stop.terminal.index()].store_for(c).is_some() {
                break;
            }
        }
        lowest
    }

    /// What a train's engine can take over each leg of its service. Nothing without a
    /// service, or if there is no way between its stops.
    pub fn tonnage_rating(&self, train: TrainId) -> Option<RatingView> {
        let service = self.services.get(&train)?;
        let (wagons, load) = self.behind_tender(train);
        let count = service.stops.len();
        let legs: Vec<LegRating> = service
            .legs
            .iter()
            .enumerate()
            .filter_map(|(i, leg)| {
                let r = leg.ruling?;
                Some(LegRating {
                    from: service.stops[i].terminal,
                    to: service.stops[(i + 1) % count].terminal,
                    grade: r.grade,
                    tonnes: r.rated.max(0.0),
                    payload: r.rated - wagons,
                })
            })
            .collect();
        let least = legs.iter().min_by(|a, b| a.tonnes.total_cmp(&b.tonnes))?;
        let name = |t: TerminalId| &self.stations[t.index()].name;
        let words = format!(
            "Rated at {:.0} t behind the tender from {} to {} ({} up): {wagons:.0} t of wagons and {}.",
            least.tonnes,
            name(least.from),
            name(least.to),
            percent(least.grade),
            if least.payload > 0.5 { format!("{:.0} t of load", least.payload) } else { "no load".into() },
        );
        Some(RatingView { behind: wagons + load, wagons, words, legs })
    }

    /// Why a train has come to a stand on a grade, for the log: the one thing a player
    /// cannot see by looking.
    pub(crate) fn why_stalled(&self, train: TrainId, edge: logistically_rail::EdgeId) -> String {
        let name = format!("Train {}", train.0 + 1);
        let railway = &self.line.railway;
        let (wagons, load) = self.behind_tender(train);
        let behind = wagons + load;
        let middle = railway.network().edge(edge).map_or(0.0, |e| e.length() / 2.0);
        let place = self.line.point(&self.land, edge, middle).map_or_else(String::new, |at| self.beside(at));
        let grade = railway.network().edge(edge).map_or(0.0, |e| e.grade(Dir::Forward).abs());
        let curve = railway.network().edge(edge).map_or(0.0, |e| railway.rules().curve_coefficient / e.spec.min_radius);
        let now = railway.network().condition(edge);
        let best =
            self.engine_of(train).map_or(0.0, |engine| self.can_take(&engine, grade, curve, 1.0, 1.0).max(0.0));
        if now.adhesion < 1.0 && behind <= best {
            let rail = if now.adhesion < self.rules.rating_adhesion { "ice on the rails" } else { "a wet or frosty rail" };
            return format!(
                "{name} has stalled on the {} grade {place}: its wheels slip on {rail}. It has {behind:.0} t behind the tender, and will try again until it can get up.",
                percent(grade)
            );
        }
        format!(
            "{name} has stalled on the {} grade {place}: it has {behind:.0} t behind the tender and its engine can take {best:.0} t there. It will not get up as it is: send it back down, or unload it.",
            percent(grade)
        )
    }
}

/// "1.3%".
pub(crate) fn percent(grade: f64) -> String {
    format!("{:.1}%", grade.max(0.0) * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_engine_is_rated_as_the_railways_of_the_time_rated_theirs() {
        let sim = Simulation::new(1870, 1870);
        let engine = sim.engine_of(sim.line.works_train.unwrap()).unwrap();
        let near = |got: f64, want: f64| assert!((got - want).abs() < 0.12 * want, "{got:.0} t, not about {want}");
        // On a dry rail: what the rail crate's own trials found.
        near(sim.can_take(&engine, 0.01, 0.0, 1.0, 1.0), 295.0);
        near(sim.can_take(&engine, 0.02, 0.0, 1.0, 1.0), 150.0);
        near(sim.can_take(&engine, 0.03, 0.0, 1.0, 1.0), 90.0);
        // Rated for winter it takes a third to a quarter less.
        let r = &sim.rules;
        for grade in [0.01, 0.02, 0.03] {
            let rated = sim.can_take(&engine, grade, 0.0, r.rating_adhesion, r.rating_resistance);
            let best = sim.can_take(&engine, grade, 0.0, 1.0, 1.0);
            assert!((0.6..0.8).contains(&(rated / best)), "{rated:.0} of {best:.0} t up {}", percent(grade));
        }
        assert!(sim.can_take(&engine, 0.0, 0.0, 1.0, 1.0) >= sim.rules.rating_most, "level track is no limit");
        assert!(sim.can_take(&engine, 0.12, 0.0, 1.0, 1.0) < 0.0, "it cannot get itself up a wall");
    }
}
