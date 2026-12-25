//! When a train may set out, going by the track others have booked: how single lines were
//! worked by timetable, the inferior train waiting for the superior.
//!
//! What a player can count on:
//!
//! - A train that is on time has the track it booked, and goes.
//! - It still has it if it is late by no more than [`crate::Rules::booking_grace`], and
//!   others wait for it that long. After that its place is lost, and it goes when it can
//!   get to its next stop, or to a loop on the way where it can stand clear, without
//!   taking track in anybody's booked time.
//! - A train with no timetable has no place to lose: it always waits for such a gap.
//! - It is not left standing in the way either. If a platform it stands at is booked by
//!   another train, it leaves, full or not, while there is still time to be clear.
//!
//! All of this is settled when a train is about to leave a stop, or a loop it was booked to
//! wait in. Once it is running, the railway's own signals and dispatcher look after it.
use crate::bookings::Path;
use crate::sections::Section;
use crate::timetable::following;
use crate::trains::{Phase, Service};
use crate::{Simulation, TrainId};
use logistically_core::{GameTime, Span};
use logistically_rail::{TrackPos, TrainStatus};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

/// When looking for a time to get out of a platform, how far apart the times tried are, in
/// seconds, and how many are.
const TRY_EVERY: i64 = 300;
const TRIES: usize = 24;

/// A wait in a loop still to come.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Waiting {
    pub at: TrackPos,
    /// Which visit of the leg it comes at the end of.
    visit: usize,
    pub until: GameTime,
    /// The road was booked for it. If not, it only fits in between others here, and goes on
    /// when it can, whatever the time.
    booked: bool,
    /// When it came to a stand there, once it has.
    since: Option<GameTime>,
}

/// What keeps a train from setting out.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Kept {
    /// The train whose booking it is.
    pub train: TrainId,
    section: Arc<Section>,
    since: GameTime,
    told: bool,
}

impl Kept {
    pub fn words(&self) -> String {
        format!("Waiting for Train {}, which has {} booked", self.train.0 + 1, self.section.name)
    }
}

/// A section another train has, or will have, margins included.
#[derive(Clone, Debug)]
struct Claim {
    train: TrainId,
    section: Arc<Section>,
    from: i64,
    to: i64,
}

impl Service {
    /// When its bookings have it leave the stop it stands at.
    fn booked_out(&self) -> Option<GameTime> {
        if self.next == 0 {
            return self.booked.as_ref().map(|b| b.due);
        }
        let turn = self.running()?;
        Some(turn.booked? + Span(turn.working.as_ref()?.calls.get(self.next)?.1))
    }

    /// When it means to go on, if it is standing in a loop.
    pub fn waiting_in_loop(&self) -> Option<GameTime> {
        self.waits.front().filter(|w| w.since.is_some()).map(|w| w.until)
    }

    /// The moments on its way at which its bookings let it go on.
    pub fn booked_away(&self) -> impl Iterator<Item = GameTime> + '_ {
        self.waits.iter().map(|w| w.until).chain(self.booked_out())
    }
}

/// The first claim that a train running over these visits of `path` would cut across, if
/// its head left the end of the visit before at `sets_out`, with how much later it would
/// have to go to miss it.
fn in_the_way<'a>(
    path: &Path,
    visits: Range<usize>,
    sets_out: i64,
    claims: &'a [Claim],
) -> Option<(&'a Claim, i64)> {
    let gone = path.visits[visits.start].enter;
    let at = |seconds: f64| sets_out + (seconds - gone).round() as i64;
    path.visits[visits]
        .iter()
        .flat_map(|v| v.holds.iter().map(move |(section, clear, _)| (section, at(v.enter), at(*clear))))
        .flat_map(|(section, from, to)| {
            claims.iter().filter(move |c| c.section.id == section.id && from < c.to && c.from < to).map(move |c| (c, c.to - from))
        })
        .max_by_key(|(_, later)| *later)
}

/// The first time from `from` on, and before `until`, at which a leg could be run from a
/// visit on without cutting across a claim.
fn first_gap(path: &Path, first: usize, from: i64, until: i64, claims: &[Claim]) -> Option<i64> {
    let mut at = from;
    while at < until {
        match in_the_way(path, first..path.visits.len(), at, claims) {
            Some((_, later)) => at += later.max(1),
            None => return Some(at),
        }
    }
    None
}

