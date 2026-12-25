//! What a service is worth: how many people a train more a day brings, what the post
//! office pays for, what a market will take, what holds a works back, and what the owners
//! of works do about the service they get.
mod common;

use common::plans::{Sensible, buy_wagons, run_sensibly_to, sensible_opening};
use common::*;
use logistically_core::{Money, SiteId, Span, TimeOfDay, TownId, TrainId, Weekday, Weekdays};
use logistically_economy::Category;
use logistically_sim::{Answer, Frequency, Limit, PLAYER, Simulation, Stop, Timetable};
use std::sync::LazyLock;

fn saved(sim: &Simulation) -> Vec<u8> {
    let mut file = Vec::new();
    sim.save(&mut file).expect("a game can be saved");
    file
}

fn loaded(file: &[u8]) -> Simulation {
    Simulation::load(&mut &file[..]).expect("a saved game can be loaded")
}

fn went(sim: &Simulation, key: &str) -> f64 {
    let c = sim.commodity(key).unwrap();
    sim.cargo_accounts().into_iter().find(|a| a.commodity == c).map_or(0.0, |a| a.went)
}

/// A line between two towns, one train with a coach and a boxcar for the mail, and a mail
/// contract; nothing has run yet. Built once and loaded by each test.
struct TwoTowns {
    file: Vec<u8>,
    train: TrainId,
    home: TownId,
    other: TownId,
}

static TWO_TOWNS: LazyLock<TwoTowns> = LazyLock::new(|| {
    let mut sim = new_game();
    let sawmill = sim.works_sites("sawmill")[0];
    let market = sim.site_view(sawmill).unwrap().needs.iter().find(|n| !n.inbound).unwrap().other_end;
    let market_at = site_at(&sim, market);
    build_line_to(&mut sim, market_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    let at_other = terminal_near(&mut sim, market_at);
    let train = sim.line.works_train.unwrap();
    // Set to work first, so that it draws off the exchange siding.
    sim.set_service(train, vec![Stop::unload_at(at_home), Stop::unload_at(at_other)]).unwrap();
    let cut = buy_wagons(&mut sim, &["coach", "boxcar"]);
    sim.collect_wagons(train, cut).unwrap();
    let mut hours = 0;
    while sim.line.railway.cut(cut).is_some() {
        sim.run_for(Span::HOUR);
        hours += 1;
        assert!(hours < 48, "the coach was never fetched");
    }
    match sim.offer_mail_contract().expect("the post office hears the offer") {
        Answer::Accepted(_) => {}
        Answer::Countered { proposal, .. } => {
            sim.accept(proposal).expect("its own counter is acceptable");
        }
        Answer::Rejected { reasons } => panic!("the post office would not sign: {reasons:?}"),
    }
    let next = sim.calendar().next_at(sim.now(), TimeOfDay::MIDNIGHT);
    sim.advance(next.0 as f64);
    let both = [sim.commodity("passengers").unwrap(), sim.commodity("mail").unwrap()];
    sim.set_service(train, vec![Stop::load_at(at_home, &both, false), Stop::load_at(at_other, &both, false)]).unwrap();
    TwoTowns { file: saved(&sim), train, home: sim.home_town(), other: common::plans::town_of(&sim, market) }
});

impl TwoTowns {
    /// The game with the train booked, or the reason it could not be.
    fn booked(&self, table: Timetable) -> Simulation {
        let mut sim = loaded(&self.file);
        sim.set_timetable(self.train, table).unwrap_or_else(|why| panic!("{why}"));
        sim
    }

    fn a_day(&self, times: u32) -> Simulation {
        let sim = loaded(&self.file);
        let plan = sim
            .propose_timetable(self.train, Frequency::Daily(times), Weekdays::EVERY_DAY, sim.rules.running_hours())
            .unwrap_or_else(|why| panic!("{times} a day: {why}"));
        self.booked(plan.timetable)
    }
}

#[test]
fn a_second_train_a_day_brings_many_more_people_and_a_tenth_hardly_any() {
    let scene = &*TWO_TOWNS;
    let trips = |a_day| scene.a_day(a_day).pair_service(scene.home, scene.other).unwrap();
    let (one, two, six, most) = (trips(1), trips(2), trips(6), trips(10));
    for p in [&one, &two, &six, &most] {
        eprintln!("{p:?}");
    }
    assert!((one.trains_a_week, two.trains_a_week) == (7.0, 14.0));
    assert!(two.trips_a_month > one.trips_a_month * 1.25, "{} -> {}", one.trips_a_month, two.trips_a_month);
    let (first, last) = (two.trips_a_month - one.trips_a_month, most.trips_a_month - six.trips_a_month);
    assert!(last >= 0.0 && last / 4.0 < first / 8.0, "a train more: {first} at first, {} at last", last / 4.0);
    assert!(two.same_day_return > one.same_day_return, "a second train brings people home the same day");
}

#[test]
fn a_train_in_the_middle_of_the_night_brings_nobody() {
    let scene = &*TWO_TOWNS;
    let table = |hour| Timetable::at(&[TimeOfDay::hm(hour, 15)], Weekdays::EVERY_DAY);
    let (mut night, mut day) = (scene.booked(table(0)), scene.booked(table(9)));
    assert!(night.pair_service(scene.home, scene.other).is_none());
    for sim in [&mut night, &mut day] {
        run_days(sim, 30);
    }
    assert_eq!(went(&night, "passengers"), 0.0, "nobody travels at midnight");
    assert!(went(&day, "passengers") > 20.0, "{}", went(&day, "passengers"));
}

/// What the post office paid and took back over some days.
fn mail_money(sim: &Simulation) -> (Money, Money) {
    let entries = sim.economy.ledger().entries();
    let sum = |c: Category, in_: bool| -> Money {
        entries
            .iter()
            .filter(|e| e.category == c && if in_ { e.to == Some(PLAYER) } else { e.from == Some(PLAYER) })
            .map(|e| e.amount)
            .sum()
    };
    (sum(Category::Subsidy, true), sum(Category::Penalty, false))
}

#[test]
fn the_post_office_pays_for_days_kept_and_not_for_more_trains() {
    let scene = &*TWO_TOWNS;
    let mut daily = scene.a_day(1);
    let mut often = scene.a_day(4);
    let mut weekly = scene.booked(Timetable::at(&[TimeOfDay::hm(9, 0)], Weekdays::of(&[Weekday::Monday])));
    for sim in [&mut daily, &mut often, &mut weekly] {
        run_days(sim, 75);
    }
    let (paid, kept_back) = mail_money(&daily);
    assert!(paid > Money::ZERO && kept_back == Money::ZERO, "paid {paid}, kept back {kept_back}");
    assert_eq!(mail_money(&often), (paid, kept_back), "four trains a day are paid what one is");
    let (paid, kept_back) = mail_money(&weekly);
    assert!(kept_back > paid.scaled(0.5), "of {paid} for a mail once a week, {kept_back} was kept back");
    assert!(weekly.log().iter().any(|l| l.text.contains("The post office kept back")));
    let view = weekly.mail_view().unwrap();
    assert!(view.earned < 0.5, "{}", view.words);
}

/// A line to the logging camp, its works founded, a terminal at each end and one train
/// to carry its logs home, with no timetable yet. Built once and loaded by each test.
struct CampLine {
    file: Vec<u8>,
    train: TrainId,
    camp: SiteId,
}

static CAMP_LINE: LazyLock<CampLine> = LazyLock::new(|| {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp);
    build_line_to(&mut sim, camp_at);
    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    agree_rate(&mut sim, camp, 0);
    let logs = sim.commodity("logs").unwrap();
    let train = sim.line.works_train.unwrap();
    common::plans::lengthen(&mut sim, train, &["log_car", "log_car", "log_car", "log_car"]);
    sim.set_service(train, vec![Stop::load_at(at_camp, &[logs], false), Stop::unload_at(at_home)]).unwrap();
    CampLine { file: saved(&sim), train, camp }
});

