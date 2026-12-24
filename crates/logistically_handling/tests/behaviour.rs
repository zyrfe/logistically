//! Behaviour of stores, equipment, terminals and links, one rule per test.
mod common;

use common::*;
use logistically_core::{CargoHold, GameTime, SiteId, Span, Stocks, VehicleId};
use logistically_handling::*;

const SITE: SiteId = SiteId(0);

fn at(minutes: i64) -> GameTime {
    GameTime(0) + Span::minutes(minutes)
}

/// A terminal with one spot of `positions` reaching one store, with `equipment` there.
struct Rig {
    world: HandlingWorld,
    stocks: Stocks,
    terminal: TerminalId,
    store: StoreId,
}

fn rig(
    g: &Goods,
    kind: StoreKind,
    footprint: f64,
    commodity: logistically_core::CommodityId,
    positions: u16,
    equipment: &[EquipmentKind],
) -> Rig {
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1960));
    world.set_container_commodity(g.boxes, &g.catalog).unwrap();
    let mut stocks = Stocks::new();
    let store = world
        .build_store(&mut stocks, &g.catalog, SITE, kind, footprint, &[commodity])
        .unwrap()
        .id;
    let terminal = world.build_terminal(SITE);
    let spot = world.add_spot(terminal, positions, &[store]).unwrap();
    for &e in equipment {
        world.install(terminal, Place::Spot(spot), e).unwrap();
    }
    Rig {
        world,
        stocks,
        terminal,
        store,
    }
}

impl Rig {
    fn stock(&self) -> logistically_core::StockId {
        self.world.store(self.store).unwrap().compartments()[0]
    }

    fn fill_store(&mut self, quantity: f64) {
        let s = self.stock();
        self.stocks.put(s, quantity);
    }

    fn berth<'a>(&self, position: u16, vehicle: u32, hold: &'a mut CargoHold, order: Order) -> Berth<'a> {
        Berth {
            terminal: self.terminal,
            spot: SpotId(0),
            position,
            vehicle: VehicleId(vehicle),
            hold,
            fittings: Fittings::NONE,
            order,
        }
    }

    fn run(&mut self, now: GameTime, g: &Goods, berths: &mut [Berth]) -> Report {
        self.world.advance(now, &mut self.stocks, &g.catalog, berths).unwrap()
    }
}

#[test]
fn a_hopper_is_not_loaded_with_liquid() {
    let g = goods();
    let mut r = rig(&g, StoreKind::Tank, 100.0, g.oil, 1, &[EquipmentKind::SteamPump]);
    r.fill_store(500.0);
    let mut hold = hopper();
    let order = Order::fill(g.oil);
    let report = {
        let mut berths = [r.berth(0, 1, &mut hold, order)];
        r.run(at(60), &g, &mut berths)
    };
    assert!(hold.is_empty());
    assert_eq!(r.stocks.get(r.stock()).quantity, 500.0);
    assert_eq!(
        report.berths[0].status,
        BerthStatus::Blocked(Blocked::HoldRefuses { commodity: g.oil })
    );
}

#[test]
fn a_full_store_blocks_unloading_and_says_so() {
    let g = goods();
    let mut r = rig(&g, StoreKind::OpenPile, 50.0, g.coal, 1, &[EquipmentKind::ShovelGang]);
    // 50 m² of pile holds 125 m³, which is about 104 tonnes of coal.
    let capacity = r.stocks.get(r.stock()).capacity;
    assert!((capacity - 125.0 / 1.2).abs() < 1e-9);
    r.fill_store(capacity - 5.0);
    let mut hold = hopper();
    hold.put(g.coal, 20.0, &g.catalog);
    let report = {
        let mut berths = [r.berth(0, 1, &mut hold, Order::empty())];
        r.run(at(120), &g, &mut berths)
    };
    assert!((hold.amount(g.coal) - 15.0).abs() < 1e-6);
    assert!((report.berths[0].moved - 5.0).abs() < 1e-6);
    assert_eq!(
        report.berths[0].status,
        BerthStatus::Blocked(Blocked::StoreFull { store: r.store })
    );
}

