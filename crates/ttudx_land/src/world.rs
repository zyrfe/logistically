//! The company on the land: its money, crews and spoil, the track it has planned, and
//! the clock that turns plans into open track.
//!
//! Construction is physical. A planned edge is only worked once finished track reaches
//! one of its ends, because that is how the crew, the rails and the sleepers get there.
//! A crew then advances the railhead from that end, cutting and filling as it goes, at a
//! pace set by how much earth is in the way.
use crate::{
    alignment::Segment,
    earthworks::{self, Caps, Survey},
    rules::Rules,
    terrain::{Terrain, WORLD_HALF},
    track::{EdgeId, EdgeState, End, NodeId, Side, TrackGraph},
};
use glam::DVec2;
use std::f64::consts::TAU;
use ttudx_core::{Calendar, GameTime, Money, SEA_LEVEL, Span};

pub struct Company {
    pub funds: Money,
    pub crews: u32,
    /// Loose spoil on hand, in cubic metres, waiting to be used as fill or tipped.
    pub spoil: f64,
    /// Running totals, in cubic metres.
    pub cut: f64,
    pub fill: f64,
    pub borrowed: f64,
    pub tipped: f64,
}

/// A free end of track that new track can continue from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Anchor {
    pub node: NodeId,
    pub side: Side,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AnchorPoint {
    pub anchor: Anchor,
    pub position: DVec2,
    pub height: f32,
    /// The heading track would leave along.
    pub heading: f64,
}

/// Why a proposed segment cannot be built as drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Problem {
    TooShort,
    TooLong,
    TooSharp { radius: f64 },
    TurnsBack,
    TooSteep { grade: f64 },
    CutTooDeep { depth: f32 },
    FillTooHigh { height: f32 },
    UnderWater,
    OffTheMap,
}

/// A segment as surveyed: what it is, what it would take, and what is wrong with it.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub segment: Segment,
    pub survey: Survey,
    pub cost: Money,
    /// Working days for one crew.
    pub crew_days: f64,
    pub problems: Vec<Problem>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobStatus {
    /// Finished track does not reach either end yet.
    NoAccess,
    /// Reachable, but every crew is busy.
    NoCrew,
    Working,
    /// The crew is standing idle: too much spoil on hand and nowhere to put it.
    SpoilFull,
    /// The crew is standing idle: the company cannot pay.
    NoFunds,
}

/// An ordered piece of construction: one edge, from plan to open track.
#[derive(Clone, Debug)]
pub struct Job {
    pub edge: EdgeId,
    pub status: JobStatus,
    has_crew: bool,
    /// Hours of work still owed for ground already moved.
    owed_hours: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Started(EdgeId),
    Opened(EdgeId),
}

pub struct World {
    pub terrain: Terrain,
    pub track: TrackGraph,
    pub company: Company,
    pub rules: Rules,
    pub calendar: Calendar,
    pub now: GameTime,
    pub jobs: Vec<Job>,
    pub events: Vec<Event>,
    /// Where the company starts: the middle of its first stretch of track.
    pub home: DVec2,
}

impl World {
    /// A new world: untouched land, and a company with a short stretch of open track on
    /// a level site near the middle of the map.
    pub fn new(seed: u32, start_year: i32) -> Self {
        let rules = Rules::default();
        let mut terrain = Terrain::new(seed);
        let mut track = TrackGraph::default();
        let (home, heading) = find_site(&terrain);
        let level = terrain.height_at(home.x, home.y);
        let half = crate::alignment::direction(heading) * (0.5 * rules.starting_track);
        let segment = Segment::straight(home - half, home + half).with_heights(level, level);
        let open = Caps {
            start: true,
            end: true,
        };
        earthworks::grade(
            &mut terrain,
            &segment,
            &rules.formation,
            (0.0, segment.length),
            (0.0, segment.length),
            open,
        );
        let first = track.add_node(segment.start, level, segment.heading);
        track.extend(first, Side::Forward, segment, Survey::default(), EdgeState::Open);
        Self {
            terrain,
            track,
            company: Company {
                funds: Money::dollars(rules.starting_funds),
                crews: rules.starting_crews,
                spoil: 0.0,
                cut: 0.0,
                fill: 0.0,
                borrowed: 0.0,
                tipped: 0.0,
            },
            rules,
            calendar: Calendar::new(start_year),
            now: GameTime(0),
            jobs: Vec::new(),
            events: Vec::new(),
            home,
        }
    }

