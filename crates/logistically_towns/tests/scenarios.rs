//! Scenario tests: short stories about towns, told through the public API.
use logistically_core::{GameTime, Ground, Money, PartyId, SiteId, Span, TownId};
use logistically_towns::plat::survey_lot;
use logistically_towns::*;

const RAILWAY: PartyId = PartyId(1);
const LAND_CO: PartyId = PartyId(2);
const SETTLERS: PartyId = PartyId(3);
const MINING_CO: PartyId = PartyId(4);

fn flat(_: f64, _: f64) -> f32 {
    50.0
}

fn month(n: i64) -> GameTime {
    GameTime(0) + Span::days(30 * n)
}

fn site(name: &str, at: P2, plan: PlatPlan) -> TownSite {
    TownSite {
        name: name.to_string(),
        station: at,
        track_heading: 0.0,
        plan,
        townsite_company: LAND_CO,
        railway: RAILWAY,
        residents: SETTLERS,
        tenure: Tenure::RailwayGrant { holder: RAILWAY },
    }
}

fn posting(site: u32, at: P2, unskilled: u32, wage: f64) -> JobPosting {
    JobPosting {
        site: SiteId(site),
        at,
        openings: [unskilled, 0],
        wage: [Money::dollars(wage), Money::dollars(wage * 1.6)],
    }
}

/// The game's side of migration in these stories: carry everyone who wants to move.
fn carry_everyone(towns: &mut Towns) {
    for d in towns.migration_demand().to_vec() {
        let people = match d.from {
            Origin::Town(from) => towns.board(from, d.people).unwrap(),
            Origin::OffMap => d.people,
        };
        towns.arrive(d.to, d.from, people).unwrap();
    }
}

#[test]
fn a_station_on_a_plain_is_platted_around_a_river_and_a_steep_bank() {
    // A plain at 50 m. A river runs east-west 100 m south of the station; east of
    // x = 60 the land climbs a steep bank.
    let ground = |x: f64, z: f64| -> f32 {
        if (100.0..130.0).contains(&z) {
            -2.0
        } else if x > 60.0 {
            (50.0 + (x - 60.0) * 0.4) as f32
        } else {
            50.0
        }
    };
    let mut towns = Towns::new(1, GameTime(0));
    let town = towns
        .found_town(&site("Riverbend", P2::new(0.0, 0.0), PlatPlan::TTown), &ground, GameTime(0))
        .unwrap();

    let events = towns.take_events();
    let Some(TownEvent::TownFounded { plots, rejected_water, rejected_slope, .. }) =
        events.iter().find(|e| matches!(e, TownEvent::TownFounded { .. }))
    else {
        panic!("no founding event");
    };
    assert!(*plots > 30, "a real plat: {plots} plots");
    assert!(*rejected_water > 0, "lots in the river were left out");
    assert!(*rejected_slope > 0, "lots on the bank were left out");

    // Every plot the surveyor kept is dry and buildable, and none reaches past the
    // foot of the bank or into the river.
    for p in towns.plots_of(town).filter(|p| p.zone != Zone::Railway) {
        assert!(survey_lot(&p.footprint, &ground).is_ok());
        for c in p.footprint.corners() {
            assert!(!(100.0..130.0).contains(&c.z), "plot {:?} in the river", p.id);
        }
    }
    // The land company bought the grant land from the railway.
    assert!(events.iter().any(|e| matches!(
        e,
        TownEvent::LandAcquired { buyer, seller: Some(s), .. } if *buyer == LAND_CO && *s == RAILWAY
    )));
    // Plots carry owners and uses.
    assert!(towns.plots_of(town).any(|p| p.owner == RAILWAY && p.siding_access));
    assert!(towns.plots_of(town).any(|p| p.owner == LAND_CO && p.zone == Zone::Commercial));
    assert!(towns.plots_of(town).all(|p| p.current_use() == PlotUse::Vacant || p.zone == Zone::Railway));
}

