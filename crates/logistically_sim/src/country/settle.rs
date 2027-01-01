//! A game in a country. Its ground is the open land the country was founded on, its towns
//! are the country's own settlements, and the company begins at one of them.
//!
//! Only the settlements near enough to matter are simulated: those round home from the
//! first day, and others once track or a terminal is planned or built near them. The rest
//! are the country's alone, with a name, a place, people and roads. A settlement keeps its
//! number, name and people when it becomes a simulated town, and its place to within
//! [`CountryRules::town_site_reach`](crate::rules::CountryRules::town_site_reach).
//!
//! Which kind a game is can be read from its land: see [`Simulation::is_in_country`].
use super::dealings::Held;
use super::home::by_rail;
use super::possession::{Ground as Strip, points_of};
use super::{FoundingStage, Groundwork, HomeChoice, words};
use crate::map::SiteKind;
use crate::rules::{LOGGING, ProspectKind};
use crate::{Outcome, Refusal, Simulation, ventures};
use glam::DVec2;
use logistically_core::{Money, Span, TownId};
use logistically_land::{Cover, World};
use logistically_region::owners::Right;
use logistically_towns::P2;
use logistically_towns::tuning::HOUSEHOLD_SIZE;
use std::collections::BTreeSet;
use std::sync::Arc;

/// June, by which the roads are judged when it is asked what can be reached.
const SUMMER: u32 = 6;
/// Metres between the places looked at for a town's square.
const SQUARE_LOOK: f64 = 100.0;

/// Where the company began.
#[derive(Clone, PartialEq, Debug)]
pub struct HomeView {
    pub town: TownId,
    pub name: String,
    /// "Province of Ashland". None in a game with no country, or one still being founded again.
    pub province: Option<String>,
    /// The middle of the company's first track, where a camera might begin.
    pub at: DVec2,
}

impl Simulation {
    /// A new game in a country, from the first half of its founding: the rest is founded
    /// here, which takes many seconds at the full grain, so do it on another thread. `begun`
    /// is told of each stage as it begins. The company starts at [`Groundwork::home`], on the
    /// opening day of the year the country was prepared for, with the province's charter and
    /// the land its first track is on.
    pub fn in_country(groundwork: Groundwork, begun: &mut dyn FnMut(FoundingStage)) -> Outcome<Simulation> {
        if !groundwork.ground.is_open() || groundwork.record.is_some() {
            return Err(Refusal::new("That is the country of a game already begun."));
        }
        let Some(home) = groundwork.home() else {
            return Err(Refusal::new("There is nowhere in this country for a railway company to begin."));
        };
        let (seed, year) = (groundwork.seed, groundwork.begins);
        // The forest stands before the first track is cleared through it.
        let cover = Cover::new(seed).with_forest(groundwork.forest());
        let land = World::beginning_with(groundwork.cut.untouched(), cover, home.at, home.heading, year);
        let mut sim = Self::untenanted(Self::on_opening_day(land, year), u64::from(seed));
        let country = groundwork.finish(begun);
        sim.country_record = Some(country.record());
        sim.country = Some(Arc::new(country));
        sim.redraw_and_tell(&[]);
        sim.open_post_office();
        sim.settle_country(&home)?;
        sim.keep_plots_clear();
        sim.post_aid_offers();
        sim.economy.refresh_offers(&ventures::NoOtherTransport);
        sim.charter_what_stands();
        sim.hold_what_stands();
        sim.strikes.line_changed();
        sim.look_over_line();
        sim.water_newcomers();
        sim.open_ground();
        sim.sync_camps();
        Ok(sim)
    }

    /// Whether this game is played in a country, its towns the country's own. If not it is a
    /// bare game, though one may have had a country laid over it: see
    /// [`Simulation::lay_country_over`].
    pub fn is_in_country(&self) -> bool {
        self.land.terrain.is_open()
    }

    /// Whether no time can pass until the country is founded again: a loaded game played in
    /// one. Its rivers are not saved and not yet cut into its ground, so nothing that stands
    /// on the ground or is planned on it can be trusted either: [`Simulation::advance`] does
    /// nothing, and [`Simulation::plan_proposal`] and [`Simulation::start_project`] refuse.
    pub fn waits_for_country(&self) -> bool {
        self.is_in_country() && (self.country.is_none() || self.land.terrain.watercourses().is_none())
    }