#[test]
fn an_empty_store_blocks_loading_and_says_so() {
    let g = goods();
    let mut r = rig(&g, StoreKind::Bunker, 50.0, g.coal, 1, &[EquipmentKind::Chute]);
    r.fill_store(8.0);
    let mut hold = hopper();
    let report = {
        let mut berths = [r.berth(0, 1, &mut hold, Order::fill(g.coal))];
        r.run(at(30), &g, &mut berths)
    };
    assert!((hold.amount(g.coal) - 8.0).abs() < 1e-9);
    assert_eq!(
        report.berths[0].status,
        BerthStatus::Blocked(Blocked::StoreEmpty { store: r.store })
    );
}

#[test]
fn halving_staff_halves_throughput() {
    let g = goods();
    let moved = |staffing: f64| {
        let mut r = rig(&g, StoreKind::OpenPile, 1000.0, g.coal, 1, &[EquipmentKind::ShovelGang]);
        r.fill_store(1000.0);
        r.world.set_staffing(r.terminal, staffing).unwrap();
        // A big wagon, so the gang never runs out of work in the hour.
        let mut hold = CargoHold::new(logistically_core::HandlingSet::of(&[logistically_core::Handling::DryBulk]), 100.0, 200.0);
        let mut berths = [r.berth(0, 1, &mut hold, Order::fill(g.coal))];
        r.run(at(60), &g, &mut berths).berths[0].moved
    };
    let full = moved(1.0);
    let half = moved(0.5);
    assert!((full - 15.0).abs() < 1e-9, "a gang shovels 15 t an hour, got {full}");
    assert!((half - full / 2.0).abs() < 1e-9);
}

#[test]
fn no_staff_means_no_work_and_says_so() {
    let g = goods();
    let mut r = rig(&g, StoreKind::OpenPile, 1000.0, g.coal, 1, &[EquipmentKind::ShovelGang]);
    r.fill_store(1000.0);
    r.world.set_staffing(r.terminal, 0.0).unwrap();
    let mut hold = hopper();
    let report = {
        let mut berths = [r.berth(0, 1, &mut hold, Order::fill(g.coal))];
        r.run(at(60), &g, &mut berths)
    };
    assert!(hold.is_empty());
    assert_eq!(report.berths[0].status, BerthStatus::Blocked(Blocked::NoStaff));
    assert!(r.world.set_staffing(r.terminal, 1.5).is_err());
}

#[test]
fn a_shovel_gang_dwells_forty_times_longer_than_a_tipple() {
    let g = goods();
    let dwell = |equipment: EquipmentKind| {
        let mut r = rig(&g, StoreKind::Bunker, 100.0, g.coal, 1, &[equipment]);
        r.fill_store(500.0);
        let mut hold = hopper();
        let mut berths = [r.berth(0, 1, &mut hold, Order::fill(g.coal))];
        let report = r.run(at(180), &g, &mut berths);
        assert_eq!(report.berths[0].status, BerthStatus::Done);
        report.berths[0].finished_at.expect("finished") - GameTime(0)
    };
    // 20 tonnes: 80 minutes for six men at 15 t/h, 2 minutes under a 600 t/h tipple.
    assert_eq!(dwell(EquipmentKind::ShovelGang), Span::minutes(80));
    assert_eq!(dwell(EquipmentKind::Tipple), Span::minutes(2));
}

#[test]
fn a_machine_that_finishes_a_wagon_moves_to_the_next_within_the_same_step() {
    let g = goods();
    let mut r = rig(&g, StoreKind::Bunker, 100.0, g.coal, 3, &[EquipmentKind::Tipple]);
    r.fill_store(500.0);
    let (mut a, mut b, mut c) = (hopper(), hopper(), hopper());
    let report = {
        let mut berths = [
            r.berth(2, 3, &mut c, Order::fill(g.coal)),
            r.berth(0, 1, &mut a, Order::fill(g.coal)),
            r.berth(1, 2, &mut b, Order::fill(g.coal)),
        ];
        r.run(at(10), &g, &mut berths)
    };
    // Worked in position order, two minutes each, back to back.
    assert_eq!(report.berths[1].finished_at, Some(at(2)));
    assert_eq!(report.berths[2].finished_at, Some(at(4)));
    assert_eq!(report.berths[0].finished_at, Some(at(6)));
}

