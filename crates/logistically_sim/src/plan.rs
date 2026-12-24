//! Working out what a train should load where, from nothing but the terminals it is to
//! call at: the panel a player sets a route with asks only for the stops.
use crate::{Outcome, Refusal, Simulation, SiteRole, Stop, TerminalId};
use logistically_core::{CommodityId, Span};

impl Simulation {
    /// The stops for a service calling at these terminals in turn. At each, a train
    /// unloads what is wanted there and loads whatever has somewhere to go further round:
    /// the goods of a works served by this terminal that are bound for a place served by
    /// another of the stops, goods another stop's works draws from here, and travellers
    /// and mail where both ends have a town. A stop that loads freight waits for a full
    /// load of it; if it loads people as well, for no longer than
    /// `Rules::mixed_train_wait_hours`.
    pub fn plan_service(&self, calls: &[TerminalId]) -> Outcome<Vec<Stop>> {
        if let Some(bad) = calls.iter().find(|t| t.index() >= self.stations.len()) {
            return Err(Refusal::new(format!("There is no terminal {}.", bad.0)));
        }
        let sites = self.sites();
        let served = |site: logistically_core::SiteId| sites.get(site.index()).and_then(|s| s.served_by);
        let elsewhere = |here: TerminalId, there: Option<TerminalId>| {
            there.is_some_and(|there| there != here && calls.contains(&there))
        };
        let mut stops = Vec::with_capacity(calls.len());
        for &here in calls {
            let mut load: Vec<CommodityId> = Vec::new();
            let add = |load: &mut Vec<CommodityId>, c: CommodityId| {
                if !load.contains(&c) {
                    load.push(c);
                }
            };
            for site in sites.iter().filter(|s| s.role == SiteRole::Works) {
                for need in &site.needs {
                    let (from, to) = if need.inbound {
                        (served(need.other_end), site.served_by)
                    } else {
                        (site.served_by, served(need.other_end))
                    };
                    if from == Some(here) && elsewhere(here, to) {
                        add(&mut load, need.commodity);
                    }
                }
            }
            let freight_only = !load.is_empty();
            let town = |t: TerminalId| self.stations[t.index()].town;
            if town(here).is_some() && calls.iter().any(|&t| t != here && town(t).is_some() && town(t) != town(here)) {
                add(&mut load, self.passengers);
                add(&mut load, self.mail);
            }
            // Freight is worth waiting for; with people aboard, not for ever.
            let longest_wait = (freight_only && load.contains(&self.passengers))
                .then(|| Span::seconds((self.rules.mixed_train_wait_hours * 3600.0) as i64));
            stops.push(Stop { terminal: here, unload: true, load, wait_for_full: freight_only, longest_wait });
        }
        Ok(stops)
    }
}
