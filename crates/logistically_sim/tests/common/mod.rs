//! What every scenario needs: a line built to somewhere, a terminal on it, a rate
//! agreed, and checks that cargo is conserved.
#![allow(dead_code)]
pub mod plans;

use glam::DVec2;
use logistically_core::{Money, SiteId, Span};
use logistically_sim::{Answer, DealId, Simulation, TerminalId};

/// The seed every scenario plays.
pub const SEED: u32 = 1870;

pub fn new_game() -> Simulation {
    Simulation::new(SEED, 1870)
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

/// Runs time until every piece of track ordered is open. Returns the days it took.
pub fn finish_track(sim: &mut Simulation) -> u32 {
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
