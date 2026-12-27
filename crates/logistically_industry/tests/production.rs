//! Works production over time, built from the shipped data.
use logistically_core::{Catalog, CommodityId, GameTime, PartyId, SiteId, Stocks};
use logistically_industry::{
    Cause, Deposit, IndustryData, Report, Stall, Works, WorksError, WorksKindId, load_default, tuning,
};

struct World {
    data: IndustryData,
    catalog: Catalog,
    stocks: Stocks,
}

impl World {
    fn new() -> Self {
        let mut catalog = Catalog::new();
        let data = load_default(&mut catalog).unwrap();
        World {
            data,
            catalog,
            stocks: Stocks::new(),
        }
    }

    fn id(&self, key: &str) -> CommodityId {
        self.catalog.id(key).unwrap()
    }

    fn kind(&self, key: &str) -> WorksKindId {
        self.data.works_by_key(key).unwrap().id
    }

    fn recipe(&self, key: &str) -> logistically_industry::RecipeId {
        self.data.recipe_by_key(key).unwrap().id
    }

    fn deposit(&self, key: &str, size: f64, grade: f64) -> Deposit {
        Deposit::new(self.data.deposit_by_key(key).unwrap(), size, grade).unwrap()
    }

    fn build(&mut self, kind: &str, tier: usize, deposit: Option<Deposit>) -> Works {
        let kind = self.kind(kind);
        Works::build(
            &self.data,
            kind,
            tier,
            SiteId(1),
            1970,
            GameTime(0),
            deposit,
            &mut self.stocks,
        )
        .unwrap()
    }

    /// Sets a stock's quantity and capacity outright.
    fn fill(&mut self, works: &Works, key: &str, quantity: f64, capacity: f64) {
        let stock = works.stock(self.id(key)).unwrap();
        let s = self.stocks.get_mut(stock);
        s.capacity = capacity;
        s.quantity = quantity;
    }

    fn qty(&self, works: &Works, key: &str) -> f64 {
        self.stocks.get(works.stock(self.id(key)).unwrap()).quantity
    }
}

fn day(n: f64) -> GameTime {
    GameTime((n * 86_400.0).round() as i64)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * (1.0 + a.abs().max(b.abs()))
}

#[test]
fn a_blast_furnace_turns_ore_coke_and_limestone_into_pig_iron_and_slag() {
    let mut w = World::new();
    let mut furnace = w.build("blast_furnace", 0, None);
    w.fill(&furnace, "iron_ore", 10_000.0, 10_000.0);
    w.fill(&furnace, "coke", 10_000.0, 10_000.0);
    w.fill(&furnace, "limestone", 10_000.0, 10_000.0);
    w.fill(&furnace, "pig_iron", 0.0, 10_000.0);
    w.fill(&furnace, "slag", 0.0, 10_000.0);
    let report = furnace.advance(day(10.0), 1.0, &mut w.stocks).unwrap();
    // Tier one makes 30 tonnes a day.
    assert!(close(w.qty(&furnace, "pig_iron"), 300.0));
    assert!(close(w.qty(&furnace, "slag"), 240.0));
    assert!(close(w.qty(&furnace, "iron_ore"), 10_000.0 - 660.0));
    assert!(close(report.produced_of(w.id("pig_iron")), 300.0));
    assert!(close(report.working_days, 10.0));
    assert!(!report.idle && report.stalls.is_empty());
}

#[test]
fn output_is_proportional_to_staffing() {
    let mut w = World::new();
    let mut furnace = w.build("blast_furnace", 0, None);
    for k in ["iron_ore", "coke", "limestone"] {
        w.fill(&furnace, k, 10_000.0, 10_000.0);
    }
    w.fill(&furnace, "pig_iron", 0.0, 10_000.0);
    w.fill(&furnace, "slag", 0.0, 10_000.0);
    furnace.advance(day(10.0), 0.5, &mut w.stocks).unwrap();
    assert!(close(w.qty(&furnace, "pig_iron"), 150.0));
    // More than a full workforce is no better than a full one.
    furnace.advance(day(20.0), 3.0, &mut w.stocks).unwrap();
    assert!(close(w.qty(&furnace, "pig_iron"), 450.0));
}

