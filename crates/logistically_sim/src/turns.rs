//! Every turn a train makes round its service: when it was booked, when it ran, what it
//! carried, and from those how long a turn takes and how well the train keeps time.
use crate::timetable::{Timetable, span_words};
use crate::bookings::Working;
use crate::trains::{Phase, Service};
use crate::views::Amount;
use crate::{Simulation, TerminalId, TrainId};
use logistically_core::{CommodityId, GameTime, Span, TimeOfDay, VehicleId};
use logistically_rail::KindId;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// One call of one turn.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Call {
    pub terminal: TerminalId,
    pub booked_arrival: Option<GameTime>,
    pub booked_departure: Option<GameTime>,
    pub arrived: Option<GameTime>,
    /// When there was nothing left to do for it but wait: for goods, or for its time.
    pub ready: Option<GameTime>,
    pub left: Option<GameTime>,
    /// Seconds that waiting in loops added on the way here, stopping and starting included.
    pub waited: i64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TurnState {
    /// The train is out on it now.
    Running,
    Finished,
    /// Booked, but not begun when the next was due.
    Dropped,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Turn {
    /// When its timetable had it leave the first stop. A train without one has turns
    /// too, which nobody booked.
    pub booked: Option<GameTime>,
    pub state: TurnState,
    /// The first stop, the others in turn, and the first again. Empty if dropped.
    pub calls: Vec<Call>,
    pub carried: Vec<(CommodityId, f64)>,
    /// The train was sent to collect wagons on the way: no guide to how long turns take.
    pub disturbed: bool,
    /// The track it had booked.
    pub working: Option<Arc<Working>>,
}

impl Turn {
    pub fn dropped(booked: GameTime) -> Turn {
        Turn { booked: Some(booked), state: TurnState::Dropped, calls: Vec::new(), carried: Vec::new(), disturbed: false, working: None }
    }

    /// When it was booked or, failing that, began.
    pub fn time(&self) -> Option<GameTime> {
        self.booked.or_else(|| self.calls.first()?.left)
    }

    /// How late it left its first stop.
    fn late(&self) -> Option<Span> {
        Some(self.calls.first()?.left? - self.booked?)
    }
}

/// The run from one stop to the next, and the standing there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Leg {
    pub run: Span,
    pub stand: Span,
    measured: bool,
}

/// How long a turn takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TurnTime {
    /// On the move. Time held for other trains is left out.
    pub running: Span,
    /// Standing at the stops along the way.
    pub standing: Span,
    /// Standing at the first stop before it could leave again.
    pub turnround: Span,
    /// Whether every part of it is measured from turns the train has made. If not, some
    /// or all of it is reckoned from the train, its load and the track.
    pub measured: bool,
}

impl TurnTime {
    /// From leaving the first stop to being back at it.
    pub fn away(&self) -> Span {
        self.running + self.standing
    }
}

impl Service {
    /// The turn the train is out on.
    pub fn running(&self) -> Option<&Turn> {
        self.turns.iter().rev().find(|t| t.state == TurnState::Running)
    }

    pub fn running_mut(&mut self) -> Option<&mut Turn> {
        self.turns.iter_mut().rev().find(|t| t.state == TurnState::Running)
    }

    /// The time before which it may not leave the stop it is bound for or standing at,
    /// if its timetable gives one.
    pub fn leaves_at(&self) -> Option<GameTime> {
        let booked = self.booked.as_ref()?;
        if self.next == 0 {
            return Some(booked.due);
        }
        let after = booked.table.not_before.get(self.next).copied().flatten()?;
        Some(self.running()?.booked? + after)
    }

    /// The record of the call it is making. A call at the first stop ends the turn
    /// before it.
    fn call_here(&mut self) -> Option<&mut Call> {
        if self.next == 0 {
            self.turns.iter_mut().rev().find(|t| t.state == TurnState::Finished)?.calls.last_mut()
        } else {
            let next = self.next;
            self.running_mut()?.calls.get_mut(next)
        }
    }

    pub fn disturbed(&mut self) {
        if let Some(turn) = self.running_mut() {
            turn.disturbed = true;
        }
    }

    /// Counts goods put aboard toward the turn they will be carried on.
    pub fn count_aboard(&mut self, commodity: CommodityId, quantity: f64) {
        let list = if self.next == 0 {
            &mut self.aboard
        } else if let Some(turn) = self.running_mut() {
            &mut turn.carried
        } else {
            return;
        };
        match list.iter_mut().find(|(c, _)| *c == commodity) {
            Some((_, q)) => *q += quantity,
            None => list.push((commodity, quantity)),
        }
    }
}