    /// Every free end of track, planned or built.
    pub fn anchors(&self) -> Vec<AnchorPoint> {
        let mut found = Vec::new();
        for (id, node) in self.track.nodes() {
            for side in [Side::Forward, Side::Back] {
                if node.edges(side).is_empty() {
                    found.push(AnchorPoint {
                        anchor: Anchor { node: id, side },
                        position: node.position,
                        height: node.height,
                        heading: node.heading_out(side),
                    });
                }
            }
        }
        found
    }

    /// Surveys a segment from a free end to a point. The far end sits on the ground
    /// there, raised or lowered by `lift`, but no steeper from the start than the rules
    /// allow: where the land climbs faster than a train can, the line cuts or fills.
    /// None if the anchor is not free or no curve from it reaches the point.
    pub fn propose(&self, anchor: Anchor, target: DVec2, lift: f32) -> Option<Proposal> {
        let node = self.track.node(anchor.node)?;
        if !node.edges(anchor.side).is_empty() {
            return None;
        }
        let rules = &self.rules;
        let segment =
            Segment::tangent_to(node.position, node.heading_out(anchor.side), target)?;
        let rise = (rules.max_grade * segment.length) as f32;
        let ground = self.terrain.height_at(target.x, target.y) + lift;
        let end = ground
            .clamp(node.height - rise, node.height + rise)
            .max(SEA_LEVEL + rules.freeboard);
        let segment = segment.with_heights(node.height, end);

        let mut problems = Vec::new();
        if segment.length < rules.min_length {
            problems.push(Problem::TooShort);
        }
        if segment.length > rules.max_length {
            problems.push(Problem::TooLong);
        }
        if let Some(radius) = segment.radius().filter(|r| *r < rules.min_radius) {
            problems.push(Problem::TooSharp { radius });
        }
        if segment.sweep() > rules.max_sweep {
            problems.push(Problem::TurnsBack);
        }
        if segment.grade().abs() > rules.max_grade + 1e-6 {
            problems.push(Problem::TooSteep {
                grade: segment.grade(),
            });
        }
        if target.abs().max_element() > WORLD_HALF - 100.0 {
            problems.push(Problem::OffTheMap);
        }
        // A hopeless curve is not worth measuring, and could be enormous.
        let measurable = segment.length <= rules.max_length * 1.5;
        let survey = if measurable {
            let caps = Caps {
                start: !self.track.is_reached(anchor.node) && node.forward.is_empty() && node.back.is_empty(),
                end: true,
            };
            earthworks::survey(&self.terrain, &segment, &rules.formation, caps, 2)
        } else {
            Survey::default()
        };
        if survey.max_cut > rules.max_cut {
            problems.push(Problem::CutTooDeep {
                depth: survey.max_cut,
            });
        }
        if survey.max_fill > rules.max_fill {
            problems.push(Problem::FillTooHigh {
                height: survey.max_fill,
            });
        }
        if measurable && self.crosses_water(&segment) {
            problems.push(Problem::UnderWater);
        }
        let earth = survey.volumes.total();
        Some(Proposal {
            cost: Money::dollars(earth * rules.earth_cost + segment.length * rules.track_cost),
            crew_days: (earth / rules.earth_per_hour + segment.length / rules.track_per_hour)
                / 24.0,
            segment,
            survey,
            problems,
        })
    }

    fn crosses_water(&self, segment: &Segment) -> bool {
        let steps = (segment.length / 10.0).ceil().max(1.0) as usize;
        (0..=steps).any(|i| {
            let p = segment.point(segment.length * i as f64 / steps as f64);
            self.terrain.height_at(p.x, p.y) < SEA_LEVEL
        })
    }