#[test]
fn plots_nearer_the_station_are_worth_more_and_the_breakdown_says_why() {
    let mut towns = Towns::new(2, GameTime(0));
    let town = towns
        .found_town(&site("Plainview", P2::new(1000.0, 2000.0), PlatPlan::Orthogonal), &flat, GameTime(0))
        .unwrap();
    let residential: Vec<&Plot> = towns.plots_of(town).filter(|p| p.zone == Zone::Residential).collect();
    let near = residential.iter().min_by(|a, b| a.walk_to_station.total_cmp(&b.walk_to_station)).unwrap();
    let far = residential.iter().max_by(|a, b| a.walk_to_station.total_cmp(&b.walk_to_station)).unwrap();
    let v_near = towns.valuation(near.id).unwrap();
    let v_far = towns.valuation(far.id).unwrap();
    assert!(v_near.land > v_far.land);
    let walk = |v: &Valuation| *v.line(ValueFactor::StationWalk).unwrap();
    assert!(walk(&v_near).amount > walk(&v_far).amount);
    assert!(walk(&v_near).measure < walk(&v_far).measure, "the measure is the walking distance");
    for v in [&v_near, &v_far] {
        assert_eq!(v.lines.iter().map(|l| l.amount).sum::<Money>(), v.land);
    }

    // Main street frontage and a siding are reasons too.
    let main = towns.plots_of(town).find(|p| p.zone == Zone::Commercial).unwrap();
    assert!(towns.valuation(main.id).unwrap().line(ValueFactor::MainStreet).is_some());
    let trackside = towns.plots_of(town).find(|p| p.siding_access && p.zone == Zone::Industrial).unwrap();
    assert!(towns.valuation(trackside.id).unwrap().line(ValueFactor::Siding).is_some());

    // A locomotive yard next to the near lot costs it value, and says so.
    let before = towns.valuation(near.id).unwrap().land;
    let near_id = near.id;
    let yard = Nuisance { at: near.footprint.centre, radius: 300.0, strength: 0.6 };
    towns.set_nuisances(town, vec![yard]).unwrap();
    let after = towns.valuation(near_id).unwrap();
    assert!(after.land < before);
    assert!(after.line(ValueFactor::Nuisance).unwrap().amount < Money::ZERO);
}

#[test]
fn a_remote_mine_cannot_staff_until_housing_is_built() {
    let mut towns = Towns::new(3, GameTime(0));
    let town = towns.found_town(&site("Junction", P2::new(0.0, 0.0), PlatPlan::TTown), &flat, GameTime(0)).unwrap();
    towns.arrive(town, Origin::OffMap, 450).unwrap();
    let mine_at = P2::new(15_000.0, 4_000.0);
    let jobs = [posting(7, mine_at, 40, 45.0)];
    let inputs = Inputs { jobs: &jobs, ..Inputs::default() };

    let report = towns.advance(month(1), &inputs, &flat).unwrap();
    let st = report.staffing[0];
    assert_eq!(st.fraction, 0.0);
    assert_eq!(st.shortfall, Some(Shortfall::NoReachableWorkers));
    assert!(
        !report.migration.iter().any(|d| d.to != town),
        "nobody can be sent to a mine they could not live near"
    );

    // The mining company builds a company town at the mine.
    let terms = CompanyTerms { rent: Money::dollars(5.0), store: true, store_markup: 0.1 };
    let camp = towns
        .open_company_town(
            &CompanyTownSpec {
                name: "Mine No. 1".into(),
                employer: SiteId(7),
                owner: MINING_CO,
                at: mine_at + P2::new(0.0, 300.0),
                heading: 0.3,
                houses: 35,
                terms,
            },
            &flat,
            month(1),
        )
        .unwrap();
    assert!(towns.take_events().iter().any(|e| matches!(
        e,
        TownEvent::CompanyHousingBuilt { owner, cost, .. } if *owner == MINING_CO && *cost > Money::ZERO
    )));

    // Housing alone staffs nothing: the next month, people want to go there...
    let report = towns.advance(month(2), &inputs, &flat).unwrap();
    assert_eq!(report.staffing[0].fraction, 0.0);
    let to_mine: u32 = report.migration.iter().filter(|d| d.to == camp).map(|d| d.people).sum();
    assert!(to_mine > 100, "families want to move to the mine: {to_mine}");
    // ...and some of them are the idle men of Junction, nearest first.
    assert!(report.migration.iter().any(|d| d.to == camp && d.from == Origin::Town(town)));

    // The game carries them; once they have arrived the mine is staffed.
    carry_everyone(&mut towns);
    let report = towns.advance(month(3), &inputs, &flat).unwrap();
    assert!(report.staffing[0].fraction > 0.95, "staffed: {:?}", report.staffing[0]);
    assert!(report.staffing[0].housed > 30.0);
    assert!(towns.take_events().iter().any(|e| matches!(e, TownEvent::CompanyIncome { owner, .. } if *owner == MINING_CO)));
}

