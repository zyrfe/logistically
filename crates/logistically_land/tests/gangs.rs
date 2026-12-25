//! Construction worked by gangs of men: shifts, the week, daylight, weather, several gangs
//! on one job, queues, work ahead of the rails, whose gangs they are and what they work
//! with, and forecasts that come true.
use logistically_core::{Conditions, GameTime, Money, Sky, Span, Steady, TimeOfDay, Weekdays};
use logistically_land::{
    Anchor, Cover, CoverRules, EdgeId, EdgeState, Event, GangId, GeologyRules, GangStatus, JobStatus, Outfit, OutfitId, Rules, WorkPattern, World,
    alignment::direction,
};

/// The scenario starts at midnight on Saturday 1 January 1870; Monday is two days on.
const MONDAY: i64 = 2;

fn at(day: i64, hour: i64) -> GameTime {
    GameTime(0) + Span::days(day) + Span::hours(hour)
}

/// A company with a number of gangs of forty, and money enough.
fn world(gangs: u32) -> World {
    let mut world = World::new(1870, 1870);
    world.rules = Rules::realistic();
    world.rules.spoil_limit = 1e9;
    world.company.crews = gangs;
    world.company.funds = Money::dollars(5e6);
    world.work_by_gangs();
    world
}

/// Orders straight track on from one free end, in pieces.
fn order(world: &mut World, pieces: usize, length: f64) -> Vec<EdgeId> {
    let mut from: Anchor = world.anchors()[0].anchor;
    let mut edges = Vec::new();
    for _ in 0..pieces {
        let a = world.anchors().into_iter().find(|a| a.anchor == from).unwrap();
        let target = a.position + direction(a.heading) * length;
        let proposal = [0.0f32, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0, 16.0, -16.0]
            .into_iter()
            .filter_map(|lift| world.propose(from, target, lift))
            .filter(|p| p.problems.is_empty())
            .min_by(|a, b| a.crew_days.total_cmp(&b.crew_days))
            .expect("a clean survey");
        let (edge, end) = world.commit(from, &proposal).unwrap();
        edges.push(edge);
        from = end;
    }
    edges
}

fn finish(world: &mut World, sky: &dyn Sky) -> GameTime {
    let start = world.now;
    while !world.jobs.is_empty() {
        world.advance_under(world.now + Span::HOUR, sky);
        assert!(world.now < start + Span::days(3000), "never finished: {:?}", world.jobs);
    }
    world.now
}

fn moved(world: &World) -> f64 {
    world.company.cut + world.company.fill
}

fn ids(world: &World) -> Vec<GangId> {
    world.gangs().iter().map(|g| g.id).collect()
}

/// A sky that is fair until `from` and has `then` from there to `to`.
struct Spell {
    from: GameTime,
    to: GameTime,
    then: Conditions,
}

impl Sky for Spell {
    fn conditions(&self, time: GameTime, x: f64, z: f64, elevation: f64) -> Conditions {
        let now = if time >= self.from && time < self.to { self.then } else { Conditions::FAIR };
        Steady(now).conditions(time, x, z, elevation)
    }
}

/// Always the same, but for night and day.
fn always(then: Conditions) -> Steady {
    Steady(then)
}

#[test]
fn a_gang_works_its_shift_and_no_longer() {
    let mut world = world(1);
    let edge = order(&mut world, 1, 1200.0)[0];
    world.advance(at(MONDAY, 7));
    let before = world.track.edge(edge).unwrap().state;
    world.advance(at(MONDAY, 12));
    assert_eq!(world.jobs[0].status, JobStatus::Working);
    assert_ne!(world.track.edge(edge).unwrap().state, before);
    assert_eq!(world.crews_working(), 1);
    world.advance(at(MONDAY, 17));
    let evening = (moved(&world), world.track.edge(edge).unwrap().state);
    world.advance(at(MONDAY + 1, 7));
    assert_eq!(world.jobs[0].status, JobStatus::OffShift);
    assert_eq!(world.crews_working(), 0);
    assert_eq!((moved(&world), world.track.edge(edge).unwrap().state), evening);
}

