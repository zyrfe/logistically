//! [`Towns`]: every town and plot in the game, founding and platting, queries, and the
//! migration hooks the game calls when it carries people.
use crate::events::{TownError, TownEvent};
use crate::geom::{P2, SiteFrame};
use crate::labour::Staffing;
use crate::migration::{MigrationDemand, MigrationMode, Origin};
use crate::plat::{self, LotSpec, PlatOutcome, PlatPlan};
use crate::plot::{Building, BuildingKind, Frontage, Plot, PlotId, Tenure, Zone};
use crate::town::{LabourStats, SalePolicy, Town, TownKind};
use crate::tuning as t;
use crate::value::{self, Market, Nuisance, Valuation};
use serde::{Deserialize, Serialize};
use logistically_core::{GameTime, Ground, Money, PartyId, Rng, TownId};

/// A request to survey a townsite at a station.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TownSite {
    pub name: String,
    pub station: P2,
    /// Direction of the track through the station, radians from east toward south.
    pub track_heading: f64,
    pub plan: PlatPlan,
    /// Who surveys and sells the lots (often the railway's own land company).
    pub townsite_company: PartyId,
    /// Who keeps the right-of-way and station grounds.
    pub railway: PartyId,
    /// The party standing for the town's residents as buyers and builders.
    pub residents: PartyId,
    pub tenure: Tenure,
}

/// The towns subsystem.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Towns {
    pub(crate) towns: Vec<Town>,
    /// Indexed by [`PlotId`]; `None` once a plot is given up (a camp moving on).
    pub(crate) plots: Vec<Option<Plot>>,
    pub(crate) events: Vec<TownEvent>,
    pub(crate) rng: Rng,
    pub migration_mode: MigrationMode,
    /// Time of the last completed monthly step.
    pub(crate) clock: GameTime,
    pub(crate) staffing: Vec<Staffing>,
    pub(crate) demand: Vec<MigrationDemand>,
    /// Lots their owners (a railway holding granted or bought lots) have put on the
    /// price list: settlers buy them as they would the townsite company's.
    #[serde(default)]
    pub(crate) listed: std::collections::BTreeSet<PlotId>,
}

impl Towns {
    /// An empty map. `start` is the time from which months are counted.
    pub fn new(seed: u64, start: GameTime) -> Self {
        Towns {
            towns: Vec::new(),
            plots: Vec::new(),
            events: Vec::new(),
            rng: Rng::new(seed),
            migration_mode: MigrationMode::default(),
            clock: start,
            staffing: Vec::new(),
            demand: Vec::new(),
            listed: std::collections::BTreeSet::new(),
        }
    }

    // ----------------------------------------------------------------- queries

    pub fn town(&self, id: TownId) -> Option<&Town> {
        self.place_of(id).map(|i| &self.towns[i])
    }

    /// Where a town is in the list. One founded here is where its number says; one that came
    /// with a number of its own ([`Towns::found_town_as`]) must be looked for.
    fn place_of(&self, id: TownId) -> Option<usize> {
        let i = id.index();
        if self.towns.get(i).is_some_and(|t| t.id == id) {
            return Some(i);
        }
        self.towns.iter().position(|t| t.id == id)
    }

    pub fn towns(&self) -> impl Iterator<Item = &Town> {
        self.towns.iter()
    }

    pub fn plot(&self, id: PlotId) -> Option<&Plot> {
        self.plots.get(id.index()).and_then(Option::as_ref)
    }

    /// Every plot of a town; empty for an unknown town.
    pub fn plots_of(&self, town: TownId) -> impl Iterator<Item = &Plot> {
        self.town(town)
            .map(|t| t.plots.as_slice())
            .unwrap_or(&[])
            .iter()
            .filter_map(|p| self.plot(*p))
    }

    /// A plot's value with its breakdown by factor.
    pub fn valuation(&self, plot: PlotId) -> Option<Valuation> {
        let p = self.plot(plot)?;
        let town = self.town(p.town)?;
        Some(value::valuation(p, town.market, town.on_line.then_some(&town.frame), &town.nuisances))
    }

    /// Staffing of an employer as of the last month.
    pub fn staffing(&self, site: logistically_core::SiteId) -> Option<&Staffing> {
        self.staffing.iter().find(|s| s.site == site)
    }