#[test]
fn a_remote_mine_staffs_from_a_town_once_a_commute_exists() {
    let mut towns = Towns::new(4, GameTime(0));
    let town = towns.found_town(&site("Junction", P2::new(0.0, 0.0), PlatPlan::TTown), &flat, GameTime(0)).unwrap();
    towns.arrive(town, Origin::OffMap, 450).unwrap();
    let jobs = [posting(7, P2::new(15_000.0, 0.0), 40, 45.0)];
    let report = towns.advance(month(1), &Inputs { jobs: &jobs, ..Inputs::default() }, &flat).unwrap();
    assert_eq!(report.staffing[0].fraction, 0.0);

    // A workmen's train makes the trip in 35 minutes.
    let commutes = [Commute { town, site: SiteId(7), minutes: 35.0 }];
    let inputs = Inputs { jobs: &jobs, commutes: &commutes, ..Inputs::default() };
    let report = towns.advance(month(2), &inputs, &flat).unwrap();
    assert_eq!(report.staffing[0].fraction, 1.0);
    assert_eq!(report.staffing[0].commuting, 40.0);
}

#[test]
fn a_construction_camp_moves_with_the_railhead_and_one_camp_becomes_a_town() {
    let mut towns = Towns::new(5, GameTime(0));
    towns.migration_mode = MigrationMode::SettleDirectlyWithoutTransport;
    let crew = 9;
    let first = P2::new(-20_000.0, 0.0);
    let camp = towns
        .open_camp(
            &CampSpec {
                name: "End of Track".into(),
                employer: SiteId(crew),
                owner: RAILWAY,
                at: first,
                heading: 0.0,
                bunkhouses: 2,
            },
            &flat,
            GameTime(0),
        )
        .unwrap();

    // A winter at the first site: the camp fills and followers gather.
    let jobs = [posting(crew, first, 80, 40.0)];
    let report = towns.advance(month(5), &Inputs { jobs: &jobs, ..Inputs::default() }, &flat).unwrap();
    assert!(report.staffing[0].fraction > 0.9);
    assert!(towns.town(camp).unwrap().followers > 10.0);

    // In spring the railhead moves on 8 km; a station stays behind.
    let second = P2::new(-12_000.0, 0.0);
    let station = site("Winter Quarters", first, PlatPlan::Orthogonal);
    let left = towns.relocate_camp(camp, second, 0.0, Some(&station), &flat, month(5)).unwrap();
    let new_town = left.expect("a winter camp leaves a town behind");
    let t = towns.town(new_town).unwrap();
    assert_eq!(t.name, "Winter Quarters");
    assert!(t.households >= 1.0);
    assert!(towns.take_events().iter().any(|e| matches!(e, TownEvent::CampMoved { .. })));
    assert!(towns.town(camp).unwrap().centre().distance(second) < 1.0);

    // The workers moved with the camp, so the crew at the new railhead is staffed.
    let jobs = [posting(crew, second, 80, 40.0)];
    let report = towns.advance(month(6), &Inputs { jobs: &jobs, ..Inputs::default() }, &flat).unwrap();
    assert!(report.staffing[0].fraction > 0.85, "{:?}", report.staffing[0]);

    // If the railhead runs far ahead of the camp, the crew goes short.
    let far = P2::new(-2_000.0, 0.0);
    let jobs = [posting(crew, far, 80, 40.0)];
    let report = towns.advance(month(7), &Inputs { jobs: &jobs, ..Inputs::default() }, &flat).unwrap();
    assert!(report.staffing[0].fraction < 0.5);

    // A brief stop leaves nothing behind.
    let stop = site("Siding 12", second, PlatPlan::TTown);
    let left = towns.relocate_camp(camp, far, 0.0, Some(&stop), &flat, month(7)).unwrap();
    assert_eq!(left, None);
}