impl Simulation {
    /// A train has come to a stand at the stop it was bound for. Returns when.
    pub(crate) fn note_arrival(&mut self, train: TrainId, now: GameTime) -> GameTime {
        let service = self.services.get_mut(&train).expect("only called for a service");
        let at = service.arrived.take().unwrap_or(now);
        let count = service.stops.len();
        let terminal = service.stops[service.next].terminal;
        let before = service.stops[(service.next + count - 1) % count].terminal;
        if service.next == 0 {
            if let Some(turn) = service.running_mut() {
                turn.state = TurnState::Finished;
                if let Some(call) = turn.calls.last_mut() {
                    call.arrived = Some(at);
                }
            }
        } else if let Some(call) = service.call_here() {
            call.arrived = Some(at);
        }
        self.record_arrival(train, terminal, at);
        if self.services[&train].next == 0 {
            self.keep_bookings_true(train);
        }
        // It came from the stop before, unless it was only just given this service.
        let came = self.services[&train].turns.iter().any(|t| t.state != TurnState::Dropped);
        if came {
            self.run_was_cleared(before, terminal);
        }
        at
    }

    /// A train is about to leave the stop it stands at. From the first stop, this
    /// begins a turn.
    pub(crate) fn note_departure(&mut self, train: TrainId, now: GameTime) {
        self.record_departure(train, now);
        let calendar = self.calendar();
        let old = now + Span::days(-self.rules.graph_days);
        let keep = self.rules.turns_judged.max(self.rules.punctuality_turns);
        let service = self.services.get_mut(&train).expect("only called for a service");
        if service.next != 0 {
            if let Some(call) = service.call_here() {
                call.left = Some(now);
            }
            return;
        }
        let working = service.booked.as_ref().and_then(|b| b.working(&calendar, b.due));
        let due = service.booked.as_mut().map(|b| {
            let due = b.due;
            b.move_on(&calendar);
            due
        });
        let carried = std::mem::take(&mut service.aboard);
        let mut calls = match due {
            Some(due) => self.booked_calls(train, due),
            None => self.unbooked_calls(train),
        };
        calls[0].left = Some(now);
        let service = self.services.get_mut(&train).expect("checked");
        service.turns.push_back(Turn { booked: due, state: TurnState::Running, calls, carried, disturbed: false, working });
        while service.turns.len() > keep && service.turns[0].time().is_none_or(|t| t < old) {
            service.turns.pop_front();
        }
    }

    /// Notes which trains have just run out of anything to do at their stops but wait,
    /// from the wagons worked this step.
    pub(crate) fn note_ready(&mut self, now: GameTime, worked: impl Iterator<Item = (TrainId, VehicleId)>) {
        let mut busy: Vec<TrainId> = Vec::new();
        for (train, vehicle) in worked {
            if let Some(s) = self.services.get(&train)
                && !s.idle.contains(&vehicle)
                && !s.done.contains(&vehicle)
            {
                busy.push(train);
            }
        }
        for (train, service) in &mut self.services {
            if service.phase == Phase::Loading
                && !busy.contains(train)
                && let Some(call) = service.call_here()
            {
                call.ready.get_or_insert(now);
            }
        }
    }

    fn unbooked_calls(&self, train: TrainId) -> Vec<Call> {
        let stops = &self.services[&train].stops;
        stops
            .iter()
            .chain(stops.first())
            .map(|s| Call { terminal: s.terminal, booked_arrival: None, booked_departure: None, arrived: None, ready: None, left: None, waited: 0 })
            .collect()
    }

    /// The calls of a turn leaving the first stop at `due`, each at the time it should
    /// be made going by how long turns take.
    pub(crate) fn booked_calls(&self, train: TrainId, due: GameTime) -> Vec<Call> {
        let mut calls = self.unbooked_calls(train);
        calls[0].booked_departure = Some(due);
        // As the track is booked, if it is.
        if let Some(working) =
            self.services[&train].booked.as_ref().and_then(|b| b.working(&self.calendar(), due))
            && working.calls.len() == calls.len()
        {
            let last = calls.len() - 1;
            for (i, (call, times)) in calls.iter_mut().zip(&working.calls).enumerate().skip(1) {
                call.booked_arrival = Some(due + Span(times.0));
                call.booked_departure = (i < last).then_some(due + Span(times.1));
            }
            return calls;
        }
        let holds = self.services[&train].booked.as_ref().map_or(&[][..], |b| &b.table.not_before);
        let last = calls.len() - 1;
        let mut left = due;
        for (i, leg) in (1..).zip(self.legs(train).unwrap_or_default()) {
            let arrival = left + leg.run;
            calls[i].booked_arrival = Some(arrival);
            if i < last {
                left = arrival + leg.stand;
                if let Some(hold) = holds.get(i).copied().flatten() {
                    left = left.max(due + hold);
                }
                calls[i].booked_departure = Some(left);
            }
        }
        calls
    }

