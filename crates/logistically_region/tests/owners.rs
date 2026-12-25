//! Who owns the lots, on a made-up country with real rivers and towns.
use glam::DVec2;
use logistically_core::PartyId;
use logistically_region::holdings::{Deed, Holder, Holding, Holdings, LotKind, When};
use logistically_region::owners::{Disposition, How, Owner, Right, Rules, Title};
use logistically_region::provinces::{Inheritance, Policies};
use logistically_region::holdings;
use std::sync::OnceLock;

#[path = "provinces_country/mod.rs"]
mod country;
use country::{small, small_rules};

/// The small country in 1900, with the same custom of inheritance everywhere.
fn land(custom: Inheritance) -> &'static Holdings {
    static LANDS: OnceLock<[Holdings; 3]> = OnceLock::new();
    let lands = LANDS.get_or_init(|| {
        let c = small();
        [Inheritance::Divided, Inheritance::EqualShares, Inheritance::Eldest].map(|custom| {
            let mut provinces = c.provinces(&small_rules());
            for p in provinces.all().to_vec() {
                provinces.set_policies(p.id, Policies { inheritance: custom, ..p.policies });
            }
            let mut land = Holdings::found(1, &c.land, &c.water, &c.courses, &c.viability, &c.towns, provinces, &holdings::Rules::default());
            land.advance(1900);
            land
        })
    });
    &lands[custom as usize]
}

/// Settled lots round the larger towns, long ones among them.
fn lots(land: &Holdings) -> Vec<Holding> {
    let mut out: Vec<Holding> = small().towns.iter().take(12).flat_map(|t| land.within(t.at - 4_000.0, t.at + 4_000.0)).filter(|h| h.holder == Holder::Settler).collect();
    out.sort_by_key(|h| h.id);
    out.dedup_by_key(|h| h.id);
    assert!(out.len() > 300, "{}", out.len());
    out
}

const LATE: When = When { year: 1899, day: 200 };

fn titles(land: &Holdings) -> Vec<(Holding, Vec<Title>)> {
    let rules = Rules::default();
    lots(land).into_iter().map(|h| { let t = land.title(&h, LATE, &rules); (h, t) }).collect()
}

#[test]
fn the_owner_on_a_day_is_the_same_however_and_whenever_it_is_asked() {
    let rules = Rules::default();
    let land = land(Inheritance::Divided);
    let day = When { year: 1883, day: 123 };
    for lot in lots(land).iter().step_by(5) {
        let then = land.title(lot, day, &rules);
        assert_eq!(then, land.title(lot, day, &rules));
        assert_eq!(then, land.title(&land.lot(lot.id).unwrap(), day, &rules));
        // Asked from a later day, everything up to this one is as it was.
        let later = land.title(lot, LATE, &rules);
        let up_to: Vec<_> = later[0].steps.iter().filter(|s| s.on <= day).cloned().collect();
        assert_eq!(then[0].steps, up_to);
    }
    // And a country only carried as far as 1884 says the same of it.
    let c = small();
    let mut early = Holdings::found(1, &c.land, &c.water, &c.courses, &c.viability, &c.towns, land.provinces().clone(), &holdings::Rules::default());
    early.advance(1884);
    for lot in lots(land).iter().filter(|l| l.taken.unwrap() < 1883).step_by(9) {
        assert_eq!(early.title(&early.lot(lot.id).unwrap(), day, &rules), land.title(lot, day, &rules));
    }
}

#[test]
fn a_chain_of_title_begins_with_a_grant_and_goes_forward() {
    let land = land(Inheritance::EqualShares);
    for (lot, titles) in titles(land) {
        for title in titles {
            if title.steps.is_empty() {
                // Taken up later in the year.
                assert_eq!((title.owner(), lot.taken), (Owner::Crown, Some(1899)));
                continue;
            }
            assert_eq!(title.steps[0].how, How::Granted);
            assert!(title.steps.windows(2).all(|p| p[0].on <= p[1].on), "{:?}", title.steps);
            let settled = title.steps.iter().find(|s| matches!(s.to, Owner::Person(_))).expect("somebody took it up");
            assert_eq!(Some(settled.on.year), lot.taken);
            for step in &title.steps {
                if let Owner::Person(p) = &step.to {
                    assert!((14..100).contains(&p.age(step.on)), "{step:?}");
                }
            }
        }
    }
}

