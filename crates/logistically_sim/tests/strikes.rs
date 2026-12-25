//! Hazards strike the open line about as often as the advice said they would, and it costs
//! something. The country is founded once, at the preview grain, and one game is laid out in
//! it; the histories are played on from there.
mod common;

use common::*;
use glam::DVec2;
use logistically_core::{GameTime, Span};
use logistically_land::{EdgeId, EdgeState, Event, Segment, Side, Survey};
use logistically_sim::*;
use std::sync::{Mutex, OnceLock};

/// Two lines of the preview country of [`SEED`], found by looking: under a slope that sends
/// down avalanches about once in two winters, and into a plain that floods as often.
const UNDER_SNOW: [DVec2; 2] = [DVec2::new(6_560.0, -55_354.0), DVec2::new(7_173.0, -60_317.0)];
const ON_THE_PLAIN: [DVec2; 2] = [DVec2::new(31_896.0, -30_019.0), DVec2::new(36_391.0, -32_208.0)];
const YEARS: i64 = 25;

/// Lays open track on the ground from one point to another, as if by magic.
fn lay(sim: &mut Simulation, [a, b]: [DVec2; 2]) -> Vec<EdgeId> {
    let heading = (b - a).to_angle();
    let pieces = (a.distance(b) / 500.0).ceil() as usize;
    let point = |k: usize| a.lerp(b, k as f64 / pieces as f64);
    let height = |p: DVec2| sim.land.terrain.height_at(p.x, p.y);
    let heights: Vec<f32> = (0..=pieces).map(|k| height(point(k))).collect();
    let mut node = sim.land.track.add_node(a, heights[0], heading);
    let mut edges = Vec::new();
    for k in 0..pieces {
        let segment = Segment::straight(point(k), point(k + 1)).with_heights(heights[k], heights[k + 1]);
        let track = &mut sim.land.track;
        let (edge, next) = track.extend(node, Side::Forward, segment, Survey::default(), EdgeState::Open).unwrap();
        sim.land.events.push(Event::Opened(edge));
        edges.push(edge);
        node = next;
    }
    sim.take_up_track();
    edges
}

/// A company with money and no gangs of its own, so that a place is put right by the one
/// party of section men whose hours are quoted.
fn rich() -> Simulation {
    let mut land = Simulation::opening_land(SEED, 1870);
    land.company.funds = Money::dollars(20_000_000.0);
    land.company.crews = 0;
    Simulation::on(land, SEED)
}

struct Laid {
    /// With its country, for the one test that has something built.
    game: Mutex<Option<Simulation>>,
    file: Vec<u8>,
    /// Avalanches and floods a year, by the advice for the same lines before they were laid.
    advised: [f64; 2],
}

fn laid() -> &'static Laid {
    static LAID: OnceLock<Laid> = OnceLock::new();
    LAID.get_or_init(|| {
        let mut sim = rich();
        sim.lay_country_over(Grain::Preview, &mut |_| {}).unwrap();
        let rate = |line: &[DVec2], kind: HazardKind| -> f64 {
            sim.hazards_along(line).unwrap().hazards.iter().filter(|h| h.kind == kind).map(|h| h.a_year).sum()
        };
        let advised = [rate(&UNDER_SNOW, HazardKind::Avalanche), rate(&ON_THE_PLAIN, HazardKind::Flood)];
        lay(&mut sim, UNDER_SNOW);
        lay(&mut sim, ON_THE_PLAIN);
        let mut file = Vec::new();
        sim.save(&mut file).unwrap();
        Laid { game: Mutex::new(Some(sim)), file, advised }
    })
}

fn load(file: &[u8]) -> Simulation {
    Simulation::load(&mut { file }).unwrap()
}

/// What was seen of one strike while it lasted.
struct Seen {
    since: GameTime,
    /// Hours the men at the place reckoned on when it was struck.
    quoted: f64,
    open_again: Option<GameTime>,
}

struct History {
    sim: Simulation,
    seen: Vec<Seen>,
    drifts: usize,
    /// Those that left the rails at least 10 cm deeper than the hour before.
    deepened: usize,
}

