//! Water drawn from made-up rivers, lakes and wells.
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Normals, Sky};
use logistically_region::ByMonth;
use logistically_region::hydrology::{Fitted, FittedMouth, FittedPoint, Hydrology, Mouth, Rules as Survey};
use logistically_region::supply::{DAILY, Draw, Needs, Origin, Priority, Rules, Supply};

struct Climate(f64, [f64; 12]);

impl Sky for Climate {
    fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
        Conditions::FAIR
    }

    fn normals(&self, _: f64, _: f64, _: f64) -> Normals {
        Normals { temperature: [self.0; 12], precipitation: self.1 }
    }
}

const DRY_SUMMER: [f64; 12] = [150.0, 140.0, 90.0, 20.0, 5.0, 0.0, 0.0, 0.0, 0.0, 30.0, 90.0, 140.0];

fn survey(ground: &dyn logistically_core::Ground, sky: &Climate) -> Hydrology {
    Hydrology::survey(ground, sky, 40_000.0, &Survey { cell: 1000.0, ..Survey::default() })
}

fn valley(x: f64, z: f64) -> f32 {
    (400.0 - z * 0.005 + x.abs() * 0.01) as f32
}

fn bowl(x: f64, z: f64) -> f32 {
    let away = (x * x + z * z).sqrt() / 20_000.0;
    (500.0 - z * 0.001 - 200.0 * (1.0 - away * away).max(0.0)) as f32
}

fn wet_valley() -> Hydrology {
    survey(&valley, &Climate(8.0, [100.0; 12]))
}

fn on_trunk(water: &Hydrology, share: f64) -> Origin {
    let trunk = &water.rivers()[0];
    Origin::River { id: trunk.id, along: trunk.length() * share }
}

fn draw(from: Origin, priority: Priority, daily: f32) -> Draw {
    Draw { from, priority, want: ByMonth::steady(daily), returned: 0.0 }
}

#[test]
fn a_draw_upstream_leaves_less_downstream() {
    let water = wet_valley();
    let mut supply = Supply::new(Rules::default());
    let (up, down) = (on_trunk(&water, 0.3), on_trunk(&water, 0.9));
    let before = supply.spare(&water, down);
    let id = supply.draw(draw(up, Priority::Works, 20_000.0));
    supply.settle(&water);
    assert_eq!(supply.given(id).mean(), 20_000.0);
    let after = supply.spare(&water, down);
    let missing = (before.mean() - after.mean()) / supply.rules().river_share;
    assert!((missing - 20_000.0).abs() < 100.0, "{missing}");
    assert!(supply.withdraw(id).is_some());
    supply.settle(&water);
    assert_eq!(supply.spare(&water, down), before);
}

#[test]
fn what_is_put_back_is_there_downstream() {
    let water = wet_valley();
    let mut supply = Supply::new(Rules::default());
    let before = supply.spare(&water, on_trunk(&water, 0.9));
    supply.draw(Draw { returned: 1.0, ..draw(on_trunk(&water, 0.3), Priority::Works, 20_000.0) });
    supply.settle(&water);
    assert_eq!(supply.spare(&water, on_trunk(&water, 0.9)), before);
}

#[test]
fn a_draw_on_a_tributary_is_felt_on_the_trunk_below_it_only() {
    let water = wet_valley();
    let trunk = &water.rivers()[0];
    let (id, joins) = trunk.joined_by[trunk.joined_by.len() / 2];
    let mut supply = Supply::new(Rules::default());
    supply.draw(draw(Origin::River { id, along: water.river(id).map_or(0.0, |r| r.length() * 0.8) }, Priority::People, 5000.0));
    supply.settle(&water);
    let gone = |along: f64| trunk.at(along).flow.mean() - supply.flow_left(&water, trunk.id, along).mean();
    assert_eq!(gone(joins - 100.0), 0.0);
    assert!((gone(joins + 100.0) * DAILY - 5000.0).abs() < 50.0);
}

#[test]
fn a_draw_is_felt_below_the_meeting_where_the_rivers_were_moved_to() {
    let mut water = wet_valley();
    let lines: Vec<Fitted> = water
        .rivers()
        .iter()
        .map(|river| {
            let parts = (river.length() / 90.0).ceil() as usize;
            let point = |k: usize| {
                let surveyed = river.length() * k as f64 / parts as f64;
                let old = river.at(surveyed);
                let aside = DVec2::new((old.at.y / 900.0).sin(), (old.at.x / 700.0).cos()) * 250.0;
                FittedPoint { at: old.at + aside, surveyed, bed: old.bed, bank: old.bank, width: old.width }
            };
            Fitted { id: river.id, points: (0..=parts).map(point).collect(), mouth: FittedMouth::AsSurveyed }
        })
        .collect();
    let surveyed = water.rivers()[0].length();
    assert!(water.refit(&lines).is_empty());
    let trunk = &water.rivers()[0];
    assert!(trunk.length() > surveyed + 500.0, "{} {surveyed}", trunk.length());
    let (id, joins) = trunk.joined_by[trunk.joined_by.len() / 2];
    let mut supply = Supply::new(Rules::default());
    let from = Origin::River { id, along: water.river(id).map_or(0.0, |r| r.length() * 0.8) };
    supply.draw(draw(from, Priority::People, 5000.0));
    supply.settle(&water);
    let gone = |along: f64| trunk.at(along).flow.mean() - supply.flow_left(&water, trunk.id, along).mean();
    assert_eq!(gone(joins - 1.0), 0.0);
    assert!((gone(joins + 1.0) * DAILY - 5000.0).abs() < 50.0);
}

