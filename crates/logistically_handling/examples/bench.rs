//! How long one game hour takes at scale: 2,000 terminals, 5,000 wagons all being worked
//! at once, and 1,000 conveyors. Every wagon is too big to finish within the hour, so
//! every machine is busy every step: the worst case.
//!
//! Run with `cargo run --release --example bench -p logistically_handling`.
use std::time::Instant;
use logistically_core::{CargoHold, Catalog, GameTime, Handling, HandlingSet, SiteId, Span, Stocks, Unit, VehicleId};
use logistically_handling::*;

const TERMINALS: usize = 2_000;
const WAGONS: usize = 5_000;
const LINKS: usize = 1_000;

struct Setup {
    world: HandlingWorld,
    stocks: Stocks,
    catalog: Catalog,
    holds: Vec<CargoHold>,
    places: Vec<(TerminalId, SpotId, u16, Order)>,
}

fn setup() -> Setup {
    let mut catalog = Catalog::new();
    let coal = catalog.add("coal", "Coal", Unit::Tonne, Handling::DryBulk, 1.0, 1.2);
    let goods = catalog.add("goods", "Goods", Unit::Tonne, Handling::BreakBulk, 1.0, 2.5);
    let mut world = HandlingWorld::new(GameTime(0), Tech::new(1900));
    let mut stocks = Stocks::new();
    let mut spots = Vec::new();
    let mut piles = Vec::new();
    for i in 0..TERMINALS {
        let site = SiteId(i as u32);
        let pile = world
            .build_store(&mut stocks, &catalog, site, StoreKind::OpenPile, 50_000.0, &[coal])
            .unwrap()
            .id;
        let shed = world
            .build_store(&mut stocks, &catalog, site, StoreKind::Shed, 5_000.0, &[goods])
            .unwrap()
            .id;
        for s in [pile, shed] {
            let k = world.store(s).unwrap().compartments()[0];
            stocks.put(k, stocks.get(k).capacity / 2.0);
        }
        let t = world.build_terminal(site);
        let s0 = world.add_spot(t, 2, &[pile]).unwrap();
        let s1 = world.add_spot(t, 1, &[shed]).unwrap();
        for _ in 0..2 {
            world.install(t, Place::Spot(s0), EquipmentKind::ShovelGang).unwrap();
        }
        world.install(t, Place::Spot(s1), EquipmentKind::PorterGang).unwrap();
        spots.push((t, s0, 0u16, true));
        spots.push((t, s0, 1, true));
        spots.push((t, s1, 0, false));
        piles.push(world.store(pile).unwrap().compartments()[0]);
    }
    for i in 0..LINKS {
        let (a, b) = (piles[i], piles[(i + 1) % TERMINALS]);
        world.build_link(&stocks, &catalog, LinkKind::Conveyor, a, b, 1_000.0).unwrap();
    }
    let mut holds = Vec::new();
    let mut places = Vec::new();
    for (w, &(t, spot, position, bulk)) in spots.iter().take(WAGONS).enumerate() {
        let (commodity, class) = if bulk { (coal, Handling::DryBulk) } else { (goods, Handling::BreakBulk) };
        let mut hold = CargoHold::new(HandlingSet::of(&[class]), 1_000.0, 2_500.0);
        // Half load, half unload.
        let order = if w % 2 == 0 {
            Order::fill(commodity)
        } else {
            hold.put(commodity, 500.0, &catalog);
            Order::empty()
        };
        holds.push(hold);
        places.push((t, spot, position, order));
    }
    Setup {
        world,
        stocks,
        catalog,
        holds,
        places,
    }
}

fn run(s: &mut Setup, slice: Span, until: GameTime, check: bool) -> (f64, u32) {
    let started = Instant::now();
    let mut now = s.world.clock();
    let mut ticks = 0;
    while now < until {
        now = (now + slice).min(until);
        let mut berths: Vec<Berth> = s
            .holds
            .iter_mut()
            .zip(&s.places)
            .enumerate()
            .map(|(v, (hold, &(terminal, spot, position, order)))| Berth {
                terminal,
                spot,
                position,
                vehicle: VehicleId(v as u32),
                hold,
                fittings: Fittings::NONE,
                order,
            })
            .collect();
        let report = s.world.advance(now, &mut s.stocks, &s.catalog, &mut berths).unwrap();
        ticks += report.ticks;
        assert!(!check || report.berths.iter().all(|b| !matches!(b.status, BerthStatus::Blocked(_))));
    }
    (started.elapsed().as_secs_f64() * 1_000.0, ticks)
}

fn main() {
    // `bench [hour|minute|second|setup] [hours]` runs one way of slicing time only, so
    // that its CPU time can be read with `/usr/bin/time` on a busy machine (subtract a
    // `setup` run). With no arguments, every way is timed by the wall clock, each hour
    // separately, reporting the best and the median.
    let args: Vec<String> = std::env::args().collect();
    let hours: i64 = args.get(2).and_then(|h| h.parse().ok()).unwrap_or(10);
    let modes = [
        ("hour", "one call per hour", Span::hours(1)),
        ("minute", "a call per minute", Span::minutes(1)),
        ("second", "a call per second", Span::seconds(1)),
    ];
    if let Some(mode) = args.get(1) {
        let mut s = setup();
        if let Some(&(_, label, slice)) = modes.iter().find(|m| m.0 == mode) {
            let (ms, _) = run(&mut s, slice, GameTime(0) + Span::hours(hours), true);
            println!("{label}: {hours} h in {ms:.1} ms wall");
        }
        return;
    }
    println!("{TERMINALS} terminals, {WAGONS} wagons all being worked, {LINKS} conveyors; ms per game hour:");
    for (_, label, slice) in modes {
        let mut s = setup();
        let mut times = Vec::new();
        for h in 1..=hours {
            times.push(run(&mut s, slice, GameTime(0) + Span::hours(h), true).0);
        }
        times.sort_by(f64::total_cmp);
        println!("  {label:<18} best {:7.2}  median {:7.2}", times[0], times[times.len() / 2]);
    }
}