    /// Orders a surveyed segment built. Returns the new edge and the free end at its far
    /// side, or None if the proposal has problems or the anchor is no longer free.
    pub fn commit(&mut self, anchor: Anchor, proposal: &Proposal) -> Option<(EdgeId, Anchor)> {
        if !proposal.problems.is_empty() {
            return None;
        }
        let node = self.track.node(anchor.node)?;
        if !node.edges(anchor.side).is_empty() {
            return None;
        }
        let (edge, end) = self.track.extend(
            anchor.node,
            anchor.side,
            proposal.segment,
            proposal.survey,
            EdgeState::Planned,
        )?;
        self.jobs.push(Job {
            edge,
            status: JobStatus::NoAccess,
            has_crew: false,
            owed_hours: 0.0,
        });
        Some((
            edge,
            Anchor {
                node: end,
                side: Side::Forward,
            },
        ))
    }

    /// Withdraws the most recently ordered edge, if no ground has been broken on it.
    pub fn cancel_last(&mut self) -> Option<EdgeId> {
        let job = self.jobs.last()?;
        if job.has_crew {
            return None;
        }
        let edge = job.edge;
        if !self.track.remove_planned(edge) {
            return None;
        }
        self.jobs.pop();
        Some(edge)
    }

    /// Hauls spoil on hand to a point and tips it there. Returns the volume placed.
    pub fn tip_spoil(&mut self, at: DVec2) -> f64 {
        let volume = self.company.spoil.min(self.rules.tip_load);
        if volume < 1.0 || self.terrain.height_at(at.x, at.y) < SEA_LEVEL {
            return 0.0;
        }
        let placed = earthworks::tip(&mut self.terrain, at, volume, self.rules.tip_run);
        self.company.spoil = (self.company.spoil - placed).max(0.0);
        self.company.tipped += placed;
        self.company.funds -= Money::dollars(placed * self.rules.tip_cost);
        placed
    }

    pub fn crews_working(&self) -> u32 {
        self.jobs.iter().filter(|j| j.has_crew).count() as u32
    }

    /// Runs the world forward to `until`, an hour at a time.
    pub fn advance(&mut self, until: GameTime) {
        while self.now + Span::HOUR <= until {
            self.now += Span::HOUR;
            self.hour();
        }
    }

    fn hour(&mut self) {
        // Free crews go to the oldest orders that finished track now reaches.
        let mut free = self.company.crews.saturating_sub(self.crews_working());
        for job in &mut self.jobs {
            if job.has_crew {
                continue;
            }
            let Some(from) = self.track.reached_end(job.edge) else {
                job.status = JobStatus::NoAccess;
                continue;
            };
            if free == 0 {
                job.status = JobStatus::NoCrew;
                continue;
            }
            free -= 1;
            job.has_crew = true;
            job.status = JobStatus::Working;
            if let Some(edge) = self.track.edge_mut(job.edge) {
                edge.state = EdgeState::Building {
                    from,
                    progress: 0.0,
                };
            }
            self.events.push(Event::Started(job.edge));
        }

        for index in 0..self.jobs.len() {
            if self.jobs[index].has_crew {
                self.work(index);
            }
        }
        let track = &self.track;
        self.jobs
            .retain(|job| !track.edge(job.edge).is_some_and(|e| e.is_open()));
    }

    /// One crew's hour on one job.
    fn work(&mut self, index: usize) {
        let id = self.jobs[index].edge;
        let mut hours = 1.0;
        let owed = self.jobs[index].owed_hours.min(hours);
        self.jobs[index].owed_hours -= owed;
        hours -= owed;

        while hours > 0.0 {
            let Some(edge) = self.track.edge(id) else {
                return;
            };
            let EdgeState::Building { from, progress } = edge.state else {
                return;
            };
            let segment = edge.segment;
            let length = segment.length;
            if self.company.spoil > self.rules.spoil_limit {
                self.jobs[index].status = JobStatus::SpoilFull;
                return;
            }
            if self.company.funds <= Money::ZERO {
                self.jobs[index].status = JobStatus::NoFunds;
                return;
            }
            self.jobs[index].status = JobStatus::Working;

            let next = (progress + self.rules.stride).min(length);
            let (built, window) = match from {
                End::A => ((0.0, next), (progress, next)),
                End::B => ((length - next, length), (length - next, length - progress)),
            };
            // The end the crew set out from joins finished track; the far end is open
            // ground until something is built beyond it.
            let caps = Caps {
                start: from == End::B && !self.track.is_reached(edge.a),
                end: from == End::A && !self.track.is_reached(edge.b),
            };
            let moved = earthworks::grade(
                &mut self.terrain,
                &segment,
                &self.rules.formation,
                built,
                window,
                caps,
            );
            let step = next - progress;

            let company = &mut self.company;
            company.cut += moved.cut;
            company.fill += moved.fill;
            company.spoil += moved.cut;
            let from_spoil = moved.fill.min(company.spoil);
            company.spoil -= from_spoil;
            let borrowed = moved.fill - from_spoil;
            company.borrowed += borrowed;
            company.funds -= Money::dollars(
                moved.total() * self.rules.earth_cost
                    + borrowed * self.rules.borrow_cost
                    + step * self.rules.track_cost,
            );

            let took =
                moved.total() / self.rules.earth_per_hour + step / self.rules.track_per_hour;
            if took > hours {
                self.jobs[index].owed_hours += took - hours;
            }
            hours -= took;

            let edge = self.track.edge_mut(id).expect("the edge was just read");
            edge.moved.add(moved);
            if next >= length {
                edge.state = EdgeState::Open;
                self.events.push(Event::Opened(id));
                return;
            }
            edge.state = EdgeState::Building {
                from,
                progress: next,
            };
        }
    }
}

