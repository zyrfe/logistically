//! Dealing for the land under a line, the provinces' charters, aid and law. Each scenario
//! founds a country of its own at the preview grain, which takes most of its time.
mod common;

use common::*;
use glam::DVec2;
use logistically_core::{Span, TimeOfDay, Weekday, Weekdays};
use logistically_land::{EdgeId, EdgeState, Event, JobStatus, Segment, Side, Survey};
use logistically_sim::*;

/// The company's own province gives cash, fences its lines, sets fares, keeps Sunday, and
/// has land divided among the children; people live close together in it.
const STRICT: u32 = 1880;
/// The company's own territory gives land.
const GENEROUS: u32 = 1870;

fn rich(seed: u32) -> Simulation {
    let mut land = Simulation::opening_land(seed, 1870);
    land.company.funds = Money::dollars(5_000_000.0);
    let mut sim = Simulation::on(land, seed);
    sim.lay_country_over(Grain::Preview, &mut |_| {}).expect("nobody has surveyed it yet");
    sim
}

/// Lays straight pieces of track on the ground as if by magic, planned or open.
fn lay(sim: &mut Simulation, a: DVec2, b: DVec2, state: EdgeState) -> Vec<EdgeId> {
    let pieces = (a.distance(b) / 500.0).ceil() as usize;
    let point = |k: usize| a.lerp(b, k as f64 / pieces as f64);
    let height = |p: DVec2| sim.land.terrain.height_at(p.x, p.y);
    let heights: Vec<f32> = (0..=pieces).map(|k| height(point(k))).collect();
    let mut node = sim.land.track.add_node(a, heights[0], (b - a).to_angle());
    let mut edges = Vec::new();
    for k in 0..pieces {
        let segment = Segment::straight(point(k), point(k + 1)).with_heights(heights[k], heights[k + 1]);
        let (edge, next) = sim.land.track.extend(node, Side::Forward, segment, Survey::default(), state).unwrap();
        if state == EdgeState::Open {
            sim.land.events.push(Event::Opened(edge));
        }
        edges.push(edge);
        node = next;
    }
    edges
}

fn booked(sim: &Simulation, category: Category, income: bool) -> Money {
    let ours = |e: &&logistically_economy::Entry| e.category == category && (if income { e.to } else { e.from }) == Some(PLAYER);
    sim.economy.ledger().entries().iter().filter(ours).map(|e| e.amount).sum()
}

fn said(sim: &Simulation, words: &str) -> bool {
    sim.log().iter().any(|l| l.text.contains(words))
}

#[test]
fn with_no_country_there_is_nobody_to_deal_with() {
    let mut sim = new_game();
    let target = sim.land.home + DVec2::new(0.0, 3_000.0);
    order_line_to(&mut sim, target);
    let pieces: Vec<EdgeId> = sim.land.jobs.iter().map(|j| j.edge).collect();
    assert!(sim.deal_for_pieces(&pieces).is_err() && sim.ask_for_charter(0).is_err());
    assert!(sim.pieces_land(&pieces).is_none());
    sim.run_for(Span::days(20));
    assert!(sim.land.jobs.iter().all(|j| j.closed().is_empty() && j.status != JobStatus::NoRight));
    assert!(sim.charters().is_empty() && sim.land_rights().is_empty() && sim.dealings().is_empty());
}