#[test]
fn below_the_minimum_crew_nothing_is_made_and_the_report_says_so() {
    let mut w = World::new();
    let mut furnace = w.build("blast_furnace", 0, None);
    for k in ["iron_ore", "coke", "limestone"] {
        w.fill(&furnace, k, 1000.0, 1000.0);
    }
    let report = furnace
        .advance(day(5.0), tuning::MIN_STAFFING_TO_RUN * 0.9, &mut w.stocks)
        .unwrap();
    assert_eq!(w.qty(&furnace, "pig_iron"), 0.0);
    assert!(report.idle);
    assert_eq!(report.stalls, vec![Stall::Understaffed]);
}

#[test]
fn production_stops_when_an_input_runs_out_and_names_it() {
    let mut w = World::new();
    let mut furnace = w.build("blast_furnace", 0, None);
    w.fill(&furnace, "iron_ore", 10_000.0, 10_000.0);
    w.fill(&furnace, "limestone", 10_000.0, 10_000.0);
    // Two tonnes of coke per tonne of iron: 100 t of coke is 50 t of iron.
    w.fill(&furnace, "coke", 100.0, 10_000.0);
    w.fill(&furnace, "pig_iron", 0.0, 10_000.0);
    w.fill(&furnace, "slag", 0.0, 10_000.0);
    let report = furnace.advance(day(10.0), 1.0, &mut w.stocks).unwrap();
    assert!(close(w.qty(&furnace, "pig_iron"), 50.0));
    assert_eq!(w.qty(&furnace, "coke"), 0.0);
    assert!(close(report.working_days, 50.0 / 30.0));
    assert!(report.idle);
    assert_eq!(
        report.stalls,
        vec![Stall::Starved {
            recipe: w.recipe("smelt_pig_iron_hot_blast"),
            commodity: w.id("coke")
        }]
    );
}

#[test]
fn production_stops_when_an_output_stock_is_full() {
    let mut w = World::new();
    let mut furnace = w.build("blast_furnace", 0, None);
    for k in ["iron_ore", "coke", "limestone"] {
        w.fill(&furnace, k, 10_000.0, 10_000.0);
    }
    w.fill(&furnace, "pig_iron", 0.0, 10_000.0);
    w.fill(&furnace, "slag", 0.0, 40.0);
    let report = furnace.advance(day(10.0), 1.0, &mut w.stocks).unwrap();
    // 0.8 t of slag per tonne of iron: the slag bank fills at 50 t of iron.
    assert!(close(w.qty(&furnace, "pig_iron"), 50.0));
    assert!(
        matches!(report.stalls[..], [Stall::OutputFull { commodity, .. }] if commodity == w.id("slag"))
    );
}

/// Runs a scenario with several recipes stopping at different times, either in one
/// call or in many, and returns every stock quantity afterwards.
fn ironworks_scenario(slices: &[f64]) -> Vec<f64> {
    let mut w = World::new();
    let mut works = w.build("ironworks", 0, None);
    let rails = w.recipe("puddle_and_roll_rails");
    let bar = w.recipe("puddle_and_roll_bar");
    let plate = w.recipe("puddle_and_roll_plate");
    works
        .set_mix(&[(rails, 0.5), (bar, 0.3), (plate, 0.2)])
        .unwrap();
    w.fill(&works, "pig_iron", 400.0, 10_000.0);
    w.fill(&works, "steam_coal", 900.0, 10_000.0);
    w.fill(&works, "iron_rail", 0.0, 60.0);
    w.fill(&works, "iron_bar", 0.0, 10_000.0);
    w.fill(&works, "iron_plate", 0.0, 25.0);
    w.fill(&works, "scrap", 0.0, 10_000.0);
    let mut t = 0.0;
    for s in slices {
        t += s;
        works.advance(day(t), 0.8, &mut w.stocks).unwrap();
    }
    [
        "pig_iron",
        "steam_coal",
        "iron_rail",
        "iron_bar",
        "iron_plate",
        "scrap",
    ]
    .iter()
    .map(|k| w.qty(&works, k))
    .collect()
}