#[test]
fn a_town_with_no_jobs_shrinks() {
    let mut towns = Towns::new(6, GameTime(0));
    let town = towns.found_town(&site("Hopeful", P2::new(0.0, 0.0), PlatPlan::Symmetric), &flat, GameTime(0)).unwrap();
    towns.arrive(town, Origin::OffMap, 900).unwrap();
    let start = towns.town(town).unwrap().households;
    towns.advance(month(36), &Inputs::default(), &flat).unwrap();
    let end = towns.town(town).unwrap().households;
    assert!(end < start * 0.4, "{start} households fell only to {end}");
    let events = towns.take_events();
    assert!(events.iter().any(|e| matches!(e, TownEvent::MigrantsLeft { .. })));
    assert!(events.iter().any(|e| matches!(e, TownEvent::Built { kind: BuildingKind::House, .. })));
    assert!(
        events.iter().any(|e| matches!(e, TownEvent::BuildingAbandoned { .. })),
        "empty houses are abandoned"
    );
    assert!(towns.town(town).unwrap().labour.unemployment > 0.5);
}

#[test]
fn a_town_with_work_grows_builds_and_plats_an_addition() {
    let mut towns = Towns::new(7, GameTime(0));
    towns.migration_mode = MigrationMode::SettleDirectlyWithoutTransport;
    let town = towns.found_town(&site("Millford", P2::new(0.0, 0.0), PlatPlan::TTown), &flat, GameTime(0)).unwrap();
    let jobs = [posting(1, P2::new(400.0, 300.0), 300, 45.0), posting(2, P2::new(-200.0, -500.0), 100, 50.0)];
    let conditions = [TownConditions { town, service: 0.8, goods: 0.9 }];
    let inputs = Inputs { jobs: &jobs, conditions: &conditions, ..Inputs::default() };
    towns.advance(month(48), &inputs, &flat).unwrap();
    let t = towns.town(town).unwrap();
    assert!(t.households > 200.0, "households {}", t.households);
    let events = towns.take_events();
    assert!(events.iter().any(|e| matches!(e, TownEvent::AdditionPlatted { .. })));
    assert!(events.iter().any(|e| matches!(e, TownEvent::Built { kind: BuildingKind::Shop, .. })));
    assert!(events.iter().any(|e| matches!(e, TownEvent::Built { kind: BuildingKind::School, .. })));
    assert!(events.iter().any(|e| matches!(
        e,
        TownEvent::PlotSold { seller, buyer, method: SaleMethod::PriceList, .. } if *seller == LAND_CO && *buyer == SETTLERS
    )));
    assert!(towns.staffing(SiteId(1)).unwrap().fraction > 0.95);
    // Land is dearer in the grown town than when it was platted.
    let main = towns.plots_of(town).find(|p| p.zone == Zone::Commercial).unwrap();
    assert!(towns.valuation(main.id).unwrap().line(ValueFactor::TownSizeAndDemand).unwrap().measure > 0.1);
}

#[test]
fn a_plot_auction_pays_the_townsite_company() {
    let mut towns = Towns::new(8, GameTime(0));
    let town = towns.found_town(&site("Auctionville", P2::new(0.0, 0.0), PlatPlan::TTown), &flat, GameTime(0)).unwrap();
    towns.take_events();
    let best = towns
        .plots_of(town)
        .filter(|p| p.zone == Zone::Commercial)
        .max_by_key(|p| p.assessed)
        .unwrap();
    let (plot, reserve) = (best.id, best.assessed);
    let bids = [
        Bid { bidder: PartyId(10), max_price: reserve.scaled(3.0) },
        Bid { bidder: PartyId(11), max_price: reserve.scaled(2.0) },
    ];
    let sale = towns.auction_plot(plot, reserve, &bids).unwrap();
    assert_eq!(sale.seller, LAND_CO);
    assert_eq!(sale.buyer, PartyId(10));
    assert_eq!(sale.price, reserve.scaled(2.0) + Money::dollars(5.0));
    assert_eq!(towns.plot(plot).unwrap().owner, PartyId(10));
    assert!(towns.take_events().contains(&TownEvent::PlotSold {
        town,
        plot,
        seller: LAND_CO,
        buyer: PartyId(10),
        price: sale.price,
        method: SaleMethod::Auction,
    }));
    // Sold is sold.
    assert_eq!(towns.auction_plot(plot, reserve, &bids), Err(TownError::NotForSale(plot)));

    // Trackside lots on the right-of-way are the railway's to sell.
    let trackside = towns.plots_of(town).find(|p| p.siding_access && p.zone == Zone::Industrial).unwrap().id;
    let sale = towns.auction_plot(trackside, Money::ZERO, &[Bid { bidder: PartyId(12), max_price: Money::dollars(100.0) }]).unwrap();
    assert_eq!(sale.seller, RAILWAY);
    towns.build(trackside, BuildingKind::Works, PartyId(12), GameTime(0)).unwrap();

    // Opening day: lots go under the hammer to the excursion crowd.
    let sales = towns.hold_opening_auction(town).unwrap();
    assert!(!sales.is_empty());
    assert!(sales.iter().all(|s| s.seller == LAND_CO && s.method == SaleMethod::Auction));
}

