//! The default rules and unmarked stock run trains exactly as they did before period
//! running was added: the rest of the game was built and tuned on that running.
mod common;
use common::*;
use logistically_core::{GameTime, Rng, Span};
use logistically_rail::*;

/// Folds a number, to the millimetre or mm/s, into a running hash (FNV-1a).
fn fold(hash: &mut u64, x: f64) {
    for b in ((x * 1000.0).round() as i64).to_le_bytes() {
        *hash = (*hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
}

/// Half a day of loaded and empty trains over a hilly, winding line with loops, as one
/// number made from where every train is, and how fast, each minute.
fn fingerprint(seed: u64) -> u64 {
    let mut rng = Rng::new(seed);
    let mut rw = railway();
    let coal = rw.catalog().iter().next().expect("the catalog has coal").id;
    let catalog = rw.catalog().clone();
    let mut nodes = vec![rw.add_node()];
    let mut heights = vec![100.0];
    let mut places = Vec::new();
    let mut firsts = Vec::new();
    for i in 0..24 {
        let (a, b) = (nodes[i], rw.add_node());
        nodes.push(b);
        let length = rng.range(250.0, 1800.0);
        let rise = length * rng.range(-0.012, 0.012);
        let (from, to) = (heights[i], heights[i] + rise);
        heights.push(to);
        let spec = EdgeSpec {
            height_from: from,
            height_to: to,
            min_radius: rng.range(300.0, 4000.0),
            speed_limit: rng.range(9.0, 28.0),
            ..spec((a, Side::B), (b, Side::A), length)
        };
        let main = rw.add_edge(spec.clone()).unwrap();
        firsts.push(main);
        if i % 6 == 3 {
            let side = rw.add_edge(EdgeSpec { speed_limit: 8.0, ..spec }).unwrap();
            let stretches = vec![(main, 20.0, length - 20.0), (side, 20.0, length - 20.0)];
            places.push(rw.add_location(Location { name: format!("{i}"), stretches }).unwrap());
        }
    }
    rw.signal_junctions();
    let mut trains = Vec::new();
    for (k, wagons) in [(3, 1), (15, 4)] {
        let length = rw.network().edge(firsts[k]).unwrap().length();
        let t = train_at(&mut rw, TrackPos { edge: firsts[k], offset: length - 25.0 }, Dir::Forward, wagons);
        for (_, hold) in rw.train_holds_mut(t).unwrap() {
            hold.put(coal, rng.range(0.0, 55.0), &catalog);
        }
        let orders = (0..5)
            .flat_map(|_| {
                let to = places[rng.below(places.len())];
                [Order::GoTo(Destination::Location(to)), Order::Wait(Span::seconds(rng.below(600) as i64))]
            })
            .collect();
        rw.set_orders(t, orders, true).unwrap();
        trains.push(t);
    }
    let mut hash = 0xcbf2_9ce4_8422_2325;
    for minute in 1..=720 {
        rw.advance(GameTime(minute * 60));
        for &t in &trains {
            let extent = rw.train_extent(t).unwrap();
            let (de, pos) = extent.head().unwrap();
            fold(&mut hash, de.index() as f64);
            fold(&mut hash, pos);
            fold(&mut hash, rw.train_speed(t).unwrap());
        }
    }
    hash
}

#[test]
fn the_default_rules_run_trains_exactly_as_they_always_have() {
    let got: Vec<u64> = (1..=6).map(fingerprint).collect();
    assert_eq!(got, BEFORE, "{got:#x?}");
}

/// Recorded from the crate as it stood before period running was added.
const BEFORE: [u64; 6] = [
    0x5b39_e697_c17e_3a26,
    0xe839_570f_0edb_6aff,
    0xcfd8_42af_621e_943b,
    0xf543_c439_21eb_e674,
    0x581b_fe53_3523_48bb,
    0xcba9_7f85_4145_0211,
];
