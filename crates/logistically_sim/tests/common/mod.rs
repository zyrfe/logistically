//! What every scenario needs: a line built to somewhere, a terminal on it, a rate
//! agreed, and checks that cargo is conserved.
#![allow(dead_code)]
pub mod first_year;
pub mod plans;

use glam::DVec2;
use logistically_core::{Money, SiteId, Span};
use logistically_land::{Attach, EdgeId, End, GangId};
use logistically_sim::{Answer, DealId, Simulation, TerminalId};

/// The seed every scenario plays.
pub const SEED: u32 = 1870;

pub fn new_game() -> Simulation {
    Simulation::new(SEED, 1870)
}

/// What a founding comes to, part by part, to the last bit of every figure: the same seed
/// must give the same, whoever asks and however many threads there were.
pub fn founding_digest(sim: &Simulation) -> Vec<(&'static str, u64)> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let of = |thing: &dyn std::fmt::Debug| {
        // With no keys of its own, unlike a HashMap's, so that it is the same in any process.
        let mut hasher = DefaultHasher::new();
        format!("{thing:?}").hash(&mut hasher);
        hasher.finish()
    };
    let view = sim.country_view().expect("it is in a country");
    let country = sim.country().expect("it is in a country");
    let (home, reach) = (sim.home(), DVec2::splat(15_000.0));
    let town = |t: &logistically_sim::TownView| (t.id, t.at, t.population, t.plots.iter().map(|p| (p.centre, p.value)).collect::<Vec<_>>());
    vec![
        ("home", of(&home)),
        ("settlements", of(&view.settlements)),
        ("provinces and borders", of(&(&view.provinces, &view.borders))),
        ("roads", of(&view.roads)),
        ("waters", of(&(&view.rivers, &view.lakes, &view.coasts))),
        ("land taken up", of(&country.settled_land(4_000.0))),
        ("holdings round home", of(&sim.lots_within(home.at - reach, home.at + reach))),
        ("holdings and hazards on a line", {
            let line: Vec<DVec2> = (0..=60).map(|k| home.at + DVec2::new(1_000.0, 400.0) * f64::from(k)).collect();
            of(&(sim.land_along(&line, None), sim.hazards_along(&line)))
        }),
        ("towns and their lots", of(&sim.towns().iter().map(town).collect::<Vec<_>>())),
        ("businesses", of(&sim.sites())),
        ("the game as saved", sim.digest()),
    ]
}

/// Orders track from the free end nearest `target` until the line ends within a few
/// hundred metres of it, then runs time until every piece is open. Returns the days
/// it took.
pub fn build_line_to(sim: &mut Simulation, target: DVec2) -> u32 {
    order_line_to(sim, target);
    finish_track(sim)
}

/// Orders track from the free end nearest `target` until the line ends near it, without
/// waiting for any of it to be built.
pub fn order_line_to(sim: &mut Simulation, target: DVec2) {
    assert!(try_order_line_to(sim, target), "no way on could be surveyed toward {target:?}");
}

/// Orders track toward `target` as [`order_line_to`] does; false if somewhere on the
/// way no way on could be surveyed (what was ordered up to there stays ordered).
pub fn try_order_line_to(sim: &mut Simulation, target: DVec2) -> bool {
    loop {
        let anchors = sim.land.anchors();
        let a = anchors
            .iter()
            .min_by(|a, b| a.position.distance(target).total_cmp(&b.position.distance(target)))
            .expect("the line has free ends");
        let left = a.position.distance(target);
        if left < 600.0 {
            return true;
        }
        let step = left.min(1500.0);
        // Of the ways on that have no problems, the one that takes least work for the
        // ground it gains.
        let mut best: Option<(f64, logistically_land::Proposal)> = None;
        let toward = (target - a.position).normalize();
        for share in [1.0, 0.7, 0.4] {
            for swing in [0.0f64, 0.25, -0.25, 0.5, -0.5] {
                for lift in [0.0f32, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0] {
                    let aim = a.position + glam::DVec2::from_angle(swing).rotate(toward) * step * share;
                    let Some(p) = sim.land.propose(a.anchor, aim, lift) else { continue };
                    let gained = left - p.pieces.last().map_or(a.position, |piece| piece.segment.end()).distance(target);
                    if !p.problems.is_empty() || gained < 40.0 {
                        continue;
                    }
                    let score = p.crew_days / gained;
                    if best.as_ref().is_none_or(|b| score < b.0) {
                        best = Some((score, p));
                    }
                }
            }
        }
        let Some((_, p)) = best else {
            return false;
        };
        assert!(sim.land.commit(a.anchor, &p).is_some(), "a clean survey can be ordered");
    }
}

