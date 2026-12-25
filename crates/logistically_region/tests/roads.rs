//! Roads on small countries made for the purpose.
use glam::DVec2;
use logistically_core::{Rng, TownId};
use logistically_region::waters::{ByMonth, Crossing, Dry, Source, WaterKind, Waters};
use logistically_region::{
    CrossingKind, Lines, Place, Reason, RoadClass, RoadRules, Roads, Survey, Tenure, Unsurveyed,
};

const HALF: f64 = 64_000.0;

/// Width and depth in metres and flow in cubic metres a second, by month.
type Channel = (ByMonth, ByMonth, ByMonth);

/// Rivers as lines on the map, each with its channel at every point, and round lakes.
#[derive(Default)]
struct Country {
    rivers: Vec<(Vec<DVec2>, Box<dyn Fn(DVec2) -> Channel + Sync>)>,
    lakes: Vec<(DVec2, f64)>,
}

impl Waters for Country {
    fn sources(&self, _at: DVec2, _reach: f64) -> Vec<Source> {
        Vec::new()
    }

    fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
        let way = to - from;
        let mut out = Vec::new();
        for (line, channel) in &self.rivers {
            for w in line.windows(2) {
                let bank = w[1] - w[0];
                let turn = way.perp_dot(bank);
                let t = (w[0] - from).perp_dot(bank) / turn;
                let u = (w[0] - from).perp_dot(way) / turn;
                if turn != 0.0 && (0.0..1.0).contains(&t) && (0.0..1.0).contains(&u) {
                    let at = from + way * t;
                    let (width, depth, flow) = channel(at);
                    out.push(Crossing { kind: WaterKind::River, at, along: way.length() * t, width, depth, flow });
                }
            }
        }
        for &(centre, radius) in &self.lakes {
            let t = ((centre - from).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let at = from + way * t;
            if at.distance(centre) < radius {
                let steady = ByMonth::steady;
                out.push(Crossing {
                    kind: WaterKind::Lake,
                    at,
                    along: way.length() * t,
                    width: steady(500.0),
                    depth: steady(20.0),
                    flow: ByMonth::ZERO,
                });
            }
        }
        out.sort_by(|a, b| a.along.total_cmp(&b.along));
        out
    }

    fn is_water(&self, at: DVec2) -> bool {
        self.lakes.iter().any(|(c, r)| c.distance(at) < *r)
    }
}

fn channel(width: f32, depth: f32, speed: f32) -> Channel {
    let flow = width * depth * speed * 2.0 / 3.0;
    (ByMonth::steady(width), ByMonth::steady(depth), ByMonth::steady(flow))
}

/// Too fast for a boat and too deep for a wagon.
fn torrent() -> Channel {
    channel(60.0, 4.0, 4.0)
}

/// Still enough for a ferry all year, and never fordable.
fn deep() -> Channel {
    channel(200.0, 4.0, 1.0)
}

fn shallow() -> Channel {
    channel(60.0, 0.5, 0.8)
}

/// A ford, but a torrent from April to June.
fn floods_in_spring() -> Channel {
    let (mut width, mut depth, mut flow) = shallow();
    for m in 3..6 {
        (width.0[m], depth.0[m], flow.0[m]) = (80.0, 3.0, 640.0);
    }
    (width, depth, flow)
}

/// A river straight down the middle of the map from its north edge to its south.
fn down_the_middle(channel: impl Fn(DVec2) -> Channel + Sync + 'static) -> Country {
    river(vec![DVec2::new(100.0, -HALF * 1.1), DVec2::new(100.0, HALF * 1.1)], channel)
}

fn river(line: Vec<DVec2>, channel: impl Fn(DVec2) -> Channel + Sync + 'static) -> Country {
    Country { rivers: vec![(line, Box::new(channel))], lakes: Vec::new() }
}

fn plain(_x: f64, _z: f64) -> f32 {
    50.0
}

fn town(id: u32, x: f64, z: f64, people: f64) -> Place {
    Place { id: TownId(id), at: DVec2::new(x, z), people }
}

fn lay(places: &[Place], ground: &(dyn logistically_core::Ground + Sync), waters: &(dyn Waters + Sync)) -> Roads {
    Roads::lay(places, ground, waters, &Unsurveyed, HALF, &RoadRules::default())
}

const A: TownId = TownId(1);
const B: TownId = TownId(2);

#[test]
fn two_towns_on_a_plain_are_joined_nearly_straight() {
    // Not along the grid nor across its corners.
    let roads = lay(&[town(1, -40_000.0, -11_000.0, 3000.0), town(2, 35_000.0, 14_000.0, 3000.0)], &plain, &Dry);
    let detour = roads.detour(A, B, 6).unwrap();
    assert!(detour < 1.04, "{detour}");
    let route = roads.route(A, B, 6).unwrap();
    let line = roads.line(&route);
    assert_eq!(line[0], DVec2::new(-40_000.0, -11_000.0));
    assert_eq!(*line.last().unwrap(), DVec2::new(35_000.0, 14_000.0));
}

#[test]
fn a_ridge_sends_the_road_through_the_pass() {
    // A ridge 900 m high along the middle, let down to 100 m at 25 km north.
    let ridge = |x: f64, z: f64| {
        let pass = 1.0 - 0.9 * (-((z + 25_000.0) / 3000.0).powi(2)).exp();
        (50.0 + 900.0 * pass * (-(x / 3000.0).powi(2)).exp()) as f32
    };
    let roads = lay(&[town(1, -30_000.0, 0.0, 3000.0), town(2, 30_000.0, 0.0, 3000.0)], &ridge, &Dry);
    let route = roads.route(A, B, 6).unwrap();
    let highest = roads.line(&route).iter().map(|p| ridge(p.x, p.y)).fold(0.0, f32::max);
    assert!(highest < 250.0, "{highest}");
    assert!(route.climb < 250.0, "{}", route.climb);
    assert!(roads.detour(A, B, 6).unwrap() > 1.2);
}