#[test]
fn a_second_wagon_waits_while_the_only_machine_is_busy() {
    let g = goods();
    let mut r = rig(&g, StoreKind::OpenPile, 1000.0, g.coal, 2, &[EquipmentKind::ShovelGang]);
    r.fill_store(1000.0);
    let (mut a, mut b) = (hopper(), hopper());
    let report = {
        let mut berths = [
            r.berth(0, 1, &mut a, Order::fill(g.coal)),
            r.berth(1, 2, &mut b, Order::fill(g.coal)),
        ];
        r.run(at(30), &g, &mut berths)
    };
    assert_eq!(report.berths[0].status, BerthStatus::Working);
    assert_eq!(report.berths[1].status, BerthStatus::Waiting);
    assert!(b.is_empty());
}

#[test]
fn a_trestle_only_empties_wagons_with_bottom_doors() {
    let g = goods();
    let mut r = rig(&g, StoreKind::OpenPile, 1000.0, g.coal, 1, &[EquipmentKind::Trestle]);
    let mut hold = hopper();
    hold.put(g.coal, 20.0, &g.catalog);
    let report = {
        let mut berths = [r.berth(0, 1, &mut hold, Order::empty())];
        r.run(at(10), &g, &mut berths)
    };
    assert_eq!(report.berths[0].status, BerthStatus::Blocked(Blocked::WagonNotFitted));
    let report = {
        let mut berth = r.berth(0, 1, &mut hold, Order::empty());
        berth.fittings = Fittings::BOTTOM_DUMP;
        r.run(at(20), &g, &mut [berth])
    };
    assert_eq!(report.berths[0].status, BerthStatus::Done);
    assert!(hold.is_empty());
}

#[test]
fn a_shovel_gang_cannot_dig_out_a_silo() {
    let g = goods();
    let mut r = rig(&g, StoreKind::Silo, 100.0, g.coal, 1, &[EquipmentKind::ShovelGang]);
    r.fill_store(100.0);
    let mut hold = hopper();
    let report = {
        let mut berths = [r.berth(0, 1, &mut hold, Order::fill(g.coal))];
        r.run(at(60), &g, &mut berths)
    };
    assert_eq!(
        report.berths[0].status,
        BerthStatus::Blocked(Blocked::NoEquipmentForStore { store: r.store })
    );
}

#[test]
fn a_spot_without_suitable_equipment_says_which_class_is_missing() {
    let g = goods();
    let mut r = rig(&g, StoreKind::Tank, 100.0, g.oil, 1, &[]);
    r.fill_store(100.0);
    let mut hold = tank_wagon();
    let report = {
        let mut berths = [r.berth(0, 1, &mut hold, Order::fill(g.oil))];
        r.run(at(60), &g, &mut berths)
    };
    assert_eq!(
        report.berths[0].status,
        BerthStatus::Blocked(Blocked::NoEquipment {
            handling: logistically_core::Handling::LiquidBulk
        })
    );
    let mut coal_hold = hopper();
    let report = {
        let mut berths = [r.berth(0, 1, &mut coal_hold, Order::fill(g.coal))];
        r.run(at(70), &g, &mut berths)
    };
    assert_eq!(
        report.berths[0].status,
        BerthStatus::Blocked(Blocked::NoStore { commodity: g.coal })
    );
}

#[test]
fn passengers_board_from_a_platform() {
    let g = goods();
    let mut r = rig(&g, StoreKind::Platform, 200.0, g.passengers, 1, &[EquipmentKind::PlatformEdge]);
    r.fill_store(150.0);
    let mut coach = CargoHold::new(logistically_core::HandlingSet::of(&[logistically_core::Handling::Passenger]), 10.0, 60.0);
    let report = {
        let mut berths = [r.berth(0, 1, &mut coach, Order::fill(g.passengers))];
        r.run(at(10), &g, &mut berths)
    };
    // 60 m³ at 0.5 m³ a head holds 120 passengers; 2,400 an hour board in 3 minutes.
    assert!((coach.amount(g.passengers) - 120.0).abs() < 1e-9);
    assert_eq!(report.berths[0].status, BerthStatus::Done);
    assert_eq!(report.berths[0].finished_at, Some(at(3)));
}