#[test]
fn a_line_is_built_once_its_land_is_dealt_for_and_run_by_the_law_of_the_province() {
    let mut sim = rich(STRICT);
    let home = sim.land.home;
    let charter = sim.charters();
    assert!(charter.len() == 1 && charter[0].held, "it has the charter of its own province");
    let target = home + DVec2::from_angle(3.0 * 0.785) * 3_500.0;

    // A project with a day set for it starts by itself, and its gangs keep off all the same.
    let near = |p: DVec2| p.distance(target);
    let anchor = sim.land.anchors().into_iter().min_by(|a, b| near(a.position).total_cmp(&near(b.position))).unwrap();
    let toward = (target - anchor.position).normalize();
    let piece = [0.0f32, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0]
        .into_iter()
        .filter_map(|lift| sim.land.propose(anchor.anchor, anchor.position + toward * 900.0, lift))
        .find(|p| p.problems.is_empty())
        .expect("a clean survey");
    let planned = sim.land.plan_proposal(None, &piece).unwrap();
    let gangs: Vec<_> = sim.land.gangs().iter().map(|g| g.id).collect();
    assert!(sim.land.assign_gangs(planned.project, &gangs));
    let day = sim.now() + Span::days(3);
    assert!(sim.land.schedule_project(planned.project, Some(day)));
    sim.run_for(Span::days(5));
    let begun = |j: &&logistically_land::Job| planned.built.edges.contains(&j.edge) && j.is_ordered();
    assert!(sim.land.jobs.iter().filter(begun).any(|j| !j.closed().is_empty()));
    assert!(said(&sim, "has not been asked"));

    order_line_to(&mut sim, target);
    let pieces: Vec<EdgeId> = sim.land.jobs.iter().map(|j| j.edge).collect();

    // Nothing is done past the first ground that is somebody's.
    let before = sim.pieces_land(&pieces).unwrap();
    assert!(before.unasked > 5 && before.asked == 0 && before.charters.is_empty(), "{before:?}");
    sim.run_for(Span::days(40));
    let job = sim.land.jobs.iter().find(|j| !j.closed().is_empty()).expect("it is not the company's");
    let (edge, shut) = (job.edge, job.closed()[0].0);
    assert!(sim.land.jobs.iter().any(|j| j.status == JobStatus::NoRight));
    assert!(sim.awaited(edge).unwrap().ends_with("has not been asked for the land"), "{:?}", sim.awaited(edge));
    assert!(sim.land.jobs.iter().flat_map(|j| j.graded_stretches().iter().map(move |g| (j, g))).all(|(j, g)| {
        j.closed().iter().all(|c| g.1 <= c.0 + 1e-6 || g.0 >= c.1 - 1e-6)
    }));
    let first = pieces.iter().position(|p| *p == edge).unwrap();
    let to: f64 = pieces[..first].iter().map(|p| sim.land.track.edge(*p).unwrap().segment.length).sum();
    assert!((before.stops_at.unwrap() - to - shut).abs() < 30.0, "{:?} against {}", before.stops_at, to + shut);
    let open = |sim: &Simulation| pieces.iter().filter(|p| sim.land.track.edge(**p).unwrap().is_open()).count();
    assert!(open(&sim) < pieces.len());

    // It costs what the survey said, and the lawyers.
    let mut points: Vec<DVec2> = Vec::new();
    for p in &pieces {
        let segment = sim.land.track.edge(*p).unwrap().segment;
        points.extend((0..20).map(|k| segment.point(segment.length * f64::from(k) / 20.0)));
        if p == pieces.last().unwrap() {
            points.push(segment.end());
        }
    }
    let told = sim.land_along(&points, None).unwrap();
    let dealt = sim.deal_for_pieces(&pieces).unwrap();
    let expected = (told.cheapest - told.awards).as_dollars();
    assert!((dealt.figures.as_dollars() / expected - 1.0).abs() < 0.05, "{} against {expected}", dealt.figures);
    assert!(sim.deal_for_pieces(&pieces).is_err() || !dealt.refused.is_empty(), "nobody is asked twice");
    assert!(sim.awaited(edge).unwrap().starts_with("Waiting for "), "{:?}", sim.awaited(edge));
    for (lot, _, lawful) in &dealt.refused {
        assert!(lawful);
        sim.take_by_law(&pieces, *lot).unwrap();
    }
    let spent = booked(&sim, Category::Capital, false);
    let mut days = 0;
    while !sim.dealings().is_empty() {
        sim.run_for(Span::DAY);
        days += 1;
        assert!(days < 700, "{:?}", sim.dealings());
    }
    assert!(booked(&sim, Category::Capital, false) > spent);
    let paid: Money = sim.land_rights().iter().map(|r| r.paid).sum();
    assert!(paid >= dealt.fees && paid.as_dollars() > 0.7 * expected, "{paid}");
    assert!(sim.pieces_land(&pieces).unwrap().stops_at.is_none());

    // Then it is built, and the province pays for each kilometre.
    finish_track(&mut sim);
    assert_eq!(sim.awaited(edge), None);
    sim.run_for(Span::HOUR);
    let km: f64 = pieces.iter().map(|p| sim.land.track.edge(*p).unwrap().segment.length).sum::<f64>() / 1_000.0;
    let aid = booked(&sim, Category::Aid, true).as_dollars();
    assert!((aid / (1_700.0 * km) - 1.0).abs() < 0.05, "{aid} for {km} km");
    assert!(said(&sim, "km of line."));

    // Its ends, and a train that may not run on a Sunday.
    let (a, b) = (terminal_near(&mut sim, home), terminal_near(&mut sim, target));
    // Its limit of 1.97 cents a kilometre stands for a share of the usual fare for now.
    let share = sim.fare_between(a, b) / sim.rules.fare;
    assert!((share - sim.rules.country.fare_share(1.97)).abs() < 1e-9 && (0.6..0.9).contains(&share), "{share}");
    let words = format!("Fares may be no more than {:.0}% of the usual.", share * 100.0);
    assert!(sim.charters()[0].terms.contains(&words), "{:?}", sim.charters()[0].terms);
    let train = sim.line.works_train.unwrap();
    sim.set_service(train, vec![Stop::load_at(a, &[], false), Stop::load_at(b, &[], false)]).unwrap();
    let daily = Timetable::at(&[TimeOfDay::hm(9, 0)], Weekdays::EVERY_DAY);
    let refused = sim.set_timetable(train, daily).unwrap_err();
    assert!(refused.0.contains("Sunday"), "{refused}");
    let offered = sim.propose_timetable(train, Frequency::Daily(1), Weekdays::EVERY_DAY, sim.rules.running_hours()).unwrap();
    assert!(offered.timetable.departures.iter().all(|d| !d.days.contains(Weekday::Sunday)));
    let (mut ran, mut hours) = (0, 0);
    for _ in 0..14 * 24 * 4 {
        sim.run_for(Span::minutes(15));
        let date = sim.calendar().date(sim.now());
        let moving = sim.line.railway.train_speed(train).unwrap_or(0.0).abs() > 0.1;
        if date.weekday == Weekday::Sunday && date.hour >= 2 {
            assert!(!moving, "it runs on Sunday {date}");
            hours += 1;
        } else {
            ran += usize::from(moving);
        }
    }
    assert!(ran > 100 && hours > 100, "{ran} {hours}");
    assert!(said(&sim, "stands until Monday"));

    // The year's tax: one in a hundred of what the line cost, all of it in one province.
    while booked(&sim, Category::Tax, false) == Money::ZERO {
        sim.run_for(Span::DAY);
        assert!(sim.calendar().date(sim.now()).year < 1873, "no tax was ever charged");
    }
    let (_, tax) = sim.charters()[0].taxes[0];
    assert!(tax > Money::dollars(100.0) && tax < sim.property().scaled(0.0101), "{tax}");
}

