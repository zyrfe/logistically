//! A synthetic railway at the target scale: 50 double-track rings of 96 km, each track
//! with four stations that have a platform loop beside the main line. 10,000 edges,
//! 500 trains of a locomotive and ten wagons (5,000 wagons), every train calling at the
//! stations of its track in turn. Prints how long it takes to build and to run.
//!
//! `cargo run --release -p logistically_rail --example scale`
use std::time::Instant;
use logistically_core::{Catalog, GameTime, Handling, HandlingSet, Rng, Span, TrainId, Unit};
use logistically_rail::*;

const RINGS: usize = 50;
const EDGES_PER_TRACK: usize = 96;
const STATIONS_PER_TRACK: usize = 4;
const TRAINS_PER_TRACK: usize = 5;
const WAGONS_PER_TRAIN: usize = 10;
const EDGE_LENGTH: f64 = 1000.0;

fn kinds() -> Vec<VehicleKind> {
    vec![
        VehicleKind {
            key: "loco".into(),
            name: "Locomotive".into(),
            length: 20.0,
            tare_tonnes: 110.0,
            max_speed: 30.0,
            traction: Some(Traction { power_kw: 2000.0, max_tractive_effort_kn: 300.0, drivers_tonnes: None }),
            hold: None,
            brakes: None,
        },
        VehicleKind {
            key: "hopper".into(),
            name: "Hopper".into(),
            length: 15.0,
            tare_tonnes: 20.0,
            max_speed: 30.0,
            traction: None,
            hold: Some(HoldSpec {
                accepts: HandlingSet::of(&[Handling::DryBulk]),
                max_tonnes: 60.0,
                max_cubic_metres: 80.0,
            }),
            brakes: None,
        },
    ]
}

struct Track {
    main: Vec<EdgeId>,
    stations: Vec<LocationId>,
    /// Which way trains run on this track.
    dir: Dir,
}

fn build(rw: &mut Railway, rng: &mut Rng) -> Vec<Track> {
    let mut tracks = Vec::new();
    for _ in 0..RINGS {
        for dir in [Dir::Forward, Dir::Backward] {
            let nodes: Vec<NodeId> = (0..EDGES_PER_TRACK).map(|_| rw.add_node()).collect();
            // Rolling country: a few hills round the ring, grades up to about 1 in 150.
            let phase = rng.range(0.0, std::f64::consts::TAU);
            let heights: Vec<f64> = (0..EDGES_PER_TRACK)
                .map(|i| 100.0 + 40.0 * (phase + i as f64 * std::f64::consts::TAU * 3.0 / EDGES_PER_TRACK as f64).sin())
                .collect();
            let mut main = Vec::with_capacity(EDGES_PER_TRACK);
            let mut stations = Vec::new();
            let station_every = EDGES_PER_TRACK / STATIONS_PER_TRACK;
            for i in 0..EDGES_PER_TRACK {
                let j = (i + 1) % EDGES_PER_TRACK;
                let spec = EdgeSpec {
                    from: (nodes[i], Side::B),
                    to: (nodes[j], Side::A),
                    length: EDGE_LENGTH,
                    height_from: heights[i],
                    height_to: heights[j],
                    min_radius: rng.range(600.0, 5000.0),
                    speed_limit: if rng.chance(0.1) { 20.0 } else { 30.0 },
                    reversible: false,
                };
                let is_station = i % station_every == station_every / 2;
                let e = rw.add_edge(spec.clone()).unwrap();
                // A signal near the far end in the running direction.
                let offset = if dir == Dir::Forward { EDGE_LENGTH - 20.0 } else { 20.0 };
                rw.add_signal(Signal { edge: e, offset, facing: dir, kind: SignalKind::Path }).unwrap();
                main.push(e);
                if is_station {
                    let p = rw.add_edge(EdgeSpec { speed_limit: 15.0, ..spec }).unwrap();
                    rw.add_signal(Signal { edge: p, offset, facing: dir, kind: SignalKind::Path }).unwrap();
                    let loc = rw
                        .add_location(Location {
                            name: format!("station {}", stations.len()),
                            stretches: vec![(e, 200.0, 800.0), (p, 200.0, 800.0)],
                        })
                        .unwrap();
                    stations.push(loc);
                }
            }
            tracks.push(Track { main, stations, dir });
        }
    }
    tracks
}