#[test]
fn results_do_not_depend_on_how_time_is_sliced() {
    let whole = ironworks_scenario(&[30.0]);
    let hourly = ironworks_scenario(&[1.0 / 24.0; 720]);
    let ragged: Vec<f64> = [0.3, 2.9, 0.01, 7.0, 1.79, 18.0].to_vec();
    assert!(close(ragged.iter().sum::<f64>(), 30.0));
    let uneven = ironworks_scenario(&ragged);
    for ((a, b), c) in whole.iter().zip(&hourly).zip(&uneven) {
        assert!(
            close(*a, *b) && close(*a, *c),
            "{whole:?}\n{hourly:?}\n{uneven:?}"
        );
    }
    // The scenario really does stop recipes part-way: rails and plate fill up,
    // and the pig iron or coal runs out.
    assert!(close(whole[2], 60.0) && close(whole[4], 25.0));
    assert!(whole[0] < 1e-6 || whole[1] < 1e-6);
}

#[test]
fn a_mine_works_out_its_deposit_and_reports_it_depleted() {
    let mut w = World::new();
    let seam = w.deposit("steam_coal_seam", 1000.0, 1.0);
    let mut colliery = w.build("colliery", 0, Some(seam));
    w.fill(&colliery, "pit_props", 1000.0, 1000.0);
    w.fill(&colliery, "steam_coal", 0.0, 1e9);
    let report = colliery.advance(day(10.0), 1.0, &mut w.stocks).unwrap();
    // 300 t a day would be 3000 t; the seam holds 1000.
    assert!(close(w.qty(&colliery, "steam_coal"), 1000.0));
    assert!(close(report.drawn, 1000.0));
    assert_eq!(colliery.deposit().unwrap().remaining(), Some(0.0));
    assert_eq!(
        report.stalls,
        vec![Stall::Depleted {
            recipe: w.recipe("mine_steam_coal")
        }]
    );
    // What is left after closing is the worked-out deposit.
    let returned = colliery.close().unwrap();
    assert!(returned.is_exhausted());
}

#[test]
fn a_richer_deposit_yields_more_per_day() {
    let mut w = World::new();
    let rich = w.deposit("iron_ore_body", 1e9, 1.4);
    let mut mine = w.build("iron_mine", 0, Some(rich));
    w.fill(&mine, "pit_props", 1000.0, 1000.0);
    w.fill(&mine, "iron_ore", 0.0, 1e9);
    mine.advance(day(1.0), 1.0, &mut w.stocks).unwrap();
    assert!(close(w.qty(&mine, "iron_ore"), 150.0 * 1.4));
}

#[test]
fn tier_supplies_are_used_up_with_the_work() {
    let mut w = World::new();
    let seam = w.deposit("steam_coal_seam", 1e9, 1.0);
    let mut colliery = w.build("colliery", 0, Some(seam));
    // 0.02 m3 of props per tonne: 2 m3 is 100 t of coal.
    w.fill(&colliery, "pit_props", 2.0, 100.0);
    w.fill(&colliery, "steam_coal", 0.0, 1e9);
    let report = colliery.advance(day(1.0), 1.0, &mut w.stocks).unwrap();
    assert!(close(w.qty(&colliery, "steam_coal"), 100.0));
    assert!(
        matches!(report.stalls[..], [Stall::Starved { commodity, .. }] if commodity == w.id("pit_props"))
    );
}

fn forest_scenario(slices: &[f64]) -> (f64, f64, Report) {
    let mut w = World::new();
    let forest = w.deposit("forest", 10_000.0, 1.0);
    let mut camp = w.build("logging_camp", 0, Some(forest));
    w.fill(&camp, "logs", 0.0, 1e9);
    let mut t = 0.0;
    let mut last = Report::default();
    for s in slices {
        t += s;
        last = camp.advance(day(t), 1.0, &mut w.stocks).unwrap();
    }
    (
        w.qty(&camp, "logs"),
        camp.deposit().unwrap().remaining().unwrap(),
        last,
    )
}