    /// Where the company began.
    pub fn home(&self) -> HomeView {
        let at = self.land.home;
        HomeView {
            town: self.home_town,
            name: self.towns.town(self.home_town).map_or_else(String::new, |t| t.name.clone()),
            province: self.country().and_then(|c| c.holdings.provinces().at(at)).map(words::title),
            at,
        }
    }

    /// What a new business at a place is called after: the nearest settlement that no other of
    /// the kind is called after. None in a bare game, which makes a name up.
    pub(crate) fn country_name_for(&self, at: DVec2, suffix: &str) -> Option<String> {
        let country = self.country().filter(|_| self.is_in_country())?;
        let used = |name: &str| self.sites.iter().any(|s| s.name == format!("{name} {suffix}"));
        let free = country.places.iter().filter(|p| !used(&p.name));
        let nearest = free.min_by(|a, b| a.settlement.at.distance(at).total_cmp(&b.settlement.at.distance(at)));
        nearest.map(|p| p.name.clone())
    }

    /// Whether the country bars building at a place: in water or on its bank, or in a
    /// reserve.
    pub(crate) fn country_keeps(&self, at: DVec2) -> bool {
        self.is_in_country()
            && self.country().is_some_and(|c| {
                c.water().wet(at, self.rules.country.bank) || c.holdings.blocks().iter().any(|b| b.reserve && b.contains(at))
            })
    }

    /// Makes a simulated town of one of the country's settlements. None, with nothing
    /// changed, if there is no ground near it for a town square.
    fn take_in(&mut self, id: TownId) -> Option<TownId> {
        let place = self.country()?.places.iter().find(|p| p.id == id)?;
        let (name, middle, people) = (place.name.clone(), place.settlement.at, place.settlement.people);
        let n = (self.rules.country.town_site_reach / SQUARE_LOOK) as i32;
        let mut near: Vec<DVec2> = (-n..=n)
            .flat_map(|z| (-n..=n).map(move |x| DVec2::new(f64::from(x), f64::from(z)) * SQUARE_LOOK))
            .filter(|off| off.length() <= self.rules.country.town_site_reach)
            .collect();
        near.sort_by(|a, b| a.length().total_cmp(&b.length()));
        let at = near.into_iter().map(|off| middle + off).find(|p| self.buildable(*p))?;
        let town = self.take_in_at(id, &name, at, (self.land.home - at).to_angle(), people)?;
        self.stand_up_town(town);
        Some(town)
    }

    /// Puts up the houses, shops and public buildings of a town that was there before the
    /// company was, clear of track, planned or built, and of whatever else stands.
    fn stand_up_town(&mut self, town: TownId) {
        let r = &self.rules.country;
        let (off, now) = (r.lot_from_track, self.now());
        let founded = now + Span::days(-(r.town_age_years * 365.25) as i64);
        let Some(middle) = self.towns.town(town).map(|t| DVec2::new(t.centre().x, t.centre().z)) else { return };
        let track: Vec<DVec2> = self
            .land
            .track
            .edges()
            .filter(|(_, e)| e.segment.point(e.segment.length / 2.0).distance(middle) <= self.rules.country.simulated_from_track)
            .flat_map(|(_, e)| points_of(&e.segment, off / 3.0))
            .collect();
        let sites = &self.sites;
        let free = |p: P2| {
            let p = DVec2::new(p.x, p.z);
            track.iter().all(|t| t.distance(p) > off)
                && sites.iter().filter(|s| !matches!(s.kind, SiteKind::Market(_))).all(|s| s.at.distance(p) > s.half.length() + off / 2.0)
        };
        // A town with more people than lots can be found for keeps them, crowded.
        let _ = self.towns.stand_up(town, founded, now, &self.land.terrain, &free);
    }

    /// Whether a works might stand somewhere without a town's lots under it.
    fn clear_of_lots(&self, at: DVec2) -> bool {
        let (along, across) = self.rules.works_size;
        let off = DVec2::new(along, across).length() / 2.0 + self.rules.country.works_from_lots;
        self.towns.towns().flat_map(|t| self.towns.plots_of(t.id)).all(|p| {
            let c = p.footprint.centre;
            DVec2::new(c.x, c.z).distance(at) > off
        })
    }