/// Orders track toward `target` with no piece steeper than `grade`, going further round
/// and moving more earth than [`try_order_line_to`] would to get it. False if no way on
/// could be surveyed; what was ordered up to there stays ordered. It keeps to the surface:
/// no tunnel, and no cutting deeper than eight metres, for one long hole in the way of the
/// rails holds up everything beyond it, however many gangs there are. It stops within 800
/// metres, well inside the reach of a station.
pub fn survey_line(land: &mut logistically_land::World, target: DVec2, grade: f64) -> bool {
    let allowed = land.rules.clone();
    land.rules.max_grade = grade;
    land.rules.max_tunnel_length = 0.0;
    land.rules.max_cut = 8.0;
    land.rules.tunnel_below = 8.0;
    let mut arrived = false;
    for _ in 0..80 {
        let anchors = land.anchors();
        let a = anchors
            .iter()
            .min_by(|a, b| a.position.distance(target).total_cmp(&b.position.distance(target)))
            .expect("the line has free ends");
        let left = a.position.distance(target);
        if left < 800.0 {
            arrived = true;
            break;
        }
        let toward = (target - a.position).normalize();
        let mut best: Option<(f64, logistically_land::Proposal)> = None;
        for share in [1.0, 0.7, 0.4, 0.25] {
            for swing in [0.0f64, 0.25, -0.25, 0.5, -0.5, 0.8, -0.8] {
                for lift in [0.0f32, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0, 18.0, -18.0, 25.0, -25.0] {
                    let aim = a.position + DVec2::from_angle(swing).rotate(toward) * left.min(1500.0) * share;
                    let Some(p) = land.propose(a.anchor, aim, lift) else { continue };
                    let gained = left - p.pieces.last().map_or(a.position, |x| x.segment.end()).distance(target);
                    if !p.problems.is_empty() || gained < 40.0 {
                        continue;
                    }
                    let score = p.crew_days / gained;
                    if best.as_ref().is_none_or(|b| score < b.0) {
                        best = Some((score, p));
                    }
                }
            }
        }
        let Some((_, p)) = best else { break };
        assert!(land.commit(a.anchor, &p).is_some(), "a clean survey can be ordered");
    }
    land.rules = allowed;
    arrived
}

/// Hires contract gangs of the usual size, to work wherever there is work until paid off.
pub fn hire_gangs(sim: &mut Simulation, how_many: usize) -> Vec<GangId> {
    (0..how_many).map(|_| sim.land.hire_gang(40).expect("there is money to take on a gang")).collect()
}

pub fn pay_off(sim: &mut Simulation, gangs: Vec<GangId>) {
    for gang in gangs {
        sim.land.disband_gang(gang);
    }
}

/// Runs time until every piece of track ordered is open. Returns the days it took. Four
/// gangs are hired to help the company's own, and paid off after: those who call this
/// want a line to run trains on, and tests/gangs.rs is about building it.
pub fn finish_track(sim: &mut Simulation) -> u32 {
    let hired = hire_gangs(sim, 4);
    let days = wait_for_track(sim);
    pay_off(sim, hired);
    days
}

/// Runs time until every piece of track ordered is open, with the gangs there are.
pub fn wait_for_track(sim: &mut Simulation) -> u32 {
    let mut days = 0;
    while sim.land.track.edges().any(|(_, e)| !e.is_open()) {
        sim.run_for(Span::DAY);
        days += 1;
        // Cuttings make spoil faster than embankments use it; tip the rest off the line.
        let mut heap = 0;
        while sim.land.company.spoil > sim.land.rules.spoil_limit / 2.0 && heap < 50 {
            let side = sim.land.home + DVec2::new(900.0 + 40.0 * f64::from(heap % 5), 40.0 * f64::from(heap / 5));
            sim.land.tip_spoil(side);
            heap += 1;
        }
        assert!(days < 400, "the line was never finished");
    }
    days
}

/// A terminal on the open track nearest a point.
pub fn terminal_near(sim: &mut Simulation, at: DVec2) -> TerminalId {
    let on = sim.land.track_near(at, 20_000.0).expect("there is track").position;
    sim.build_terminal(on).expect("a terminal can be built on open track")
}

/// Offers the business at a site what it offers for a need, and takes any counter.
pub fn agree_rate(sim: &mut Simulation, site: SiteId, need: usize) -> DealId {
    let offer = sim.site_view(site).unwrap().needs[need].offer.unwrap_or(Money::dollars(1.0));
    match sim.offer_rate(site, need, offer, 36).expect("terms can be put") {
        Answer::Accepted(deal) => deal,
        Answer::Countered { proposal, .. } => sim.accept(proposal).expect("its own counter is acceptable"),
        Answer::Rejected { reasons } => panic!("rejected: {reasons:?}"),
    }
}

/// Every commodity inside the simulation is exactly what came in less what went out.
pub fn assert_conserved(sim: &Simulation) {
    for a in sim.cargo_accounts() {
        let expected = a.came - a.went;
        assert!(
            (a.inside - expected).abs() <= 1e-6 * a.came.max(1.0),
            "{}: {} inside, but {} came and {} went",
            a.name,
            a.inside,
            a.came,
            a.went
        );
        assert!(a.inside >= -1e-9, "{}: less than nothing inside", a.name);
    }
}

pub fn site_at(sim: &Simulation, site: SiteId) -> DVec2 {
    sim.site_view(site).unwrap().at
}