#[test]
fn a_cut_out_forest_keeps_yielding_only_what_grows_back() {
    // 60 work units a day at 1.2 m3 standing per m3 of logs: 72 m3 a day out of a
    // 10,000 m3 stand that regrows 2% a year (about 0.55 m3 a day).
    let (logs, left, report) = forest_scenario(&[400.0]);
    let regrowth_per_day = 10_000.0 * 0.02 / tuning::DAYS_PER_YEAR;
    let days_to_clear = 10_000.0 / (72.0 - regrowth_per_day);
    let expected = (days_to_clear * 72.0 + (400.0 - days_to_clear) * regrowth_per_day) / 1.2;
    assert!(close(logs, expected), "{logs} vs {expected}");
    assert!(left.abs() < 1e-9);
    assert!(!report.idle);
    assert!(matches!(report.stalls[..], [Stall::RegrowthLimited { .. }]));
    let (sliced_logs, _, _) = forest_scenario(&[0.5; 800]);
    assert!(close(logs, sliced_logs));
}

#[test]
fn an_extraction_works_needs_a_deposit_it_can_work() {
    let mut w = World::new();
    let colliery = w.kind("colliery");
    let refused = Works::build(
        &w.data,
        colliery,
        0,
        SiteId(1),
        1900,
        GameTime(0),
        None,
        &mut w.stocks,
    )
    .unwrap_err();
    assert_eq!(refused.reason, WorksError::NeedsDeposit);

    let ore = w.deposit("iron_ore_body", 1e6, 1.0);
    let refused = Works::build(
        &w.data,
        colliery,
        0,
        SiteId(1),
        1900,
        GameTime(0),
        Some(ore.clone()),
        &mut w.stocks,
    )
    .unwrap_err();
    assert_eq!(refused.reason, WorksError::CannotWorkDeposit);
    assert_eq!(
        refused.deposit,
        Some(ore.clone()),
        "the deposit is handed back"
    );

    let furnace = w.kind("blast_furnace");
    let refused = Works::build(
        &w.data,
        furnace,
        0,
        SiteId(1),
        1900,
        GameTime(0),
        Some(ore),
        &mut w.stocks,
    )
    .unwrap_err();
    assert_eq!(refused.reason, WorksError::NoDepositNeeded);
}

#[test]
fn a_taconite_range_needs_the_taconite_era_mine() {
    let mut w = World::new();
    let mine = w.kind("iron_mine");
    let range = w.deposit("taconite_range", 1e8, 1.0);
    let early = Works::build(
        &w.data,
        mine,
        0,
        SiteId(1),
        1960,
        GameTime(0),
        Some(range),
        &mut w.stocks,
    );
    let refused = early.unwrap_err();
    assert_eq!(refused.reason, WorksError::CannotWorkDeposit);
    let ok = Works::build(
        &w.data,
        mine,
        2,
        SiteId(1),
        1960,
        GameTime(0),
        refused.deposit,
        &mut w.stocks,
    )
    .unwrap();
    assert_eq!(ok.mix(), vec![(w.recipe("mine_taconite"), 1.0)]);
}

#[test]
fn a_tier_cannot_be_built_before_its_year() {
    let mut w = World::new();
    let steelworks = w.kind("steelworks");
    let refused = Works::build(
        &w.data,
        steelworks,
        2,
        SiteId(1),
        1900,
        GameTime(0),
        None,
        &mut w.stocks,
    )
    .unwrap_err();
    assert_eq!(refused.reason, WorksError::NotYetAvailable(1955));
    let missing = Works::build(
        &w.data,
        steelworks,
        99,
        SiteId(1),
        1900,
        GameTime(0),
        None,
        &mut w.stocks,
    )
    .unwrap_err();
    assert_eq!(missing.reason, WorksError::NoSuchTier(99));
}