#[test]
fn a_gang_does_nothing_on_a_sunday() {
    let mut world = world(1);
    order(&mut world, 1, 1200.0);
    // Saturday is worked.
    world.advance(at(0, 12));
    assert_eq!(world.jobs[0].status, JobStatus::Working);
    world.advance(at(1, 0));
    let saturday = moved(&world);
    world.advance(at(1, 12));
    assert_eq!(world.jobs[0].status, JobStatus::RestDay);
    world.advance(at(2, 0));
    assert_eq!(moved(&world), saturday);
    // One job may be worked every day though the company rests.
    let edge = world.jobs[0].edge;
    assert!(world.set_job_pattern(edge, Some(WorkPattern { days: Weekdays::EVERY_DAY, ..WorkPattern::DAY_SHIFT })));
    world.advance(at(8, 12));
    assert_eq!(world.calendar.weekday(world.now).name(), "Sun");
    assert_eq!(world.jobs[0].status, JobStatus::Working);
}

#[test]
fn work_stops_at_dark_unless_there_are_lamps() {
    let winter = always(Conditions { sunrise: 8.0, sunset: 15.0, ..Conditions::FAIR });
    let run = |lamps: bool| {
        let mut world = world(1);
        order(&mut world, 1, 2000.0);
        world.company.pattern.lamps = lamps;
        world.advance_under(at(0, 16), &winter);
        let status = world.jobs[0].status;
        world.advance_under(at(1, 0), &winter);
        (status, world.gangs()[0].status(), world.jobs[0].graded(), world.company.funds)
    };
    let (dark, lit) = (run(false), run(true));
    assert_eq!(dark.0, JobStatus::Dark);
    assert_eq!(lit.0, JobStatus::Working);
    assert!(lit.2 > dark.2);
}

#[test]
fn lamps_and_late_shifts_cost_more_for_the_same_line() {
    let cost = |pattern: WorkPattern| {
        let mut world = world(1);
        order(&mut world, 1, 1200.0);
        world.company.pattern = pattern;
        let funds = world.company.funds;
        let done = finish(&mut world, &Steady::default());
        (done, (funds - world.company.funds).as_dollars())
    };
    let (day, day_cost) = cost(WorkPattern::DAY_SHIFT);
    let (two, two_cost) = cost(WorkPattern::TWO_SHIFTS);
    let (three, three_cost) = cost(WorkPattern::ROUND_THE_CLOCK);
    assert!(three < two && two < day, "{day:?} {two:?} {three:?}");
    assert!(two_cost > day_cost * 1.001 && three_cost > day_cost * 1.001, "{day_cost} {two_cost} {three_cost}");
}

#[test]
fn a_day_shift_in_fair_weather_costs_the_contract_price_and_no_more() {
    let mut world = world(1);
    let edge = order(&mut world, 1, 1200.0)[0];
    let funds = world.company.funds;
    finish(&mut world, &Steady::default());
    let e = world.track.edge(edge).unwrap();
    let r = &world.rules;
    // Clearing and rock are in no contract price: they cost the day's wages and the powder.
    let labour = r.labour.as_ref().unwrap();
    let rules = &world.cover.rules().clearing;
    let extra = labour.clearing_cost(&e.tally.clearing.toil(rules))
        + labour.rock_extra(e.tally.rock, &logistically_land::Work::in_rock(e.tally.rock).toil(rules));
    assert!(extra > 0.0);
    let price =
        e.moved.total() * r.earth_cost + world.company.borrowed * r.borrow_cost + e.segment.length * r.track_cost + extra;
    let paid = (funds - world.company.funds).as_dollars();
    assert!((paid - price).abs() < 0.001 * price, "paid {paid}, priced {price}");
}

#[test]
fn frozen_ground_stops_the_digging_but_track_goes_down_on_what_is_graded() {
    let mut world = world(1);
    let edge = order(&mut world, 1, 1500.0)[0];
    let frost = always(Conditions { frozen: true, temperature: -8.0, ..Conditions::FAIR });
    world.advance_under(at(0, 12), &frost);
    assert_eq!(world.jobs[0].status, JobStatus::Working, "there are trees to fell");
    assert_eq!(moved(&world), 0.0);
    // Two gangs in fair weather grade ahead of the rails; then the frost comes.
    world.hire_gang(40).unwrap();
    world.advance(at(MONDAY, 17));
    let earth = moved(&world);
    assert!(world.jobs[0].graded_stretches().len() > 1, "{:?}", world.jobs[0]);
    world.advance_under(at(MONDAY + 4, 12), &frost);
    assert_eq!(moved(&world), earth);
    assert_eq!(world.jobs[0].status, JobStatus::Frozen);
    let EdgeState::Building { progress, .. } = world.track.edge(edge).unwrap().state else { panic!() };
    assert_eq!(progress, world.jobs[0].graded(), "every metre graded up to the first gap has its rails");
}