#[test]
fn lots_deeded_to_the_railway_are_its_own_and_settlers_buy_those_it_lists() {
    let mut towns = Towns::new(9, GameTime(0));
    towns.migration_mode = MigrationMode::SettleDirectlyWithoutTransport;
    let town = towns.found_town(&site("Giftford", P2::new(0.0, 0.0), PlatPlan::TTown), &flat, GameTime(0)).unwrap();
    towns.take_events();
    let deeded = towns.deed_lots(town, LAND_CO, RAILWAY, 20).unwrap();
    assert_eq!(deeded.len(), 20);
    assert!(deeded.iter().all(|p| towns.plot(*p).unwrap().owner == RAILWAY));
    let gifts = towns.take_events();
    assert!(gifts.iter().all(|e| matches!(e, TownEvent::PlotSold { method: SaleMethod::Gift, price, .. } if *price == Money::ZERO)));
    // Alternate lots, so the railway has some of each kind and the proprietors keep
    // the rest.
    let zone = |p: &PlotId| towns.plot(*p).unwrap().zone;
    assert!(deeded.iter().any(|p| zone(p) == Zone::Residential) && deeded.iter().any(|p| zone(p) == Zone::Commercial));
    assert!(towns.plots_of(town).any(|p| p.owner == LAND_CO && p.zone == Zone::Commercial));

    // Held lots are not sold; listed ones are, to settlers, and the money is the
    // railway's. The townsite company sells nothing of its own here.
    towns.set_sale_policy(town, SalePolicy::Withheld).unwrap();
    let residential: Vec<PlotId> = deeded.iter().copied().filter(|p| towns.plot(*p).unwrap().zone == Zone::Residential).collect();
    for &p in &residential {
        towns.list_plot(p, RAILWAY).unwrap();
    }
    assert!(towns.list_plot(deeded[0], LAND_CO).is_err(), "only the owner lists a lot");
    let jobs = [posting(1, P2::new(400.0, 300.0), 120, 45.0)];
    let conditions = [TownConditions { town, service: 0.8, goods: 0.9 }];
    let inputs = Inputs { jobs: &jobs, conditions: &conditions, ..Inputs::default() };
    towns.advance(month(6), &inputs, &flat).unwrap();
    let events = towns.take_events();
    let sold: Vec<(PartyId, Money)> = events
        .into_iter()
        .filter_map(|e| match e {
            TownEvent::PlotSold { seller, buyer, price, method: SaleMethod::PriceList, .. } if buyer == SETTLERS => Some((seller, price)),
            _ => None,
        })
        .collect();
    assert!(!sold.is_empty(), "settlers bought listed lots");
    assert!(sold.iter().all(|(seller, price)| *seller == RAILWAY && *price > Money::ZERO));
    assert!(residential.iter().any(|p| towns.plot(*p).unwrap().owner == SETTLERS && !towns.is_listed(*p)));

    // The railway may also put one of its lots under the hammer, though the
    // proprietors sell nothing: a reserve no local bid meets keeps it the railway's.
    let held = *deeded.iter().find(|p| towns.plot(**p).unwrap().owner == RAILWAY).unwrap();
    let assessed = towns.plot(held).unwrap().assessed;
    assert!(matches!(towns.auction_own_plot(held, RAILWAY, assessed.scaled(10.0)), Err(TownError::ReserveNotMet { .. })));
    assert_eq!(towns.plot(held).unwrap().owner, RAILWAY);
    assert!(towns.auction_own_plot(held, LAND_CO, Money::ZERO).is_err(), "only the owner auctions a lot");
    let sale = towns.auction_own_plot(held, RAILWAY, assessed.scaled(0.5)).unwrap();
    assert_eq!((sale.seller, sale.buyer, sale.method), (RAILWAY, SETTLERS, SaleMethod::Auction));
    assert!(sale.price >= assessed.scaled(0.5));
}

