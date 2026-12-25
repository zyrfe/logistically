//! Stock of about 1870, the same figures as `logistically_sim`'s
//! `data/rolling_stock_period.ron`, and straight test tracks for it.
use logistically_core::{Handling, HandlingSet, TrainId};
use logistically_rail::*;

pub const ENGINE: KindId = KindId(0);
pub const TENDER: KindId = KindId(1);
pub const GONDOLA: KindId = KindId(2);
pub const COACH: KindId = KindId(3);

pub const MPH: f64 = 0.44704;
pub const FOOT: f64 = 0.3048;

pub fn kinds() -> Vec<VehicleKind> {
    let kind = |key: &str, length, tare_tonnes, max_speed, brakes, braked_tonnes| VehicleKind {
        key: key.into(),
        name: key.into(),
        length,
        tare_tonnes,
        max_speed,
        traction: None,
        hold: None,
        brakes: Some(Brakes { kind: brakes, braked_tonnes }),
    };
    vec![
        VehicleKind {
            traction: Some(Traction {
                power_kw: 225.0,
                max_tractive_effort_kn: 50.0,
                drivers_tonnes: Some(19.0),
            }),
            ..kind("loco_4_4_0", 10.2, 30.0, 20.0, BrakeKind::Air, 0.0)
        },
        kind("tender_4_4_0", 7.0, 20.0, 20.0, BrakeKind::Air, 10.0),
        VehicleKind {
            hold: Some(HoldSpec {
                accepts: HandlingSet::of(&[Handling::DryBulk]),
                max_tonnes: 18.0,
                max_cubic_metres: 22.0,
            }),
            ..kind("gondola", 9.6, 8.0, 8.9, BrakeKind::Hand, 8.0)
        },
        kind("coach", 18.0, 22.0, 15.6, BrakeKind::Air, 22.0),
    ]
}

pub fn railway() -> Railway {
    Railway::new(Rules::period(), super::catalog(), kinds()).expect("valid kinds")
}

/// Edges end to end, each (length, grade), with the speed limit far above any train's.
pub fn profile(rw: &mut Railway, edges: &[(f64, f64)]) -> Vec<EdgeId> {
    let mut height = 500.0;
    let mut a = rw.add_node();
    edges
        .iter()
        .map(|&(length, grade)| {
            let b = rw.add_node();
            let spec = EdgeSpec {
                from: (a, Side::B),
                to: (b, Side::A),
                length,
                height_from: height,
                height_to: height + length * grade,
                min_radius: 1e9,
                speed_limit: 40.0,
                reversible: true,
            };
            height += length * grade;
            a = b;
            rw.add_edge(spec).unwrap()
        })
        .collect()
}

/// An engine, its tender and `cars`, standing with its head at `head`; gondolas are
/// loaded full.
pub fn train(rw: &mut Railway, head: TrackPos, cars: &[KindId]) -> TrainId {
    let kinds: Vec<KindId> = [ENGINE, TENDER].iter().chain(cars).copied().collect();
    let cut = rw.deliver(&kinds, head, Dir::Forward).unwrap();
    let t = rw.form_train(cut).unwrap();
    let catalog = rw.catalog().clone();
    let coal = catalog.iter().next().unwrap().id;
    for (_, hold) in rw.train_holds_mut(t).unwrap() {
        hold.put(coal, 18.0, &catalog);
    }
    t
}

pub fn go(rw: &mut Railway, t: TrainId, edge: EdgeId, offset: f64) {
    let to = Destination::Track(TrackPos { edge, offset });
    rw.set_orders(t, vec![Order::GoTo(to)], false).unwrap();
}