#[test]
fn a_road_bends_to_the_ground_it_crosses() {
    // Knolls 60 m high and 2 km apart.
    let knolls = |x: f64, z: f64| (100.0 + 30.0 * (x / 330.0).sin() * (z / 330.0).sin()) as f32;
    let straight = RoadRules { wander_sides: 0, ..RoadRules::default() };
    let places = [town(1, -20_000.0, -3000.0, 3000.0), town(2, 20_000.0, 4000.0, 3000.0)];
    let climbed = |rules: &RoadRules| {
        let roads = Roads::lay(&places, &knolls, &Dry, &Unsurveyed, HALF, rules);
        let line = roads.line(&roads.route(A, B, 6).unwrap());
        let mut climbed = 0.0;
        for w in line.windows(2) {
            let pieces = (w[0].distance(w[1]) / 50.0).ceil() as usize;
            let height = |n: usize| {
                let at = w[0].lerp(w[1], n as f64 / pieces as f64);
                knolls(at.x, at.y)
            };
            climbed += (0..pieces).map(|n| (height(n + 1) - height(n)).max(0.0)).sum::<f32>();
        }
        (climbed, roads.detour(A, B, 6).unwrap())
    };
    let (over, _) = climbed(&straight);
    let (round, detour) = climbed(&RoadRules::default());
    assert!(round < 0.7 * over, "{round} m against {over} m");
    assert!(detour < 1.2, "{detour}");
}

#[test]
fn every_road_over_a_torrent_goes_by_its_one_ford() {
    let ford = 40_000.0;
    let waters = down_the_middle(move |at| if (at.y - ford).abs() < 1500.0 { shallow() } else { torrent() });
    let places = [
        town(1, -10_000.0, -40_000.0, 2000.0),
        town(2, 10_000.0, -40_000.0, 2000.0),
        town(3, -20_000.0, 0.0, 2000.0),
        town(4, 20_000.0, 5000.0, 2000.0),
    ];
    let roads = lay(&places, &plain, &waters);
    assert_eq!(roads.crossings().len(), 1);
    let place = &roads.crossings()[0];
    assert_eq!(place.kind, CrossingKind::Ford);
    assert!((place.at.y - ford).abs() < 1500.0);
    // Twenty kilometres apart, and eighty down and eighty back.
    let detour = roads.detour(A, B, 6).unwrap();
    assert!(detour > 7.5, "{detour}");
    let need = roads.depends_on(A, B, 6);
    assert_eq!((need.len(), need[0].crossing, need[0].extra_hours), (1, place.id, None));
}

#[test]
fn a_ford_shut_in_spring_cuts_the_road_in_those_months_only() {
    let waters = down_the_middle(|_| floods_in_spring());
    let roads = lay(&[town(1, -10_000.0, 0.0, 2000.0), town(2, 10_000.0, 0.0, 2000.0)], &plain, &waters);
    for month in 1..=12 {
        assert_eq!(roads.route(A, B, month).is_none(), (4..=6).contains(&month), "month {month}");
    }
    assert_eq!(roads.crossings()[0].months_shut(), 3);
}

#[test]
fn a_spring_flood_sends_wagons_round_by_the_ferry() {
    // A ford opposite the towns, and a ferry far to the south which a third and fourth
    // town keep going.
    let waters = down_the_middle(|at| if at.y > 25_000.0 { deep() } else { floods_in_spring() });
    let places = [
        town(1, -10_000.0, 0.0, 6000.0),
        town(2, 10_000.0, 0.0, 6000.0),
        town(3, -5000.0, 35_000.0, 6000.0),
        town(4, 5000.0, 35_000.0, 6000.0),
    ];
    let roads = lay(&places, &plain, &waters);
    let (spring, summer) = (roads.route(A, B, 5).unwrap(), roads.route(A, B, 8).unwrap());
    assert!(summer.length < 25_000.0, "{}", summer.length);
    assert!(spring.length > 50_000.0, "{}", spring.length);
    let kind = |r: &logistically_region::Route| roads.crossing(r.crossings[0]).unwrap().kind;
    assert_eq!((kind(&spring), kind(&summer)), (CrossingKind::Ferry, CrossingKind::Ford));
}

#[test]
fn a_deep_river_low_in_late_summer_has_a_ferry_that_is_forded_then() {
    let waters = down_the_middle(|_| {
        let (mut width, mut depth, mut flow) = deep();
        for m in 7..9 {
            (width.0[m], depth.0[m], flow.0[m]) = (60.0, 0.5, 15.0);
        }
        (width, depth, flow)
    });
    let roads = lay(&[town(1, -10_000.0, 0.0, 2000.0), town(2, 10_000.0, 0.0, 2000.0)], &plain, &waters);
    assert_eq!(roads.crossings()[0].kind, CrossingKind::Ferry);
    let (june, august) = (roads.haul(A, B, 6).unwrap(), roads.haul(A, B, 8).unwrap());
    assert!(june.route.hours > august.route.hours + 0.5);
    assert!(june.team_hours_a_tonne > august.team_hours_a_tonne + 3.0);
}

/// A country whose rivers have shallows, and ice in some months.
struct Known(Country, f32, [bool; 12]);

impl Waters for Known {
    fn sources(&self, at: DVec2, reach: f64) -> Vec<Source> {
        self.0.sources(at, reach)
    }
    fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
        self.0.crossings(from, to)
    }
    fn is_water(&self, at: DVec2) -> bool {
        self.0.is_water(at)
    }
    fn ford_depth(&self, crossing: &Crossing) -> ByMonth {
        ByMonth(crossing.depth.0.map(|d| d * self.1))
    }
    fn ice(&self, _at: DVec2) -> [bool; 12] {
        self.2
    }
}

