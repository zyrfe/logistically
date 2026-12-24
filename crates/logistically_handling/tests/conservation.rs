//! Cargo never vanishes and never appears, and the outcome does not depend on how time
//! is sliced. Both checked on a seeded, randomised world with every kind of move in it.
mod common;

use common::*;
use logistically_core::{CargoHold, GameTime, Handling, HandlingSet, Rng, SiteId, Span, Stocks, VehicleId};
use logistically_handling::*;

struct Term {
    id: TerminalId,
    /// Positions at each spot.
    spots: Vec<u16>,
    pile: StoreId,
    bunker: StoreId,
    tank: StoreId,
    shed: StoreId,
    stack: StoreId,
}

struct Scenario {
    world: HandlingWorld,
    stocks: Stocks,
    terms: Vec<Term>,
    holds: Vec<CargoHold>,
    fittings: Vec<Fittings>,
}

fn first_stock(world: &HandlingWorld, s: StoreId) -> logistically_core::StockId {
    world.store(s).unwrap().compartments()[0]
}

fn scenario(g: &Goods, seed: u64) -> Scenario {
    let mut rng = Rng::new(seed);
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1960));
    world.set_container_commodity(g.boxes, &g.catalog).unwrap();
    let mut stocks = Stocks::new();
    let c = &g.catalog;
    let mut terms = Vec::new();
    for i in 0..4 {
        let site = SiteId(i);
        let mut store = |kind, m2, what| world.build_store(&mut stocks, c, site, kind, m2, &[what]).unwrap().id;
        let pile = store(StoreKind::OpenPile, 400.0, g.coal);
        let bunker = store(StoreKind::Bunker, 60.0, g.coal);
        let tank = store(StoreKind::Tank, 60.0, g.oil);
        let shed = store(StoreKind::Shed, 200.0, g.goods);
        let stack = store(StoreKind::ContainerStack, 300.0, g.boxes);
        let pens = store(StoreKind::StockPens, 200.0, g.cattle);
        let id = world.build_terminal(site);
        let s0 = world.add_spot(id, 3, &[pile, bunker]).unwrap();
        let s1 = world.add_spot(id, 2, &[tank]).unwrap();
        let s2 = world.add_spot(id, 2, &[shed, stack]).unwrap();
        let s3 = world.add_spot(id, 1, &[pens]).unwrap();
        use EquipmentKind::*;
        for (spot, kinds) in [
            (s0, &[ShovelGang, Tipple, Trestle][..]),
            (s1, &[SteamPump][..]),
            (s2, &[PorterGang, ContainerCrane, SteamCrane][..]),
            (s3, &[CattleRamp][..]),
        ] {
            for &k in kinds {
                world.install(id, Place::Spot(spot), k).unwrap();
            }
        }
        world.install(id, Place::Yard, Forklift).unwrap();
        world.install(id, Place::Yard, PorterGang).unwrap();
        for s in [pile, bunker, tank, shed, pens] {
            let k = first_stock(&world, s);
            let cap = stocks.get(k).capacity;
            stocks.put(k, rng.range(0.0, cap));
        }
        let k = first_stock(&world, stack);
        stocks.put(k, (2 + rng.below(5)) as f64);
        if rng.chance(0.5) {
            world.commission_containers(&stocks, stack).unwrap();
        }
        terms.push(Term {
            id,
            spots: vec![3, 2, 2, 1],
            pile,
            bunker,
            tank,
            shed,
            stack,
        });
    }
    let st = |w: &HandlingWorld, s| first_stock(w, s);
    let links = [
        (LinkKind::Conveyor, st(&world, terms[0].pile), st(&world, terms[1].pile), 800.0),
        (LinkKind::Pipeline, st(&world, terms[0].tank), st(&world, terms[2].tank), 20_000.0),
        (LinkKind::CartRoad, st(&world, terms[1].shed), st(&world, terms[3].shed), 5_000.0),
        (LinkKind::BarrowRun, st(&world, terms[2].bunker), st(&world, terms[2].pile), 100.0),
        (LinkKind::CargoRopeway, st(&world, terms[3].pile), st(&world, terms[0].bunker), 3_000.0),
    ];
    for (kind, from, to, d) in links {
        world.build_link(&stocks, c, kind, from, to, d).unwrap();
    }
    let mut holds = Vec::new();
    let mut fittings = Vec::new();
    for v in 0..20 {
        let (mut hold, fit) = match v {
            0..=7 => (hopper(), if v % 2 == 0 { Fittings::BOTTOM_DUMP } else { Fittings::NONE }),
            8..=11 => (tank_wagon(), Fittings::NONE),
            12..=15 => (box_van(), Fittings::NONE),
            16..=18 => (container_flat(), Fittings::NONE),
            _ => (CargoHold::new(HandlingSet::of(&[Handling::Livestock]), 20.0, 60.0), Fittings::NONE),
        };
        // Some arrive part-loaded, and some flats bring new boxes from the works.
        match v {
            0..=7 if rng.chance(0.5) => {
                hold.put(g.coal, rng.range(0.0, 20.0), c);
            }
            8..=11 if rng.chance(0.5) => {
                hold.put(g.oil, rng.range(0.0, 30.0), c);
            }
            12..=15 if rng.chance(0.5) => {
                hold.put(g.goods, rng.range(0.0, 15.0), c);
            }
            16..=18 if rng.chance(0.5) => {
                hold.put(g.boxes, 2.0, c);
            }
            _ => {}
        }
        holds.push(hold);
        fittings.push(fit);
    }
    Scenario {
        world,
        stocks,
        terms,
        holds,
        fittings,
    }
}