impl CampLine {
    fn booked(&self, times: &[u32], days: Weekdays) -> Simulation {
        let mut sim = loaded(&self.file);
        let times: Vec<TimeOfDay> = times.iter().map(|&h| TimeOfDay::hm(h, 0)).collect();
        sim.set_timetable(self.train, Timetable::at(&times, days)).unwrap_or_else(|why| panic!("{why}"));
        sim
    }

    /// The last whole month of the camp's record.
    fn last_month(&self, sim: &Simulation) -> logistically_sim::WorkMonthView {
        let record = sim.works_record(self.camp);
        record[record.len() - 2].clone()
    }
}

#[test]
fn a_camp_called_at_once_a_week_says_its_store_was_full_and_a_daily_train_cures_it() {
    let scene = &*CAMP_LINE;
    let mut weekly = scene.booked(&[8], Weekdays::of(&[Weekday::Monday]));
    let mut daily = scene.booked(&[8, 13], Weekdays::EVERY_DAY);
    for sim in [&mut weekly, &mut daily] {
        run_days(sim, 230);
    }
    let (seldom, often) = (scene.last_month(&weekly), scene.last_month(&daily));
    eprintln!("{} | {}", seldom.words, often.words);
    assert_eq!(seldom.limit, Limit::Transport, "{}", seldom.words);
    assert!(seldom.words.contains("outbound store full of logs"), "{}", seldom.words);
    let accounted = seldom.ran + seldom.lost.iter().map(|l| l.share).sum::<f64>();
    assert!((accounted - 1.0).abs() < 1e-6, "all of its time is accounted for: {accounted}");
    assert!(often.ran > seldom.ran * 1.5 && often.made > seldom.made * 1.5, "{} | {}", seldom.words, often.words);
    // The service at the camp says the same from the railway's side.
    let (few, many) = (weekly.place_service(scene.camp).unwrap(), daily.place_service(scene.camp).unwrap());
    eprintln!("{} {}\n{} {}", few.words, few.goods[0].words, many.words, many.goods[0].words);
    assert!((few.calls_a_week - 1.0).abs() < 0.4 && (many.calls_a_week - 14.0).abs() < 1.0);
    assert!(few.goods[0].waited_days > many.goods[0].waited_days);
    assert!(few.goods[0].space_a_week < many.goods[0].space_a_week);
}