#[test]
fn a_ford_is_made_at_the_shallows() {
    let river = || down_the_middle(|_| channel(60.0, 1.2, 0.9));
    let places = [town(1, -10_000.0, 0.0, 2000.0), town(2, 10_000.0, 0.0, 2000.0)];
    let kind = |waters: &(dyn Waters + Sync)| lay(&places, &plain, waters).crossings()[0].kind;
    assert_eq!(kind(&river()), CrossingKind::Ferry);
    assert_eq!(kind(&Known(river(), 0.4, [false; 12])), CrossingKind::Ford);
}

#[test]
fn ice_opens_a_crossing_but_does_not_make_one() {
    let places = [town(1, -10_000.0, 0.0, 2000.0), town(2, 10_000.0, 0.0, 2000.0)];
    let mut winter = [false; 12];
    (winter[0], winter[3]) = (true, true);
    // Frozen in January, and in April when it would be in flood.
    let ford = lay(&places, &plain, &Known(down_the_middle(|_| floods_in_spring()), 1.0, winter));
    assert_eq!(ford.crossings()[0].months_shut(), 2);
    assert!(ford.route(A, B, 4).is_some() && ford.route(A, B, 5).is_none());
    let ferry = lay(&places, &plain, &Known(down_the_middle(|_| deep()), 1.0, winter));
    let (january, june) = (ferry.haul(A, B, 1).unwrap(), ferry.haul(A, B, 6).unwrap());
    assert!(january.team_hours_a_tonne < june.team_hours_a_tonne - 3.0);
    let torrent = lay(&places, &plain, &Known(down_the_middle(|_| torrent()), 1.0, winter));
    assert!(torrent.crossings().is_empty() && torrent.route(A, B, 1).is_none());
}

#[test]
fn nothing_crosses_a_salt_lake() {
    struct Salt(Country);
    impl Waters for Salt {
        fn sources(&self, at: DVec2, reach: f64) -> Vec<Source> {
            self.0.sources(at, reach)
        }
        fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
            self.0.crossings(from, to).into_iter().map(|c| Crossing { kind: WaterKind::SaltLake, ..c }).collect()
        }
        fn is_water(&self, at: DVec2) -> bool {
            self.0.is_water(at)
        }
    }
    let waters = Salt(Country { rivers: Vec::new(), lakes: vec![(DVec2::ZERO, 12_000.0)] });
    let roads = lay(&[town(1, -25_000.0, 0.0, 2000.0), town(2, 25_000.0, 0.0, 2000.0)], &plain, &waters);
    let line = roads.line(&roads.route(A, B, 6).unwrap());
    assert!(line.windows(2).all(|w| waters.crossings(w[0], w[1]).is_empty()));
}

#[test]
fn a_river_nobody_can_cross_keeps_its_banks_apart() {
    let waters = down_the_middle(|_| torrent());
    let places = [
        town(1, -10_000.0, 0.0, 2000.0),
        town(2, 10_000.0, 0.0, 2000.0),
        town(3, -20_000.0, 20_000.0, 500.0),
        town(4, 20_000.0, 20_000.0, 500.0),
    ];
    let roads = lay(&places, &plain, &waters);
    assert_eq!(roads.groups(), vec![vec![TownId(1), TownId(3)], vec![TownId(2), TownId(4)]]);
    assert!(roads.route(A, B, 8).is_none());
    assert!(roads.route(A, TownId(3), 8).is_some());
}

#[test]
fn a_river_nobody_can_cross_is_gone_round_at_its_head() {
    let waters = river(vec![DVec2::new(100.0, -45_000.0), DVec2::new(100.0, HALF * 1.1)], |_| torrent());
    let roads = lay(&[town(1, -10_000.0, 0.0, 2000.0), town(2, 10_000.0, 0.0, 2000.0)], &plain, &waters);
    assert!(roads.crossings().is_empty());
    let detour = roads.detour(A, B, 8).unwrap();
    assert!((4.3..5.2).contains(&detour), "{detour}");
}

#[test]
fn a_busy_lonely_ferry_calls_for_a_settlement() {
    let waters = down_the_middle(|_| deep());
    let places = [town(1, -25_000.0, 0.0, 9000.0), town(2, 25_000.0, 0.0, 9000.0)];
    let mut roads = lay(&places, &plain, &waters);
    let proposed = roads.proposed_places();
    assert_eq!(proposed.len(), 1);
    assert_eq!(proposed[0].reason, Reason::Ferry);
    assert!(proposed[0].at.distance(roads.crossings()[0].at) < 1500.0);
    // Once it is founded, on the road, the call is answered and the road as it was.
    let before = roads.route(A, B, 6).unwrap();
    assert!(roads.add_place(town(3, proposed[0].at.x, proposed[0].at.y, 40.0), &plain, &waters, &Unsurveyed));
    assert!(roads.proposed_places().is_empty());
    let after = roads.route(A, B, 6).unwrap();
    assert!((before.length - after.length).abs() < 1.0);
    assert!(roads.route(TownId(3), B, 6).unwrap().length < before.length);
}

#[test]
fn a_quiet_ferry_does_not() {
    let waters = down_the_middle(|_| deep());
    let roads = lay(&[town(1, -25_000.0, 0.0, 300.0), town(2, 25_000.0, 0.0, 300.0)], &plain, &waters);
    assert!(roads.proposed_places().is_empty());
}

