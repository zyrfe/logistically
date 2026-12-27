//! Towns that were there before anybody looked: the lots surveyed and the houses, shops
//! and public buildings put up over the years that led to the people now living in them.
//!
//! A town founded in play begins as bare lots and builds as settlers come. One that is
//! already some years old when the game first takes notice of it is stood up at once.
use crate::events::TownError;
use crate::geom::P2;
use crate::plot::{Building, BuildingKind, PlotId, Zone};
use crate::town::TownKind;
use crate::tuning as t;
use crate::world::Towns;
use logistically_core::{GameTime, Ground, TownId};

/// Whether a lot is one of those passed over while the ones about it were built on.
fn passed_over(id: PlotId) -> bool {
    id.0.wrapping_mul(2_654_435_761).rotate_left(11).is_multiple_of(t::STANDING_GAP_ONE_IN)
}

impl Towns {
    /// Builds an open town as its people would have by `now` since it was `founded`: rings
    /// platted until there are lots for all and some to spare, a home for every household,
    /// the shops they support, and the church, school and hall of a town that size. Nothing
    /// is put on a lot whose middle is not `free`. It is history, not news: no events and no
    /// money. Returns the households no lot could be found for, in a town grown to the
    /// largest that is ever platted.
    pub fn stand_up(
        &mut self,
        town: TownId,
        founded: GameTime,
        now: GameTime,
        ground: &dyn Ground,
        free: &dyn Fn(P2) -> bool,
    ) -> Result<f64, TownError> {
        let tw = self.town(town).ok_or(TownError::UnknownTown(town))?;
        if !matches!(tw.kind, TownKind::Open) || tw.abandoned {
            return Err(TownError::BadInput("only an open town that is lived in can be stood up"));
        }
        let (households, goods) = (tw.households, tw.goods);
        let news = self.events.len();
        let shops_wanted = (households / t::HOUSEHOLDS_PER_SHOP * goods).floor() as usize;
        // Lots of a zone with nothing on them, the most valuable first.
        let vacant = |towns: &Towns, zone: Zone| {
            let mut lots: Vec<_> = towns
                .plots_of(town)
                .filter(|p| p.zone == zone && p.building.is_none() && free(p.footprint.centre))
                .map(|p| (std::cmp::Reverse(p.assessed), p.id))
                .collect();
            lots.sort();
            lots.into_iter().map(|(_, id)| id).collect::<Vec<PlotId>>()
        };
        let (shops, homes) = loop {
            let mut shops = vacant(self, Zone::Commercial);
            shops.truncate(shops_wanted);
            let mut lots = vacant(self, Zone::Residential);
            let houses = (households - shops.len() as f64).ceil().max(0.0) as usize;
            let spare = (t::ADDITION_MIN_VACANT_SHARE * lots.len() as f64).max(t::ADDITION_MIN_VACANT_LOTS as f64);
            let gaps = lots.iter().filter(|l| passed_over(**l)).count();
            let enough = lots.len() as f64 >= houses as f64 + spare.max(gaps as f64);
            let rings = self.town(town).map_or(0, |tw| tw.rings);
            if !enough {
                self.plat_addition(town, ground)?;
                if self.town(town).is_some_and(|tw| tw.rings > rings) {
                    continue;
                }
            }
            // Those passed over come last, and are built on only if there is nothing else.
            lots.sort_by_key(|l| passed_over(*l));
            lots.truncate(houses);
            break (shops, lots);
        };
        let housed = (shops.len() + homes.len()) as f64;
        let civic: Vec<(PlotId, BuildingKind)> = vacant(self, Zone::Civic)
            .into_iter()
            .zip([BuildingKind::Church, BuildingKind::School, BuildingKind::Hall])
            .zip(t::CIVIC_THRESHOLDS)
            .filter(|(_, from)| households >= *from)
            .map(|(built, _)| built)
            .collect();
        // The best lots were built on first.
        for (kind, lots) in [(BuildingKind::Shop, &shops), (BuildingKind::House, &homes)] {
            for (n, lot) in lots.iter().enumerate() {
                self.stood(*lot, kind, founded, now, (n as f64 + 0.5) / lots.len() as f64);
            }
        }
        for (n, (lot, kind)) in civic.iter().enumerate() {
            self.stood(*lot, *kind, founded, now, (n as f64 + 1.0) / 4.0);
        }
        self.town_mut(town)?.founded = founded;
        self.update_market(town);
        self.events.truncate(news);
        Ok((households - housed).max(0.0))
    }