/// The years with nothing built against anything, watched hour by hour.
fn unguarded() -> &'static History {
    static PLAYED: OnceLock<History> = OnceLock::new();
    PLAYED.get_or_init(|| {
        let mut sim = load(&laid().file);
        let until = GameTime(Span::days(YEARS * 365).0);
        let (mut seen, mut drifts, mut deepened, mut told) = (Vec::<Seen>::new(), 0, 0, 0);
        let (mut events, mut deepest) = (0, 0.0);
        while sim.now() < until {
            sim.run_for(Span::HOUR);
            let struck = sim.closures();
            for c in &struck {
                assert!(matches!(c.cause, ClosureCause::Struck(kind) if kind != HazardKind::Drift), "{c:?}");
                let since = c.since.unwrap();
                if since == sim.now() {
                    let quoted = (c.until.unwrap() - since).0 as f64 / 3600.0;
                    seen.push(Seen { since, quoted, open_again: None });
                }
                for (edge, ..) in &c.reaches {
                    let rail = sim.line.rail_edge(*edge).unwrap();
                    assert!(sim.line.railway.network().condition(rail).closed);
                }
            }
            for s in seen.iter_mut().filter(|s| s.open_again.is_none()) {
                if !struck.iter().any(|c| c.since == Some(s.since)) {
                    s.open_again = Some(sim.now());
                }
            }
            if sim.log().len() > told {
                told = sim.log().len();
                let record = sim.hazard_record();
                let new = record.events[events..].iter().filter(|e| e.kind == HazardKind::Drift).count();
                drifts += new;
                if new > 0 && sim.line_weather().deepest > deepest + 10.0 {
                    deepened += new;
                }
                events = record.events.len();
            }
            deepest = sim.line_weather().deepest;
        }
        History { sim, seen, drifts, deepened }
    })
}

fn count(record: &HazardRecordView, kind: HazardKind, held: bool) -> usize {
    record.events.iter().filter(|e| e.kind == kind && e.held.is_some() == held).count()
}

#[test]
fn the_line_is_struck_about_as_often_as_was_advised() {
    let record = unguarded().sim.hazard_record();
    for (kind, a_year) in [HazardKind::Avalanche, HazardKind::Flood].into_iter().zip(laid().advised) {
        let (struck, advised) = (count(&record, kind, false) as f64, a_year * YEARS as f64);
        println!("{kind:?}: {struck} struck, {advised:.1} advised");
        assert!(advised > 6.0, "{kind:?} {advised}");
        assert!((0.35..2.2).contains(&(struck / advised)), "{kind:?}: {struck} struck, {advised:.1} advised");
        // The record keeps the same count against itself.
        let kept: f64 = record.stretches.iter().filter(|(_, l)| l.kind == kind).map(|(_, l)| l.advised).sum();
        assert!((0.6..1.6).contains(&(kept / advised)), "{kind:?}: {kept:.1} by the record, {advised:.1} advised");
    }
    assert_eq!(record.held, 0);
}

#[test]
fn a_strike_shuts_the_line_for_its_hours_and_costs_money() {
    let History { sim, seen, .. } = unguarded();
    let record = sim.hazard_record();
    assert!(seen.len() > 10, "{}", seen.len());
    let mut alone = 0;
    for (i, s) in seen.iter().enumerate() {
        let Some(open) = s.open_again else { continue };
        let hours = (open - s.since).0 as f64 / 3600.0;
        assert!(hours >= s.quoted.floor(), "{hours} and not {}", s.quoted);
        // With one party, a place waits while another is worked at.
        let others = seen.iter().enumerate().any(|(k, o)| k != i && o.since < open && o.open_again.is_none_or(|t| t > s.since));
        if !others {
            alone += 1;
            assert!(hours <= s.quoted + 1.01, "{hours} and not {}", s.quoted);
        }
    }
    assert!(alone > 5);
    for e in record.events.iter().filter(|e| e.over && e.kind != HazardKind::Drift) {
        assert!(e.cost > Money::ZERO && e.hours >= 1.0, "{e:?}");
    }
    assert_eq!(record.cost, record.events.iter().filter(|e| e.over).map(|e| e.cost).sum());
    // Said in words, with what would have stopped it the first time.
    let said = |words: &str| sim.log().iter().filter(|l| l.text.contains(words)).count();
    assert!(said("An avalanche has shut the line") > 0 && said("A flood has shut the line") > 0);
    assert!(said("The line is clear again") > 0);
    assert!(sim.log().iter().any(|l| l.text.contains("An avalanche has") && l.text.contains("would stop")));
}