/// Where each vehicle stands for a call, and what it is told to do.
type Placement = Vec<Option<(TerminalId, SpotId, u16, Order)>>;

fn random_placement(g: &Goods, s: &Scenario, rng: &mut Rng) -> Placement {
    let mut taken = std::collections::HashSet::new();
    let commodities = [g.coal, g.oil, g.goods, g.cattle, g.passengers];
    let picks = [Pick::Any, Pick::Empty, Pick::Loaded, Pick::Holding(g.goods)];
    (0..s.holds.len())
        .map(|_| {
            if !rng.chance(0.8) {
                return None;
            }
            let t = &s.terms[rng.below(s.terms.len())];
            let spot = rng.below(t.spots.len());
            let position = rng.below(t.spots[spot] as usize) as u16;
            if !taken.insert((t.id, spot, position)) {
                return None;
            }
            let order = match rng.below(6) {
                0 | 1 => Order::Load {
                    commodity: commodities[rng.below(commodities.len())],
                    until: if rng.chance(0.5) { f64::INFINITY } else { rng.range(0.0, 25.0) },
                },
                2 => Order::empty(),
                3 => Order::LiftOn {
                    pick: picks[rng.below(picks.len())],
                    until: 1 + rng.below(2) as u32,
                },
                4 => Order::LiftOff {
                    pick: picks[rng.below(picks.len())],
                },
                _ => Order::Hold,
            };
            Some((t.id, SpotId(spot as u16), position, order))
        })
        .collect()
}

fn advance(g: &Goods, s: &mut Scenario, now: GameTime, placement: &Placement) -> Report {
    let mut berths: Vec<Berth> = s
        .holds
        .iter_mut()
        .enumerate()
        .filter_map(|(v, hold)| {
            let (terminal, spot, position, order) = placement[v]?;
            Some(Berth {
                terminal,
                spot,
                position,
                vehicle: VehicleId(v as u32),
                hold,
                fittings: s.fittings[v],
                order,
            })
        })
        .collect();
    s.world.advance(now, &mut s.stocks, &g.catalog, &mut berths).unwrap()
}

fn total(s: &Scenario) -> Vec<f64> {
    let mut t = s.world.tally(&s.stocks);
    for h in &s.holds {
        add_hold(&mut t, h);
    }
    t
}

/// Random container jobs at random terminals; the ones that make no sense are refused.
fn random_jobs(g: &Goods, s: &mut Scenario, rng: &mut Rng) {
    for _ in 0..3 {
        let t = &s.terms[rng.below(s.terms.len())];
        let at_stack = s.world.containers().at_stack(t.stack).to_vec();
        if at_stack.is_empty() {
            continue;
        }
        let container = at_stack[rng.below(at_stack.len())];
        let job = if rng.chance(0.5) {
            ContainerJob::Stuff {
                container,
                store: t.shed,
                commodity: g.goods,
                until: rng.range(1.0, 20.0),
            }
        } else {
            ContainerJob::Strip {
                container,
                store: t.shed,
            }
        };
        let id = t.id;
        let _ = s.world.queue_container_job(&s.stocks, &g.catalog, id, job);
    }
}