#[test]
fn at_a_death_the_land_goes_as_the_custom_says() {
    let whose = |step: &logistically_region::owners::Step| match &step.to {
        Owner::Person(p) => p.name.split_once(' ').unwrap().1.to_string(),
        Owner::Estate { of, .. } => of.name.split_once(' ').unwrap().1.to_string(),
        other => panic!("{other:?}"),
    };
    let mut inherited = [0; 3];
    for (k, custom) in [Inheritance::Divided, Inheritance::EqualShares, Inheritance::Eldest].into_iter().enumerate() {
        let (mut divided, mut sold) = (0, 0);
        for (lot, titles) in titles(land(custom)) {
            if titles.len() > 1 {
                divided += 1;
                assert_eq!(custom, Inheritance::Divided);
                assert!(matches!(lot.kind, LotKind::LongLot { .. }));
                assert_eq!((titles[0].part.0, titles[titles.len() - 1].part.1), (0.0, 1.0));
                assert!(titles.windows(2).all(|p| p[0].part.1 == p[1].part.0 && p[0].id != p[1].id));
            }
            for title in &titles {
                for pair in title.steps.windows(2) {
                    match pair[1].how {
                        How::Inherited | How::Divided if pair[0].how == How::Died => {
                            assert_eq!(whose(&pair[0]), whose(&pair[1]));
                            let Owner::Estate { until, .. } = &pair[0].to else { panic!() };
                            assert_eq!(*until, pair[1].on);
                            inherited[k] += 1;
                        }
                        How::Bought if pair[0].how == How::Died => {
                            let Owner::Estate { of, .. } = &pair[0].to else { panic!() };
                            sold += usize::from(of.heirs > 0);
                        }
                        _ => {}
                    }
                }
            }
        }
        match custom {
            Inheritance::Divided => assert!(divided > 5, "{divided}"),
            Inheritance::EqualShares => assert!(sold > 5, "{sold}"),
            Inheritance::Eldest => assert_eq!(sold, 0),
        }
    }
    assert!(inherited.iter().all(|n| *n > 20), "{inherited:?}");
}

#[test]
fn a_divided_lot_is_shown_in_strips_that_make_it_up() {
    let land = land(Inheritance::Divided);
    let rules = Rules::default();
    let (lot, _) = titles(land).into_iter().find(|(h, t)| t.len() > 1 && h.outline.len() >= 4 && h.area() > 200_000.0).unwrap();
    let middle = lot.middle();
    let strips: Vec<_> = land.owned_within(middle - 1.0, middle + 1.0, LATE, &rules).into_iter().filter(|(h, _)| h.id.undivided() == lot.id).collect();
    assert!(strips.len() > 1);
    let sum: f64 = strips.iter().map(|(h, _)| h.area()).sum();
    assert!((sum / lot.area() - 1.0).abs() < 1e-6);
    assert!(land.owner_at(middle, LATE, &rules).is_some());
}

#[test]
fn bad_years_bring_foreclosures() {
    let (mut bad, mut good) = (0, 0);
    for (_, titles) in titles(land(Inheritance::EqualShares)) {
        for step in titles.iter().flat_map(|t| &t.steps).filter(|s| s.how == How::Foreclosed) {
            assert!(matches!(step.to, Owner::Bank(_)));
            match step.on.year {
                1873..=1878 => bad += 1,
                1879..=1884 => good += 1,
                _ => {}
            }
        }
    }
    assert!(bad >= 8 && bad > 2 * good, "{bad} in six bad years and {good} in the six after");
}

#[test]
fn a_neighbour_who_buys_the_next_lot_owns_both() {
    let land = land(Inheritance::EqualShares);
    let rules = Rules::default();
    let mut seen = 0;
    for (lot, titles) in titles(land) {
        let Some(k) = titles[0].steps.iter().position(|s| s.how == How::Joined) else { continue };
        let on = titles[0].steps[k].on;
        let buyer = &titles[0].steps[k].to;
        let round = land.owned_within(lot.middle() - 2_500.0, lot.middle() + 2_500.0, on, &rules);
        assert!(round.iter().any(|(h, t)| h.id != lot.id && t.owner() == *buyer), "nobody next to {:?} is {buyer:?}", lot.kind);
        seen += 1;
    }
    assert!(seen > 0);
}