#[test]
fn bad_berths_are_refused_without_changing_anything() {
    let g = goods();
    let mut r = rig(&g, StoreKind::OpenPile, 1000.0, g.coal, 2, &[EquipmentKind::ShovelGang]);
    r.fill_store(1000.0);
    let (mut a, mut b) = (hopper(), hopper());
    let clock = r.world.clock();
    {
        let mut berths = [
            r.berth(0, 1, &mut a, Order::fill(g.coal)),
            r.berth(0, 2, &mut b, Order::fill(g.coal)),
        ];
        let err = r.world.advance(at(60), &mut r.stocks, &g.catalog, &mut berths);
        assert!(matches!(err, Err(HandlingError::PositionTaken { .. })));
    }
    {
        let mut berths = [r.berth(5, 1, &mut a, Order::fill(g.coal))];
        let err = r.world.advance(at(60), &mut r.stocks, &g.catalog, &mut berths);
        assert!(matches!(err, Err(HandlingError::PositionOutOfRange { .. })));
    }
    {
        let mut berths = [
            r.berth(0, 1, &mut a, Order::fill(g.coal)),
            r.berth(1, 1, &mut b, Order::fill(g.coal)),
        ];
        let err = r.world.advance(at(60), &mut r.stocks, &g.catalog, &mut berths);
        assert_eq!(err, Err(HandlingError::VehicleTwice(VehicleId(1))));
    }
    assert_eq!(r.world.clock(), clock);
    assert!(a.is_empty() && b.is_empty());
    let err = r.world.advance(GameTime(-60), &mut r.stocks, &g.catalog, &mut []);
    assert_eq!(err.unwrap_err(), HandlingError::TimeWentBackwards);
}

#[test]
fn kinds_are_not_built_before_their_year() {
    let g = goods();
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1870));
    let mut stocks = Stocks::new();
    let silo = world.build_store(&mut stocks, &g.catalog, SITE, StoreKind::Silo, 100.0, &[g.coal]);
    assert!(silo.is_ok());
    assert_eq!(
        world.build_store(&mut stocks, &g.catalog, SITE, StoreKind::Tank, 0.5, &[g.oil]).unwrap_err(),
        HandlingError::BadFootprint {
            min_m2: 10.0,
            max_m2: 5_000.0
        }
    );
    assert_eq!(
        world.build_store(&mut stocks, &g.catalog, SITE, StoreKind::Silo, 100.0, &[g.oil]).unwrap_err(),
        HandlingError::Unsuitable(logistically_core::Handling::LiquidBulk)
    );
    let t = world.build_terminal(SITE);
    let spot = world.add_spot(t, 1, &[]).unwrap();
    assert_eq!(
        world.install(t, Place::Spot(spot), EquipmentKind::RotaryDumper).unwrap_err(),
        HandlingError::NotYetAvailable { year: 1900 }
    );
    assert_eq!(
        world.install(t, Place::Spot(spot), EquipmentKind::ContainerCrane).unwrap_err(),
        HandlingError::ContainersLocked
    );
    assert!(world.install(t, Place::Spot(spot), EquipmentKind::ShovelGang).is_ok());
    assert_eq!(world.workers_needed(t), Some(6));
}

#[test]
fn a_store_holds_its_footprint_times_its_density() {
    let g = goods();
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1900));
    let mut stocks = Stocks::new();
    let built = world
        .build_store(&mut stocks, &g.catalog, SITE, StoreKind::Silo, 200.0, &[g.coal])
        .unwrap();
    // 200 m² x 25 m³/m² = 5,000 m³, at 1.2 m³ a tonne.
    let stock = world.store(built.id).unwrap().compartments()[0];
    assert!((stocks.get(stock).capacity - 5_000.0 / 1.2).abs() < 1e-9);
    assert_eq!(built.cost, logistically_core::Money::dollars(3_000.0));
    // Two compartments share the footprint.
    let shed = world
        .build_store(&mut stocks, &g.catalog, SITE, StoreKind::Shed, 100.0, &[g.goods, g.goods])
        .unwrap_err();
    assert_eq!(shed, HandlingError::BadCommodityList);
}