#[test]
fn a_bridge_shortens_the_ways_that_should_use_it() {
    let ford = 40_000.0;
    let waters = down_the_middle(move |at| if (at.y - ford).abs() < 1500.0 { shallow() } else { torrent() });
    let places = [
        town(1, -10_000.0, -20_000.0, 2000.0),
        town(2, 10_000.0, -20_000.0, 2000.0),
        town(3, -10_000.0, 42_000.0, 2000.0),
        town(4, 10_000.0, 42_000.0, 2000.0),
    ];
    let mut roads = lay(&places, &plain, &waters);
    let before = roads.route(A, B, 6).unwrap();
    let south = roads.route(TownId(3), TownId(4), 6).unwrap();
    let at = DVec2::new(100.0, -20_300.0);
    let promised = roads.if_bridged(at, &plain, &waters, &Unsurveyed).unwrap();
    assert_eq!(roads.route(A, B, 6).unwrap(), before);
    let id = roads.add_bridge(at, &plain, &waters, &Unsurveyed).unwrap();
    let after = roads.route(A, B, 6).unwrap();
    assert!(before.length > 120_000.0 && after.length < 21_000.0, "{} {}", before.length, after.length);
    assert_eq!(after.crossings, vec![id]);
    assert_eq!(roads.crossing(id).unwrap().at, at);
    assert!(promised.nearer.iter().any(|n| (n.0, n.1) == (A, B) && (n.3 - after.hours).abs() < 1e-6));
    // Those who had the ford at their door still use it.
    assert_eq!(roads.route(TownId(3), TownId(4), 6).unwrap().crossings, south.crossings);
    assert!(roads.add_bridge(DVec2::new(30_000.0, 0.0), &plain, &waters, &Unsurveyed).is_none());
}

#[test]
fn a_bridge_joins_banks_that_never_met() {
    let waters = down_the_middle(|_| torrent());
    let mut roads = lay(&[town(1, -10_000.0, 0.0, 2000.0), town(2, 10_000.0, 0.0, 2000.0)], &plain, &waters);
    assert!(roads.route(A, B, 6).is_none());
    roads.add_bridge(DVec2::new(100.0, 3000.0), &plain, &waters, &Unsurveyed).unwrap();
    assert!(roads.detour(A, B, 6).unwrap() < 1.2);
}

#[test]
fn a_bridge_at_a_ferry_takes_its_place() {
    let waters = down_the_middle(|_| deep());
    let mut roads = lay(&[town(1, -25_000.0, 0.0, 900.0), town(2, 25_000.0, 0.0, 900.0)], &plain, &waters);
    let ferry = roads.crossings()[0].clone();
    let before = roads.route(A, B, 6).unwrap();
    // Not quite where the boat was.
    let id = roads.add_bridge(ferry.at + DVec2::new(0.0, 1900.0), &plain, &waters, &Unsurveyed).unwrap();
    let after = roads.route(A, B, 6).unwrap();
    assert_eq!(after.crossings, vec![id]);
    assert_eq!(roads.crossings().len(), 1);
    assert!(after.hours < before.hours - 0.5, "{} {}", before.hours, after.hours);
}

#[test]
fn a_bridge_beside_a_brook_is_known_by_its_own_id() {
    let mut waters = down_the_middle(|_| torrent());
    // Within the same step as the river, and met before it.
    let brook = vec![DVec2::new(20.0, -HALF * 1.1), DVec2::new(20.0, HALF * 1.1)];
    waters.rivers.push((brook, Box::new(|_| channel(3.0, 0.1, 0.5))));
    let mut roads = lay(&[town(1, -10_000.0, 0.0, 2000.0), town(2, 10_000.0, 0.0, 2000.0)], &plain, &waters);
    let id = roads.add_bridge(DVec2::new(100.0, 0.0), &plain, &waters, &Unsurveyed).unwrap();
    assert_eq!(roads.crossing(id).unwrap().kind, CrossingKind::Bridge);
    assert_eq!(roads.route(A, B, 6).unwrap().crossings, vec![id]);
}

#[test]
fn a_lake_is_gone_round() {
    let waters = Country { rivers: Vec::new(), lakes: vec![(DVec2::ZERO, 12_000.0)] };
    let roads = lay(&[town(1, -25_000.0, 0.0, 2000.0), town(2, 25_000.0, 0.0, 2000.0)], &plain, &waters);
    let line = roads.line(&roads.route(A, B, 6).unwrap());
    for w in line.windows(2) {
        assert!(waters.crossings(w[0], w[1]).is_empty());
    }
    assert!((1.05..1.3).contains(&roads.detour(A, B, 6).unwrap()));
}

#[test]
fn a_wide_river_is_ferried_though_its_bed_fills_the_grid() {
    struct Wide(Country);
    impl Waters for Wide {
        fn sources(&self, at: DVec2, reach: f64) -> Vec<Source> {
            self.0.sources(at, reach)
        }
        fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
            self.0.crossings(from, to)
        }
        fn is_water(&self, at: DVec2) -> bool {
            (at.x - 512.0).abs() < 400.0
        }
    }
    // Along a column of grid points, all of them under it.
    let line = vec![DVec2::new(512.0, -HALF * 1.1), DVec2::new(512.0, HALF * 1.1)];
    let waters = Wide(river(line, |_| channel(800.0, 5.0, 0.8)));
    let roads = lay(&[town(1, -10_000.0, 0.0, 2000.0), town(2, 10_000.0, 0.0, 2000.0)], &plain, &waters);
    assert_eq!(roads.crossings()[0].kind, CrossingKind::Ferry);
    assert!(roads.detour(A, B, 6).unwrap() < 1.05);
}

#[test]
fn roads_to_small_places_leave_the_trunk_and_are_worse() {
    let mut places = vec![town(1, -20_000.0, 0.0, 9000.0), town(2, 20_000.0, 0.0, 9000.0)];
    for i in 0..6 {
        places.push(town(3 + i, i as f64 * 5000.0 - 12_000.0, 9000.0 + 700.0 * i as f64, 40.0));
    }
    let roads = lay(&places, &plain, &Dry);
    let trunk = roads.route(A, B, 6).unwrap();
    assert!(roads.detour(A, B, 6).unwrap() < 1.05);
    let roads = &roads;
    let class = |r: &logistically_region::Route| -> Vec<RoadClass> {
        r.stretches.iter().map(|s| roads.stretches()[s.0 as usize].class).collect()
    };
    assert!(class(&trunk).into_iter().all(|c| c == RoadClass::WagonRoad));
    assert!(class(&roads.route(TownId(3), A, 6).unwrap()).into_iter().any(|c| c < RoadClass::WagonRoad));
}