#[test]
fn upgrading_brings_new_recipes_and_charges_for_them() {
    let mut w = World::new();
    let steelworks = w.kind("steelworks");
    let mut works = Works::build(
        &w.data,
        steelworks,
        0,
        SiteId(1),
        1870,
        GameTime(0),
        None,
        &mut w.stocks,
    )
    .unwrap();
    assert!(
        works.stock(w.id("scrap")).is_none(),
        "Bessemer takes no scrap"
    );
    assert_eq!(
        works.upgrade(&w.data, 1870, &mut w.stocks),
        Err(WorksError::NotYetAvailable(1880))
    );

    let cost = works.upgrade(&w.data, 1880, &mut w.stocks).unwrap();
    let tier = &w.data.works[steelworks.index()].tiers[1];
    assert_eq!(cost.money, tier.cost.money.scaled(tuning::UPGRADE_FRACTION));
    assert!(!cost.materials.is_empty());
    assert_eq!(works.tier(), 1);
    assert!(
        works.stock(w.id("scrap")).is_some(),
        "open hearth takes scrap"
    );
    // The Bessemer share carries over; open hearth must be given a share to run.
    let bessemer = w.recipe("bessemer_steel");
    let open_hearth = w.recipe("open_hearth_steel");
    assert_eq!(works.mix(), vec![(bessemer, 1.0), (open_hearth, 0.0)]);
    works
        .set_mix(&[(bessemer, 0.4), (open_hearth, 0.6)])
        .unwrap();

    works.upgrade(&w.data, 1970, &mut w.stocks).unwrap();
    works.upgrade(&w.data, 1970, &mut w.stocks).unwrap();
    assert_eq!(
        works.upgrade(&w.data, 1970, &mut w.stocks),
        Err(WorksError::NoHigherTier)
    );
}

#[test]
fn made_on_site_inputs_have_no_stock() {
    let mut w = World::new();
    let works = w.build("steelworks", 2, None);
    let commodities: Vec<CommodityId> = works.inputs().iter().map(|(c, _)| *c).collect();
    assert!(commodities.contains(&w.id("pig_iron")));
    assert!(commodities.contains(&w.id("lime")));
    assert!(w.catalog.id("oxygen").is_none());
}

#[test]
fn bad_calls_are_refused_rather_than_panicking() {
    let mut w = World::new();
    let mut furnace = w.build("blast_furnace", 0, None);
    furnace.advance(day(2.0), 1.0, &mut w.stocks).unwrap();
    assert_eq!(
        furnace.advance(day(1.0), 1.0, &mut w.stocks),
        Err(WorksError::TimeWentBackwards)
    );
    assert_eq!(
        furnace.advance(day(3.0), f64::NAN, &mut w.stocks),
        Err(WorksError::BadStaffing)
    );
    assert_eq!(
        furnace.advance(day(3.0), -0.5, &mut w.stocks),
        Err(WorksError::BadStaffing)
    );

    let coal_stock = w.stocks.add(w.id("steam_coal"), 10.0);
    assert!(matches!(
        furnace.bind_stock(w.id("coke"), coal_stock, &w.stocks),
        Err(WorksError::WrongCommodity { .. })
    ));
    assert_eq!(
        furnace.bind_stock(w.id("steam_coal"), coal_stock, &w.stocks),
        Err(WorksError::NotUsedHere(w.id("steam_coal")))
    );
    let rails = w.recipe("roll_steel_rails");
    assert_eq!(
        furnace.set_mix(&[(rails, 1.0)]),
        Err(WorksError::NotRunHere(rails))
    );
    let smelt = w.recipe("smelt_pig_iron_hot_blast");
    assert_eq!(furnace.set_mix(&[(smelt, 1.5)]), Err(WorksError::BadShares));

    // A works whose stock was never added to this book.
    let mut empty_book = Stocks::new();
    assert!(matches!(
        furnace.advance(day(4.0), 1.0, &mut empty_book),
        Err(WorksError::MissingStock(_))
    ));
}