#[test]
fn a_link_delivers_after_its_transit_time_and_counts_what_is_on_the_way() {
    let g = goods();
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1900));
    let mut stocks = Stocks::new();
    let a = stocks.add(g.coal, 10_000.0);
    let b = stocks.add(g.coal, 10_000.0);
    stocks.put(a, 5_000.0);
    // 1.5 km of belt at 2.5 m/s: ten minutes end to end, 600 t/h.
    let link = world
        .build_link(&stocks, &g.catalog, LinkKind::Conveyor, a, b, 1_500.0)
        .unwrap();
    assert_eq!(world.link(link.id).unwrap().transit_seconds(), 600);
    world.advance(at(8), &mut stocks, &g.catalog, &mut []).unwrap();
    assert_eq!(stocks.get(b).quantity, 0.0);
    let on_belt = world.link(link.id).unwrap().in_transit();
    assert!((on_belt - 80.0).abs() < 1e-9);
    assert!((stocks.get(a).quantity + on_belt - 5_000.0).abs() < 1e-9);
    world.advance(at(72), &mut stocks, &g.catalog, &mut []).unwrap();
    // Delivery from minute 10 to minute 72 at 10 t a minute.
    assert!((stocks.get(b).quantity - 620.0).abs() < 1e-9);
    assert_eq!(world.link(link.id).unwrap().status(), LinkStatus::Running);
    assert!(world.take_operating_costs() > logistically_core::Money::ZERO);
}

#[test]
fn a_link_stops_when_the_far_end_is_full_and_holds_what_it_carries() {
    let g = goods();
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1900));
    let mut stocks = Stocks::new();
    let a = stocks.add(g.oil, 10_000.0);
    let b = stocks.add(g.oil, 100.0);
    stocks.put(a, 1_000.0);
    let link = world
        .build_link(&stocks, &g.catalog, LinkKind::Pipeline, a, b, 3_600.0)
        .unwrap()
        .id;
    world.advance(at(240), &mut stocks, &g.catalog, &mut []).unwrap();
    let l = world.link(link).unwrap();
    assert_eq!(l.status(), LinkStatus::DestinationFull);
    assert_eq!(stocks.get(b).quantity, 100.0);
    assert!((stocks.get(a).quantity + l.in_transit() + 100.0 - 1_000.0).abs() < 1e-9);
    // Taking some out of the far end lets it move again.
    stocks.take(b, 50.0);
    let one_step = Span::seconds(logistically_handling::tuning::TICK_SECONDS);
    world.advance(at(240) + one_step, &mut stocks, &g.catalog, &mut []).unwrap();
    let l = world.link(link).unwrap();
    assert!(stocks.get(b).quantity > 50.0);
    assert_ne!(l.status(), LinkStatus::DestinationFull);
    assert!((stocks.get(a).quantity + l.in_transit() + stocks.get(b).quantity + 50.0 - 1_000.0).abs() < 1e-9);
}

#[test]
fn a_link_refuses_mismatched_ends_and_unsuitable_cargo() {
    let g = goods();
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1900));
    let mut stocks = Stocks::new();
    let coal = stocks.add(g.coal, 100.0);
    let oil = stocks.add(g.oil, 100.0);
    let oil2 = stocks.add(g.oil, 100.0);
    let k = LinkKind::Conveyor;
    assert_eq!(world.build_link(&stocks, &g.catalog, k, coal, oil, 10.0).unwrap_err(), HandlingError::MismatchedEnds);
    assert_eq!(
        world.build_link(&stocks, &g.catalog, k, oil, oil2, 10.0).unwrap_err(),
        HandlingError::Unsuitable(logistically_core::Handling::LiquidBulk)
    );
    assert!(matches!(
        world.build_link(&stocks, &g.catalog, LinkKind::Pipeline, oil, oil2, 0.0),
        Err(HandlingError::BadDistance { .. })
    ));
}