#[test]
fn a_tonne_costs_about_what_it_did() {
    let roads = lay(&[town(1, -20_000.0, 0.0, 9000.0), town(2, 20_000.0, 0.0, 9000.0)], &plain, &Dry);
    let haul = roads.haul(A, B, 6).unwrap();
    // A team and driver at 35 cents an hour; a short ton is 0.907 tonnes.
    let cents = haul.team_hours_a_tonne * 35.0 * 0.907 / (haul.route.length / 1609.0);
    assert!((18.0..32.0).contains(&cents), "{cents} cents a ton-mile");
}

/// Hills, a lake and a winding river that floods, with places scattered over them.
fn mixed(count: usize) -> (Vec<Place>, impl Fn(f64, f64) -> f32, Country) {
    let ground = |x: f64, z: f64| (300.0 + 250.0 * (x / 9000.0).sin() * (z / 7000.0).cos()) as f32;
    let line = (-70..=70).map(|i| DVec2::new(37.0 + 9000.0 * (i as f64 / 9.0).sin(), i as f64 * 1000.0)).collect();
    let mut waters = river(line, |at| if (at.y / 8000.0).sin() > 0.3 { floods_in_spring() } else { torrent() });
    waters.lakes.push((DVec2::new(35_000.0, 20_000.0), 9000.0));
    let mut rng = Rng::new(5);
    let mut places: Vec<Place> = Vec::new();
    while places.len() < count {
        let at = DVec2::new(rng.range(-60_000.0, 60_000.0), rng.range(-60_000.0, 60_000.0));
        if !waters.is_water(at) {
            let people = 60.0 / rng.unit().max(0.01);
            places.push(Place { id: TownId(places.len() as u32), at, people });
        }
    }
    (places, ground, waters)
}

#[test]
fn the_same_country_has_the_same_roads() {
    let (places, ground, waters) = mixed(60);
    let (one, two) = (lay(&places, &ground, &waters), lay(&places, &ground, &waters));
    assert_eq!(one.stretches(), two.stretches());
    assert_eq!(one.crossings(), two.crossings());
}

#[test]
fn a_record_gives_back_the_same_roads() {
    let (places, ground, waters) = mixed(40);
    let mut roads = lay(&places[..39], &ground, &waters);
    roads.add_place(places[39], &ground, &waters, &Unsurveyed);
    roads.add_bridge(waters.rivers[0].0[70], &ground, &waters, &Unsurveyed).unwrap();
    let again = Roads::restore(&roads.record(), &ground, &waters, &Unsurveyed, HALF, &RoadRules::default());
    assert_eq!(roads.stretches(), again.stretches());
    assert_eq!(roads.crossings(), again.crossings());
}

#[test]
fn roads_meet_water_only_at_their_crossings_and_every_place_is_joined() {
    let (places, ground, waters) = mixed(80);
    let roads = lay(&places, &ground, &waters);
    assert_eq!(roads.groups().len(), 1, "{:?}", roads.groups());
    for s in roads.stretches() {
        assert_eq!(s.line[0], roads.junction(s.ends[0]));
        assert_eq!(*s.line.last().unwrap(), roads.junction(s.ends[1]));
        for (i, w) in s.line.windows(2).enumerate() {
            let marked = s.crossings.iter().any(|m| m.point as usize == i || m.point as usize == i + 1);
            assert!(marked || waters.crossings(w[0], w[1]).is_empty(), "{w:?}");
        }
    }
    for c in roads.crossings() {
        assert!(roads.stretches()[c.stretch as usize].crossings.iter().any(|m| m.crossing == c.id));
    }
}

#[test]
fn a_place_founded_later_is_joined_and_moves_no_road() {
    let (places, ground, waters) = mixed(40);
    let mut roads = lay(&places[..39], &ground, &waters);
    let before = roads.route(TownId(0), TownId(1), 8).unwrap();
    assert!(roads.add_place(places[39], &ground, &waters, &Unsurveyed));
    assert!(!roads.add_place(places[39], &ground, &waters, &Unsurveyed));
    assert!(roads.route(TownId(39), TownId(0), 8).is_some());
    assert!(roads.route(TownId(0), TownId(1), 8).unwrap().hours <= before.hours * 1.1);
}

/// Degrees from the nearest of the eight points of the compass.
fn off_compass(way: DVec2) -> f64 {
    let off = way.y.atan2(way.x).to_degrees().rem_euclid(45.0);
    off.min(45.0 - off)
}

#[test]
fn a_road_over_a_level_plain_goes_at_whatever_bearing_its_towns_lie() {
    // Every fourth bearing that is not close to a compass point itself.
    let clear = (1..180).step_by(4).map(f64::from).filter(|b| (b % 45.0 - 22.5).abs() < 11.0);
    let mut long = Vec::new();
    for bearing in clear {
        let half_way = DVec2::from_angle(bearing.to_radians()) * 35_000.0;
        let places = [town(1, -half_way.x, -half_way.y, 3000.0), town(2, half_way.x, half_way.y, 3000.0)];
        let roads = lay(&places, &plain, &Dry);
        let line = roads.line(&roads.route(A, B, 6).unwrap());
        let astray = line.iter().map(|p| (half_way.perp_dot(*p) / half_way.length()).abs()).fold(0.0, f64::max);
        assert!(astray < 0.06 * 70_000.0, "{bearing} degrees: {astray} m from the straight line");
        // Nor is it ruled: somewhere it is a hundred metres off.
        assert!(astray > 100.0, "{bearing} degrees: {astray} m from the straight line");
        assert!(roads.detour(A, B, 6).unwrap() < 1.05);
        // The longest stretch within a degree and a half of a compass point.
        let (mut along, mut most) = (0.0_f64, 0.0_f64);
        for w in line.windows(2) {
            let piece = w[1] - w[0];
            along = if off_compass(piece) < 1.5 { along + piece.length() } else { 0.0 };
            most = most.max(along);
        }
        assert!(most < 2500.0, "{bearing} degrees: {most} m on a point of the compass");
        long.push(most);
    }
    // A road that wanders is bound to face each point now and then, but not for long.
    let over = long.iter().filter(|m| **m > 2000.0).count();
    println!("{over} of {} roads keep to a compass point for more than 2 km", long.len());
    assert!(over * 10 < long.len(), "{long:.0?}");
}

