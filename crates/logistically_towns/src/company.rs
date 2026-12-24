//! Company towns and construction camps.
//!
//! An employer at a remote site can build houses (and, if it likes, a store) to
//! attract and hold workers. It pays to build, collects rent and store profit, and
//! lives with the trade-offs the historical record shows: housing tied to the job
//! keeps men at a remote mine, but a dear rent or a gouging company store raises
//! unrest, unrest raises turnover, and enough of it brings a strike (Pullman, 1894;
//! the coalfields, again and again).
//!
//! Railway construction lived in moving camps at the railhead: bunk cars and tents
//! for the graders and track gangs, and a crowd of followers (the Union Pacific's
//! "Hell on Wheels"). A camp relocates with the work. Where a camp stayed long beside
//! a station, as winter camps did, some followers stay behind and a town begins.
use crate::events::{TownError, TownEvent};
use crate::geom::{P2, SiteFrame};
use crate::plat::{self, LotSpec};
use crate::plot::{Building, BuildingKind, Tenure, Zone};
use crate::town::{CompanyTerms, LabourStats, SalePolicy, Town, TownKind};
use crate::tuning as t;
use crate::value::Market;
use crate::world::{TownSite, Towns};
use serde::{Deserialize, Serialize};
use logistically_core::{GameTime, Ground, Money, PartyId, SiteId, TownId};

/// A request for company housing at a works.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CompanyTownSpec {
    pub name: String,
    pub employer: SiteId,
    /// Who pays and owns: the employer's party.
    pub owner: PartyId,
    /// Where the houses go (usually beside the works) and the direction the rows run.
    pub at: P2,
    pub heading: f64,
    pub houses: u32,
    pub terms: CompanyTerms,
}

/// A request for a construction camp.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CampSpec {
    pub name: String,
    /// The crew (or depot) the camp houses workers for.
    pub employer: SiteId,
    pub owner: PartyId,
    pub at: P2,
    pub heading: f64,
    pub bunkhouses: u32,
}