#[test]
fn a_works_can_be_moved_onto_a_shared_stock() {
    let mut w = World::new();
    let mut furnace = w.build("blast_furnace", 0, None);
    let yard = w.stocks.add(w.id("pig_iron"), 1e6);
    furnace
        .bind_stock(w.id("pig_iron"), yard, &w.stocks)
        .unwrap();
    for k in ["iron_ore", "coke", "limestone"] {
        w.fill(&furnace, k, 1000.0, 1000.0);
    }
    w.fill(&furnace, "slag", 0.0, 1e6);
    furnace.advance(day(1.0), 1.0, &mut w.stocks).unwrap();
    assert!(close(w.stocks.get(yard).quantity, 30.0));
}

#[test]
fn an_empty_mix_reports_no_recipe() {
    let mut w = World::new();
    let mut furnace = w.build("blast_furnace", 0, None);
    furnace.set_mix(&[]).unwrap();
    let report = furnace.advance(day(1.0), 1.0, &mut w.stocks).unwrap();
    assert!(report.idle);
    assert_eq!(report.stalls, vec![Stall::NoRecipe]);
}

#[test]
fn a_claimed_deposit_carries_its_claim_into_the_works() {
    let mut w = World::new();
    let mut seam = w.deposit("coking_coal_seam", 1e6, 1.0);
    seam.claim(PartyId(7)).unwrap();
    let colliery = w.build("colliery", 0, Some(seam));
    assert_eq!(colliery.deposit().unwrap().claimed_by, Some(PartyId(7)));
    assert_eq!(colliery.mix(), vec![(w.recipe("mine_coking_coal"), 1.0)]);
}

#[test]
fn one_early_logging_camp_keeps_the_first_sawmill_busy_without_a_glut() {
    let w = World::new();
    let logs = w.id("logs");
    let (camp, mill) = (&w.data.works_by_key("logging_camp").unwrap().tiers[0], &w.data.works_by_key("sawmill").unwrap().tiers[0]);
    let (fell, saw) = (w.data.recipe_by_key("fell_timber").unwrap(), w.data.recipe_by_key("saw_lumber").unwrap());
    let cut = camp.capacity / fell.work * fell.output_amount(logs);
    let sawn = mill.capacity / saw.work * saw.input_amount(logs);
    assert!(sawn <= cut && sawn >= 0.9 * cut, "the camp cuts {cut:.0} m3 of logs a day; the mill saws {sawn:.0}");
    assert!(mill.workers < camp.workers, "a mill keeps fewer hands than the camp that feeds it");
}

fn lost(report: &Report, cause: Cause) -> f64 {
    report.lost.iter().filter(|(c, _)| *c == cause).map(|(_, d)| d).sum()
}

#[test]
fn a_works_says_how_much_of_its_time_each_shortage_cost_it() {
    let mut w = World::new();
    let mut mill = w.build("sawmill", 0, None);
    let recipe = w.recipe("saw_lumber");
    mill.run_only(recipe).unwrap();
    // 33 a day of logs' worth of sawing at 1.8 of logs each: four days' logs, then none.
    let logs = w.id("logs");
    w.fill(&mill, "lumber", 0.0, 10_000.0);
    w.fill(&mill, "logs", 1e6, 1e6);
    let daily = mill.advance(day(1.0), 1.0, &mut w.stocks).unwrap().consumed_of(logs);
    w.fill(&mill, "logs", daily * 4.0, 1e6);
    let report = mill.advance(day(11.0), 0.5, &mut w.stocks).unwrap();
    // At half its hands the logs last eight days, and half of those are lost to hands.
    assert!(close(report.ran, 4.0), "{report:?}");
    assert!(close(lost(&report, Cause::Hands), 4.0), "{report:?}");
    assert!(close(lost(&report, Cause::Input(logs)), 2.0), "{report:?}");
}