#[test]
fn every_commodity_is_conserved_through_random_work() {
    let g = goods();
    let (mut lifted, mut jobs_done, mut refused) = (0.0, 0, 0);
    for seed in 1..=8 {
        let mut s = scenario(&g, seed);
        let mut rng = Rng::new(seed * 1_000 + 7);
        let start = total(&s);
        let mut now = GameTime(0);
        let mut moved = 0.0;
        for round in 0..60 {
            for t in 0..s.terms.len() {
                let f = [0.0, 0.5, 1.0, rng.unit()][rng.below(4)];
                s.world.set_staffing(s.terms[t].id, f).unwrap();
            }
            if round % 3 == 0 {
                random_jobs(&g, &mut s, &mut rng);
            }
            if rng.chance(0.1) {
                let stack = s.terms[rng.below(s.terms.len())].stack;
                s.world.commission_containers(&s.stocks, stack).unwrap();
            }
            let placement = random_placement(&g, &s, &mut rng);
            now += Span::seconds(rng.below(3 * 3600) as i64);
            let report = advance(&g, &mut s, now, &placement);
            moved += report.berths.iter().map(|b| b.moved).sum::<f64>();
            jobs_done += report.finished_jobs.len();
            let placed = placement.iter().flatten();
            for (b, (_, _, _, order)) in report.berths.iter().zip(placed) {
                if matches!(order, Order::LiftOn { .. } | Order::LiftOff { .. }) {
                    lifted += b.moved;
                }
                if matches!(b.status, BerthStatus::Blocked(Blocked::HoldRefuses { .. })) {
                    refused += 1;
                }
            }
            let after = total(&s);
            assert!(tallies_match(&start, &after), "seed {seed} round {round}: {start:?} became {after:?}");
            // Boxes are whole: no stock or hold carries a fraction of one.
            for h in &s.holds {
                let b = h.amount(g.boxes);
                assert!((b - b.round()).abs() < 1e-6);
            }
        }
        // The test is only worth something if things actually moved.
        assert!(moved > 100.0, "seed {seed}: only {moved} moved");
        assert!(!s.world.containers().is_empty());
    }
    assert!(lifted >= 10.0, "only {lifted} boxes lifted");
    assert!(jobs_done >= 5, "only {jobs_done} container jobs finished");
    assert!(refused > 0, "no wrong cargo was ever offered");
}

#[test]
fn slicing_time_differently_gives_the_same_world() {
    let g = goods();
    for seed in [3, 11, 42] {
        let mut whole = scenario(&g, seed);
        let mut sliced = scenario(&g, seed);
        let mut rng = Rng::new(seed);
        let placement = random_placement(&g, &whole, &mut rng);
        random_jobs(&g, &mut whole, &mut Rng::new(seed + 1));
        random_jobs(&g, &mut sliced, &mut Rng::new(seed + 1));
        let end = GameTime(0) + Span::hours(6);

        let report = advance(&g, &mut whole, end, &placement);
        let mut finished = vec![None; report.berths.len()];
        let mut now = GameTime(0);
        let mut moved = vec![0.0; report.berths.len()];
        while now < end {
            now = (now + Span::seconds(rng.below(17 * 60) as i64 + 1)).min(end);
            let r = advance(&g, &mut sliced, now, &placement);
            for (i, b) in r.berths.iter().enumerate() {
                finished[i] = finished[i].or(b.finished_at);
                moved[i] += b.moved;
            }
        }
        assert_eq!(whole.world.clock(), sliced.world.clock());
        for i in 0..whole.stocks.len() {
            let k = logistically_core::StockId(i as u32);
            assert_eq!(whole.stocks.get(k), sliced.stocks.get(k), "seed {seed} stock {i}");
        }
        assert_eq!(whole.holds, sliced.holds, "seed {seed}");
        for (a, b) in whole.world.links().iter().zip(sliced.world.links()) {
            assert_eq!(a.in_transit(), b.in_transit());
        }
        for (a, b) in whole.world.containers().iter().zip(sliced.world.containers().iter()) {
            assert_eq!(a, b);
        }
        for (i, b) in report.berths.iter().enumerate() {
            assert_eq!(b.finished_at, finished[i], "seed {seed} berth {i}");
            assert!((b.moved - moved[i]).abs() < 1e-6);
        }
        assert_eq!(whole.world.take_operating_costs(), sliced.world.take_operating_costs());
    }
}