#[test]
fn in_frost_a_gang_fells_and_clears_and_does_not_dig() {
    let mut world = world(1);
    // Three pieces, so that it must go on from one to the next.
    let edges = order(&mut world, 3, 900.0);
    let frost = always(Conditions { frozen: true, temperature: -8.0, ..Conditions::FAIR });
    world.advance_under(at(60, 12), &frost);
    let felled = |world: &World| -> Vec<u32> {
        edges.iter().map(|e| world.track.edge(*e).unwrap().tally.clearing.fell.iter().sum()).collect()
    };
    let winter = felled(&world);
    for edge in &edges {
        let tally = &world.track.edge(*edge).unwrap().tally;
        assert_eq!((tally.earth + tally.fill, tally.clearing.grub.iter().sum::<u32>()), (0.0, 0));
        assert!(tally.hours.clearing > 0.0 || tally.clearing.fell.iter().sum::<u32>() == 0);
    }
    assert!(world.jobs.iter().any(|j| j.status == JobStatus::Frozen));
    // At the thaw the way is clear, and it is open sooner than if nothing had been done.
    let mut late = self::world(1);
    order(&mut late, 3, 900.0);
    late.now = world.now;
    let sky = Steady::default();
    let (ready, late) = (finish(&mut world, &sky), finish(&mut late, &sky));
    assert!(ready < late, "{ready:?} {late:?}");
    let all = felled(&world);
    assert!(all.iter().sum::<u32>() > 50, "there must be woods to fell: {all:?}");
    assert!(winter.iter().zip(&all).all(|(w, a)| f64::from(*w) >= 0.9 * f64::from(*a)), "{winter:?} of {all:?}");
}

#[test]
fn a_cutting_that_is_mostly_rock_is_dug_in_frost_and_earth_is_not() {
    let after = |rock: bool| {
        let mut world = world(1);
        let depth = if rock { -1000.0 } else { 1000.0 };
        let geology = GeologyRules {
            thin: depth,
            ordinary: 0.0,
            lowland: 0.0,
            valley: 0.0,
            variation: 0.0,
            bare: (10.0, 11.0),
            ..GeologyRules::default()
        };
        world.cover = Cover::with_rules(1870, CoverRules::default(), geology);
        // Straight on and well down into the ground.
        let a = world.anchors()[0];
        let target = a.position + direction(a.heading) * 400.0;
        let proposal = world.propose(a.anchor, target, -9.0).unwrap();
        assert!(proposal.problems.is_empty(), "{:?}", proposal.problems);
        world.commit(a.anchor, &proposal).unwrap();
        let said = world.forecast(at(30, 0), &Steady(Conditions { frozen: true, temperature: -8.0, ..Conditions::FAIR }));
        world.advance_under(at(30, 0), &always(Conditions { frozen: true, temperature: -8.0, ..Conditions::FAIR }));
        assert!(rock || said.job(world.jobs[0].edge).is_none_or(|j| j.finishes.is_none()));
        (world.company.rock, world.company.cut)
    };
    let (rock, all) = after(true);
    assert!(rock > 500.0 && rock > 0.99 * all, "{rock} of {all}");
    assert_eq!(after(false), (0.0, 0.0));
}

#[test]
fn deep_snow_stops_everything_and_hard_rain_slows_it() {
    let after = |sky: Conditions| {
        let mut world = world(1);
        order(&mut world, 1, 2000.0);
        world.advance_under(at(0, 17), &always(sky));
        (world.jobs[0].status, world.jobs[0].graded())
    };
    let fair = after(Conditions::FAIR);
    let wet = after(Conditions { precipitation: 8.0, ..Conditions::FAIR });
    let buried = after(Conditions { snow_depth: 0.8, temperature: -2.0, ..Conditions::FAIR });
    assert_eq!(fair.0, JobStatus::Working);
    assert_eq!(wet.0, JobStatus::Working);
    assert!(wet.1 > 0.0 && wet.1 < 0.8 * fair.1, "{} against {}", wet.1, fair.1);
    assert_eq!(buried, (JobStatus::SnowedIn, 0.0));
}

