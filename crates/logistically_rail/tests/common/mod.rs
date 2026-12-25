//! Layouts and rolling stock shared by the integration tests.
#![allow(dead_code)]
pub mod period;
use logistically_core::{Catalog, Handling, HandlingSet, TrainId, Unit};
use logistically_rail::*;

pub const LOCO: KindId = KindId(0);
pub const WAGON: KindId = KindId(1);
pub const WEAK_LOCO: KindId = KindId(2);

pub fn kinds() -> Vec<VehicleKind> {
    vec![
        VehicleKind {
            key: "loco".into(),
            name: "Locomotive".into(),
            length: 20.0,
            tare_tonnes: 100.0,
            max_speed: 30.0,
            traction: Some(Traction { power_kw: 1500.0, max_tractive_effort_kn: 250.0, drivers_tonnes: None }),
            hold: None,
            brakes: None,
        },
        VehicleKind {
            key: "hopper".into(),
            name: "Hopper".into(),
            length: 15.0,
            tare_tonnes: 20.0,
            max_speed: 25.0,
            traction: None,
            hold: Some(HoldSpec {
                accepts: HandlingSet::of(&[Handling::DryBulk]),
                max_tonnes: 60.0,
                max_cubic_metres: 80.0,
            }),
            brakes: None,
        },
        VehicleKind {
            key: "tank_engine".into(),
            name: "Small tank engine".into(),
            length: 10.0,
            tare_tonnes: 40.0,
            max_speed: 15.0,
            traction: Some(Traction { power_kw: 300.0, max_tractive_effort_kn: 60.0, drivers_tonnes: None }),
            hold: None,
            brakes: None,
        },
    ]
}

pub fn catalog() -> Catalog {
    let mut c = Catalog::new();
    c.add("coal", "Coal", Unit::Tonne, Handling::DryBulk, 1.0, 1.2);
    c
}

pub fn railway() -> Railway {
    Railway::new(Rules::default(), catalog(), kinds()).expect("valid kinds")
}