/// Looks for somewhere level, not far from the middle of the map and comfortably above
/// the sea, and the direction in which the ground there is flattest.
fn find_site(terrain: &Terrain) -> (DVec2, f64) {
    let mut best = (f32::INFINITY, DVec2::ZERO);
    let spacing = 400.0;
    for gz in -15..=15 {
        for gx in -15..=15 {
            let at = DVec2::new(f64::from(gx) * spacing, f64::from(gz) * spacing);
            let here = terrain.height_at(at.x, at.y);
            if !(8.0..=220.0).contains(&here) {
                continue;
            }
            let mut rough = 0.0f32;
            for step in 0..8 {
                let direction = crate::alignment::direction(TAU * f64::from(step) / 8.0);
                for reach in [150.0, 300.0, 600.0] {
                    let p = at + direction * reach;
                    rough = rough.max((terrain.height_at(p.x, p.y) - here).abs());
                }
            }
            // Prefer the middle of the map, a little.
            let score = rough + (at.length() / 1000.0) as f32;
            if score < best.0 {
                best = (score, at);
            }
        }
    }
    let at = best.1;
    let here = terrain.height_at(at.x, at.y);
    let mut flattest = (f32::INFINITY, 0.0);
    for step in 0..16 {
        let heading = TAU * f64::from(step) / 32.0;
        let direction = crate::alignment::direction(heading);
        let rough: f32 = (-6..=6)
            .map(|k| {
                let p = at + direction * (f64::from(k) * 50.0);
                (terrain.height_at(p.x, p.y) - here).abs()
            })
            .sum();
        if rough < flattest.0 {
            flattest = (rough, heading);
        }
    }
    (at, flattest.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        World::new(1870, 1870)
    }

    /// The free end to build from, and a point some way ahead of it.
    fn ahead(world: &World, distance: f64, aside: f64) -> (Anchor, DVec2) {
        let point = world.anchors()[0];
        let forward = crate::alignment::direction(point.heading);
        let left = DVec2::new(-forward.y, forward.x);
        (point.anchor, point.position + forward * distance + left * aside)
    }

    #[test]
    fn a_new_company_has_open_track_with_two_free_ends() {
        let world = world();
        let (planned, building, open) = world.track.lengths();
        assert_eq!((planned, building), (0.0, 0.0));
        assert!((open - world.rules.starting_track).abs() < 1e-6);
        assert_eq!(world.anchors().len(), 2);
        // The track sits on formation that was graded for it.
        let level = world.terrain.height_at(world.home.x, world.home.y);
        let node = world.track.nodes().next().unwrap().1;
        assert!((node.height - level).abs() < 1e-3);
    }

    #[test]
    fn a_curve_too_sharp_is_refused() {
        let mut world = world();
        let (anchor, target) = ahead(&world, 60.0, 60.0);
        let proposal = world.propose(anchor, target, 0.0).unwrap();
        assert!(proposal
            .problems
            .iter()
            .any(|p| matches!(p, Problem::TooSharp { .. })));
        assert!(world.commit(anchor, &proposal).is_none());
    }

    #[test]
    fn the_far_end_never_climbs_faster_than_the_ruling_grade() {
        let world = world();
        let (anchor, target) = ahead(&world, 800.0, 100.0);
        let proposal = world.propose(anchor, target, 200.0).unwrap();
        assert!(proposal.segment.grade() <= world.rules.max_grade + 1e-6);
    }

    #[test]
    fn ordered_track_is_built_from_the_railhead_and_opens() {
        let mut world = world();
        let (anchor, target) = ahead(&world, 700.0, 80.0);
        let proposal = world.propose(anchor, target, 0.0).unwrap();
        assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
        let funds = world.company.funds;
        let (edge, next) = world.commit(anchor, &proposal).unwrap();

        // A second piece beyond it has no access until the first is open.
        let onward = world.anchors().into_iter().find(|a| a.anchor == next).unwrap();
        let further = onward.position + crate::alignment::direction(onward.heading) * 500.0;
        let second = world.propose(next, further, 0.0).unwrap();
        assert!(second.problems.is_empty(), "{:?}", second.problems);
        let (beyond, _) = world.commit(next, &second).unwrap();

        world.advance(GameTime(0) + Span::hours(3));
        let state = world.track.edge(edge).unwrap().state;
        assert!(matches!(state, EdgeState::Building { from: End::B, progress } if progress > 0.0) ||
                matches!(state, EdgeState::Building { from: End::A, progress } if progress > 0.0));
        assert_eq!(world.track.edge(beyond).unwrap().state, EdgeState::Planned);
        assert_eq!(world.jobs[1].status, JobStatus::NoAccess);

        world.advance(GameTime(0) + Span::days(400));
        assert!(world.track.edge(edge).unwrap().is_open());
        assert!(world.track.edge(beyond).unwrap().is_open());
        assert!(world.jobs.is_empty());
        assert!(world.company.funds < funds);

        // The ground under the new track is at formation level.
        let segment = world.track.edge(edge).unwrap().segment;
        let middle = segment.point(segment.length / 2.0);
        let ground = world.terrain.height_at(middle.x, middle.y);
        assert!((ground - segment.height_at(segment.length / 2.0)).abs() < 0.05);
        // And what was moved is close to what the survey said.
        let edge = world.track.edge(edge).unwrap();
        let (expected, moved) = (edge.survey.volumes.total(), edge.moved.total());
        assert!((expected - moved).abs() < 0.15 * moved.max(100.0), "{expected} vs {moved}");
    }

    #[test]
    fn only_as_many_jobs_are_worked_as_there_are_crews() {
        let mut world = world();
        world.company.crews = 1;
        let ends = world.anchors();
        for point in &ends {
            let target = point.position + crate::alignment::direction(point.heading) * 600.0;
            let proposal = world.propose(point.anchor, target, 0.0).unwrap();
            assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
            world.commit(point.anchor, &proposal).unwrap();
        }
        world.advance(GameTime(0) + Span::hours(2));
        assert_eq!(world.crews_working(), 1);
        assert_eq!(world.jobs[1].status, JobStatus::NoCrew);
    }

    #[test]
    fn a_planned_edge_can_be_withdrawn_until_ground_is_broken() {
        let mut world = world();
        let (anchor, target) = ahead(&world, 500.0, 0.0);
        let proposal = world.propose(anchor, target, 0.0).unwrap();
        world.commit(anchor, &proposal).unwrap();
        assert!(world.cancel_last().is_some());
        assert_eq!(world.anchors().len(), 2);

        world.commit(anchor, &proposal).unwrap();
        world.advance(GameTime(0) + Span::hours(2));
        assert!(world.cancel_last().is_none());
    }

    #[test]
    fn tipping_spoil_raises_the_ground_and_empties_the_pile() {
        let mut world = world();
        world.company.spoil = 6000.0;
        let at = world.home + DVec2::new(150.0, 150.0);
        let before = world.terrain.height_at(at.x, at.y);
        let placed = world.tip_spoil(at);
        assert!((placed - 6000.0).abs() < 100.0);
        assert!(world.terrain.height_at(at.x, at.y) > before + 3.0);
        assert!(world.company.spoil < 100.0);
    }
}