#[test]
fn gouging_rent_and_store_prices_bring_a_strike() {
    let run = |rent: f64, markup: f64| -> bool {
        let mut towns = Towns::new(9, GameTime(0));
        towns.migration_mode = MigrationMode::SettleDirectlyWithoutTransport;
        let at = P2::new(10_000.0, 10_000.0);
        towns
            .open_company_town(
                &CompanyTownSpec {
                    name: "Pullman".into(),
                    employer: SiteId(3),
                    owner: MINING_CO,
                    at,
                    heading: 0.0,
                    houses: 30,
                    terms: CompanyTerms { rent: Money::dollars(rent), store: true, store_markup: markup },
                },
                &flat,
                GameTime(0),
            )
            .unwrap();
        let jobs = [posting(3, at, 35, 32.0)];
        towns.advance(month(12), &Inputs { jobs: &jobs, ..Inputs::default() }, &flat).unwrap();
        towns.take_events().iter().any(|e| matches!(e, TownEvent::Strike { .. }))
    };
    assert!(run(14.0, 0.8), "dear rent and a gouging store bring a strike");
    assert!(!run(4.0, 0.05), "fair terms keep the peace");
}

#[test]
fn bad_input_is_refused_not_panicked_on() {
    let mut towns = Towns::new(10, GameTime(0));
    let mut s = site("Nowhere", P2::new(f64::NAN, 0.0), PlatPlan::TTown);
    assert!(matches!(towns.found_town(&s, &flat, GameTime(0)), Err(TownError::BadInput(_))));
    s.station = P2::new(0.0, 0.0);
    let sea = |_: f64, _: f64| -5.0f32;
    assert_eq!(towns.found_town(&s, &sea, GameTime(0)), Err(TownError::InWater));
    assert_eq!(towns.arrive(TownId(99), Origin::OffMap, 5), Err(TownError::UnknownTown(TownId(99))));
    towns.advance(month(2), &Inputs::default(), &flat).unwrap();
    assert_eq!(towns.advance(month(1), &Inputs::default(), &flat), Err(TownError::TimeWentBackwards));
}

/// Two hundred towns, mostly small, a few hundred employers: one month.
#[test]
fn two_hundred_towns_advance_a_month_quickly() {
    let mut towns = Towns::new(11, GameTime(0));
    towns.migration_mode = MigrationMode::SettleDirectlyWithoutTransport;
    let mut rng = logistically_core::Rng::new(42);
    let mut jobs = Vec::new();
    for n in 0..200u32 {
        let at = P2::new(rng.range(-32_000.0, 32_000.0), rng.range(-32_000.0, 32_000.0));
        let plan = [PlatPlan::TTown, PlatPlan::Orthogonal, PlatPlan::Symmetric][n as usize % 3];
        let mut s = site(&format!("Town {n}"), at, plan);
        s.track_heading = rng.range(0.0, 3.0);
        let town = towns.found_town(&s, &flat, GameTime(0)).unwrap();
        // Mostly small, a few large.
        let people = if n % 20 == 0 { 4000 } else { rng.range(40.0, 900.0) as u32 };
        towns.arrive(town, Origin::OffMap, people).unwrap();
        for _ in 0..2 {
            let off = P2::new(rng.range(-2000.0, 2000.0), rng.range(-2000.0, 2000.0));
            jobs.push(posting(jobs.len() as u32, at + off, rng.range(5.0, 120.0) as u32, rng.range(30.0, 60.0)));
        }
    }
    let conditions: Vec<TownConditions> =
        (0..200).map(|n| TownConditions { town: TownId(n), service: 0.5, goods: 0.7 }).collect();
    let inputs = Inputs { jobs: &jobs, conditions: &conditions, ..Inputs::default() };
    // Warm up for a year so towns have built and platted.
    towns.advance(month(12), &inputs, &flat).unwrap();
    let plots: usize = towns.towns().map(|t| t.plots.len()).sum();
    let started = std::time::Instant::now();
    towns.advance(month(13), &inputs, &flat).unwrap();
    let elapsed = started.elapsed();
    println!("200 towns, {plots} plots, {} jobs: one month in {elapsed:?}", jobs.len());
    // Generous enough for an unoptimised test build; see the crate report for release.
    assert!(elapsed.as_millis() < 500, "{elapsed:?}");
}

#[allow(dead_code)]
fn assert_ground_is_object_safe(g: &dyn Ground) -> f32 {
    g.height(0.0, 0.0)
}