#[test]
fn what_the_railway_has_bought_has_no_further_history() {
    let rules = Rules::default();
    let mut land = land(Inheritance::Divided).clone();
    let railway = PartyId(3);
    let on = When { year: 1880, day: 60 };
    let lot = lots(&land).into_iter().find(|l| l.taken.unwrap() < 1850).unwrap();
    let before = land.title(&lot, When { year: 1880, day: 59 }, &rules);
    land.convey(Deed { lots: vec![lot.id], to: Holder::Party(railway), on });
    let now = land.lot(lot.id).unwrap();
    assert_eq!(now.holder, Holder::Party(railway));
    let after = land.title(&now, LATE, &rules);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].owner(), Owner::Party(railway));
    assert_eq!(after[0].steps.last().unwrap().on, on);
    assert_eq!(after[0].steps[..after[0].steps.len() - 1], before[0].steps[..]);
    assert_eq!(land.title(&now, When { year: 1880, day: 59 }, &rules), before);
    // Sold on to a settler, it has a history again.
    let sold = When { year: 1885, day: 10 };
    land.convey(Deed { lots: vec![lot.id], to: Holder::Settler, on: sold });
    let again = land.title(&land.lot(lot.id).unwrap(), sold, &rules);
    assert!(matches!(again[0].owner(), Owner::Person(_)));
}

fn line() -> [DVec2; 3] {
    let at = small().towns[0].at;
    [at + DVec2::new(-9_000.0, -4_000.0), at + DVec2::new(500.0, 1_500.0), at + DVec2::new(11_000.0, 2_000.0)]
}

#[test]
fn a_line_across_settled_country_lists_its_owners() {
    let land = land(Inheritance::Divided);
    let line = line();
    let length: f64 = line.windows(2).map(|p| p[0].distance(p[1])).sum();
    let claims = land.claims(&line, 30.0, LATE, &Rules::default());
    assert!((claims.length() / length - 1.0).abs() < 1e-3, "{} of {length}", claims.length());
    assert!(claims.claims.len() > 15);
    assert!(claims.claims.windows(2).all(|p| p[0].first <= p[1].first));
    let mut cut_in_two = 0;
    for c in &claims.claims {
        assert!(c.strip_worth <= c.worth);
        match c.disposition {
            Disposition::Closed | Disposition::Known => assert!(c.offers.is_empty()),
            Disposition::Holdout => assert!(c.offers.iter().all(|o| o.multiple > 0.7)),
            _ => assert!(!c.offers.is_empty()),
        }
        let of = |right| c.offers.iter().find(|o| o.right == right);
        if let (Some(way), Some(sale)) = (of(Right::Way), of(Right::Sale)) {
            assert!(way.figure <= sale.figure);
        }
        if let Owner::Estate { until, .. } = &c.owner {
            assert!(c.offers[0].days >= f64::from(until.year - LATE.year) * 300.0);
        }
        cut_in_two += usize::from(c.left.len() == 2 && c.owner != Owner::Crown);
        if c.left.len() == 2 && c.owner != Owner::Crown {
            assert!(c.severance.0 > 0);
        }
    }
    assert!(cut_in_two > 5);
}

#[test]
fn public_land_is_the_crowns_at_the_provinces_price() {
    let c = small();
    let land = Holdings::found(1, &c.land, &c.water, &c.courses, &c.viability, &c.towns, c.provinces(&small_rules()), &holdings::Rules::default());
    let line = line();
    let claims = land.claims(&line, 100.0, When { year: 1870, day: 1 }, &Rules::default());
    let public: Vec<_> = claims.claims.iter().filter(|c| c.holding.public()).collect();
    assert!(!public.is_empty());
    for claim in public {
        assert_eq!(claim.owner, Owner::Crown);
        let price = land.provinces().get(claim.holding.province).unwrap().policies.land_price;
        let sale = claim.offers.iter().find(|o| o.right == Right::Sale).unwrap();
        assert!((sale.figure.as_dollars() - price.as_dollars() * claim.area * 1e-4).abs() < 0.02);
        assert_eq!(claim.severance.0, 0);
        assert!(claim.compelled.is_none());
    }
}