#[test]
fn owners_die_and_hold_out_while_the_company_deals() {
    let mut sim = rich(STRICT);
    let home = sim.land.home;
    let way = DVec2::from_angle(2.0 * 0.785);
    let pieces = lay(&mut sim, home + way * 2_000.0, home + way * 42_000.0, EdgeState::Planned);
    let provinces: Vec<u32> = sim.pieces_land(&pieces).unwrap().charters.iter().map(|c| c.province).collect();
    for p in provinces {
        sim.ask_for_charter(p).unwrap();
        assert!(sim.ask_for_charter(p).is_err());
    }
    // One for a lease and one for the whole holding; everybody else for what is cheapest.
    let offering = |sim: &Simulation, right: LandRight| {
        let lots = sim.pieces_land(&pieces).unwrap().lots.into_iter();
        lots.filter(|l| l.state == LandState::Unasked).find(|l| l.offers.iter().any(|o| o.right == right)).expect("somebody offers it").lot
    };
    let whole = offering(&sim, LandRight::Whole);
    sim.ask_for_land(&pieces, whole, LandRight::Whole).unwrap();
    let leased = offering(&sim, LandRight::Lease);
    sim.ask_for_land(&pieces, leased, LandRight::Lease).unwrap();
    let dealt = sim.deal_for_pieces(&pieces).unwrap();
    assert!(dealt.asked > 100 && !dealt.refused.is_empty(), "{dealt:?}");
    sim.run_for(Span::days(10));

    // A game saved in the middle of it goes on the same.
    let mut file = Vec::new();
    sim.save(&mut file).unwrap();
    let mut again = Simulation::load(&mut &file[..]).unwrap();
    assert!(again.country_is_due() && again.deal_for_pieces(&pieces).is_err());
    again.survey_country(&mut |_| {}).unwrap();
    for game in [&mut sim, &mut again] {
        game.run_for(Span::days(60));
    }
    assert_eq!(sim.digest(), again.digest());
    drop(again);
    assert!(sim.charters().iter().all(|c| c.held));

    // Everybody who will deal is settled with, though some have died or sold.
    let mut days = 0;
    while sim.dealings().iter().any(|d| d.state != LandState::Refused) {
        sim.run_for(Span::DAY);
        days += 1;
        assert!(days < 900, "{:?}", sim.dealings());
    }
    assert!(said(&sim, "has died before signing") || said(&sim, "is now that of"), "nobody died or sold");

    // What was leased costs the same again each year; what was bought whole is the company's.
    let rights = sim.land_rights();
    let (rent, due) = rights.iter().find(|r| r.right == LandRight::Lease).expect("it was leased").rent.expect("by the year");
    assert!(rent > Money::ZERO && due > sim.now());
    let years = (booked(&sim, Category::Operating, false).as_dollars() / rent.as_dollars()).floor();
    assert!(years >= 1.0, "{years}");
    let bought = rights.iter().filter(|r| r.right == LandRight::Whole).count();
    let ours = sim.pieces_land(&pieces).unwrap().lots.iter().filter(|l| l.owner == "The company").count();
    assert!(bought >= 1 && ours == bought, "{ours} of {bought}");

    // The first holdout stops the line; the law clears it, in its months and at its price.
    let view = sim.pieces_land(&pieces).unwrap();
    let left: Vec<&LotStateView> = view.lots.iter().filter(|l| !matches!(l.state, LandState::Held(_) | LandState::Public | LandState::Refused)).collect();
    assert!(view.refused > 0 && left.is_empty(), "{left:?}");
    let first = view.lots.iter().find(|l| l.state == LandState::Refused).unwrap();
    assert!((view.stops_at.unwrap() - first.from).abs() < 1.0);
    let award = first.award.clone().expect("the law lets it be taken");
    sim.take_by_law(&pieces, first.lot).unwrap();
    assert!(sim.ask_for_land(&pieces, first.lot, LandRight::Way).is_err(), "it is before the arbitrators");
    let cash = booked(&sim, Category::Capital, false);
    let wait = award.days.ceil() as i64;
    sim.run_for(Span::days(wait - 2));
    assert_eq!(sim.pieces_land(&pieces).unwrap().stops_at, view.stops_at);
    sim.run_for(Span::days(4));
    let paid = booked(&sim, Category::Capital, false) - cash;
    assert!((paid - award.figure - Money::dollars(sim.rules.country.conveyancing)).as_dollars().abs() < 1.0, "{paid}");
    let after = sim.pieces_land(&pieces).unwrap();
    assert!(after.stops_at.is_none_or(|s| s > view.stops_at.unwrap()), "{:?}", after.stops_at);
}