#[test]
fn a_full_store_is_blamed_for_the_time_it_cost_however_the_time_is_cut_up() {
    let once = |cuts: u32| {
        let mut w = World::new();
        let mut mill = w.build("sawmill", 0, None);
        let recipe = w.recipe("saw_lumber");
        mill.run_only(recipe).unwrap();
        w.fill(&mill, "logs", 1e6, 1e6);
        let lumber = w.id("lumber");
        let (mut ran, mut full) = (0.0, 0.0);
        for i in 1..=cuts {
            let r = mill.advance(day(30.0 * f64::from(i) / f64::from(cuts)), 1.0, &mut w.stocks).unwrap();
            assert!(close(r.ran + r.lost.iter().map(|l| l.1).sum::<f64>(), r.days), "{r:?}");
            ran += r.ran;
            full += lost(&r, Cause::StoreFull(lumber));
        }
        (ran, full)
    };
    let (ran, full) = once(1);
    // Its store holds ten days' work.
    assert!(close(ran, tuning::STOCK_BUFFER_DAYS) && close(full, 20.0), "{ran} {full}");
    let (ran, full) = once(97);
    assert!((ran - 10.0).abs() < 1e-3 && (full - 20.0).abs() < 1e-3, "{ran} {full}");
}

#[test]
fn a_works_on_short_time_makes_less_and_says_its_customers_are_why() {
    let mut w = World::new();
    let mut mill = w.build("sawmill", 0, None);
    let recipe = w.recipe("saw_lumber");
    mill.run_only(recipe).unwrap();
    w.fill(&mill, "logs", 1e6, 1e6);
    w.fill(&mill, "lumber", 0.0, 1e6);
    mill.set_orders(0.6);
    let report = mill.advance(day(10.0), 1.0, &mut w.stocks).unwrap();
    assert!(close(report.ran, 6.0) && close(lost(&report, Cause::Orders), 4.0), "{report:?}");
}

#[test]
fn a_works_given_more_plant_of_the_same_kind_makes_more_and_wants_more_hands() {
    let mut w = World::new();
    let mut mill = w.build("sawmill", 0, None);
    let recipe = w.recipe("saw_lumber");
    mill.run_only(recipe).unwrap();
    w.fill(&mill, "logs", 1e6, 1e6);
    w.fill(&mill, "lumber", 0.0, 1e6);
    let lumber = w.id("lumber");
    let before = mill.advance(day(10.0), 1.0, &mut w.stocks).unwrap().produced_of(lumber);
    let hands = mill.workers();
    mill.resize(&w.data, 1.5, &mut w.stocks).unwrap();
    let after = mill.advance(day(20.0), 1.0, &mut w.stocks).unwrap().produced_of(lumber);
    assert!(close(after, before * 1.5), "{before} then {after}");
    assert_eq!(mill.workers(), (f64::from(hands) * 1.5).round() as u32);
    assert_eq!(mill.mix()[0].1 + mill.mix().iter().skip(1).map(|m| m.1).sum::<f64>(), 1.0, "it still makes what it made");
}

#[test]
fn a_works_short_of_water_makes_what_it_has_water_for_and_says_so() {
    let run = |water: f64, staff: f64| {
        let mut w = World::new();
        let mut mill = w.build("sawmill", 0, None);
        let recipe = w.recipe("saw_lumber");
        mill.run_only(recipe).unwrap();
        w.fill(&mill, "logs", 1e6, 1e6);
        w.fill(&mill, "lumber", 0.0, 1e6);
        mill.set_water(water);
        let report = mill.advance(day(10.0), staff, &mut w.stocks).unwrap();
        assert!(close(report.ran + report.lost.iter().map(|l| l.1).sum::<f64>(), 10.0), "{report:?}");
        report
    };
    let report = run(0.3, 1.0);
    assert!(close(report.ran, 3.0) && close(lost(&report, Cause::Water), 7.0), "{report:?}");
    assert_eq!(report.stalls, vec![Stall::ShortOfWater]);
    // Half the hands could use only half the water anyway.
    let report = run(0.6, 0.5);
    assert!(close(report.ran, 5.0) && lost(&report, Cause::Water) == 0.0 && report.stalls.is_empty(), "{report:?}");
    let report = run(0.0, 1.0);
    assert!(report.idle && close(lost(&report, Cause::Water), 10.0), "{report:?}");
}