#[test]
fn a_road_turns_no_sharp_corner_but_at_a_junction_or_a_crossing() {
    let (places, ground, waters) = mixed(80);
    let hills = lay(&places, &ground, &waters);
    for (roads, name) in [(&scattered(), "plain"), (&hills, "hills")] {
        for s in roads.stretches() {
            for i in 1..s.line.len() - 1 {
                let near = s.crossings.iter().any(|m| {
                    s.line[m.point as usize].distance(s.line[i]) < 1000.0
                });
                let turn = (s.line[i] - s.line[i - 1]).angle_to(s.line[i + 1] - s.line[i]).to_degrees().abs();
                assert!(near || turn < 45.0, "{name}: {turn} degrees at {}", s.line[i]);
            }
        }
    }
}

#[test]
fn a_branch_leaves_a_trunk_at_a_slant() {
    // A small place well off a trunk, trading with the great town at one end of it.
    let mut places = vec![town(1, -40_000.0, -9000.0, 12_000.0), town(2, 40_000.0, 11_000.0, 3000.0)];
    places.push(town(3, 4_000.0, 17_000.0, 60.0));
    // Enough others, far away, for the two to be joined first.
    places.extend((0..5).map(|i| town(4 + i, -55_000.0 + 4000.0 * i as f64, -55_000.0, 10.0)));
    let roads = lay(&places, &plain, &Dry);
    let route = roads.route(TownId(3), A, 6).unwrap();
    let line = roads.line(&route);
    let end = roads.junction(roads.stretches()[route.stretches[0].0 as usize].ends[usize::from(!route.stretches[0].1)]);
    let at = line.iter().position(|p| *p == end).unwrap();
    let there = |step: i64| {
        let mut i = at as i64;
        while line[i as usize].distance(end) < 2000.0 && (1..line.len() as i64 - 1).contains(&i) {
            i += step;
        }
        line[i as usize]
    };
    let turn = (end - there(-1)).angle_to(there(1) - end).to_degrees().abs();
    let end = roads.stretches()[route.stretches[0].0 as usize].ends[usize::from(!route.stretches[0].1)];
    let meeting = roads.stretches().iter().filter(|s| s.ends.contains(&end)).count();
    assert!(meeting >= 3 && turn < 75.0, "{meeting} roads meet, {turn} degrees");
}

/// Metres of road by how far its bearing lies from the nearest of the eight points of the
/// compass, in nine bins of 2.5 degrees, as shares of the whole. It is taken over chords
/// of about two kilometres, so that a small wander does not hide a ruled line.
fn bearings<'a>(lines: impl Iterator<Item = &'a [DVec2]>) -> [f64; 9] {
    let mut bins = [0.0; 9];
    for line in lines {
        let mut from = line[0];
        for &at in &line[1..] {
            let chord = at - from;
            if chord.length() >= 2000.0 {
                bins[((off_compass(chord) / 2.5) as usize).min(8)] += chord.length();
                from = at;
            }
        }
    }
    let all: f64 = bins.iter().sum();
    bins.map(|b| b / all)
}

/// A level plain with three hundred places scattered over it.
fn scattered() -> Roads {
    let mut rng = Rng::new(11);
    let half = 150_000.0;
    let places: Vec<Place> = (0..300)
        .map(|i| town(i, rng.range(-half, half) * 0.95, rng.range(-half, half) * 0.95, 80.0 / rng.unit().max(0.01)))
        .collect();
    Roads::lay(&places, &plain, &Dry, &Unsurveyed, half, &RoadRules::default())
}

#[test]
fn a_plain_with_many_places_shows_no_grid_in_its_roads() {
    let roads = scattered();
    assert_eq!(roads.groups().len(), 1);
    let bins = bearings(roads.stretches().iter().map(|s| s.line.as_slice()));
    println!("bearings, 2.5 degree bins from the compass points: {bins:.3?}");
    // Even bearings would put a ninth, 0.111, in each.
    assert!(bins.iter().all(|b| (0.08..0.145).contains(b)), "{bins:.3?}");
}

/// Land as it is held: how it was laid out and what share is taken, by place, and a round
/// holding that lets nobody through.
struct Held {
    survey: fn(DVec2) -> Survey,
    taken: fn(DVec2) -> f32,
    closed: Option<(DVec2, f64)>,
}

impl Tenure for Held {
    fn survey(&self, at: DVec2) -> Survey {
        (self.survey)(at)
    }

    fn taken(&self, at: DVec2) -> f32 {
        (self.taken)(at)
    }