    fn take_in_at(&mut self, id: TownId, name: &str, at: DVec2, heading: f64, people: f64) -> Option<TownId> {
        let before = (self.next_party, self.rng.clone());
        let town = self.found_town_as(Some(id), name, at, heading, people / HOUSEHOLD_SIZE);
        if town.is_none() {
            (self.next_party, self.rng) = before;
        }
        town
    }

    /// Settlements that are not simulated and lie where `near` says, the largest first.
    fn untaken(&self, near: impl Fn(DVec2) -> bool) -> Vec<TownId> {
        let places = self.country().map_or(&[][..], |c| &c.places);
        places.iter().filter(|p| near(p.settlement.at) && self.towns.town(p.id).is_none()).map(|p| p.id).collect()
    }

    /// Makes simulated towns of the settlements that track, planned or built, or a terminal
    /// has come near to.
    pub(crate) fn take_in_settlements(&mut self) {
        if !self.is_in_country() {
            return;
        }
        let reach = self.rules.country.simulated_from_track;
        // Track comes in pieces far shorter than the reach, so their middles will do.
        let track = self.land.track.edges().map(|(_, e)| e.segment.point(e.segment.length / 2.0));
        let points: Vec<DVec2> = track.chain(self.stations.iter().map(|s| s.at)).collect();
        let mut came = false;
        for id in self.untaken(|at| points.iter().any(|p| p.distance(at) <= reach)) {
            if let Some(town) = self.take_in(id) {
                let _ = self.towns.set_on_line(town, false);
                came = true;
            }
        }
        if came {
            // They were there all along: it is not news.
            self.towns.take_events();
            self.post_aid_offers();
            self.open_ground();
            self.sync_camps();
        }
    }

    /// Lays out the home town round the starting track, the towns about it, and the
    /// prospects: the country's cousin of `lay_out_map`.
    fn settle_country(&mut self, home: &HomeChoice) -> Outcome<()> {
        let at = self.land.home;
        let side = DVec2::from_angle(home.heading).perp();
        let town = self
            .take_in_at(home.town, &home.name, at, home.heading, home.people)
            .ok_or_else(|| Refusal::new(format!("No town could be laid out at {}.", home.name)))?;
        self.home_town = town;
        self.depot =
            self.add_site(format!("{} depot", home.name), at + side * 40.0, DVec2::new(30.0, 15.0), home.heading, SiteKind::Depot);
        self.stand_up_town(town);
        let _ = self.towns.set_on_line(town, true);
        let reach = self.rules.country.simulated_from_home;
        for id in self.untaken(|p| p.distance(at) <= reach) {
            if let Some(town) = self.take_in(id) {
                let _ = self.towns.set_on_line(town, false);
            }
        }
        self.open_settled_land();
        self.find_prospects(home);
        self.towns.take_events();
        let _ = self.economy.take_events();
        Ok(())
    }