pub fn spec(from: (NodeId, Side), to: (NodeId, Side), length: f64) -> EdgeSpec {
    EdgeSpec {
        from,
        to,
        length,
        height_from: 100.0,
        height_to: 100.0,
        min_radius: 2000.0,
        speed_limit: 25.0,
        reversible: false,
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Section {
    Single(f64),
    /// A passing loop: two parallel tracks of these lengths, signalled at both ends.
    Loop(f64, f64),
    /// A loop of three parallel tracks.
    Loop3(f64, f64, f64),
}

/// A line running west to east. Every edge runs from a node's B side to the next node's
/// A side, so Forward is eastward.
pub struct Line {
    pub nodes: Vec<NodeId>,
    /// Edges per section.
    pub sections: Vec<Vec<EdgeId>>,
    pub west: LocationId,
    pub east: LocationId,
    /// One location per loop track: (section, track) -> location.
    pub loop_tracks: Vec<(usize, usize, LocationId)>,
}

/// Builds a line whose first and last sections are terminal stubs, with locations at
/// both ends. Loops get signals at both ends of each track, of the given kind.
pub fn line(rw: &mut Railway, sections: &[Section], kind: SignalKind) -> Line {
    build_line(rw, sections, Some(kind))
}

/// The same line with no signals but those the railway places itself at junctions.
pub fn auto_line(rw: &mut Railway, sections: &[Section]) -> Line {
    let line = build_line(rw, sections, None);
    rw.signal_junctions();
    line
}

fn build_line(rw: &mut Railway, sections: &[Section], kind: Option<SignalKind>) -> Line {
    let mut nodes = vec![rw.add_node()];
    let mut edges = Vec::new();
    let mut loop_tracks = Vec::new();
    for (i, s) in sections.iter().enumerate() {
        let a = *nodes.last().unwrap();
        let b = rw.add_node();
        nodes.push(b);
        match *s {
            Section::Single(len) => {
                edges.push(vec![rw.add_edge(spec((a, Side::B), (b, Side::A), len)).unwrap()]);
            }
            Section::Loop(..) | Section::Loop3(..) => {
                let lengths = match *s {
                    Section::Loop(l1, l2) => vec![l1, l2],
                    Section::Loop3(l1, l2, l3) => vec![l1, l2, l3],
                    Section::Single(_) => unreachable!(),
                };
                let mut v = Vec::new();
                for (t, len) in lengths.into_iter().enumerate() {
                    let e = rw.add_edge(spec((a, Side::B), (b, Side::A), len)).unwrap();
                    if let Some(kind) = kind {
                        rw.add_signal(Signal { edge: e, offset: len - 10.0, facing: Dir::Forward, kind }).unwrap();
                        rw.add_signal(Signal { edge: e, offset: 10.0, facing: Dir::Backward, kind }).unwrap();
                    }
                    let loc = rw
                        .add_location(Location { name: format!("loop{i}.{t}"), stretches: vec![(e, 20.0, len - 20.0)] })
                        .unwrap();
                    loop_tracks.push((i, t, loc));
                    v.push(e);
                }
                edges.push(v);
            }
        }
    }
    let first = edges[0][0];
    let last = *edges.last().unwrap().first().unwrap();
    let last_len = rw.network().edge(last).unwrap().length();
    let west = rw
        .add_location(Location { name: "west".into(), stretches: vec![(first, 20.0, 400.0)] })
        .unwrap();
    let east = rw
        .add_location(Location { name: "east".into(), stretches: vec![(last, last_len - 400.0, last_len - 20.0)] })
        .unwrap();
    Line { nodes, sections: edges, west, east, loop_tracks }
}

/// A loco and `wagons` hoppers delivered with the head at `head`, made into a train.
pub fn train_at(rw: &mut Railway, head: TrackPos, facing: Dir, wagons: usize) -> TrainId {
    let mut kinds = vec![LOCO];
    kinds.extend(std::iter::repeat_n(WAGON, wagons));
    let cut = rw.deliver(&kinds, head, facing).expect("room to deliver");
    rw.form_train(cut).expect("cut forms a train")
}

/// Every train and cut extent, checked pairwise for overlap, and every train holding
/// the track it stands on. Panics on overlap.
pub fn assert_no_overlap(rw: &Railway) {
    assert_trains_hold_their_track(rw);
    let mut extents: Vec<(String, Extent)> = Vec::new();
    for t in rw.trains() {
        extents.push((format!("{t:?}"), rw.train_extent(t).unwrap()));
    }
    for (c, cut) in rw.cuts() {
        extents.push((format!("{c:?}"), cut.extent.clone()));
    }
    for i in 0..extents.len() {
        for j in i + 1..extents.len() {
            assert!(
                !extents[i].1.overlaps(&extents[j].1, rw.network()),
                "{} and {} overlap at t={:?}: {:?} / {:?}",
                extents[i].0,
                extents[j].0,
                rw.now(),
                extents[i].1,
                extents[j].1
            );
        }
    }
}

/// Every train holds all the track it stands on, so nothing else can be let onto it.
pub fn assert_trains_hold_their_track(rw: &Railway) {
    for t in rw.trains() {
        let extent = rw.train_extent(t).unwrap();
        for (edge, lo, hi) in extent.intervals(rw.network()) {
            // Points four metres apart, kept just inside the piece.
            let n = ((hi - lo) / 4.0).ceil().max(1.0) as usize;
            for k in 0..=n {
                let inset = (0.01f64).min((hi - lo) / 2.0);
                let offset = (lo + (hi - lo) * k as f64 / n as f64).clamp(lo + inset, hi - inset);
                let holder = rw.holder_at(TrackPos { edge, offset });
                assert_eq!(
                    holder,
                    Some(t),
                    "{t:?} at {:?} does not hold where it stands, {offset} m along {edge:?}\n{}",
                    rw.now(),
                    rw.describe_train(t)
                );
            }
        }
    }
}

pub fn arrivals(events: &[Timed], train: TrainId) -> Vec<Destination> {
    events
        .iter()
        .filter_map(|e| match e.event {
            Event::Arrived { train: t, destination } if t == train => Some(destination),
            _ => None,
        })
        .collect()
}