#[test]
fn a_drift_only_adds_snow() {
    let History { sim, drifts, deepened, .. } = unguarded();
    assert!(*drifts > 0, "no snow drifted in {YEARS} years");
    // By day men are at it within the hour, and a short drift is soon gone.
    println!("{deepened} of {drifts} drifts left deeper snow");
    assert!(deepened * 2 > *drifts, "{deepened} of {drifts}");
    let record = sim.hazard_record();
    assert_eq!(*drifts, count(&record, HazardKind::Drift, false));
    assert!(record.events.iter().filter(|e| e.kind == HazardKind::Drift).all(|e| e.cost == Money::ZERO && e.hours == 0.0));
    assert!(sim.log().iter().any(|l| l.text.contains("Snow has drifted")));
}

#[test]
fn a_snow_shed_holds_what_would_have_struck() {
    let mut sim = laid().game.lock().unwrap().take().expect("only this test takes it");
    let until = unguarded().sim.now();
    let record = sim.hazard_record();
    let sheds: Vec<usize> =
        record.stretches.iter().filter(|(_, l)| l.kind == HazardKind::Avalanche).map(|(number, _)| *number).collect();
    assert!(!sheds.is_empty());
    for number in &sheds {
        let offer = sim.guards_for(*number).into_iter().find(|o| o.protection == Protection::SnowShed).expect("a shed");
        let cash = sim.cash();
        assert_eq!(sim.guard_stretch(*number, Protection::SnowShed).unwrap(), offer.cost);
        assert_eq!(cash - sim.cash(), offer.cost);
        assert!(sim.guard_stretch(*number, Protection::SnowShed).is_err());
    }
    // A shed must be renewed or it holds nothing.
    sim.set_renew_as_due(true).unwrap();
    let finished = |sim: &Simulation| sim.log().iter().filter(|l| l.text.contains("the line is guarded there")).count();
    while finished(&sim) < sheds.len() {
        sim.run_for(Span::days(5));
        assert!(sim.now() < GameTime(Span::days(700).0), "{:?}", sim.log().last());
    }
    let built = sim.now();
    sim.advance(until.0 as f64);
    let (with, without) = (sim.hazard_record(), unguarded().sim.hazard_record());
    let avalanches = |record: &HazardRecordView, held: Option<bool>| -> Vec<GameTime> {
        let on = record.events.iter().filter(|e| e.kind == HazardKind::Avalanche && e.time > built);
        on.filter(|e| held.is_none_or(|h| h == e.held.is_some())).map(|e| e.time).collect()
    };
    assert_eq!(avalanches(&with, None), avalanches(&without, None), "the same history");
    let (held, all) = (avalanches(&with, Some(true)).len(), avalanches(&with, None).len());
    println!("{held} of {all} held");
    assert!(all > 4 && held * 10 >= all * 7, "{held} of {all}");
    assert!(sim.log().iter().any(|l| l.text.contains("The snow shed") && l.text.contains("held off an avalanche")));
    // Floods elsewhere are what they were.
    assert_eq!(count(&with, HazardKind::Flood, false), count(&without, HazardKind::Flood, false));
}

#[test]
fn the_same_game_is_struck_the_same_twice_and_when_loaded_in_the_middle_of_a_closure() {
    let mut sim = load(&laid().file);
    while sim.closures().is_empty() {
        sim.run_for(Span::HOUR);
    }
    let mut file = Vec::new();
    sim.save(&mut file).unwrap();
    let mut loaded = load(&file);
    assert_eq!(loaded.closures(), sim.closures());
    for game in [&mut sim, &mut loaded] {
        game.run_for(Span::days(500));
        assert!(game.hazard_record().events[0].over);
    }
    assert_eq!(loaded.digest(), sim.digest());
    let (now, first) = (sim.now(), unguarded().sim.hazard_record().events);
    let first: Vec<_> = first.into_iter().filter(|e| e.time <= now).map(|e| (e.time, e.kind, e.at)).collect();
    assert_eq!(sim.hazard_record().events.iter().map(|e| (e.time, e.kind, e.at)).collect::<Vec<_>>(), first);
}

#[test]
fn with_no_country_nothing_strikes() {
    let mut sim = rich();
    lay(&mut sim, UNDER_SNOW);
    lay(&mut sim, ON_THE_PLAIN);
    sim.run_for(Span::days(4 * 365));
    assert!(sim.open_line_hazards().is_empty() && sim.closures().is_empty());
    assert_eq!(sim.hazard_record(), HazardRecordView::default());
    assert!(!sim.log().iter().any(|l| l.text.contains("shut the line") && !l.text.contains("Snow")));
}
