//! What the railway's service comes to at each place and between towns, kept so that a card
//! or a report redrawn several times a second does not work it out afresh each time.
use crate::sim::Sim;
use bevy::{platform::collections::HashMap, prelude::*};
use logistically_core::SiteId;
use logistically_sim::{PairServiceView, PlaceServiceView};
use std::sync::Mutex;

/// Seconds of game time after which it is worked out again.
const GOOD_FOR: i64 = 3600;

#[derive(Default)]
struct Known {
    /// The world and the hour it is known for.
    of: Option<(u32, i64)>,
    places: HashMap<SiteId, Option<PlaceServiceView>>,
    pairs: Option<Vec<PairServiceView>>,
}

#[derive(Resource, Default)]
pub struct Served(Mutex<Known>);

impl Served {
    fn with<T>(&self, sim: &Sim, ask: impl FnOnce(&mut Known) -> T) -> T {
        let mut known = self.0.lock().unwrap_or_else(|broken| broken.into_inner());
        let of = Some((sim.generation(), sim.now().0.div_euclid(GOOD_FOR)));
        if known.of != of {
            *known = Known { of, ..default() };
        }
        ask(&mut known)
    }

    pub fn place(&self, sim: &Sim, site: SiteId) -> Option<PlaceServiceView> {
        self.with(sim, |known| known.places.entry(site).or_insert_with(|| sim.place_service(site)).clone())
    }

    /// Every pair of towns passenger trains link, each way.
    pub fn pairs(&self, sim: &Sim) -> Vec<PairServiceView> {
        self.with(sim, |known| known.pairs.get_or_insert_with(|| sim.pair_services()).clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Speed;
    use logistically_sim::Simulation;

    #[test]
    fn what_is_known_lasts_an_hour() {
        let mut sim = Sim::new(Simulation::new(7, 1870), Speed::Paused);
        let served = Served::default();
        let site = sim.sites()[0].id;
        assert_eq!(served.place(&sim, site), sim.place_service(site));
        assert_eq!(served.with(&sim, |known| known.places.len()), 1);
        sim.advance(7200.0);
        assert_eq!(served.with(&sim, |known| known.places.len()), 0);
    }
}