    /// Puts businesses that want transport round home by the rules of a bare game, but on
    /// ground that can be reached from home, by towns that are there already, and with
    /// logging camps only where there is timber.
    fn find_prospects(&mut self, home: &HomeChoice) {
        let at = self.land.home;
        let r = self.rules.country.clone();
        let country = self.country.clone().expect("the country is founded");
        let land = by_rail(&self.land.terrain, at, &r);
        // A place is reached by the road to the town nearest it, but a road may have a ferry
        // where a railway would want a bridge.
        let by_road: BTreeSet<TownId> =
            country.roads.reach(home.town, SUMMER, f64::MAX).into_iter().map(|(id, _)| id).chain([home.town]).collect();
        let reached = |p: DVec2| {
            let nearest = country.places.iter().min_by(|a, b| a.settlement.at.distance(p).total_cmp(&b.settlement.at.distance(p)));
            land.has(p) && nearest.is_some_and(|n| by_road.contains(&n.id))
        };
        let home_market = self.market_of(self.home_town);
        let mut others: Vec<(f64, TownId, DVec2, f64)> = self
            .towns
            .towns()
            .filter(|t| t.id != self.home_town && by_road.contains(&t.id))
            .map(|t| {
                let c = DVec2::new(t.centre().x, t.centre().z);
                (c.distance(at), t.id, c, t.population())
            })
            .collect();
        others.sort_by(|a, b| a.0.total_cmp(&b.0));

        // A camp beside the nearest town that could work it and has the timber, or if there is
        // none out of home, where the company would have to house its men: a short way if it
        // can be. The timber is asked about last, for it takes the longest.
        let (near, far) = r.camp_town_distance;
        let camp_towns: Vec<_> = others.iter().filter(|o| (near..=far).contains(&o.0) && o.3 >= r.camp_town_people).copied().collect();
        let wooded = |s: &Self, p: DVec2| reached(p) && s.clear_of_lots(p) && s.timber_for_a_camp(p);
        let mut camp = None;
        for town in &camp_towns {
            camp = self.ground_around(town.2, self.rules.village_distance, wooded).map(|p| (p, Some(*town)));
            if camp.is_some() {
                break;
            }
        }
        for range in [self.rules.first_prospect_distance, self.rules.scattered_distance] {
            camp = camp.or_else(|| self.ground_around(at, range, wooded).map(|p| (p, None)));
        }
        let first = camp.map(|(p, _)| self.add_prospect(self.rules.first_prospect, p, (at - p).to_angle(), home_market, None));
        let mut camp_town = camp.and_then(|(_, town)| town);
        // In open country there is stone instead, and no work at home for a sawmill.
        if first.is_none() {
            camp_town = camp_towns.first().copied();
            let (from, range) = camp_town.map_or((at, self.rules.first_prospect_distance), |t| (t.2, self.rules.village_distance));
            if let Some(p) = self.ground_around(from, range, |s, p| reached(p) && s.clear_of_lots(p)) {
                self.add_prospect(self.rules.remote_prospect, p, (at - p).to_angle(), home_market, None);
            }
        }

        // A works at home for what the camp ships, selling in the next town.
        let second = others.iter().find(|o| camp_town.is_none_or(|c| c.1 != o.1)).or(camp_town.as_ref()).map(|o| o.1);
        let ground = self.ground_around(at, self.rules.home_prospect_distance, |s, p| reached(p) && s.clear_of_lots(p));
        if let (Some(p), Some(second), Some(first)) = (ground, second, first) {
            let source = self.ventures[first].site;
            let market = self.market_of(second);
            self.add_prospect(self.rules.home_prospect, p, home.heading, market, Some(source));
        }

        // A deposit far from any town, which needs a company town.
        let towns = self.town_centres();
        let remote = self.rules.remote_distance;
        let ground = self.ground_around(at, self.rules.remote_from_home, |s, p| s.clear_of_lots(p) && towns.iter().all(|t| t.distance(p) >= remote) && reached(p));
        if let Some(p) = ground {
            self.add_prospect(self.rules.remote_prospect, p, (at - p).to_angle(), home_market, None);
        }

        let kinds: &'static [ProspectKind] = self.rules.scattered_kinds;
        for kind in kinds.iter().cycle().take(self.rules.scattered_prospects) {
            let sites: Vec<DVec2> = self.sites.iter().map(|s| s.at).collect();
            let range = self.rules.scattered_distance;
            let felled = kind.works == LOGGING.works;
            let ok = |s: &Self, p: DVec2| {
                s.clear_of_lots(p) && sites.iter().all(|s| s.distance(p) > 2_000.0) && reached(p) && (!felled || s.timber_for_a_camp(p))
            };
            let Some(p) = self.ground_around(at, range, ok) else {
                continue;
            };
            let market = self.nearest_market(p).unwrap_or(home_market);
            self.add_prospect(*kind, p, (self.site_at(market) - p).to_angle(), market, None);
        }
    }

    /// Enters the land under track that is there already as the company's.
    fn hold_what_stands(&mut self) {
        let (now, today) = (self.now(), self.today());
        let leg = self.rules.country.leg;
        let lines: Vec<Vec<DVec2>> =
            self.land.track.edges().filter(|(_, e)| e.is_open()).map(|(_, e)| points_of(&e.segment, leg)).collect();
        for points in lines {
            let Some(country) = self.country.clone() else { return };
            for under in country.under(&points, today) {
                let claim = &under.claim;
                self.dealings.rights.push(Held {
                    lot: claim.holding.id,
                    holding: words::lot(&claim.holding),
                    from: "Bought when the company was formed".into(),
                    right: Right::Sale,
                    paid: Money::ZERO,
                    since: now,
                    rent: None,
                    ground: Strip::of(&points, &under.legs),
                });
            }
        }
        self.dealings.stale = true;
    }
}