impl Simulation {
    /// Every section other trains have booked from now until `until`, each where the train
    /// is as late as it now is. Trains that have lost their place have none.
    fn claims_of_others(&self, train: TrainId, now: GameTime, until: GameTime) -> Vec<Claim> {
        let mut claims = Vec::new();
        let (margin, grace) = (self.rules.booking_margin, self.rules.booking_grace);
        let calendar = self.calendar();
        for (&other, service) in self.services.iter().filter(|(t, _)| **t != train) {
            let Some(booked) = &service.booked else { continue };
            let mut claim = |section: &Arc<Section>, from: i64, to: i64| {
                let (from, to) = (from - margin, to + margin);
                if to > now.0 && from < until.0 {
                    claims.push(Claim { train: other, section: section.clone(), from, to });
                }
            };
            let standing = service.phase != Phase::Travelling;
            let out = service.running().and_then(|turn| Some((turn, turn.booked?, turn.working.as_ref()?)));
            if let Some((turn, due, working)) = out {
                // The leg it is on, or has just come by.
                let count = working.calls.len() - 1;
                let to = if service.next == 0 { count } else { service.next };
                let leg = to - 1;
                let late = if standing {
                    now - (due + Span(working.calls[to].1))
                } else {
                    let left = turn.calls[leg].left.unwrap_or(now) - (due + Span(working.calls[leg].1));
                    // Held in a loop past its time it is as late as that.
                    let held = service.waits.front().filter(|w| w.since.is_some()).map_or(Span(0), |w| now - w.until);
                    left.max(held)
                };
                let late = late.0.max(0);
                let lost = late > grace;
                // Overdue on the way, it is being held: perhaps for the very train that
                // asks. The railway's dispatcher settles that, not the timetable.
                let overdue = !standing && now.0 - (due.0 + working.calls[to].0 + late) > grace;
                if overdue {
                    continue;
                }
                for slot in working.slots.iter().filter(|s| s.leg == leg || (s.leg > leg && !lost)) {
                    if lost && standing {
                        continue;
                    }
                    claim(&slot.section, due.0 + slot.from + late, due.0 + slot.to + late);
                }
            } else if service.next == 0
                && standing
                && let Some(here) = service.paths.last().and_then(Option::as_ref).and_then(|p| p.visits.last())
            {
                // Standing between turns, it has the platform until it is due out.
                for (section, ..) in here.holds.iter().filter(|h| h.2) {
                    claim(section, now.0, booked.due.0.max(now.0));
                }
            }
            let mut due = booked.due;
            while due < until {
                let late = (now - due).0.max(0);
                if late <= grace
                    && let Some(working) = booked.working(&calendar, due)
                {
                    for slot in &working.slots {
                        claim(&slot.section, due.0 + slot.from + late, due.0 + slot.to + late);
                    }
                }
                due = following(&booked.table, &calendar, due);
            }
        }
        claims
    }

    fn others_are_booked(&self, train: TrainId) -> bool {
        self.services.iter().any(|(t, s)| *t != train && s.booked.is_some())
    }