    fn bars(&self, from: DVec2, to: DVec2) -> bool {
        self.closed.is_some_and(|(centre, radius)| {
            let way = to - from;
            let t = ((centre - from).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
            (from + way * t).distance(centre) < radius
        })
    }
}

const MILE: f64 = 1609.344;

fn squares(degrees: f64) -> Survey {
    let origin = DVec2::new(311.0, -207.0);
    Survey::Sections(Lines { origin, bearing: degrees.to_radians(), between: MILE, between_cross: MILE })
}

/// Of the roads in part of the country: the share of their length that lies on one of a
/// survey's lines, and the share that goes at one of its two bearings.
fn on_lines(roads: &Roads, survey: Survey, inside: impl Fn(DVec2) -> bool) -> (f64, f64) {
    let lines = survey.lines().unwrap();
    let turn = DVec2::from_angle(-lines.bearing);
    let (mut all, mut on, mut along) = (0.0, 0.0, 0.0);
    for w in roads.stretches().iter().flat_map(|s| s.line.windows(2)).filter(|w| inside(w[0]) && inside(w[1])) {
        let far = w[0].distance(w[1]);
        let way = turn.rotate(w[1] - w[0]) / far.max(1e-9);
        let from = turn.rotate(w[0] - lines.origin);
        let off = |v: f64, between: f64| (v / between - (v / between).round()).abs() * between;
        all += far;
        let (first, second) = (way.y.abs() < 1e-3, way.x.abs() < 1e-3);
        along += if first || second { far } else { 0.0 };
        let there = (first && off(from.y, lines.between) < 1.0) || (second && off(from.x, lines.between_cross) < 1.0);
        on += if there { far } else { 0.0 };
    }
    (on / all, along / all)
}

/// A dozen towns within 40 km of the middle.
fn a_dozen() -> Vec<Place> {
    let mut rng = Rng::new(4);
    (0..12).map(|i| town(i, rng.range(-40e3, 40e3), rng.range(-40e3, 40e3), 80.0 / rng.unit().max(0.05))).collect()
}

fn lay_held(places: &[Place], waters: &(dyn Waters + Sync), held: &Held) -> Roads {
    Roads::lay(places, &plain, waters, held, HALF, &RoadRules::default())
}

#[test]
fn where_the_land_is_ruled_and_taken_roads_keep_to_its_lines() {
    let held = Held { survey: |_| squares(20.0), taken: |_| 1.0, closed: None };
    // The chief towns' own trails are older than the survey; here there are none.
    let rules = RoadRules { old_rounds: 0, ..RoadRules::default() };
    let roads = Roads::lay(&a_dozen(), &plain, &Dry, &held, HALF, &rules);
    assert_eq!(roads.groups().len(), 1);
    let (on, along) = on_lines(&roads, squares(20.0), |_| true);
    // All of it but the last stretch to each door.
    assert!(on > 0.9 && along > 0.999, "{on} on the lines, {along} along them");
    let wild = on_lines(&lay(&a_dozen(), &plain, &Dry), squares(20.0), |_| true);
    assert!(wild.0 < 0.05, "{} in the wild", wild.0);
}

#[test]
fn a_survey_with_no_takers_changes_no_road() {
    let held = Held { survey: |_| squares(20.0), taken: |_| 0.0, closed: None };
    let (ruled, wild) = (lay_held(&a_dozen(), &Dry, &held), lay(&a_dozen(), &plain, &Dry));
    assert_eq!(ruled.stretches(), wild.stretches());
}

#[test]
fn long_lots_have_a_river_road_and_cross_roads_to_the_row_behind() {
    // A river nobody crosses, and lots running back from its bank 200 m to the south.
    let way = DVec2::from_angle(0.3);
    let waters = river(vec![way * -90_000.0, way * 90_000.0], |_| torrent());
    let lots = |_: DVec2| {
        let bank = DVec2::from_angle(0.3).perp() * 200.0;
        Survey::LongLots(Lines { origin: bank, bearing: 0.3, between: 1750.0, between_cross: 5000.0 })
    };
    let held = Held { survey: lots, taken: |_| 0.9, closed: None };
    let place = |id, along: f64, back: f64| {
        let at = way * along + way.perp() * back;
        town(id, at.x, at.y, 400.0)
    };
    let places = [
        place(1, -22_000.0, 230.0),
        place(2, -3_000.0, 230.0),
        place(3, 21_000.0, 230.0),
        place(4, -9_000.0, 1980.0),
        place(5, 13_000.0, 1980.0),
    ];
    let roads = lay_held(&places, &waters, &held);
    assert_eq!(roads.groups().len(), 1);
    let (on, along) = on_lines(&roads, lots(DVec2::ZERO), |_| true);
    assert!(on > 0.95 && along > 0.999, "{on} on the lines, {along} along them");
    // By the river for nearly the whole way from the first town to the last, but where a
    // row behind had a road already; and from row to row only at the cross roads.
    let back = |p: &DVec2| way.perp_dot(*p);
    let segments = || roads.stretches().iter().flat_map(|s| s.line.windows(2));
    let front: f64 =
        segments().filter(|w| w.iter().all(|p| (back(p) - 200.0).abs() < 1.0)).map(|w| w[0].distance(w[1])).sum();
    assert!(front > 0.8 * 43_000.0, "{front} m of river road");
    let mut across = 0;
    for w in segments() {
        if (back(&w[0]) - back(&w[1])).abs() > 100.0 {
            let off = w[0].dot(way) / 5000.0;
            assert!((off - off.round()).abs() < 1e-3, "a cross road {off} gaps along");
            across += 1;
        }
    }
    assert!(across > 0);
}

#[test]
fn a_closed_holding_on_a_plain_is_gone_round() {
    let held = Held { survey: |_| Survey::Open, taken: |_| 0.0, closed: Some((DVec2::ZERO, 9000.0)) };
    let roads = lay_held(&[town(1, -30_000.0, -4000.0, 3000.0), town(2, 30_000.0, 5000.0, 3000.0)], &Dry, &held);
    let line = roads.line(&roads.route(A, B, 6).unwrap());
    assert!(line.windows(2).all(|w| !held.bars(w[0], w[1])));
    let detour = roads.detour(A, B, 6).unwrap();
    assert!((1.02..1.25).contains(&detour), "{detour}");
}

#[test]
fn roads_change_their_habit_across_a_frontier() {
    // Nothing taken in the west and all of it in the east.
    let held =
        Held { survey: |_| squares(20.0), taken: |at| (0.5 + at.x / 40_000.0).clamp(0.0, 1.0) as f32, closed: None };
    let roads = lay_held(&a_dozen(), &Dry, &held);
    assert_eq!(roads.groups().len(), 1);
    let west = on_lines(&roads, squares(20.0), |at| at.x < -20_000.0);
    let east = on_lines(&roads, squares(20.0), |at| at.x > 20_000.0);
    assert!(west.0 < 0.05 && east.0 > 0.8, "{west:?} in the west, {east:?} in the east");
}

#[test]
fn roads_join_across_the_border_of_two_surveys() {
    let two = |at: DVec2| if at.x < 0.0 { squares(20.0) } else { squares(-12.0) };
    let held = Held { survey: two, taken: |_| 1.0, closed: None };
    let roads = lay_held(&a_dozen(), &Dry, &held);
    assert_eq!(roads.groups().len(), 1);
    let west = on_lines(&roads, squares(20.0), |at| at.x < -2000.0);
    let east = on_lines(&roads, squares(-12.0), |at| at.x > 2000.0);
    assert!(west.0 > 0.85 && east.0 > 0.85, "{west:?} in the west, {east:?} in the east");
}

#[test]
fn a_trunk_older_than_the_survey_keeps_its_line() {
    let mut roads = lay(&[town(1, -40_000.0, -9000.0, 9000.0), town(2, 40_000.0, 11_000.0, 9000.0)], &plain, &Dry);
    let trunk = roads.line(&roads.route(A, B, 6).unwrap());
    let held = Held { survey: |_| squares(20.0), taken: |_| 1.0, closed: None };
    assert!(roads.add_place(town(3, 4000.0, 22_000.0, 300.0), &plain, &Dry, &held));
    let after = roads.line(&roads.route(A, B, 6).unwrap());
    assert!(trunk.iter().all(|p| after.iter().any(|q| p.distance(*q) < 1.0)), "the trunk has moved");
    // The new road to it goes by the lines.
    let spur = roads.route(TownId(3), A, 6).unwrap().stretches[0].0 as usize;
    let (from, to) = (roads.stretches()[spur].line[0], *roads.stretches()[spur].line.last().unwrap());
    let grid = DVec2::from_angle(20.0_f64.to_radians());
    for w in roads.stretches()[spur].line.windows(2) {
        let way = (w[1] - w[0]).normalize();
        assert!(way.dot(grid).abs().max(way.perp_dot(grid).abs()) > 0.99999, "{from} to {to}: {w:?}");
    }
}

#[test]
fn the_chief_towns_trails_are_older_than_the_squares() {
    let held = Held { survey: |_| squares(20.0), taken: |_| 1.0, closed: None };
    let mut places = vec![town(1, -40_000.0, -9000.0, 9000.0), town(2, 40_000.0, 11_000.0, 9000.0)];
    let mut rng = Rng::new(9);
    places.extend((3..40).map(|i| town(i, rng.range(-50e3, 50e3), rng.range(-50e3, 50e3), 60.0)));
    let roads = lay_held(&places, &Dry, &held);
    assert!(roads.detour(A, B, 6).unwrap() < 1.05);
    let (on, _) = on_lines(&roads, squares(20.0), |_| true);
    assert!(on > 0.7, "{on} on the lines");
}

#[test]
fn roads_among_holdings_of_any_shape_wind_more() {
    let places = [town(1, -30_000.0, -8000.0, 3000.0), town(2, 30_000.0, 9000.0, 3000.0)];
    let held = Held { survey: |_| Survey::Irregular, taken: |_| 1.0, closed: None };
    let turning = |roads: &Roads| {
        let line = roads.line(&roads.route(A, B, 6).unwrap());
        line.windows(3).map(|w| (w[1] - w[0]).angle_to(w[2] - w[1]).abs()).sum::<f64>()
    };
    let (wild, held) = (lay(&places, &plain, &Dry), lay_held(&places, &Dry, &held));
    assert!(turning(&held) > 1.3 * turning(&wild), "{} against {}", turning(&held), turning(&wild));
    assert!(held.detour(A, B, 6).unwrap() < 1.15);
}

/// Run with `--release -- --ignored --nocapture`.
#[test]
#[ignore = "a timing, on the full-size map"]
fn two_thousand_places_on_the_full_map() {
    let half = 524_288.0;
    let ground = |x: f64, z: f64| {
        (400.0 + 300.0 * (x / 40_000.0).sin() * (z / 31_000.0).cos() + 80.0 * (x / 5000.0).cos() * (z / 6100.0).sin())
            as f32
    };
    for count in [500, 2000] {
        let mut rng = Rng::new(1);
        let places: Vec<Place> = (0..count)
            .map(|i| Place {
                id: TownId(i),
                at: DVec2::new(rng.range(-half, half), rng.range(-half, half)),
                people: 80.0 / rng.unit().max(0.005),
            })
            .collect();
        let start = std::time::Instant::now();
        let mut roads = Roads::lay(&places, &ground, &Dry, &Unsurveyed, half, &RoadRules::default());
        println!("{count} places: {:.2} s, {} stretches", start.elapsed().as_secs_f64(), roads.stretches().len());
        for class in [RoadClass::WagonRoad, RoadClass::CartTrack, RoadClass::PackTrail] {
            println!("  {class:?}: {:.0} km", roads.length_of(class) / 1000.0);
        }
        let start = std::time::Instant::now();
        for i in 0..1000 {
            assert!(roads.route(TownId(i % count), TownId((i * 7 + 1) % count), 6).is_some());
        }
        println!("  a route: {:.3} ms", start.elapsed().as_secs_f64());
        let start = std::time::Instant::now();
        roads.reach(TownId(0), 6, f64::INFINITY);
        println!("  reach: {:.3} ms", start.elapsed().as_secs_f64() * 1000.0);
        let start = std::time::Instant::now();
        roads.add_place(Place { id: TownId(9999), at: DVec2::new(1234.0, 5678.0), people: 200.0 }, &ground, &Dry, &Unsurveyed);
        println!("  a new place: {:.2} s", start.elapsed().as_secs_f64());
    }
}