#[test]
fn a_gang_kept_idle_on_a_working_day_is_fed() {
    let mut world = world(1);
    order(&mut world, 1, 800.0);
    let funds = world.company.funds;
    let snow = always(Conditions { snow_depth: 2.0, temperature: -2.0, ..Conditions::FAIR });
    world.advance_under(at(7, 1), &snow);
    // Saturday and Monday to Friday, but not Sunday.
    assert_eq!(funds - world.company.funds, Money::dollars(6.0 * 40.0 * 0.50));
}

#[test]
fn more_gangs_finish_one_job_sooner_and_grade_apart() {
    let run = |gangs: u32| {
        let mut world = world(gangs);
        let edge = order(&mut world, 1, 2000.0)[0];
        world.advance(at(0, 9));
        let stretches = world.jobs[0].graded_stretches().len();
        assert_eq!(world.gangs_on(edge).len(), gangs as usize);
        let done = finish(&mut world, &Steady::default());
        (done, stretches, moved(&world))
    };
    let (one, two, four) = (run(1), run(2), run(4));
    assert!(two.0 < one.0 && four.0 < two.0, "{one:?} {two:?} {four:?}");
    assert_eq!((one.1, two.1, four.1), (1, 2, 4));
    // However many share it, the same ground is moved.
    assert!((one.2 - four.2).abs() < 1e-3 * one.2);
}

#[test]
fn a_short_job_has_no_room_for_many_gangs() {
    let mut world = world(12);
    let edge = order(&mut world, 1, 300.0)[0];
    world.advance(at(0, 8));
    assert!(world.gangs_on(edge).len() < 12);
    assert!(world.gangs().iter().any(|g| g.status() == GangStatus::NoWork));
    // One told to go there is told why it cannot.
    let id = *ids(&world).last().unwrap();
    world.put_gang_on(id, edge);
    world.advance(at(0, 9));
    assert_eq!(world.gang(id).unwrap().status(), GangStatus::Idle(JobStatus::Crowded));
}

#[test]
fn a_gang_works_its_queue_in_the_order_it_was_given() {
    let mut world = world(1);
    let edges = order(&mut world, 3, 400.0);
    let gang = ids(&world)[0];
    let wanted = [edges[2], edges[0], edges[1]];
    assert!(world.set_gang_queue(gang, &wanted));
    assert_eq!(world.gang(gang).unwrap().queue(), wanted);
    world.advance(at(0, 9));
    // The third piece is graded before the rails are anywhere near it.
    assert_eq!(world.gang(gang).unwrap().at(), Some(edges[2]));
    assert_eq!(world.jobs[1].status, JobStatus::NoCrew);
    let mut started = Vec::new();
    while !world.jobs.is_empty() {
        world.advance(world.now + Span::DAY);
        started.extend(world.events.drain(..).filter_map(|e| match e {
            Event::Started(edge) => Some(edge),
            _ => None,
        }));
        assert!(world.now < at(400, 0));
    }
    assert_eq!(started, wanted);
}

#[test]
fn a_gang_that_does_not_roam_keeps_to_its_orders() {
    let mut world = world(2);
    let edges = order(&mut world, 2, 600.0);
    let gangs = ids(&world);
    for &gang in &gangs {
        world.set_gang_roams(gang, false);
    }
    world.advance(at(0, 9));
    assert_eq!(moved(&world), 0.0);
    assert_eq!(world.jobs[0].status, JobStatus::NoCrew);
    world.put_gang_on(gangs[1], edges[0]);
    world.advance(at(0, 11));
    assert_eq!(world.gangs_on(edges[0]), [gangs[1]]);
    assert_eq!(world.gang(gangs[0]).unwrap().status(), GangStatus::NoWork);
    world.take_gang_off(gangs[1], edges[0]);
    world.advance(at(0, 12));
    assert!(world.gangs_on(edges[0]).is_empty());
}

