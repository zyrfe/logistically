//! A country nobody has begun to play, painted over a picture of its relief with what is
//! known of it so far: its rivers, towns and provinces. For choosing between seeds.
use super::{Frame, INK, Label, Scene, country, country::Chart, placed};
use crate::{diagram::Canvas, tool::thousands};
use bevy::{math::DVec2, prelude::*};
use logistically_land::WORLD_HALF;
use logistically_sim::{CountryView, SettlementRank};
use std::sync::Arc;

const CAPITAL: [f32; 3] = [1.0, 0.80, 0.25];
const HOME: [f32; 3] = [0.75, 0.05, 0.05];
const PAPER: [f32; 3] = [1.0, 0.97, 0.90];
/// Lines there are to say of a country.
pub const FACTS: usize = 3;

pub struct Portrait {
    /// Pixels along a side.
    pub side: usize,
    pub pixels: Vec<u8>,
    /// Where each name goes on the picture, in points, and whether it is a province's.
    pub names: Vec<(Rect, String, bool)>,
    /// What there is to say of it, a line at a time.
    pub facts: Vec<String>,
}

/// Paints a country over a square picture of its relief, to be shown so many points across.
pub fn paint(view: CountryView, relief: &[u8], home: DVec2, points: f32) -> Portrait {
    const FINER: usize = 2;
    let small = (relief.len() / 4).isqrt();
    let side = small * FINER;
    let mut canvas = Canvas::new(side, side, INK);
    for y in 0..side {
        for x in 0..side {
            // Between the middles of the four points of the relief round it.
            let near = |v: usize| {
                let at = ((v as f32 + 0.5) / FINER as f32 - 0.5).clamp(0.0, (small - 1) as f32);
                (at as usize, (at as usize + 1).min(small - 1), at.fract())
            };
            let ((left, right, u), (top, bottom, v)) = (near(x), near(y));
            for c in 0..3 {
                let at = |col: usize, row: usize| f32::from(relief[(row * small + col) * 4 + c]);
                let mixed = at(left, top).lerp(at(right, top), u).lerp(at(left, bottom).lerp(at(right, bottom), u), v);
                canvas.pixels[(y * side + x) * 4 + c] = mixed.round() as u8;
            }
        }
    }
    let chart = Chart::of_view(Arc::new(view));
    let size = Vec2::splat(side as f32);
    let scale = side as f32 / points;
    canvas.scale = scale;
    let scene = Scene {
        sim: None,
        ground: None,
        sites: &[],
        towns: &[],
        chart: Some(&chart),
        lots: &[],
        frame: Frame { middle: DVec2::ZERO, across: 2.0 * WORLD_HALF },
        size,
        scale,
        small: true,
    };
    country::paint_water(&scene, &mut canvas);
    country::paint_borders(&scene, &mut canvas);
    country::paint_settlements(&scene, &mut canvas);
    let view = &chart.view;
    let mut wanted = Vec::new();
    for province in &view.provinces {
        if let Some((name, at)) = &province.capital {
            scene.dot(&mut canvas, scene.place(*at), 9.0, INK);
            scene.dot(&mut canvas, scene.place(*at), 6.5, CAPITAL);
            // Capitals before provinces, and the greater before the less.
            wanted.push(Label { weight: 1e12 + province.people, at: *at, beside: Some(7.0), words: name.clone() });
        }
        let middle = country::middle(&province.outline);
        wanted.push(Label { weight: province.land, at: middle, beside: None, words: province.name.to_uppercase() });
    }
    // The ring again, over what has been painted on it.
    let ring: Vec<Vec2> = (0..=24)
        .map(|i| scene.place(home) + Vec2::from_angle(i as f32 / 24.0 * std::f32::consts::TAU) * 8.5 * scale)
        .collect();
    canvas.path(&ring, 4.5 * scale, PAPER, None);
    canvas.path(&ring, 2.5 * scale, HOME, None);
    let names = placed(&scene, wanted).into_iter().map(|(spot, label)| (spot, label.words, label.beside.is_none()));
    Portrait { side, names: names.collect(), facts: facts(view), pixels: canvas.pixels }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{} {}", thousands(count as f64), if count == 1 { one } else { many })
}

