//! What the provinces must be, on a made-up country with real rivers and towns.
use glam::DVec2;
use logistically_core::Rng;
use logistically_region::provinces::{BorderKind, LandSystem, Organised, Provinces, Rules, Standing};

#[path = "provinces_country/mod.rs"]
mod country;
use country::{small, small_rules};

fn founded() -> Provinces {
    small().provinces(&small_rules())
}

fn inside(ring: &[DVec2], at: DVec2) -> bool {
    (0..ring.len()).filter(|k| {
        let (a, b) = (ring[*k], ring[(k + 1) % ring.len()]);
        (a.y > at.y) != (b.y > at.y) && at.x < a.x + (b.x - a.x) * (at.y - a.y) / (b.y - a.y)
    }).count() % 2 == 1
}

fn from_line(line: &[DVec2], at: DVec2) -> f64 {
    line.windows(2)
        .map(|p| {
            let run = p[1] - p[0];
            let t = ((at - p[0]).dot(run) / run.length_squared().max(1e-12)).clamp(0.0, 1.0);
            (p[0] + run * t).distance(at)
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn every_place_is_in_exactly_one_piece() {
    let provinces = founded();
    assert!(provinces.all().len() >= 4, "{}", provinces.all().len());
    let mut rng = Rng::new(9);
    let half = small().land.half;
    for _ in 0..20_000 {
        let at = DVec2::new(rng.range(-half, half), rng.range(-half, half));
        let held: Vec<usize> = (0..provinces.all().len()).filter(|i| inside(provinces.outline(provinces.all()[*i].id), at)).collect();
        assert_eq!(held.len(), 1, "{at}: {held:?}");
        assert_eq!(provinces.piece_at(at), Some(held[0]));
        let governed = provinces.all()[held[0]].standing != Standing::Unorganised;
        assert_eq!(provinces.at(at).is_some(), governed);
    }
    assert_eq!(provinces.piece_at(DVec2::splat(2.0 * half)), None);
}

#[test]
fn no_province_is_in_pieces_and_their_areas_make_up_the_map() {
    let provinces = founded();
    let half = small().land.half;
    let mut sum = 0.0;
    for p in provinces.all() {
        let ring = provinces.outline(p.id);
        // One ring that never crosses itself is one piece without a hole.
        for i in 0..ring.len() {
            for j in i + 2..ring.len() {
                if (j + 1) % ring.len() == i {
                    continue;
                }
                let (a, b, c, d) = (ring[i], ring[i + 1], ring[j], ring[(j + 1) % ring.len()]);
                let side = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
                let cross = side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0;
                assert!(!cross, "{} crosses itself near {a}", p.name);
            }
        }
        sum += (0..ring.len()).map(|k| ring[k].perp_dot(ring[(k + 1) % ring.len()])).sum::<f64>().abs() / 2.0;
    }
    let map = 4.0 * half * half;
    assert!((sum / map - 1.0).abs() < 1e-9, "{}", sum / map);
}

#[test]
fn a_border_that_follows_a_river_stays_on_it() {
    let provinces = founded();
    let mut length = 0.0;
    for border in provinces.borders() {
        if let BorderKind::River(river) = border.kind {
            let course = &small().courses.rivers[river as usize].points;
            for pair in border.line.windows(2) {
                length += pair[0].distance(pair[1]);
                for at in [pair[0], pair[0].lerp(pair[1], 0.5), pair[1]] {
                    // A tributary's border ends on the river it joins.
                    let near = small().courses.rivers[river as usize].joins.map_or(f64::INFINITY, |j| from_line(&small().courses.rivers[j].points, at));
                    assert!(from_line(course, at).min(near) < 1.0, "{at} is {:.0} m from the river", from_line(course, at));
                }
            }
        }
    }
    assert!(length > 20_000.0, "only {length:.0} m of border follow a river");
}

#[test]
fn borders_lie_between_the_two_they_name() {
    let provinces = founded();
    for border in provinces.borders() {
        let [left, right] = border.between;
        assert_ne!(left, right);
        assert!(provinces.get(left).unwrap().neighbours.contains(&right));
        let (a, b) = (border.line[0], border.line[1]);
        let off = (b - a).perp().normalize() * 0.05;
        assert_eq!(provinces.piece_at(a.lerp(b, 0.5) - off), Some(left.0 as usize));
        assert_eq!(provinces.piece_at(a.lerp(b, 0.5) + off), Some(right.0 as usize));
    }
}

#[test]
fn every_government_has_a_name_a_capital_of_its_own_and_a_year() {
    let provinces = founded();
    let mut names: Vec<&str> = provinces.all().iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), provinces.all().len());
    for p in provinces.all() {
        let governed = p.standing != Standing::Unorganised;
        assert_eq!(p.capital.is_some(), governed);
        assert_eq!(p.organised.is_some(), governed);
        if let Some(capital) = p.capital {
            assert_eq!(provinces.piece_at(small().towns[capital].at), Some(p.id.0 as usize));
        }
    }
    let systems: Vec<LandSystem> = provinces.all().iter().filter(|p| p.standing == Standing::Province).map(|p| p.system).collect();
    assert!(systems.iter().any(|s| *s != systems[0]), "{systems:?}");
}

#[test]
fn the_same_seed_makes_the_same_provinces_and_another_does_not() {
    let (one, two) = (founded(), founded());
    assert_eq!(one.all(), two.all());
    assert_eq!(one.borders(), two.borders());
    let c = small();
    let other = Provinces::found(77, &c.land, &c.water, &c.courses, &c.towns, c.land.half, &small_rules());
    assert_ne!(one.all(), other.all());
}

#[test]
fn a_line_is_shared_out_among_the_provinces_it_crosses() {
    let provinces = founded();
    let half = small().land.half;
    let line = [DVec2::new(-half + 1.0, -0.3 * half), DVec2::new(0.1 * half, 0.2 * half), DVec2::new(half - 1.0, 0.25 * half)];
    let parts = provinces.along(&line);
    let sum: f64 = parts.iter().map(|p| p.1).sum();
    let length: f64 = line.windows(2).map(|p| p[0].distance(p[1])).sum();
    assert!(parts.len() >= 2);
    assert!((sum - length).abs() < 1e-3);
}

#[test]
fn country_without_a_government_can_be_given_one() {
    let rules = Rules { territory: 1.0, province: 1.0, ..small_rules() };
    let mut provinces = small().provinces(&rules);
    let wild = provinces.all().iter().find(|p| p.standing == Standing::Unorganised).expect("some country is thin of people").id;
    let middle = provinces.outline(wild)[0];
    provinces.organise(Organised { id: wild, year: 1874, capital: middle.to_array() });
    let p = provinces.get(wild).unwrap();
    assert_eq!((p.standing, p.organised), (Standing::Territory, Some(1874)));
}

/// `cargo test -p logistically_region --test provinces --release -- --ignored --nocapture`
#[test]
#[ignore = "takes a minute, and only tells the time"]
fn how_long_the_full_map_takes() {
    use logistically_region::holdings::{self, Holdings};
    use std::time::Instant;
    let c = country::Country::survey(2, 524_288.0, 1024.0);
    let begun = Instant::now();
    let provinces = c.provinces(&Rules::default());
    println!("{} provinces founded in {:.2} s", provinces.all().len(), begun.elapsed().as_secs_f64());
    let begun = Instant::now();
    let land = Holdings::found(2, &c.land, &c.water, &c.courses, &c.viability, &c.towns, provinces, &holdings::Rules::default());
    println!("the coarse field made to 1870 in {:.2} s", begun.elapsed().as_secs_f64());
    let begun = Instant::now();
    let count = land.within(DVec2::new(-320_000.0, -20_000.0), DVec2::new(-280_000.0, 20_000.0)).len();
    println!("{count} lots in 40 km square made in {:.0} ms", begun.elapsed().as_secs_f64() * 1e3);
}