    /// Each leg of a service, from its first stop round to the first again: the average
    /// of the last few turns, or the railway's own reckoning for a leg not yet run. Time
    /// spent waiting for other trains is no part of it: a run counts for no more than
    /// `Rules::run_over_plan` above the railway's reckoning.
    pub(crate) fn legs(&self, train: TrainId) -> Option<Vec<Leg>> {
        self.legs_at(train, None)
    }

    /// The same for the turns booked to begin at one time of day, as far as there have been
    /// any: a train may have a day's goods to load in the morning and none after noon.
    pub(crate) fn legs_at(&self, train: TrainId, at: Option<TimeOfDay>) -> Option<Vec<Leg>> {
        let service = self.services.get(&train)?;
        let dwell = Span::seconds(self.rules.stop_dwell as i64);
        let most = self.rules.turns_judged;
        let calendar = self.calendar();
        // The average of the last few turns, those of the same time of day if there are any.
        let average = |time: &dyn Fn(&Turn) -> Option<i64>| {
            let of = |alike: bool| {
                let turns = service.turns.iter().rev().filter(|t| !t.disturbed && !t.calls.is_empty());
                let turns = turns.filter(|t| !alike || (at.is_some() && t.booked.map(|b| calendar.time_of_day(b)) == at));
                let times: Vec<i64> = turns.filter_map(time).take(most).collect();
                (!times.is_empty()).then(|| Span(times.iter().sum::<i64>() / times.len() as i64))
            };
            of(true).or_else(|| of(false))
        };
        let count = service.stops.len();
        (0..count)
            .map(|i| {
                let run = average(&|t| Some((t.calls[i + 1].arrived? - t.calls[i].left?).0 - t.calls[i + 1].waited));
                let stand = average(&|t| {
                    let call = &t.calls[i + 1];
                    Some((call.ready? - call.arrived?).0.max(dwell.0))
                });
                let measured = run.is_some() && stand.is_some();
                let planned = service.legs.get(i).and_then(|l| l.plan.as_ref()).map(|plan| plan.seconds);
                let most = planned.map_or(i64::MAX, |s| (s * (1.0 + self.rules.run_over_plan)).ceil() as i64);
                let run = match run {
                    Some(run) => Span(run.0.min(most)),
                    None if let Some(seconds) = planned => Span(seconds.ceil() as i64),
                    None => self.guess_run(train, service.stops[i].terminal, service.stops[(i + 1) % count].terminal)?,
                };
                Some(Leg { run, stand: stand.unwrap_or(dwell), measured })
            })
            .collect()
    }

    /// Roughly how long a train should take from a stand at one terminal to a stand at
    /// another: used only for a leg it has not run, when the railway cannot reckon it
    /// (`work_out_legs`) because the line is shut or the train is not fit to run it.
    fn guess_run(&self, train: TrainId, from: TerminalId, to: TerminalId) -> Option<Span> {
        let railway = &self.line.railway;
        let kinds = railway.train_vehicles(train)?.iter().filter_map(|v| railway.vehicle(*v)).map(|v| v.kind);
        let most = kinds.filter_map(|k: KindId| railway.kind(k)).map(|k| k.max_speed).fold(f64::INFINITY, f64::min);
        let seconds: f64 = self
            .way(from, to)?
            .iter()
            .filter_map(|s| Some(s.length() / railway.network().edge(s.edge)?.spec.speed_limit.min(most).max(0.1)))
            .sum();
        Some(Span((seconds * (1.0 + self.rules.running_allowance)).ceil() as i64))
    }

    /// How long a turn of a train's service takes. Nothing if it has no service, or
    /// there is no way between its stops.
    pub fn turn_time(&self, train: TrainId) -> Option<TurnTime> {
        let legs = self.legs(train)?;
        let (last, along) = legs.split_last()?;
        Some(TurnTime {
            running: Span(legs.iter().map(|l| l.run.0).sum()),
            standing: Span(along.iter().map(|l| l.stand.0).sum()),
            turnround: last.stand,
            measured: legs.iter().all(|l| l.measured),
        })
    }
}

// ---- Views -----------------------------------------------------------------------------