fn facts(view: &CountryView) -> Vec<String> {
    let ranked = |rank: SettlementRank| view.settlements.iter().filter(|p| !p.own && p.rank == rank).count();
    let mut facts = vec![format!(
        "{}, {} and {}",
        plural(ranked(SettlementRank::City), "city", "cities"),
        plural(ranked(SettlementRank::MarketTown), "market town", "market towns"),
        plural(ranked(SettlementRank::Village), "village", "villages"),
    )];
    if let Some(greatest) = view.settlements.iter().filter(|p| !p.own).max_by(|a, b| a.people.total_cmp(&b.people)) {
        facts.push(format!("The largest is {}, of {} people", greatest.name, thousands(greatest.people)));
    }
    let organised = view.provinces.iter().filter(|p| p.capital.is_some()).count();
    let wild = view.provinces.len() - organised;
    facts.push(match (organised, wild) {
        (some, 0) => format!("{}, each with a capital", plural(some, "province", "provinces")),
        (0, wild) => format!("{}, with no government yet", plural(wild, "territory", "territories")),
        (some, wild) => format!("{} with a capital, and {wild} without", plural(some, "province", "provinces")),
    });
    facts
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_core::TownId;
    use logistically_sim::{Grain, ProvinceStanding, ProvinceView, SettlementView};

    fn town(id: u32, name: &str, at: DVec2, people: f64, rank: SettlementRank) -> SettlementView {
        SettlementView { id: TownId(id), name: name.into(), at, people, rank, reasons: Vec::new(), own: false }
    }

    fn country() -> CountryView {
        let far = 0.6 * WORLD_HALF;
        let province = |id, capital| ProvinceView {
            id,
            name: "Ashland".into(),
            standing: ProvinceStanding::Province,
            title: "Province of Ashland".into(),
            capital,
            organised: None,
            outline: [(-far, -far), (far, -far), (far, far), (-far, far)].map(DVec2::from).to_vec(),
            land_system: "",
            policies: Vec::new(),
            land: 1.0,
            people: 1.0,
        };
        CountryView {
            grain: Grain::Full,
            whole: false,
            half: WORLD_HALF,
            year: 1870,
            rivers: Vec::new(),
            lakes: Vec::new(),
            coasts: Vec::new(),
            settlements: vec![
                town(1, "Great Dunby", DVec2::splat(far), 40_000.0, SettlementRank::City),
                town(2, "Little Dunby", DVec2::splat(-far), 300.0, SettlementRank::Village),
            ],
            roads: Vec::new(),
            crossings: Vec::new(),
            provinces: vec![province(1, Some(("Great Dunby".into(), DVec2::splat(far)))), province(2, None)],
            borders: Vec::new(),
        }
    }

    #[test]
    fn capitals_and_provinces_are_named_and_the_relief_shows_through() {
        const SMALL: usize = 64;
        let portrait = paint(country(), &[10, 200, 30, 255].repeat(SMALL * SMALL), DVec2::ZERO, 300.0);
        assert_eq!(portrait.pixels.len(), portrait.side * portrait.side * 4);
        assert_eq!(portrait.pixels[..4], [10, 200, 30, 255], "nothing is painted in the corner");
        let named = |name: &str| portrait.names.iter().filter(|(_, words, _)| words == name).count();
        // The two provinces have one middle, and there is room there for one name.
        assert_eq!((named("Great Dunby"), named("Little Dunby"), named("ASHLAND")), (1, 0, 1));
        assert!(portrait.names.iter().all(|(spot, ..)| spot.min.cmpge(Vec2::ZERO).all() && spot.max.cmple(Vec2::splat(300.0)).all()));
    }

    #[test]
    fn there_is_as_much_to_say_as_room_is_kept_for() {
        let facts = facts(&country());
        assert_eq!(facts.len(), FACTS);
        assert_eq!(facts[0], "1 city, 0 market towns and 1 village");
        assert_eq!(facts[1], "The largest is Great Dunby, of 40,000 people");
        assert_eq!(facts[2], "1 province with a capital, and 1 without");
    }
}