#[test]
fn ground_is_graded_ahead_of_the_rails_but_no_rail_is_laid_there() {
    let mut world = world(2);
    let edges = order(&mut world, 2, 800.0);
    world.advance(at(0, 16));
    assert_eq!(world.jobs[1].status, JobStatus::Working);
    assert!(!world.jobs[1].graded_stretches().is_empty());
    assert_eq!(world.track.edge(edges[1]).unwrap().built(), None);
    assert!(world.railheads()[1].node.is_none());
    // Ground broken is not to be withdrawn.
    assert!(world.cancel_last().is_none());
    finish(&mut world, &Steady::default());
    // Both lie on ground at the level of the track, the join between them too.
    for edge in edges {
        let segment = world.track.edge(edge).unwrap().segment;
        for s in [0.0, 5.0, segment.length / 2.0, segment.length - 5.0, segment.length] {
            let p = segment.point(s);
            let off = world.terrain.height_at(p.x, p.y) - segment.height_at(s);
            assert!(off.abs() < 0.15, "{off} at {s}");
        }
    }
    // With no ground to be graded ahead, the second waits for the first.
    let mut world = self::world(2);
    world.rules.labour.as_mut().unwrap().grade_ahead = 0.0;
    order(&mut world, 2, 800.0);
    world.advance(at(0, 16));
    assert_eq!(world.jobs[1].status, JobStatus::NoAccess);
}

#[test]
fn splitting_a_job_shares_its_ground_and_its_gangs() {
    let mut world = world(2);
    let edge = order(&mut world, 1, 2000.0)[0];
    let gang = ids(&world)[0];
    world.put_gang_on(gang, edge);
    world.advance(at(MONDAY, 12));
    let graded = |world: &World| -> f64 {
        world.jobs.iter().flat_map(|j| j.graded_stretches()).map(|s| s.1 - s.0).sum()
    };
    let before = graded(&world);
    let (first, second, _) = world.split_edge(edge, 700.0).unwrap();
    assert!((graded(&world) - before).abs() < 1e-3);
    assert_eq!(world.gang(gang).unwrap().queue().len(), 2);
    finish(&mut world, &Steady::default());
    assert!([first, second].iter().all(|e| world.track.edge(*e).unwrap().is_open()));
}

#[test]
fn a_bare_crews_work_is_carried_on_by_gangs() {
    let mut world = World::new(1870, 1870);
    let edge = order(&mut world, 1, 1500.0)[0];
    world.advance(at(0, 10));
    let EdgeState::Building { progress, .. } = world.track.edge(edge).unwrap().state else { panic!() };
    assert!(progress > 0.0);
    world.work_by_gangs();
    assert_eq!(world.gangs().len() as u32, world.company.crews);
    world.advance(at(0, 11));
    assert!((world.jobs[0].graded_stretches()[0].1 - world.jobs[0].graded_stretches()[0].0) >= progress);
    finish(&mut world, &Steady::default());
    assert!(world.track.edge(edge).unwrap().is_open());
}

#[test]
fn the_forecast_agrees_with_what_then_happens() {
    let mut world = world(2);
    let edges = order(&mut world, 3, 900.0);
    // A fortnight of frost in the middle of it.
    let sky = Spell {
        from: at(10, 0),
        to: at(24, 0),
        then: Conditions { frozen: true, temperature: -5.0, ..Conditions::FAIR },
    };
    world.advance_under(at(5, 12), &sky);
    let forecast = world.forecast(at(400, 0), &sky);
    let again = world.forecast(at(400, 0), &sky);
    assert_eq!(forecast, again, "making a forecast changes nothing");
    let (now, funds) = (world.now, world.company.funds);
    let mut opened = Vec::new();
    while !world.jobs.is_empty() {
        world.advance_under(world.now + Span::HOUR, &sky);
        let when = world.now;
        opened.extend(world.events.drain(..).filter_map(|e| match e {
            Event::Opened(edge) => Some((edge, when)),
            _ => None,
        }));
    }
    assert_eq!(opened.len(), edges.len());
    for (edge, when) in opened {
        let said = forecast.job(edge).unwrap().finishes.unwrap();
        let (took, off) = ((when - now).as_days(), (when - said).as_days().abs());
        assert!(off < (0.1 * took).max(2.0), "{edge:?} opened {off} days from the forecast, after {took}");
    }
    let spent = (funds - world.company.funds).as_dollars();
    assert!((forecast.cost.as_dollars() - spent).abs() < 0.1 * spent, "{} against {spent}", forecast.cost);
    assert!(forecast.jobs.iter().any(|j| j.held_up.iter().any(|h| h.why == JobStatus::Frozen)));
    assert!(forecast.stints.iter().all(|s| s.to > s.from));
}