    /// Standing migration demand as of the last month.
    pub fn migration_demand(&self) -> &[MigrationDemand] {
        &self.demand
    }

    /// Takes every event since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<TownEvent> {
        std::mem::take(&mut self.events)
    }

    pub(crate) fn town_mut(&mut self, id: TownId) -> Result<&mut Town, TownError> {
        self.place_of(id).map(|i| &mut self.towns[i]).ok_or(TownError::UnknownTown(id))
    }

    pub(crate) fn plot_mut(&mut self, id: PlotId) -> Result<&mut Plot, TownError> {
        self.plots
            .get_mut(id.index())
            .and_then(Option::as_mut)
            .ok_or(TownError::UnknownPlot(id))
    }

    // ----------------------------------------------------------------- settings

    /// Yards, smoke and other nuisances near a town; plots are revalued.
    pub fn set_nuisances(&mut self, town: TownId, nuisances: Vec<Nuisance>) -> Result<(), TownError> {
        if nuisances
            .iter()
            .any(|n| !n.at.is_finite() || !n.radius.is_finite() || !n.strength.is_finite())
        {
            return Err(TownError::BadInput("nuisance not finite"));
        }
        self.town_mut(town)?.nuisances = nuisances;
        self.refresh_premiums(town);
        self.reassess(town);
        Ok(())
    }

    /// Whether a line runs through the town. A town platted before the railway reaches
    /// it has no trains to trouble the plots beside the right-of-way, and draws no
    /// hopefuls on the strength of its service; plots are revalued when this changes.
    pub fn set_on_line(&mut self, town: TownId, on_line: bool) -> Result<(), TownError> {
        self.town_mut(town)?.on_line = on_line;
        self.refresh_premiums(town);
        self.reassess(town);
        Ok(())
    }

    pub fn set_sale_policy(&mut self, town: TownId, policy: SalePolicy) -> Result<(), TownError> {
        self.town_mut(town)?.sale_policy = policy;
        Ok(())
    }

    // ----------------------------------------------------------------- founding

    /// Surveys a townsite around a station and plats its first rings. The townsite
    /// company buys the land under the plat on the terms of its tenure (reported as an
    /// event); the right-of-way, station grounds and trackside lots stay the railway's.
    pub fn found_town(&mut self, site: &TownSite, ground: &dyn Ground, now: GameTime) -> Result<TownId, TownError> {
        self.found_town_as(TownId(self.towns.len() as u32), site, ground, now)
    }

    /// The same for a town that has a number already, which must be no other town's and
    /// larger than the count of towns there will ever be.
    pub fn found_town_as(&mut self, id: TownId, site: &TownSite, ground: &dyn Ground, now: GameTime) -> Result<TownId, TownError> {
        if self.town(id).is_some() {
            return Err(TownError::BadInput("the number is another town's"));
        }
        if !site.station.is_finite() || !site.track_heading.is_finite() {
            return Err(TownError::BadInput("station position or heading not finite"));
        }
        if ground.is_water(site.station.x, site.station.z) {
            return Err(TownError::InWater);
        }
        let frame = SiteFrame::new(site.station, site.track_heading);
        let mut outcome = PlatOutcome::default();
        for ring in 0..t::INITIAL_RINGS {
            let o = plat::plat_ring(site.plan, &frame, ring, ground);
            outcome.lots.extend(o.lots);
            outcome.rejected_water += o.rejected_water;
            outcome.rejected_slope += o.rejected_slope;
        }
        if outcome.lots.is_empty() {
            return Err(TownError::NothingBuildable);
        }
        self.towns.push(Town {
            id,
            name: site.name.clone(),
            kind: TownKind::Open,
            frame,
            plan: Some(site.plan),
            on_line: true,
            townsite_company: site.townsite_company,
            railway: site.railway,
            residents: site.residents,
            founded: now,
            tenure: site.tenure,
            households: 0.0,
            peak_households: 0.0,
            skilled_share: t::DEFAULT_SKILLED_SHARE,
            followers: 0.0,
            plots: Vec::new(),
            rings: t::INITIAL_RINGS,
            sale_policy: SalePolicy::PriceList,
            nuisances: Vec::new(),
            market: Market::new(0.0, 0.0, 0.0),
            labour: LabourStats::default(),
            service: 0.0,
            goods: t::DEFAULT_GOODS,
            unrest: 0.0,
            wanted: 0.0,
            wanted_skilled_share: t::DEFAULT_SKILLED_SHARE,
            abandoned: false,
        });
        // The station grounds, with the depot on them.
        let grounds = plat::station_grounds(&frame);
        let depot = self.add_plot(
            id,
            LotSpec {
                footprint: grounds,
                frontage: Frontage::Track,
                zone: Zone::Railway,
                slope: 0.0,
                walk_to_station: 0.0,
                siding_access: true,
            },
            site.railway,
        );
        if let Ok(p) = self.plot_mut(depot) {
            p.building = Some(Building {
                kind: BuildingKind::Depot,
                built: now,
                occupied: true,
                months_empty: 0,
            });
        }
        let plots = self.add_lots(id, &outcome);
        self.events.push(TownEvent::TownFounded {
            town: id,
            at: site.station,
            plots,
            rejected_water: outcome.rejected_water,
            rejected_slope: outcome.rejected_slope,
        });
        self.refresh_premiums(id);
        self.reassess(id);
        Ok(id)
    }

    /// Plats the next ring of blocks as an addition. Returns the number of plots laid
    /// (zero if the town is at its limit or the ground allows nothing more).
    pub fn plat_addition(&mut self, town: TownId, ground: &dyn Ground) -> Result<u32, TownError> {
        let tw = self.town(town).ok_or(TownError::UnknownTown(town))?;
        let Some(plan) = tw.plan else {
            return Ok(0);
        };
        if tw.rings >= t::MAX_RINGS {
            return Ok(0);
        }
        let ring = tw.rings;
        let outcome = plat::plat_ring(plan, &tw.frame, ring, ground);
        self.town_mut(town)?.rings += 1;
        let plots = self.add_lots(town, &outcome);
        self.events.push(TownEvent::AdditionPlatted {
            town,
            ring,
            plots,
            rejected_water: outcome.rejected_water,
            rejected_slope: outcome.rejected_slope,
        });
        self.refresh_premiums(town);
        self.reassess(town);
        Ok(plots)
    }

    /// Adds surveyed lots: town lots to the townsite company (buying the land),
    /// trackside lots to the railway. Returns the number added.
    fn add_lots(&mut self, town: TownId, outcome: &PlatOutcome) -> u32 {
        let Some(tw) = self.town(town) else { return 0 };
        let (company, railway, tenure) = (tw.townsite_company, tw.railway, tw.tenure);
        let mut bought_m2 = 0.0;
        for lot in &outcome.lots {
            let owner = if lot.siding_access { railway } else { company };
            if owner == company {
                bought_m2 += lot.footprint.area();
            }
            self.add_plot(town, *lot, owner);
        }
        self.acquire_land(town, company, tenure, bought_m2);
        outcome.lots.len() as u32
    }

    fn acquire_land(&mut self, town: TownId, buyer: PartyId, tenure: Tenure, m2: f64) {
        let hectares = m2 / 10_000.0;
        let (seller, per_ha) = match tenure {
            Tenure::PublicDomain => (None, t::PUBLIC_LAND_PER_HA),
            Tenure::RailwayGrant { holder } if holder == buyer => return,
            Tenure::RailwayGrant { holder } => (Some(holder), t::GRANT_LAND_PER_HA),
            Tenure::PrivateClaim { claimant } if claimant == buyer => return,
            Tenure::PrivateClaim { claimant } => (Some(claimant), t::PRIVATE_CLAIM_PER_HA),
        };
        if hectares > 0.0 {
            self.events.push(TownEvent::LandAcquired {
                town,
                buyer,
                seller,
                hectares,
                price: Money::dollars(hectares * per_ha),
            });
        }
    }

    pub(crate) fn add_plot(&mut self, town: TownId, lot: LotSpec, owner: PartyId) -> PlotId {
        let id = PlotId(self.plots.len() as u32);
        self.plots.push(Some(Plot {
            id,
            town,
            footprint: lot.footprint,
            frontage: lot.frontage,
            zone: lot.zone,
            owner,
            building: None,
            slope: lot.slope,
            walk_to_station: lot.walk_to_station,
            siding_access: lot.siding_access,
            assessed: Money::ZERO,
            location_premium: 0.0,
        }));
        if let Ok(tw) = self.town_mut(town) {
            tw.plots.push(id);
        }
        id
    }

    /// Recomputes the cached location premiums of a town's plots.
    pub(crate) fn refresh_premiums(&mut self, town: TownId) {
        let Some(tw) = self.place_of(town).map(|i| &self.towns[i]) else { return };
        let track = tw.on_line.then_some(tw.frame);
        for id in &tw.plots {
            if let Some(Some(p)) = self.plots.get_mut(id.index()) {
                p.location_premium = value::premiums(p, track.as_ref(), &tw.nuisances).sum();
            }
        }
    }

    /// Reassesses a town's plots at its current market.
    pub(crate) fn reassess(&mut self, town: TownId) {
        let Some(tw) = self.place_of(town).map(|i| &self.towns[i]) else { return };
        for id in &tw.plots {
            if let Some(Some(p)) = self.plots.get_mut(id.index()) {
                p.assessed = value::assess(p, tw.market);
            }
        }
    }

    // ----------------------------------------------------------------- building

    /// Puts up a building on a vacant plot for its owner: how a business builds its
    /// warehouse on a trackside lot it bought, or the player a hotel.
    pub fn build(&mut self, plot: PlotId, kind: BuildingKind, owner: PartyId, now: GameTime) -> Result<(), TownError> {
        let p = self.plot_mut(plot)?;
        if p.owner != owner {
            return Err(TownError::NotForSale(plot));
        }
        if p.building.is_some() {
            return Err(TownError::NotVacant(plot));
        }
        p.building = Some(Building {
            kind,
            built: now,
            occupied: true,
            months_empty: 0,
        });
        let town = p.town;
        self.events.push(TownEvent::Built { town, plot, kind, owner });
        self.reassess(town);
        Ok(())
    }

    // ----------------------------------------------------------------- migration

    /// People got on a train (or wagon, or ship) at `from`, leaving it. Returns how
    /// many could board: no more than live there.
    pub fn board(&mut self, from: TownId, people: u32) -> Result<u32, TownError> {
        let tw = self.town_mut(from)?;
        let pph = tw.people_per_household();
        let boarded = f64::from(people).min(tw.households * pph).floor().max(0.0);
        tw.households -= boarded / pph;
        Ok(boarded as u32)
    }

    /// People got off at `to` and settle there. Their trades follow the town's
    /// standing demand.
    pub fn arrive(&mut self, to: TownId, from: Origin, people: u32) -> Result<(), TownError> {
        let tw = self.town_mut(to)?;
        if tw.abandoned {
            return Err(TownError::TownAbandoned(to));
        }
        let added = f64::from(people) / tw.people_per_household();
        let total = tw.households + added;
        if total > 0.0 {
            tw.skilled_share = (tw.skilled_share * tw.households + tw.wanted_skilled_share * added) / total;
        }
        tw.households = total;
        tw.peak_households = tw.peak_households.max(total);
        tw.wanted = (tw.wanted - f64::from(people)).max(0.0);
        self.events.push(TownEvent::MigrantsArrived { town: to, from, people });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plat::PlatPlan;
    use crate::plot::Zone;

    fn flat(_: f64, _: f64) -> f32 {
        50.0
    }

    #[test]
    fn plots_beside_the_right_of_way_lose_value_when_trains_start_running() {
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
        towns.set_on_line(town, false).unwrap();
        // The lot nearest the line that is not the railway's own.
        let beside = towns
            .plots_of(town)
            .filter(|p| p.zone != Zone::Railway)
            .min_by(|a, b| a.footprint.centre.z.abs().total_cmp(&b.footprint.centre.z.abs()))
            .map(|p| p.id)
            .unwrap();
        let quiet = towns.plot(beside).unwrap().assessed;
        towns.set_on_line(town, true).unwrap();
        assert!(towns.town(town).unwrap().on_line);
        assert!(towns.plot(beside).unwrap().assessed < quiet);
        assert!(towns.set_on_line(TownId(9), true).is_err());
    }
}