#[test]
fn more_trains_sell_no_more_logs_once_the_dealers_yards_are_full() {
    let scene = &*CAMP_LINE;
    // A market that takes a fifth of what the camp cuts.
    let small = |mut sim: Simulation| {
        let mut prices = sim.rules.prices.to_vec();
        let logs = prices.iter_mut().find(|p| p.key == "logs").unwrap();
        (logs.country_a_month, logs.household_a_month) = (360.0, 0.0);
        sim.rules.prices = prices.leak();
        run_days(&mut sim, 200);
        sim
    };
    let one = small(scene.booked(&[8], Weekdays::EVERY_DAY));
    let three = small(scene.booked(&[7, 11, 15], Weekdays::EVERY_DAY));
    let sold = (went(&one, "logs"), went(&three, "logs"));
    assert!((sold.1 / sold.0 - 1.0).abs() < 0.05, "three trains a day sold {} and one {}", sold.1, sold.0);
    let home = three.home_town();
    let market = three.market_view(home).into_iter().find(|m| m.name == "Logs").unwrap();
    eprintln!("{}", market.words);
    assert!(market.unsold > 0.0 && market.price < market.full_price, "{}", market.words);
    assert!(market.bought_last_month <= market.sells_a_month * 1.05);
    let month = scene.last_month(&three);
    eprintln!("{}", month.words);
    assert_eq!(month.limit, Limit::Customers, "{}", month.words);
    // Freight is paid on logs sold and on no others.
    let freight: Money = three.economy.ledger().entries().iter().filter(|e| e.category == Category::Freight).map(|e| e.amount).sum();
    let rate = three.site_view(scene.camp).unwrap().needs[0].contract.unwrap();
    assert!(freight <= rate.scaled(sold.1 + 1.0), "{freight} for {} sold at {rate}", sold.1);
    assert!(three.plant_view(scene.camp).unwrap().orders < 1.0, "the camp goes on short time");
}

#[test]
fn a_prospect_says_before_anything_is_built_what_service_it_wants() {
    let sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let needs = sim.service_needs(camp);
    assert_eq!(needs.len(), 1);
    let n = &needs[0];
    eprintln!("{}", n.words);
    assert!(!n.station && !n.rate && n.room.is_none());
    assert!(n.a_week > 0.0 && n.wagons_a_week > 1.0 && n.trains_a_week > 0.0);
    assert!(n.words.contains("a station within") && n.words.contains("a rate agreed"), "{}", n.words);
}

/// The sensible opening, ready to run.
static OPENING: LazyLock<(Vec<u8>, Sensible)> = LazyLock::new(|| {
    let mut sim = new_game();
    let plan = sensible_opening(&mut sim);
    (saved(&sim), plan)
});

#[test]
fn a_camp_kept_clear_for_half_a_year_puts_in_more_plant_and_one_seldom_called_at_takes_some_out() {
    let (file, plan) = &*OPENING;
    let mut kept = loaded(file);
    let mut neglected = loaded(file);
    neglected.set_timetable(plan.log_train, Timetable::at(&[TimeOfDay::hm(8, 0)], Weekdays::of(&[Weekday::Monday]))).unwrap();
    let wants = |sim: &Simulation| sim.site_view(plan.camp).unwrap().needs[0].per_month;
    let before = wants(&kept);
    let year = kept.calendar().date(kept.now()).year + 1;
    for sim in [&mut kept, &mut neglected] {
        run_sensibly_to(sim, year, |_| {});
        assert_conserved(sim);
    }
    let size = |sim: &Simulation| sim.plant_view(plan.camp).unwrap().size;
    eprintln!("{} {:?}\n{} {:?}", size(&kept), kept.plant_view(plan.camp), size(&neglected), neglected.plant_view(plan.camp));
    assert!(size(&kept) > 1.0 && wants(&kept) > before * 1.2);
    assert!(kept.log().iter().any(|l| l.text.contains("has been well served and can sell more")));
    assert!(size(&neglected) < 1.0 && wants(&neglected) < before);
    assert!(neglected.log().iter().any(|l| l.text.contains("for want of trains")));
    // A plan to grow is never on trains alone: the checks say what else there must be.
    assert!(kept.plant_view(plan.camp).unwrap().checks.iter().any(|c| c.words.contains("Customers would take")));
}
