//! Containers: arriving as goods, taking ids, stuffing, lifting, stripping, pooling.
mod common;

use common::*;
use logistically_core::{CargoHold, GameTime, SiteId, Span, Stocks, VehicleId};
use logistically_handling::*;

struct Depot {
    terminal: TerminalId,
    stack: StoreId,
    shed: StoreId,
}

fn depot(world: &mut HandlingWorld, stocks: &mut Stocks, g: &Goods, site: u32) -> Depot {
    let site = SiteId(site);
    let stack = world
        .build_store(stocks, &g.catalog, site, StoreKind::ContainerStack, 1_000.0, &[g.boxes])
        .unwrap()
        .id;
    let shed = world
        .build_store(stocks, &g.catalog, site, StoreKind::Shed, 500.0, &[g.goods])
        .unwrap()
        .id;
    let terminal = world.build_terminal(site);
    let spot = world.add_spot(terminal, 1, &[stack]).unwrap();
    world.install(terminal, Place::Spot(spot), EquipmentKind::ContainerCrane).unwrap();
    world.attach_store(terminal, shed).unwrap();
    world.install(terminal, Place::Yard, EquipmentKind::Forklift).unwrap();
    Depot { terminal, stack, shed }
}

struct Run {
    world: HandlingWorld,
    stocks: Stocks,
    now: GameTime,
}

impl Run {
    /// Works one vehicle at a depot's spot for `minutes`.
    fn work(&mut self, g: &Goods, d: &Depot, hold: &mut CargoHold, order: Order, minutes: i64) -> Report {
        self.now += Span::minutes(minutes);
        let mut berths = [Berth {
            terminal: d.terminal,
            spot: SpotId(0),
            position: 0,
            vehicle: VehicleId(7),
            hold,
            fittings: Fittings::NONE,
            order,
        }];
        self.world.advance(self.now, &mut self.stocks, &g.catalog, &mut berths).unwrap()
    }

    fn idle(&mut self, g: &Goods, minutes: i64) -> Report {
        self.now += Span::minutes(minutes);
        self.world.advance(self.now, &mut self.stocks, &g.catalog, &mut []).unwrap()
    }

    fn total(&self, flat: &CargoHold) -> Vec<f64> {
        let mut t = self.world.tally(&self.stocks);
        add_hold(&mut t, flat);
        t
    }
}

#[test]
fn a_container_round_trip_leaves_the_pool_where_expected() {
    let g = goods();
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1960));
    world.set_container_commodity(g.boxes, &g.catalog).unwrap();
    let mut stocks = Stocks::new();
    let a = depot(&mut world, &mut stocks, &g, 1);
    let b = depot(&mut world, &mut stocks, &g, 2);
    let shed_a = world.store(a.shed).unwrap().compartments()[0];
    let shed_b = world.store(b.shed).unwrap().compartments()[0];
    stocks.put(shed_a, 100.0);
    let mut run = Run {
        world,
        stocks,
        now: GameTime(0),
    };

    // Two new boxes arrive from the works as plain cargo on a flat.
    let mut flat = container_flat();
    assert_eq!(flat.put(g.boxes, 2.0, &g.catalog), 2.0);
    let before = run.total(&flat);
    let r = run.work(&g, &a, &mut flat, Order::LiftOff { pick: Pick::Any }, 10);
    assert_eq!(r.berths[0].status, BerthStatus::Done);
    // Two lifts at 30 an hour.
    assert_eq!(r.berths[0].finished_at, Some(GameTime(0) + Span::minutes(4)));
    assert!(flat.is_empty());
    assert_eq!(run.world.containers().len(), 2);
    assert_eq!(run.world.pool(&run.stocks, a.terminal), Some(PoolCount { empty: 2, loaded: 0 }));

    // Stuff one with goods in A's shed.
    let c0 = run.world.containers().at_stack(a.stack)[0];
    run.world
        .queue_container_job(
            &run.stocks,
            &g.catalog,
            a.terminal,
            ContainerJob::Stuff {
                container: c0,
                store: a.shed,
                commodity: g.goods,
                until: 10.0,
            },
        )
        .unwrap();
    let r = run.idle(&g, 60);
    assert_eq!(r.finished_jobs, vec![(a.terminal, c0)]);
    assert!((run.world.container(c0).unwrap().hold.amount(g.goods) - 10.0).abs() < 1e-9);
    assert!((run.stocks.get(shed_a).quantity - 90.0).abs() < 1e-9);
    assert_eq!(run.world.pool(&run.stocks, a.terminal), Some(PoolCount { empty: 1, loaded: 1 }));

    // Lift the loaded box onto the flat; it travels to B (the caller moves the wagon).
    let r = run.work(&g, &a, &mut flat, Order::LiftOn { pick: Pick::Loaded, until: 1 }, 5);
    assert_eq!(r.berths[0].status, BerthStatus::Done);
    assert_eq!(run.world.container(c0).unwrap().location, ContainerLocation::Vehicle(VehicleId(7)));
    assert!((flat.amount(g.boxes) - 1.0).abs() < 1e-9);
    assert_eq!(run.world.pool(&run.stocks, a.terminal), Some(PoolCount { empty: 1, loaded: 0 }));

    let r = run.work(&g, &b, &mut flat, Order::LiftOff { pick: Pick::Any }, 5);
    assert_eq!(r.berths[0].status, BerthStatus::Done);
    assert_eq!(run.world.container(c0).unwrap().location, ContainerLocation::Stack(b.stack));
    run.world
        .queue_container_job(&run.stocks, &g.catalog, b.terminal, ContainerJob::Strip { container: c0, store: b.shed })
        .unwrap();
    let r = run.idle(&g, 60);
    assert_eq!(r.finished_jobs, vec![(b.terminal, c0)]);
    assert!((run.stocks.get(shed_b).quantity - 10.0).abs() < 1e-9);
    assert_eq!(run.world.pool(&run.stocks, b.terminal), Some(PoolCount { empty: 1, loaded: 0 }));

    // The flows are unbalanced: A wants its two empties back.
    run.world.set_pool_target(a.terminal, Some(2)).unwrap();
    run.world.set_pool_target(b.terminal, Some(0)).unwrap();
    assert_eq!(run.world.repositioning(&run.stocks), vec![(a.terminal, -1), (b.terminal, 1)]);
    run.work(&g, &b, &mut flat, Order::LiftOn { pick: Pick::Empty, until: 1 }, 5);
    run.work(&g, &a, &mut flat, Order::LiftOff { pick: Pick::Empty }, 5);
    assert_eq!(run.world.pool(&run.stocks, a.terminal), Some(PoolCount { empty: 2, loaded: 0 }));
    assert_eq!(run.world.pool(&run.stocks, b.terminal), Some(PoolCount { empty: 0, loaded: 0 }));
    assert!(run.world.repositioning(&run.stocks).is_empty());

    // Nothing was lost on the way: boxes and goods are all accounted for.
    assert!(tallies_match(&before, &run.total(&flat)), "{before:?} vs {:?}", run.total(&flat));
}