fn main() {
    let mut catalog = Catalog::new();
    let coal = catalog.add("coal", "Coal", Unit::Tonne, Handling::DryBulk, 1.0, 1.2);
    let mut rw = Railway::new(Rules::default(), catalog.clone(), kinds()).unwrap();
    let mut rng = Rng::new(7);

    let t0 = Instant::now();
    let tracks = build(&mut rw, &mut rng);
    let edges = rw.network().edges().count();
    let built = t0.elapsed();

    let t1 = Instant::now();
    let mut trains: Vec<TrainId> = Vec::new();
    let consist: Vec<KindId> = std::iter::once(KindId(0))
        .chain(std::iter::repeat_n(KindId(1), WAGONS_PER_TRAIN))
        .collect();
    for track in &tracks {
        let spacing = EDGES_PER_TRACK / TRAINS_PER_TRACK;
        for k in 0..TRAINS_PER_TRACK {
            let e = track.main[k * spacing + 1];
            let offset = if track.dir == Dir::Forward { 600.0 } else { 400.0 };
            let cut = rw.deliver(&consist, TrackPos { edge: e, offset }, track.dir).unwrap();
            let t = rw.form_train(cut).unwrap();
            // Half the trains run loaded.
            if rng.chance(0.5) {
                for (_, hold) in rw.train_holds_mut(t).unwrap() {
                    hold.put(coal, 55.0, &catalog);
                }
            }
            let first = (k * STATIONS_PER_TRACK) / TRAINS_PER_TRACK;
            let mut orders = Vec::new();
            for s in 0..STATIONS_PER_TRACK {
                let station = track.stations[(first + s + 1) % STATIONS_PER_TRACK];
                orders.push(Order::GoTo(Destination::Location(station)));
                orders.push(Order::Wait(Span::minutes(2)));
            }
            rw.set_orders(t, orders, true).unwrap();
            trains.push(t);
        }
    }
    let wagons: usize = trains.iter().map(|&t| rw.train_vehicles(t).unwrap().len() - 1).sum();
    let placed = t1.elapsed();
    println!(
        "network: {edges} edges, {} signals, {} trains, {wagons} wagons",
        rw.network().signals().count(),
        trains.len()
    );
    println!("build {:.1} ms, place trains {:.1} ms", ms(built), ms(placed));

    // The first hour includes every train's first route search.
    let mut now = GameTime(0);
    let mut hours = Vec::new();
    let mut arrivals = 0usize;
    let mut held = 0usize;
    for _ in 0..24 {
        now += Span::hours(1);
        let t = Instant::now();
        rw.advance(now);
        hours.push(ms(t.elapsed()));
        for e in rw.drain_events() {
            match e.event {
                Event::Arrived { .. } => arrivals += 1,
                Event::Held { .. } => held += 1,
                _ => {}
            }
        }
    }
    let mean = hours.iter().sum::<f64>() / hours.len() as f64;
    let worst = hours.iter().cloned().fold(0.0, f64::max);
    println!("one game hour per call, 24 calls: first {:.1} ms, mean {mean:.1} ms, worst {worst:.1} ms", hours[0]);
    println!("in 24 game hours: {arrivals} arrivals, {held} holds at signals");

    // A day in one call, then finely sliced, to show the slicing does not matter much.
    let t = Instant::now();
    now += Span::days(1);
    rw.advance(now);
    println!("one game day in one call: {:.1} ms", ms(t.elapsed()));
    let t = Instant::now();
    for _ in 0..3600 {
        now += Span::seconds(1);
        rw.advance(now);
    }
    println!("one game hour in 3,600 one-second calls: {:.1} ms", ms(t.elapsed()));

    let t = Instant::now();
    let mut places = Vec::with_capacity(6000);
    rw.train_vehicle_places(&trains, &mut places);
    println!("positions of all {} vehicles: {:.2} ms", places.len(), ms(t.elapsed()));
    let t = Instant::now();
    places.clear();
    rw.train_vehicle_places(&trains[..20], &mut places);
    println!("positions of {} vehicles in 20 trains: {:.3} ms", places.len(), ms(t.elapsed()));

    let moving = trains.iter().filter(|&&t| rw.train_speed(t).unwrap() > 0.0).count();
    let stalled = trains.iter().filter(|&&t| rw.train_status(t) == Some(TrainStatus::Stalled)).count();
    println!("now: {moving} trains moving, {stalled} stalled");
}

fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