#[test]
fn at_one_place_people_come_before_locomotives_and_works() {
    let water = wet_valley();
    let mut supply = Supply::new(Rules::default());
    let at = on_trunk(&water, 0.5);
    let has = supply.spare(&water, at).least();
    let works = supply.draw(draw(at, Priority::Works, has));
    let other = supply.draw(draw(at, Priority::Works, has));
    let town = supply.draw(draw(at, Priority::People, has * 0.5));
    let tank = supply.draw(draw(at, Priority::Locomotives, has * 0.25));
    supply.settle(&water);
    let least = |id| supply.given(id).least() / has;
    assert!((least(town) - 0.5).abs() < 0.01 && (least(tank) - 0.25).abs() < 0.01);
    assert!((least(works) - 0.125).abs() < 0.01 && (least(other) - 0.125).abs() < 0.01);
    assert!((supply.shortfall(works).most() / has - 0.875).abs() < 0.01);
}

#[test]
fn a_seasonal_river_gives_nothing_when_it_is_dry() {
    let water = survey(&valley, &Climate(20.0, DRY_SUMMER));
    let mut supply = Supply::new(Rules::default());
    let id = supply.draw(draw(on_trunk(&water, 0.9), Priority::People, 100.0));
    supply.settle(&water);
    assert_eq!(supply.given(id).month(9), 0.0);
    assert_eq!(supply.shortfall(id).month(9), 100.0);
    assert_eq!(supply.given(id).month(1), 100.0);
}

#[test]
fn a_lake_carries_the_wet_season_over_the_dry_and_feeds_the_river_below() {
    let water = survey(&bowl, &Climate(8.0, [220.0, 220.0, 200.0, 100.0, 20.0, 0.0, 0.0, 0.0, 20.0, 100.0, 200.0, 220.0]));
    let lake = &water.lakes()[0];
    let outlet = lake.outlet.expect("a river leaves it");
    let mut supply = Supply::new(Rules::default());
    let spare = supply.spare(&water, Origin::Lake(lake.id));
    assert_eq!(spare.least(), spare.most());
    assert!((spare.mean() / (lake.outflow.mean() * DAILY * 0.5) - 1.0).abs() < 0.01);
    let below = supply.flow_left(&water, outlet, 0.0).mean();
    let id = supply.draw(draw(Origin::Lake(lake.id), Priority::People, spare.mean() * 2.0));
    supply.settle(&water);
    assert!((supply.given(id).mean() / spare.mean() - 1.0).abs() < 0.001);
    assert!((supply.flow_left(&water, outlet, 0.0).mean() / below - 0.5).abs() < 0.02);
    assert!(supply.spare(&water, Origin::Lake(lake.id)).most() < 1.0);
}

#[test]
fn the_nearest_source_that_is_enough_comes_first() {
    let water = wet_valley();
    let supply = Supply::new(Rules::default());
    let place = DVec2::new(1500.0, 20_000.0);
    // A village lives on its well; a city has to go to the river.
    let village = supply.best_sources(&water, place, &ByMonth::steady(5.0), 15_000.0, 3);
    assert!(matches!(village[0].from, Origin::Well { .. }), "{village:?}");
    assert_eq!(village[0].shortfall.most(), 0.0);
    let need = ByMonth::steady(Needs::default().town(200_000.0, true));
    let city = supply.best_sources(&water, place, &need, 15_000.0, 3);
    assert!(matches!(city[0].from, Origin::River { .. }), "{city:?}");
    assert!(city[0].carriage.lift > 0.0 && city[0].carriage.power(need.mean(), supply.rules()) > 0.0);
    assert!(city[0].shortfall.mean() <= city[1].shortfall.mean());
}

#[test]
fn a_place_with_no_rain_and_no_river_has_no_water() {
    let water = survey(&valley, &Climate(25.0, [0.0; 12]));
    let supply = Supply::new(Rules::default());
    assert!(supply.best_sources(&water, DVec2::ZERO, &ByMonth::steady(1.0), 20_000.0, 3).is_empty());
}

#[test]
fn wells_in_one_place_share_the_ground_water() {
    let water = wet_valley();
    let mut supply = Supply::new(Rules::default());
    let at = Origin::Well { x: 5100.0, z: 100.0 };
    let has = supply.spare(&water, at).mean();
    assert!(has > 100.0, "{has}");
    let a = supply.draw(draw(at, Priority::People, has));
    let b = supply.draw(draw(Origin::Well { x: 5200.0, z: 200.0 }, Priority::People, has));
    supply.settle(&water);
    assert!((supply.given(a).mean() / has - 0.5).abs() < 0.01);
    assert_eq!(supply.given(a), supply.given(b));
}

#[test]
fn a_supply_put_together_again_from_its_draws_gives_the_same() {
    let water = wet_valley();
    let mut supply = Supply::new(Rules::default());
    let id = supply.draw(draw(on_trunk(&water, 0.4), Priority::People, 3000.0));
    supply.settle(&water);
    let mut again = Supply::with_draws(Rules::default(), supply.draws().clone());
    again.settle(&water);
    assert_eq!(again.given(id), supply.given(id));
}

#[test]
fn the_way_downstream_ends_at_the_trunks_mouth() {
    let water = wet_valley();
    let last = &water.rivers()[water.rivers().len() - 1];
    let way = water.downstream(Origin::River { id: last.id, along: 0.0 });
    assert_eq!(way[0], (last.id, 0.0));
    let end = water.river(way[way.len() - 1].0).expect("a river");
    assert!(!matches!(end.mouth, Mouth::River { .. }));
}