impl Towns {
    fn new_settlement(&mut self, name: &str, kind: TownKind, owner: PartyId, frame: SiteFrame, now: GameTime) -> TownId {
        let id = TownId(self.towns.len() as u32);
        self.towns.push(Town {
            id,
            name: name.to_string(),
            kind,
            frame,
            plan: None,
            on_line: false,
            townsite_company: owner,
            railway: owner,
            residents: owner,
            founded: now,
            tenure: Tenure::PrivateClaim { claimant: owner },
            households: 0.0,
            peak_households: 0.0,
            skilled_share: t::DEFAULT_SKILLED_SHARE,
            followers: 0.0,
            plots: Vec::new(),
            rings: 0,
            sale_policy: SalePolicy::Withheld,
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
        id
    }

    fn put_up(&mut self, town: TownId, lots: &[LotSpec], kinds: impl Fn(usize) -> BuildingKind, owner: PartyId, now: GameTime) {
        for (n, lot) in lots.iter().enumerate() {
            let kind = kinds(n);
            let mut lot = *lot;
            if kind == BuildingKind::CompanyStore {
                lot.zone = Zone::Commercial;
            }
            let id = self.add_plot(town, lot, owner);
            if let Ok(p) = self.plot_mut(id) {
                p.building = Some(Building {
                    kind,
                    built: now,
                    occupied: false,
                    months_empty: 0,
                });
            }
        }
    }

    /// Builds a company town: rows of company houses, and a store if the terms say so,
    /// all owned by the employer. The cost is reported as an event.
    pub fn open_company_town(&mut self, spec: &CompanyTownSpec, ground: &dyn Ground, now: GameTime) -> Result<TownId, TownError> {
        if !spec.at.is_finite() || !spec.heading.is_finite() || !spec.terms.store_markup.is_finite() {
            return Err(TownError::BadInput("company town position, heading or markup not finite"));
        }
        if spec.houses == 0 {
            return Err(TownError::BadInput("a company town needs at least one house"));
        }
        if ground.is_water(spec.at.x, spec.at.z) {
            return Err(TownError::InWater);
        }
        let frame = SiteFrame::new(spec.at, spec.heading);
        let wanted = spec.houses as usize + usize::from(spec.terms.store);
        let outcome = plat::plat_rows(&frame, wanted, t::COMPANY_LOT_FRONTAGE, t::COMPANY_LOT_DEPTH, ground);
        if outcome.lots.len() < wanted {
            return Err(TownError::NothingBuildable);
        }
        let kind = TownKind::Company {
            employer: spec.employer,
            owner: spec.owner,
            terms: spec.terms,
        };
        let id = self.new_settlement(&spec.name, kind, spec.owner, frame, now);
        let store = spec.terms.store;
        self.put_up(
            id,
            &outcome.lots,
            |n| if store && n == 0 { BuildingKind::CompanyStore } else { BuildingKind::CompanyHouse },
            spec.owner,
            now,
        );
        let cost = t::COMPANY_HOUSE_COST * f64::from(spec.houses) + if store { t::COMPANY_STORE_COST } else { 0.0 };
        self.events.push(TownEvent::CompanyHousingBuilt {
            town: id,
            owner: spec.owner,
            houses: spec.houses,
            store,
            cost: Money::dollars(cost),
        });
        self.events.push(TownEvent::TownFounded {
            town: id,
            at: spec.at,
            plots: outcome.lots.len() as u32,
            rejected_water: outcome.rejected_water,
            rejected_slope: outcome.rejected_slope,
        });
        self.refresh_premiums(id);
        self.reassess(id);
        Ok(id)
    }

    /// Adds houses to a company town, continuing its rows.
    pub fn add_company_housing(&mut self, town: TownId, houses: u32, ground: &dyn Ground, now: GameTime) -> Result<(), TownError> {
        let tw = self.town(town).ok_or(TownError::UnknownTown(town))?;
        let TownKind::Company { owner, .. } = tw.kind else {
            return Err(TownError::NotACompanyTown(town));
        };
        let have = tw.plots.len();
        // The row layout is deterministic, so laying out the larger number and
        // skipping the lots already there continues the rows.
        let outcome = plat::plat_rows(&tw.frame, have + houses as usize, t::COMPANY_LOT_FRONTAGE, t::COMPANY_LOT_DEPTH, ground);
        let new_lots: Vec<LotSpec> = outcome.lots.into_iter().skip(have).collect();
        if new_lots.len() < houses as usize {
            return Err(TownError::NothingBuildable);
        }
        self.put_up(town, &new_lots, |_| BuildingKind::CompanyHouse, owner, now);
        self.events.push(TownEvent::CompanyHousingBuilt {
            town,
            owner,
            houses,
            store: false,
            cost: Money::dollars(t::COMPANY_HOUSE_COST * f64::from(houses)),
        });
        self.refresh_premiums(town);
        self.reassess(town);
        Ok(())
    }

    /// Changes rent and store terms in a company town.
    pub fn set_company_terms(&mut self, town: TownId, new_terms: CompanyTerms) -> Result<(), TownError> {
        if !new_terms.store_markup.is_finite() || new_terms.store_markup < 0.0 || new_terms.rent < Money::ZERO {
            return Err(TownError::BadInput("rent or markup negative"));
        }
        match &mut self.town_mut(town)?.kind {
            TownKind::Company { terms, .. } => {
                *terms = new_terms;
                Ok(())
            }
            _ => Err(TownError::NotACompanyTown(town)),
        }
    }

    /// Opens a construction camp of bunkhouses for a crew.
    pub fn open_camp(&mut self, spec: &CampSpec, ground: &dyn Ground, now: GameTime) -> Result<TownId, TownError> {
        if !spec.at.is_finite() || !spec.heading.is_finite() {
            return Err(TownError::BadInput("camp position or heading not finite"));
        }
        if spec.bunkhouses == 0 {
            return Err(TownError::BadInput("a camp needs at least one bunkhouse"));
        }
        if ground.is_water(spec.at.x, spec.at.z) {
            return Err(TownError::InWater);
        }
        let frame = SiteFrame::new(spec.at, spec.heading);
        let n = spec.bunkhouses as usize;
        let outcome = plat::plat_rows(&frame, n, t::CAMP_LOT_FRONTAGE, t::CAMP_LOT_DEPTH, ground);
        if outcome.lots.len() < n {
            return Err(TownError::NothingBuildable);
        }
        let kind = TownKind::Camp {
            employer: spec.employer,
            owner: spec.owner,
            arrived: now,
        };
        let id = self.new_settlement(&spec.name, kind, spec.owner, frame, now);
        self.put_up(id, &outcome.lots, |_| BuildingKind::Bunkhouse, spec.owner, now);
        self.events.push(TownEvent::CompanyHousingBuilt {
            town: id,
            owner: spec.owner,
            houses: spec.bunkhouses,
            store: false,
            cost: Money::dollars(t::BUNKHOUSE_COST * f64::from(spec.bunkhouses)),
        });
        self.refresh_premiums(id);
        self.reassess(id);
        Ok(id)
    }

    /// Moves a camp and its workers to a new site along the line. The game is
    /// responsible for the move being real (a work train carrying the bunk cars and
    /// men); this re-lays the camp and reports the cost.
    ///
    /// If `station_left_behind` names a station at or near the old site and the camp
    /// stayed there at least [`t::CAMP_SETTLE_MONTHS`], part of its followers stay and
    /// a town is founded there; its id is returned.
    pub fn relocate_camp(
        &mut self,
        camp: TownId,
        to: P2,
        heading: f64,
        station_left_behind: Option<&TownSite>,
        ground: &dyn Ground,
        now: GameTime,
    ) -> Result<Option<TownId>, TownError> {
        if !to.is_finite() || !heading.is_finite() {
            return Err(TownError::BadInput("camp position or heading not finite"));
        }
        let tw = self.town(camp).ok_or(TownError::UnknownTown(camp))?;
        let TownKind::Camp { employer, owner, arrived } = tw.kind else {
            return Err(TownError::NotACamp(camp));
        };
        if ground.is_water(to.x, to.z) {
            return Err(TownError::InWater);
        }
        let from = tw.centre();
        let bunkhouses = tw.plots.len();
        let frame = SiteFrame::new(to, heading);
        let outcome = plat::plat_rows(&frame, bunkhouses, t::CAMP_LOT_FRONTAGE, t::CAMP_LOT_DEPTH, ground);
        if outcome.lots.len() < bunkhouses {
            return Err(TownError::NothingBuildable);
        }
        let months_here = (now - arrived).as_days() / t::STEP_DAYS as f64;
        let followers = tw.followers;

        // Decide on a town left behind before anything changes, so a refusal to
        // found it leaves the camp where it was.
        let mut left_behind = None;
        if let Some(site) = station_left_behind
            && months_here >= t::CAMP_SETTLE_MONTHS
            && site.station.distance(from) <= t::WALK_RADIUS_M
        {
            let stay_people = followers * t::CAMP_FOLLOWERS_WHO_STAY;
            if stay_people >= t::CAMP_FOLLOWER_HOUSEHOLD_SIZE {
                let town = self.found_town(site, ground, now)?;
                let households = stay_people / t::CAMP_FOLLOWER_HOUSEHOLD_SIZE;
                let tw = self.town_mut(town)?;
                tw.households = households;
                tw.peak_households = households;
                self.town_mut(camp)?.followers -= stay_people;
                self.events.push(TownEvent::TownLeftBehind { camp, town, households });
                left_behind = Some(town);
            }
        }

        // Give up the old plots and lay the camp out again at the new site.
        let old: Vec<_> = std::mem::take(&mut self.town_mut(camp)?.plots);
        for id in old {
            if let Some(slot) = self.plots.get_mut(id.index()) {
                *slot = None;
            }
        }
        {
            let tw = self.town_mut(camp)?;
            tw.frame = frame;
            tw.kind = TownKind::Camp { employer, owner, arrived: now };
        }
        self.put_up(camp, &outcome.lots, |_| BuildingKind::Bunkhouse, owner, now);
        self.events.push(TownEvent::CampMoved {
            camp,
            owner,
            from,
            to,
            cost: Money::dollars(t::CAMP_MOVE_COST_PER_BUNKHOUSE * bunkhouses as f64),
        });
        self.refresh_premiums(camp);
        self.reassess(camp);
        Ok(left_behind)
    }
}
