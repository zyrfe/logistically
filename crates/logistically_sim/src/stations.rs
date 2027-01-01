//! Terminals: a stretch of open track where trains stand to be worked, a loading spot
//! with equipment, and a store for each thing handled there. A terminal serves the sites
//! within reach of it: works cart their goods to and from it, and a town's market buys
//! what is unloaded there for it.
use serde::{Deserialize, Serialize};
use crate::map::SiteKind;
use crate::{Outcome, PLAYER, Refusal, Simulation};
use glam::DVec2;
use logistically_core::{CommodityId, Money, SiteId, StockId, TownId};
use logistically_economy::Category;
use logistically_handling::{EquipmentKind, Place, SpotId, StoreId};
use logistically_rail::{Location, LocationId};

pub use logistically_handling::TerminalId;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Station {
    pub site: SiteId,
    pub name: String,
    pub spot: SpotId,
    pub location: LocationId,
    /// The track it takes: pieces of land edges, in metres from each edge's A end.
    /// One piece, until a switch is put in part-way along it.
    pub stretches: Vec<(logistically_land::EdgeId, f64, f64)>,
    pub at: DVec2,
    pub heading: f64,
    /// One store for each commodity handled, and the stock that is its compartment.
    pub stores: Vec<(CommodityId, StoreId, StockId)>,
    /// The town whose market and people it serves.
    pub town: Option<TownId>,
}

impl Station {
    /// Carries the track it takes across a split of `edge` at `at`, where `second` is
    /// the new piece beyond the split.
    pub fn follow_split(&mut self, edge: logistically_land::EdgeId, at: f64, second: logistically_land::EdgeId) {
        let mut stretches = Vec::with_capacity(self.stretches.len() + 1);
        for &(e, from, to) in &self.stretches {
            if e != edge || to <= at {
                stretches.push((e, from, to));
            } else if from >= at {
                stretches.push((second, from - at, to - at));
            } else {
                stretches.push((e, from, at));
                stretches.push((second, 0.0, to - at));
            }
        }
        self.stretches = stretches;
    }

    /// The length of track it takes, in metres.
    pub fn length(&self) -> f64 {
        self.stretches.iter().map(|s| s.2 - s.1).sum()
    }

    pub fn store_for(&self, commodity: CommodityId) -> Option<StockId> {
        self.stores.iter().find(|s| s.0 == commodity).map(|s| s.2)
    }
}