/// One call of a turn, booked and actual. Booked times past the first departure are
/// what the last few turns say the train should do.
#[derive(Clone, PartialEq, Debug)]
pub struct CallView {
    pub terminal: TerminalId,
    pub name: String,
    pub booked_arrival: Option<GameTime>,
    pub arrived: Option<GameTime>,
    pub booked_departure: Option<GameTime>,
    pub left: Option<GameTime>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct TurnView {
    /// When it was booked to leave; `None` for a turn made with no timetable.
    pub booked: Option<GameTime>,
    pub state: TurnState,
    /// How late it left its first stop, if it was booked and has left.
    pub late: Option<Span>,
    /// The first stop, the others in turn, and the first again. Empty if dropped.
    pub calls: Vec<CallView>,
    /// Everything put aboard for it, at any of its stops.
    pub carried: Vec<Amount>,
}

/// How well a train keeps time, over its last booked turns.
#[derive(Clone, PartialEq, Debug)]
pub struct PunctualityView {
    /// Turns booked: `on_time`, `late` and `dropped` together.
    pub booked: usize,
    pub on_time: usize,
    pub late: usize,
    pub dropped: usize,
    /// How late those that ran left, on average.
    pub average_late: Span,
    /// The same in words: "9 of the last 10 turns left on time; 1 was dropped".
    pub words: String,
}

/// A train's service: its timetable, what is next, and how it has done.
#[derive(Clone, PartialEq, Debug)]
pub struct ServiceView {
    pub train: TrainId,
    /// "Train 1".
    pub name: String,
    pub timetable: Option<Timetable>,
    /// "07:00 and 14:30, Mon to Sat", or "As often as it can".
    pub runs: String,
    /// The next departures booked from the first stop, soonest first. The first of them
    /// may be past, if the train is late for it.
    pub next: Vec<GameTime>,
    /// How long a turn takes, unless there is no way between its stops.
    pub turn_time: Option<TurnTime>,
    /// Its last turns, oldest first, with any it is making now.
    pub turns: Vec<TurnView>,
    /// `None` until it has been booked to leave.
    pub punctuality: Option<PunctualityView>,
}

impl Simulation {
    /// Every train's service.
    pub fn services(&self) -> Vec<ServiceView> {
        self.services.keys().filter_map(|&t| self.service_view(t)).collect()
    }

    pub fn service_view(&self, train: TrainId) -> Option<ServiceView> {
        let service = self.services.get(&train)?;
        let calendar = self.calendar();
        let next = service.booked.as_ref().map_or_else(Vec::new, |b| {
            let after = |t: &GameTime| b.table.next(&calendar, *t + Span::SECOND);
            std::iter::successors(Some(b.due), after).take(self.rules.departures_shown).collect()
        });
        Some(ServiceView {
            train,
            name: format!("Train {}", train.0 + 1),
            timetable: service.booked.as_ref().map(|b| b.table.clone()),
            runs: service.booked.as_ref().map_or_else(|| "As often as it can".into(), |b| b.table.words()),
            next,
            turn_time: self.turn_time(train),
            turns: service.turns.iter().map(|t| self.turn_view(t)).collect(),
            punctuality: self.punctuality(service),
        })
    }

    fn turn_view(&self, turn: &Turn) -> TurnView {
        TurnView {
            booked: turn.booked,
            state: turn.state,
            late: turn.late(),
            calls: turn
                .calls
                .iter()
                .map(|c| CallView {
                    terminal: c.terminal,
                    name: self.stations[c.terminal.index()].name.clone(),
                    booked_arrival: c.booked_arrival,
                    arrived: c.arrived,
                    booked_departure: c.booked_departure,
                    left: c.left,
                })
                .collect(),
            carried: turn.carried.iter().map(|&(c, q)| self.amount(c, q, None)).collect(),
        }
    }

    pub(crate) fn punctuality(&self, service: &Service) -> Option<PunctualityView> {
        let turns: Vec<&Turn> =
            service.turns.iter().rev().filter(|t| t.booked.is_some()).take(self.rules.punctuality_turns).collect();
        if turns.is_empty() {
            return None;
        }
        let lates: Vec<i64> = turns.iter().filter_map(|t| t.late()).map(|l| l.0).collect();
        let on_time = lates.iter().filter(|l| **l <= self.rules.on_time_within).count();
        let (booked, late) = (turns.len(), lates.len() - on_time);
        let dropped = booked - lates.len();
        let average_late = Span(lates.iter().sum::<i64>() / (lates.len() as i64).max(1));
        let mut words = match booked {
            1 => format!("The last turn {}", if on_time == 1 { "left on time" } else if late == 1 { "left late" } else { "was dropped" }),
            n if on_time == n => format!("All of the last {n} turns left on time"),
            n => format!("{on_time} of the last {n} turns left on time"),
        };
        if booked > 1 && dropped > 0 {
            words += &format!("; {dropped} {} dropped", if dropped == 1 { "was" } else { "were" });
        }
        if late > 0 {
            words += &format!("; {} late on average", span_words(average_late));
        }
        Some(PunctualityView { booked, on_time, late, dropped, average_late, words })
    }
}