    /// What stands in the way of a leg gone on with from a visit at `at`, if anything: track
    /// booked on the way, or no way out again from the stop at the end before another train
    /// wants the platform. How many legs on that is looked into is `legs_on`.
    fn leg_is_kept<'a>(
        &self,
        service: &Service,
        leg: usize,
        first: usize,
        at: i64,
        claims: &'a [Claim],
        legs_on: u32,
    ) -> Option<&'a Claim> {
        let path = service.paths.get(leg)?.as_ref()?;
        if let Some((claim, _)) = in_the_way(path, first..path.visits.len(), at, claims) {
            return Some(claim);
        }
        let arrives = at + (path.seconds - path.visits.get(first)?.enter).ceil() as i64;
        let ready = arrives + self.rules.stop_dwell as i64;
        let stands = path.visits.last()?.holds.iter().filter(|h| h.2);
        let wanted = stands
            .flat_map(|(section, ..)| claims.iter().filter(|c| c.section.id == section.id && c.to > arrives))
            .min_by_key(|c| c.from)?;
        if wanted.from < ready {
            return Some(wanted);
        }
        let onward = (leg + 1) % service.paths.len();
        let next = service.paths.get(onward)?.as_ref()?;
        if legs_on == 0 {
            return None;
        }
        // Right to the next stop, with time to stand there, or out as far as a loop.
        let mut at = ready;
        for _ in 0..TRIES {
            match first_gap(next, 0, at, wanted.from, claims) {
                Some(gap) if self.leg_is_kept(service, onward, 0, gap, claims, legs_on - 1).is_none() => return None,
                Some(gap) => at = gap + TRY_EVERY,
                None => break,
            }
        }
        let out = (ready..wanted.from)
            .step_by(TRY_EVERY as usize)
            .take(TRIES)
            .any(|at| self.loop_on_the_way(service, onward, GameTime(at), claims, legs_on - 1).is_some());
        (!out).then_some(wanted)
    }

    /// The furthest loop on a leg that a train setting out now could get to, and stand clear
    /// in until there is room to go on.
    fn loop_on_the_way(
        &self,
        service: &Service,
        leg: usize,
        now: GameTime,
        claims: &[Claim],
        legs_on: u32,
    ) -> Option<Waiting> {
        let path = service.paths.get(leg)?.as_ref()?;
        let until = now.0 + self.rules.looks_ahead;
        (1..path.visits.len().saturating_sub(1)).rev().find_map(|v| {
            let visit = &path.visits[v];
            if in_the_way(path, 0..v, now.0, claims).is_some() {
                return None;
            }
            let comes = now.0 + visit.enter as i64;
            let stops = now.0 + visit.end as i64 + self.rules.loop_stop_costs;
            // From there on, a try at a time until there is a gap with room at its end.
            let mut goes = stops;
            while self.leg_is_kept(service, leg, v + 1, goes, claims, legs_on).is_some() {
                goes = first_gap(path, v + 1, goes + 60, until, claims)?;
            }
            let clear = goes + visit.holds.iter().map(|h| h.1 - visit.end).fold(0.0, f64::max) as i64;
            // Rather not the road the railway would send others by.
            let roads = self.sections.chains[visit.chain].roads.iter().rev();
            roads.copied().find_map(|road| {
                let at = path.waits_at(&self.sections, v, road)?;
                let free = self.sections.chains[road].sections.iter().all(|(section, ..)| {
                    !claims.iter().any(|c| c.section.id == section.id && comes < c.to && c.from < clear)
                });
                free.then_some(Waiting { at, visit: v, until: GameTime(goes), booked: false, since: None })
            })
        })
    }

    /// Whether a train that is ready to leave its stop may, and sets the waits in loops it
    /// is to make on the way. Notes what keeps it if it may not.
    pub(crate) fn may_set_out(&mut self, train: TrainId, now: GameTime) -> bool {
        let service = &self.services[&train];
        let leg = service.next;
        let on_time = service.booked_out().is_some_and(|at| at <= now && (now - at).0 <= self.rules.booking_grace);
        let mut kept = None;
        let mut waits = VecDeque::new();
        if on_time {
            waits = self.booked_waits(service);
        } else if self.others_are_booked(train) {
            let claims = self.claims_of_others(train, now, now + Span(self.rules.looks_ahead));
            if let Some(claim) = self.leg_is_kept(service, leg, 0, now.0, &claims, 1) {
                waits.extend(self.loop_on_the_way(service, leg, now, &claims, 1));
                if waits.is_empty() {
                    kept = Some((claim.train, claim.section.clone()));
                }
            }
        }
        self.services.get_mut(&train).expect("only called for a service").waits = waits;
        self.keep(train, kept, now)
    }

    /// Notes what keeps a train, if anything does, and tells the player when it has been
    /// kept for a long time. Returns whether it may go.
    fn keep(&mut self, train: TrainId, by: Option<(TrainId, Arc<Section>)>, now: GameTime) -> bool {
        let long = Span((self.rules.told_kept_after * 3600.0) as i64);
        let service = self.services.get_mut(&train).expect("only called for a service");
        let Some((other, section)) = by else {
            service.kept_by = None;
            return true;
        };
        let (since, told) = service.kept_by.as_ref().map_or((now, false), |k| (k.since, k.told));
        let tell = !told && now - since >= long;
        let stop = service.stops[service.next].terminal;
        let what = section.name.clone();
        service.kept_by = Some(Kept { train: other, section, since, told: told || tell });
        if tell {
            let at = &self.stations[stop.index()].name;
            self.note(format!(
                "Train {} has stood at {at} since {}: Train {} has {what} booked, and leaves no room for it. Give it a timetable, or lay another track there.",
                train.0 + 1,
                self.calendar().date(since),
                other.0 + 1
            ));
        }
        false
    }

    /// Whether a train with no timetable must leave its platform now, or not be able to
    /// before another train has it booked.
    pub(crate) fn must_make_way(&self, train: TrainId, now: GameTime) -> bool {
        let service = &self.services[&train];
        if service.booked.is_some() || !self.others_are_booked(train) {
            return false;
        }
        let Some(Some(path)) = service.paths.get(service.next) else { return false };
        let before = (service.next + service.paths.len() - 1) % service.paths.len();
        let Some(here) = service.paths[before].as_ref().and_then(|p| p.visits.last()) else { return false };
        let claims = self.claims_of_others(train, now, now + Span(self.rules.looks_ahead));
        let wanted = here
            .holds
            .iter()
            .filter(|h| h.2)
            .flat_map(|(section, ..)| claims.iter().filter(|c| c.section.id == section.id && c.from > now.0))
            .map(|c| c.from)
            .min();
        let Some(wanted) = wanted else { return false };
        // The next look but one is still soon enough, if it finds a gap.
        let later = now.0 + 2 * crate::STEP as i64;
        first_gap(path, 0, later, wanted, &claims).is_none()
            && (self.leg_is_kept(service, service.next, 0, now.0, &claims, 1).is_none()
                || self.loop_on_the_way(service, service.next, now, &claims, 1).is_some())
    }

    /// The waits in loops that a train leaving in its booked place is to make on its next
    /// leg.
    fn booked_waits(&self, service: &Service) -> VecDeque<Waiting> {
        let turn = if service.next == 0 {
            service.booked.as_ref().and_then(|b| Some((b.due, b.working(&self.calendar(), b.due)?)))
        } else {
            service.running().and_then(|t| Some((t.booked?, t.working.clone()?)))
        };
        let Some((due, working)) = turn else { return VecDeque::new() };
        working
            .holds
            .iter()
            .filter(|h| h.leg == service.next)
            .map(|h| Waiting { at: h.at, visit: h.visit, until: due + Span(h.until), booked: true, since: None })
            .collect()
    }

    /// Lets a train that is waiting in a loop go on, once its time has come or the line
    /// ahead is clear of others' bookings.
    pub(crate) fn go_on_from_loop(&mut self, train: TrainId) {
        let now = self.now();
        let waiting = self.line.railway.train_status(train) == Some(TrainStatus::WaitingForRelease);
        let (grace, stopping) = (self.rules.booking_grace, self.rules.loop_stop_costs);
        let service = self.services.get_mut(&train).expect("only called for a service");
        let Some(wait) = service.waits.front_mut().filter(|_| waiting) else { return };
        let since = *wait.since.get_or_insert(now);
        let wait = *wait;
        let service = &self.services[&train];
        let leg = (service.next + service.stops.len() - 1) % service.stops.len();
        let on_time = wait.booked && wait.until <= now && (now - wait.until).0 <= grace;
        let mut kept = None;
        // The line may have changed since it set out; then the railway sees to it.
        let goes_on = service.paths.get(leg).and_then(Option::as_ref).is_some_and(|p| p.visits.len() > wait.visit + 1);
        if !on_time && goes_on {
            let claims = self.claims_of_others(train, now, now + Span(self.rules.looks_ahead));
            kept = self.leg_is_kept(service, leg, wait.visit + 1, now.0, &claims, 1).map(|c| (c.train, c.section.clone()));
        }
        if !self.keep(train, kept, now) {
            return;
        }
        let service = self.services.get_mut(&train).expect("checked");
        service.waits.pop_front();
        let to = service.next;
        if let Some(turn) = service.running_mut() {
            let to = if to == 0 { turn.calls.len() - 1 } else { to };
            // Stopping and starting again are no part of its run either.
            turn.calls[to].waited += (now - since).0 + stopping;
        }
        let _ = self.line.railway.release(train);
    }
}