/// Runs whole days, checking conservation at the end of each.
pub fn run_days(sim: &mut Simulation, days: u32) {
    for _ in 0..days {
        sim.run_for(Span::DAY);
        assert_conserved(sim);
    }
}

/// Prints the log and the state of every works, for when a scenario goes wrong.
pub fn dump(sim: &Simulation) {
    for line in sim.log() {
        eprintln!("{} {}", sim.calendar().date(line.time), line.text);
    }
    for site in sim.sites().into_iter().filter(|s| s.role == logistically_sim::SiteRole::Works) {
        eprintln!("{}: {} {:?} holds {:?}", site.name, site.state, site.why, site.holds);
    }
    for t in sim.trains() {
        eprintln!("{} {} next {:?} {:?}", t.name, t.status, t.next_stop, t.vehicles.iter().map(|v| (&v.kind, &v.load)).collect::<Vec<_>>());
    }
}

/// Lays a passing loop beside open line: out from part-way along a long piece of track,
/// a few metres aside, and back in further on. Tries a few places and sizes until one
/// surveys with no problems; returns the loop's pieces.
pub fn lay_loop(sim: &mut Simulation) -> Vec<EdgeId> {
    // Well away from home, so the loop is out on the line.
    let home = sim.land.home;
    lay_loop_where(sim, |at| -at.distance(home))
}

/// The same, as near a place as one can be laid.
pub fn lay_loop_near(sim: &mut Simulation, about: DVec2) -> Vec<EdgeId> {
    lay_loop_where(sim, |at| at.distance(about))
}

fn lay_loop_where(sim: &mut Simulation, least: impl Fn(DVec2) -> f64) -> Vec<EdgeId> {
    let mut pieces: Vec<(EdgeId, f64)> = sim
        .land
        .track
        .edges()
        .filter(|(_, e)| e.is_open() && e.segment.length > 1200.0)
        .map(|(id, e)| (id, e.segment.length))
        .collect();
    pieces.sort_by(|a, b| {
        let cost = |id: EdgeId| least(sim.land.track.edge(id).unwrap().segment.point(0.0));
        cost(a.0).total_cmp(&cost(b.0))
    });
    for (edge, length) in pieces {
        let segment = sim.land.track.edge(edge).unwrap().segment;
        for share in [0.3, 0.2, 0.4] {
            let at = length * share;
            let along = DVec2::from_angle(segment.heading_at(at));
            for aside in [8.0, -8.0, 10.0, -10.0] {
                for lift in [0.0f32, 1.0, -1.0, 2.0, -2.0] {
                    let from = Attach::Along { edge, at, toward: End::B };
                    let target = segment.point(at) + along * 200.0 + along.perp() * aside;
                    let Some(first) = sim.land.propose_from(from, target, lift) else { continue };
                    if !first.problems.is_empty() {
                        continue;
                    }
                    // The way out is sound: lay it, then find a way back in.
                    let built = sim.land.commit_proposal(&first).expect("a clean survey can be ordered");
                    let free = built.end.expect("the way out ends free");
                    let start = sim.land.track.node(free.node).unwrap().position;
                    for back in [450.0, 550.0, 650.0, 800.0] {
                        let Some(rejoin) = sim.land.track_near(segment.point(at + back), 1.0) else { continue };
                        let Some(join) = sim.land.propose_join(Attach::Node(free), rejoin.arriving_from(start)) else {
                            continue;
                        };
                        if join.problems.is_empty()
                            && let Some(closed) = sim.land.commit_proposal(&join)
                        {
                            return built.edges.into_iter().chain(closed.edges).collect();
                        }
                    }
                    panic!("a way out to a loop was laid but no way back in surveyed");
                }
            }
        }
    }
    panic!("no passing loop could be surveyed anywhere along the line");
}

/// Lays a loop round the point `at` on open track: out `reach` metres before it, `aside`
/// metres to one side abreast of it, and back in `reach` metres beyond.
pub fn lay_loop_round(sim: &mut Simulation, at: DVec2, reach: f64, aside: f64) {
    let middle = sim.land.track_near(at, 50.0).expect("there is track at the station");
    let along = DVec2::from_angle(middle.heading);
    let out = sim.land.track_near(middle.position - along * reach, 60.0).expect("track before the station");
    let back = sim.land.track_near(middle.position + along * reach, 60.0).expect("track beyond the station");
    let target = middle.position + along.perp() * aside;
    let first = sim.land.propose_from(out.arriving_from(out.position - along), target, 0.0).expect("a way out surveys");
    assert!(first.problems.is_empty(), "{:?}", first.problems);
    let built = sim.land.commit_proposal(&first).expect("a clean survey can be ordered");
    let free = built.end.expect("the way out ends free");
    let start = sim.land.track.node(free.node).unwrap().position;
    let join = sim.land.propose_join(Attach::Node(free), back.arriving_from(start)).expect("a way back in surveys");
    assert!(join.problems.is_empty(), "{:?}", join.problems);
    sim.land.commit_proposal(&join).expect("a clean survey can be ordered");
}