    /// Puts up a building that has stood since a share of the way from `founded` to `now`.
    fn stood(&mut self, lot: PlotId, kind: BuildingKind, founded: GameTime, now: GameTime, share: f64) {
        let Ok(p) = self.plot_mut(lot) else { return };
        let built = GameTime(founded.0 + ((now.0 - founded.0) as f64 * share) as i64);
        let (id, town) = (p.town, p.owner);
        p.building = Some(Building { kind, built, occupied: true, months_empty: 0 });
        let residents = self.town(id).map_or(town, |tw| tw.residents);
        if let Ok(p) = self.plot_mut(lot) {
            p.owner = residents;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migration::Origin;
    use crate::plat::PlatPlan;
    use crate::plot::Tenure;
    use crate::world::TownSite;
    use crate::{Inputs, Zone};
    use logistically_core::{PartyId, Span};

    fn flat(_: f64, _: f64) -> f32 {
        50.0
    }

    fn town_of(people: u32) -> (Towns, TownId) {
        let mut towns = Towns::new(1, GameTime(0));
        let site = TownSite {
            name: "Junction".into(),
            station: P2::new(0.0, 0.0),
            track_heading: 0.0,
            plan: PlatPlan::TTown,
            townsite_company: PartyId(2),
            railway: PartyId(1),
            residents: PartyId(3),
            tenure: Tenure::PublicDomain,
        };
        let town = towns.found_town(&site, &flat, GameTime(0)).unwrap();
        towns.arrive(town, Origin::OffMap, people).unwrap();
        towns.take_events();
        (towns, town)
    }

    fn standing(towns: &Towns, town: TownId, kind: BuildingKind) -> usize {
        towns.plots_of(town).filter(|p| p.building.is_some_and(|b| b.kind == kind)).count()
    }

    #[test]
    fn a_town_that_was_there_before_has_a_home_for_everybody_and_lots_to_spare() {
        for people in [45, 1_027, 3_000] {
            let (mut towns, town) = town_of(people);
            let founded = GameTime(-20 * 365 * 86_400);
            let left = towns.stand_up(town, founded, GameTime(0), &flat, &|_| true).unwrap();
            let households = towns.town(town).unwrap().households;
            let (houses, shops) = (standing(&towns, town, BuildingKind::House), standing(&towns, town, BuildingKind::Shop));
            assert_eq!(left, 0.0);
            assert_eq!((houses + shops) as f64, households.ceil(), "{people} people");
            assert_eq!(standing(&towns, town, BuildingKind::Church), usize::from(households >= 25.0));
            assert!(towns.plots_of(town).filter(|p| p.zone == Zone::Residential && p.is_vacant()).count() >= 8);
            assert!(towns.plots_of(town).filter_map(|p| p.building).all(|b| b.built >= founded && b.built <= GameTime(0)));
            assert!(towns.take_events().is_empty(), "it is history");
            // It neither builds in a rush nor falls down when its months begin to run.
            let before = houses + shops;
            towns.advance(GameTime(0) + Span::days(90), &Inputs::default(), &flat).unwrap();
            let after = standing(&towns, town, BuildingKind::House) + standing(&towns, town, BuildingKind::Shop);
            assert!(after.abs_diff(before) <= 2 + before / 20, "{before} then {after}");
        }
    }

    #[test]
    fn nothing_is_stood_up_where_it_may_not_be_and_a_city_fills_all_there_is() {
        let (mut towns, town) = town_of(1_000);
        let west = |p: P2| p.x < 0.0;
        towns.stand_up(town, GameTime(-1), GameTime(0), &flat, &west).unwrap();
        let built = towns.plots_of(town).filter(|p| p.building.is_some_and(|b| b.kind != BuildingKind::Depot));
        assert!(built.into_iter().all(|p| p.footprint.centre.x < 0.0));

        let (mut towns, town) = town_of(60_000);
        let left = towns.stand_up(town, GameTime(-1), GameTime(0), &flat, &|_| true).unwrap();
        assert!(left > 0.0 && towns.town(town).unwrap().rings == t::MAX_RINGS);
        assert!(towns.plots_of(town).filter(|p| p.zone == Zone::Residential).all(|p| !p.is_vacant()));
    }
}