#[test]
fn a_box_with_a_job_queued_is_not_lifted_away() {
    let g = goods();
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1960));
    world.set_container_commodity(g.boxes, &g.catalog).unwrap();
    let mut stocks = Stocks::new();
    let a = depot(&mut world, &mut stocks, &g, 1);
    let stack = world.store(a.stack).unwrap().compartments()[0];
    stocks.put(stack, 1.0);
    let ids = world.commission_containers(&stocks, a.stack).unwrap();
    assert_eq!(ids.len(), 1);
    // The shed is empty, so the stuffing job cannot finish.
    world
        .queue_container_job(
            &stocks,
            &g.catalog,
            a.terminal,
            ContainerJob::Stuff {
                container: ids[0],
                store: a.shed,
                commodity: g.goods,
                until: 10.0,
            },
        )
        .unwrap();
    let mut run = Run {
        world,
        stocks,
        now: GameTime(0),
    };
    let mut flat = container_flat();
    let r = run.work(&g, &a, &mut flat, Order::LiftOn { pick: Pick::Any, until: 1 }, 30);
    assert_eq!(r.berths[0].status, BerthStatus::Blocked(Blocked::NoContainer));
    run.world.cancel_container_job(a.terminal, ids[0]).unwrap();
    let r = run.work(&g, &a, &mut flat, Order::LiftOn { pick: Pick::Any, until: 1 }, 30);
    assert_eq!(r.berths[0].status, BerthStatus::Done);
}

#[test]
fn containers_are_locked_until_their_year_or_flag() {
    let g = goods();
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1900));
    world.set_container_commodity(g.boxes, &g.catalog).unwrap();
    let mut stocks = Stocks::new();
    assert_eq!(
        world
            .build_store(&mut stocks, &g.catalog, SiteId(0), StoreKind::ContainerStack, 1_000.0, &[g.boxes])
            .unwrap_err(),
        HandlingError::ContainersLocked
    );
    // A steam crane exists in 1900 but may not lift boxes yet.
    let t = world.build_terminal(SiteId(0));
    let spot = world.add_spot(t, 1, &[]).unwrap();
    world.install(t, Place::Spot(spot), EquipmentKind::SteamCrane).unwrap();
    let mut flat = container_flat();
    let report = world
        .advance(
            GameTime(600),
            &mut stocks,
            &g.catalog,
            &mut [Berth {
                terminal: t,
                spot,
                position: 0,
                vehicle: VehicleId(1),
                hold: &mut flat,
                fittings: Fittings::NONE,
                order: Order::LiftOn { pick: Pick::Any, until: 1 },
            }],
        )
        .unwrap();
    assert_eq!(report.berths[0].status, BerthStatus::Blocked(Blocked::ContainersLocked));

    // Unlocked early by a flag, the stack and the container crane can be built.
    world.set_tech(Tech {
        year: 1900,
        containerisation: true,
    });
    assert!(
        world
            .build_store(&mut stocks, &g.catalog, SiteId(0), StoreKind::ContainerStack, 1_000.0, &[g.boxes])
            .is_ok()
    );
    assert!(world.install(t, Place::Spot(spot), EquipmentKind::ContainerCrane).is_ok());
    // Its year alone unlocks it too.
    assert!(Tech::new(1956).containers_unlocked());
}