#[test]
fn a_forecast_says_what_a_job_waits_on_and_what_other_orders_would_do() {
    let mut world = world(1);
    let edges = order(&mut world, 2, 900.0);
    world.advance(at(0, 9));
    let as_it_is = world.forecast(at(400, 0), &Steady::default());
    let first = as_it_is.job(edges[0]).unwrap();
    assert_eq!((first.waiting_on, first.behind), (None, None));
    let second = as_it_is.job(edges[1]).unwrap();
    assert_eq!((second.waiting_on, second.behind), (Some(JobStatus::NoCrew), Some(edges[0])));
    assert!(second.starts.unwrap() > world.now);

    let mut sketch = world.sketch();
    sketch.hire_gang(40).unwrap();
    let with_two = sketch.forecast(at(400, 0), &Steady::default());
    assert!(with_two.finishes.unwrap() < as_it_is.finishes.unwrap());
    assert_eq!(world.gangs().len(), 1);
    // One that ends too soon to see the end says so.
    let short = world.forecast(at(1, 0), &Steady::default());
    assert_eq!(short.finishes, None);
}

#[test]
fn a_contract_gang_costs_more_for_the_same_work() {
    let run = |contract: bool| {
        let mut world = world(1);
        let edge = order(&mut world, 1, 1000.0)[0];
        if contract {
            let own = ids(&world)[0];
            let hired = world.hire_gang(40).unwrap();
            world.disband_gang(own);
            assert!(world.gang(hired).unwrap().is_contract());
            assert_eq!(world.gang(hired).unwrap().name(), "No. 2 gang");
        } else {
            assert!(!world.gangs()[0].is_contract());
            assert_eq!(world.gangs()[0].name(), "No. 1 gang");
        }
        let funds = world.company.funds;
        let done = finish(&mut world, &Steady::default());
        (done, (funds - world.company.funds).as_dollars(), world.track.edge(edge).unwrap().tally)
    };
    let (own, contract) = (run(false), run(true));
    assert_eq!(own.0, contract.0);
    let labour = Rules::realistic().labour.unwrap();
    let premium = own.2.hours.total() * labour.wage * labour.contract_premium;
    let more = contract.1 - own.1;
    assert!((more - premium).abs() < 0.03 * premium, "{more} against {premium}");
    assert!((contract.2.costs.premiums.as_dollars() - more).abs() < 0.02 * more);
}

#[test]
fn better_outfits_are_bought_and_do_their_own_work_faster() {
    let hours = |outfit: OutfitId| {
        let mut world = world(1);
        let edge = order(&mut world, 1, 1000.0)[0];
        let gang = ids(&world)[0];
        assert_eq!(world.gang(gang).unwrap().outfit(), OutfitId::BASIC);
        let funds = world.company.funds;
        let price = world.outfit_gang(gang, outfit).unwrap();
        assert_eq!(funds - world.company.funds, price);
        assert_eq!(world.outfit_gang(gang, outfit), Some(Money::ZERO), "it is not bought twice");
        finish(&mut world, &Steady::default());
        (price, world.track.edge(edge).unwrap().tally.hours)
    };
    let labour = Rules::realistic().labour.unwrap();
    assert_eq!(labour.outfits[0], Outfit::BASIC);
    let (nothing, basic) = hours(OutfitId::BASIC);
    assert_eq!(nothing, Money::ZERO);
    for (i, outfit) in labour.outfits.iter().enumerate().skip(1) {
        let (price, with) = hours(OutfitId(i));
        assert_eq!(price, Money::dollars(outfit.price));
        assert!((with.earth * outfit.equipment.earth - basic.earth).abs() < 1e-3 * basic.earth, "{}", outfit.name);
        assert!((with.track * outfit.equipment.track - basic.track).abs() < 1e-3 * basic.track);
        assert!(with.rock <= basic.rock);
    }
    let mut world = world(1);
    let gang = ids(&world)[0];
    assert_eq!(world.outfit_gang(gang, OutfitId(99)), None);
    assert!(world.name_gang(gang, "Kelly's men"));
    assert_eq!(world.gang(gang).unwrap().name(), "Kelly's men");
}