#[test]
fn a_province_gives_land_for_a_line_and_settlers_buy_it() {
    let mut sim = rich(GENEROUS);
    let home = sim.land.home;
    let way = DVec2::from_angle(5.0 * 0.785);
    lay(&mut sim, home + way * 1_000.0, home + way * 21_000.0, EdgeState::Open);
    sim.take_up_track();
    sim.run_for(Span::days(40));
    let grants = sim.land_grants();
    // Half of 32 km on both sides of 20 km is 64,000 ha, less what was taken up or water.
    assert!((10_000.0..64_000.0 * 1.05).contains(&grants.hectares), "{grants:?}");
    let price = grants.worth.as_dollars() / grants.hectares;
    assert!((price - 3.09).abs() < 0.01, "it stands in the books at the price of public land: {price}");
    let sheet = sim.balance_sheet();
    assert!(sheet.land >= grants.worth && sheet.other == Money::ZERO, "{sheet:?}");
    // A second track beside it earns nothing.
    let aside = way.perp() * 10.0;
    lay(&mut sim, home + way * 3_000.0 + aside, home + way * 9_000.0 + aside, EdgeState::Open);
    sim.take_up_track();
    sim.run_for(Span::days(31));
    assert_eq!(sim.land_grants().ever, grants.ever);
    let near = home + way * 11_000.0;
    let ours = |sim: &Simulation| sim.lots_within(near - 6_000.0, near + 6_000.0).unwrap().iter().filter(|l| l.holder == HolderKind::Ours).count();
    assert!(ours(&sim) > 0);
    sim.run_for(Span::days(700));
    let later = sim.land_grants();
    assert!(later.sold > 0.0 && later.hectares < grants.hectares, "{later:?}");
    assert!((later.hectares + later.sold - later.ever).abs() < 1.0);
    assert_eq!(later.fetched, booked(&sim, Category::Land, true));
    let fetched = later.fetched.as_dollars() / later.sold;
    assert!((price..=4.0 * price + 0.01).contains(&fetched), "{fetched} a hectare against {price}");
    assert!(said(&sim, "sold to settlers"));
    assert!(sim.charters()[0].taxes.is_empty(), "the holiday is ten years");
}
