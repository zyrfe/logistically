//! Roads over a country with provinces and holdings of its own.
use logistically_core::TownId;
use logistically_region::holdings::{self, Holdings};
use logistically_region::{Place, RoadRules, Roads, Survey, Tenure};

#[path = "provinces_country/mod.rs"]
mod country;

#[test]
fn settled_sections_have_their_roads_on_the_section_lines() {
    let country = country::small();
    let held = Holdings::found(
        3,
        &country.land,
        &country.water,
        &country.courses,
        &country.viability,
        &country.towns,
        country.provinces(&country::small_rules()),
        &holdings::Rules::default(),
    );
    let places: Vec<Place> =
        (0..).zip(&country.towns).map(|(i, t)| Place { id: TownId(i), at: t.at, people: t.people }).collect();
    let lay = |old_rounds| {
        let rules = RoadRules { old_rounds, ..RoadRules::default() };
        Roads::lay(&places, &country.land, &country.water, &held, country.land.half, &rules)
    };
    // Metres of road over well settled sections, and how many of them lie on a line.
    let on_lines = |roads: &Roads| {
        let (mut all, mut on) = (0.0, 0.0);
        for w in roads.stretches().iter().flat_map(|s| s.line.windows(2)) {
            assert!(!held.bars(w[0], w[1]), "a road through a closed holding at {}", w[0]);
            let middle = (w[0] + w[1]) / 2.0;
            let Survey::Sections(lines) = held.survey(middle) else { continue };
            if held.taken(middle) < 0.7 {
                continue;
            }
            let turn = glam::DVec2::from_angle(-lines.bearing);
            let (a, b) = (turn.rotate(w[0] - lines.origin), turn.rotate(w[1] - lines.origin));
            let near = |v: f64, between: f64| (v / between - (v / between).round()).abs() * between < 1.0;
            let along = (near(a.y, lines.between) && near(b.y, lines.between) && (a.y - b.y).abs() < 1.0)
                || (near(a.x, lines.between_cross) && near(b.x, lines.between_cross) && (a.x - b.x).abs() < 1.0);
            all += w[0].distance(w[1]);
            on += if along { w[0].distance(w[1]) } else { 0.0 };
        }
        println!("{on:.0} m of {all:.0} m on the lines");
        (all, on / all)
    };
    let (all, on) = on_lines(&lay(0));
    assert!(all > 20_000.0 && on > 0.8, "{on} of {all} m");
    // Laid as they are by default, the trails of the chief towns cut across.
    assert!(on_lines(&lay(1)).1 < on);
}