#[test]
fn a_forecast_works_for_bare_crews_too() {
    let mut world = World::new(1870, 1870);
    world.company.crews = 1;
    let edge = order(&mut world, 1, 900.0)[0];
    let said = world.forecast(at(400, 0), &Steady::default()).job(edge).unwrap().finishes.unwrap();
    let done = finish(&mut world, &Steady::default());
    assert!((done - said).as_hours().abs() <= (0.1 * done.0 as f64 / 3600.0).max(2.0), "{said:?} {done:?}");
}

#[test]
fn a_night_shift_belongs_to_the_day_it_starts() {
    let calendar = logistically_core::Calendar::new(1870);
    let night = WorkPattern { start: TimeOfDay::hm(20, 0), ..WorkPattern::DAY_SHIFT };
    // Saturday night runs into Sunday, and nothing starts on Sunday night.
    assert!(night.is_on(&calendar, at(1, 3)));
    assert!(!night.is_on(&calendar, at(1, 21)));
    assert!(!night.is_on(&calendar, at(2, 3)));
    assert_eq!(night.hours_a_week(), 60.0);
    assert_eq!(WorkPattern::ROUND_THE_CLOCK.hours_a_week(), 144.0);
}

#[test]
fn gangs_work_up_to_closed_ground_and_on_once_it_is_opened() {
    let mut world = world(1);
    let edges = order(&mut world, 2, 400.0);
    let sky = Steady::default();
    assert!(world.set_closed(edges[0], vec![(300.0, 350.0), (250.0, 320.0), (390.0, 900.0)]));
    let closed = |world: &World| world.jobs[0].closed().to_vec();
    assert_eq!(closed(&world), [(250.0, 350.0), (390.0, 400.0)]);
    // The forecast sees no end to it, says why, and does not take long to say so.
    let forecast = world.forecast(at(3000, 0), &sky);
    let job = forecast.job(edges[0]).unwrap();
    assert!(forecast.finishes.is_none() && job.finishes.is_none());
    assert!(job.held_up.iter().any(|h| h.why == JobStatus::NoRight), "{:?}", job.held_up);

    world.advance_under(at(200, 12), &sky);
    let job = &world.jobs[0];
    assert_eq!(job.status, JobStatus::NoRight);
    assert_eq!(job.graded_stretches(), [(0.0, 250.0)], "up to it and nothing beyond");
    let Some(EdgeState::Building { from: _, progress }) = world.track.edge(edges[0]).map(|e| e.state) else { panic!() };
    assert_eq!(progress, 250.0, "rails go down on what is graded");
    assert_eq!(world.jobs[1].graded_stretches(), [], "nobody goes over it to what is beyond");
    assert_eq!(world.gangs()[0].status(), GangStatus::NoWork);

    // Some of it opened, and then all.
    world.set_closed(edges[0], vec![(390.0, 400.0)]);
    world.advance_under(at(300, 12), &sky);
    assert_eq!(world.jobs[0].graded_stretches(), [(0.0, 390.0)]);
    world.set_closed(edges[0], Vec::new());
    finish(&mut world, &sky);
    assert!(edges.iter().all(|e| world.track.edge(*e).unwrap().is_open()));
    assert!(!world.set_closed(edges[0], Vec::new()), "there is no job there now");
}

#[test]
fn ground_closed_from_the_start_is_not_broken_and_stays_closed_through_a_split() {
    let mut world = world(1);
    let edge = order(&mut world, 1, 600.0)[0];
    world.set_closed(edge, vec![(0.0, 10.0), (400.0, 450.0)]);
    world.advance_under(at(30, 12), &Steady::default());
    assert_eq!(world.jobs[0].status, JobStatus::NoRight);
    assert_eq!(moved(&world), 0.0, "nothing can be begun");
    let (first, second, _) = world.split_edge(edge, 300.0).unwrap();
    let closed = |world: &World, id: EdgeId| world.jobs.iter().find(|j| j.edge == id).unwrap().closed().to_vec();
    assert_eq!(closed(&world, first), [(0.0, 10.0)]);
    assert_eq!(closed(&world, second), [(100.0, 150.0)]);
}