impl Simulation {
    /// Builds a terminal on open track as near `at` as possible, no further away than
    /// the rules allow. It serves the towns and works within reach of it.
    pub fn build_terminal(&mut self, at: DVec2) -> Outcome<TerminalId> {
        self.refuse_if_bankrupt()?;
        let snap = self.rules.terminal_snap;
        let mut best: Option<(logistically_land::EdgeId, f64, f64)> = None;
        for (id, edge) in self.land.track.edges() {
            if !edge.is_open() || self.line.rail_edge(id).is_none() {
                continue;
            }
            let (s, _) = edge.segment.project(at);
            let s = s.clamp(0.0, edge.segment.length);
            let d = edge.segment.point(s).distance(at);
            if d <= snap && best.is_none_or(|b| d < b.2) {
                best = Some((id, s, d));
            }
        }
        let Some((edge_id, s, _)) = best else {
            return Err(Refusal::new(format!(
                "There is no open track within {snap:.0} m. A terminal goes on finished track."
            )));
        };
        let segment = self.land.track.edge(edge_id).expect("found above").segment;
        let length = segment.length;
        let want = self.rules.terminal_length.min(length);
        if want < self.rules.terminal_min_length {
            return Err(Refusal::new(format!(
                "This piece of track is only {length:.0} m long; a terminal needs {:.0} m.",
                self.rules.terminal_min_length
            )));
        }
        let from = (s - want / 2.0).clamp(0.0, length - want);
        let stretch = (from, from + want);
        if let Some(other) = self
            .stations
            .iter()
            .find(|o| o.stretches.iter().any(|&(e, a, b)| e == edge_id && a < stretch.1 && stretch.0 < b))
        {
            return Err(Refusal::new(format!("That track is already taken by {}.", other.name)));
        }
        let cost = Money::dollars(self.rules.terminal_cost);
        self.can_pay(cost)?;

        let middle = (stretch.0 + stretch.1) / 2.0;
        let point = segment.point(middle);
        let heading = segment.heading_at(middle);
        let reach = self.rules.serve_reach;
        let town = self
            .towns
            .towns()
            .filter(|t| t.housed_for().is_none() || t.on_line)
            .map(|t| (t.id, DVec2::new(t.centre().x, t.centre().z).distance(point)))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(t, _)| t);
        let name = match town {
            Some(t) => self.towns.town(t).map_or_else(String::new, |t| t.name.clone()),
            None => self
                .sites
                .iter()
                .filter(|s| matches!(s.kind, SiteKind::Works(_)))
                .filter(|s| s.at.distance(point) <= reach)
                .min_by(|a, b| a.at.distance(point).total_cmp(&b.at.distance(point)))
                .map_or_else(|| format!("Halt {}", self.stations.len() + 1), |s| s.name.clone()),
        };
        let name = if self.stations.iter().any(|s| s.name == name) {
            format!("{name} {}", self.stations.len() + 1)
        } else {
            name
        };
        let rail_edge = self.line.rail_edge(edge_id).expect("checked above");
        let location = self
            .line
            .railway
            .add_location(Location { name: name.clone(), stretches: vec![(rail_edge, stretch.0, stretch.1)] })
            .map_err(|e| Refusal::new(format!("The railway could not mark the terminal: {e}")))?;
        let site = self.add_site(name.clone(), point, DVec2::new(want / 2.0, 12.0), heading, SiteKind::Terminal(TerminalId(self.stations.len() as u32)));
        let terminal = self.handling.build_terminal(site);
        let spot = self
            .handling
            .add_spot(terminal, self.rules.terminal_positions, &[])
            .map_err(|e| Refusal::new(format!("The terminal could not be laid out: {e}")))?;
        debug_assert_eq!(terminal.index(), self.stations.len());
        self.stations.push(Station {
            site,
            name: name.clone(),
            spot,
            location,
            stretches: vec![(edge_id, stretch.0, stretch.1)],
            at: point,
            heading,
            stores: Vec::new(),
            town,
        });
        self.charge_for(cost, Category::Capital, crate::finance::About::Site(site));
        if let Some(t) = town {
            let _ = self.towns.set_on_line(t, true);
            let market = self.market_of(t);
            let _ = self.economy.report_line_arrival(PLAYER, market, self.now());
            self.aid_line_arrived(t);
        }
        for v in 0..self.ventures.len() {
            let site = self.ventures[v].site;
            if self.site_at(site).distance(point) <= reach {
                let _ = self.economy.report_line_arrival(PLAYER, site, self.now());
            }
        }
        self.country_draws_to(point);
        self.open_ground();
        self.water_newcomers();
        self.note(format!("Terminal opened at {name} for {cost}."));
        self.redraw_and_tell(&[]);
        Ok(terminal)
    }

    /// The store at a terminal for a commodity, building one (with the equipment to
    /// work it) if there is none yet. The railway pays.
    pub(crate) fn ensure_store(&mut self, terminal: TerminalId, commodity: CommodityId) -> Outcome<StockId> {
        let station = self
            .stations
            .get(terminal.index())
            .ok_or_else(|| Refusal::new("There is no such terminal."))?;
        if let Some(stock) = station.store_for(commodity) {
            return Ok(stock);
        }
        let (site, spot) = (station.site, station.spot);
        let goods = self.catalog.get(commodity).clone();
        let kind = self
            .rules
            .store_for(goods.handling)
            .ok_or_else(|| Refusal::new(format!("Terminals here cannot store {}.", goods.name)))?;
        let spec = kind.spec();
        let area = if goods.handling == logistically_core::Handling::Passenger {
            self.rules.platform_area
        } else {
            self.rules.store_area
        }
        .clamp(spec.min_footprint_m2, spec.max_footprint_m2);
        let built = self
            .handling
            .build_store(&mut self.stocks, &self.catalog, site, kind, area, &[commodity])
            .map_err(|e| Refusal::new(format!("No store for {} could be built: {e}", goods.name)))?;
        let mut cost = built.cost;
        let _ = self.handling.connect_store(terminal, spot, built.id);
        let stock = self.handling.store(built.id).expect("just built").compartments()[0];
        let worked = self.handling.terminal(terminal).is_some_and(|t| {
            t.spots()[spot.index()]
                .machines()
                .iter()
                .any(|m| m.spec().handles(goods.handling) && m.spec().works_store(kind))
        });
        if !worked && let Some((equipment, count)) = self.rules.equipment_for(goods.handling) {
            for _ in 0..count {
                match self.handling.install(terminal, Place::Spot(spot), equipment) {
                    Ok(c) => cost += c,
                    Err(e) => self.note(format!("No {} could be installed: {e}", equipment_name(equipment))),
                }
            }
        }
        let station = &mut self.stations[terminal.index()];
        station.stores.push((commodity, built.id, stock));
        let name = station.name.clone();
        self.charge(cost, Category::Capital);
        self.note(format!("Built a {} for {} at {name}, with its equipment, for {cost}.", spec.name.to_lowercase(), goods.name.to_lowercase()));
        Ok(stock)
    }

}

pub(crate) fn equipment_name(kind: EquipmentKind) -> &'static str {
    kind.spec().name
}
