//! The company's town land: its station grounds and trackside lots in every town, lots
//! deeded to it as aid, and lots it has bought. It may hold a lot, put it on the price
//! list for settlers to buy as they come, auction it now to local bidders, or buy lots
//! from a townsite company ahead of the line. A lot near a station rises in value as the
//! town grows; selling it is how that rise becomes money.
use crate::finance::About;
use crate::{Outcome, PLAYER, Refusal, Simulation};
use logistically_core::{Money, TownId};
use logistically_economy::Category;
use logistically_towns::{PlotId, SaleMethod, TownEvent, Zone};

/// One lot the company holds.
#[derive(Clone, PartialEq, Debug)]
pub struct LotView {
    pub plot: PlotId,
    pub town: TownId,
    /// "Residential", "Commercial", "Industrial", "Railway".
    pub zone: String,
    /// Assessed value of the land and anything on it.
    pub value: Money,
    /// What it is worth and why, line by line: "Walk to the station: +$40".
    pub valuation: Vec<String>,
    /// Railway ground (station grounds) cannot be sold.
    pub can_sell: bool,
    pub vacant: bool,
    /// On the price list, and at what asking price.
    pub listed: Option<Money>,
    pub walk_to_station: f64,
}

/// The company's land in one town.
#[derive(Clone, PartialEq, Debug)]
pub struct TownLandView {
    pub town: TownId,
    pub name: String,
    pub plots: Vec<LotView>,
    /// Assessed value of every lot it holds there, and of those it could sell.
    pub value: Money,
    pub saleable_value: Money,
    /// What it has sold there and bought there, since the start.
    pub sold: Money,
    pub bought: Money,
    /// Lots the townsite company still has for sale, the cheapest asking price, for
    /// buying ahead of the line.
    pub proprietors_lots: usize,
    pub cheapest_asking: Option<Money>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LandView {
    pub towns: Vec<TownLandView>,
    pub value: Money,
    pub saleable_value: Money,
    pub sold: Money,
    pub bought: Money,
}

fn zone_name(zone: Zone) -> &'static str {
    match zone {
        Zone::Residential => "Residential",
        Zone::Commercial => "Commercial",
        Zone::Industrial => "Industrial",
        Zone::Civic => "Civic",
        Zone::Railway => "Railway",
    }
}

fn factor_name(factor: logistically_towns::ValueFactor) -> &'static str {
    use logistically_towns::ValueFactor::*;
    match factor {
        RawLand => "As farmland",
        TownSizeAndDemand => "The town's size and demand",
        StationWalk => "Walk to the station",
        MainStreet => "Main street frontage",
        Siding => "Rail siding",
        Nuisance => "Nearness to the yards",
        Slope => "Slope",
        Floor => "Never less than farmland",
    }
}

impl Simulation {
    /// Everything the company holds in town land, by town.
    pub fn company_land(&self) -> LandView {
        let mut view = LandView {
            towns: Vec::new(),
            value: Money::ZERO,
            saleable_value: Money::ZERO,
            sold: Money::ZERO,
            bought: Money::ZERO,
        };
        for town in self.towns.towns() {
            let mut plots = Vec::new();
            for p in self.towns.plots_of(town.id).filter(|p| p.owner == PLAYER) {
                let valuation = self
                    .towns
                    .valuation(p.id)
                    .map(|v| {
                        let mut lines: Vec<String> =
                            v.lines.iter().map(|l| format!("{}: {}", factor_name(l.factor), l.amount)).collect();
                        if v.improvements > Money::ZERO {
                            lines.push(format!("Buildings: {}", v.improvements));
                        }
                        lines
                    })
                    .unwrap_or_default();
                let vacant = p.building.is_none();
                let can_sell = p.zone != Zone::Railway && vacant;
                plots.push(LotView {
                    plot: p.id,
                    town: town.id,
                    zone: zone_name(p.zone).into(),
                    value: p.assessed,
                    valuation,
                    can_sell,
                    vacant,
                    listed: self
                        .towns
                        .is_listed(p.id)
                        .then(|| p.assessed.scaled(logistically_towns::tuning::PRICE_LIST_MARKUP)),
                    walk_to_station: p.walk_to_station,
                });
            }
            let (sold, bought) = self.land_dealings(town.id);
            let proprietors: Vec<Money> = self
                .towns
                .plots_of(town.id)
                .filter_map(|p| self.towns.asking_price(p.id))
                .collect();
            if plots.is_empty() && sold == Money::ZERO && bought == Money::ZERO {
                continue;
            }
            let value: Money = plots.iter().map(|p| p.value).sum();
            let saleable_value: Money = plots.iter().filter(|p| p.can_sell).map(|p| p.value).sum();
            view.value += value;
            view.saleable_value += saleable_value;
            view.sold += sold;
            view.bought += bought;
            view.towns.push(TownLandView {
                town: town.id,
                name: town.name.clone(),
                plots,
                value,
                saleable_value,
                sold,
                bought,
                proprietors_lots: proprietors.len(),
                cheapest_asking: proprietors.iter().copied().min(),
            });
        }
        view
    }

    /// Money the company has had from selling lots in a town, and paid for lots there.
    fn land_dealings(&self, town: TownId) -> (Money, Money) {
        let mut sold = Money::ZERO;
        let mut bought = Money::ZERO;
        for &(t, amount) in &self.land_sales {
            if t == town {
                if amount > Money::ZERO {
                    sold += amount;
                } else {
                    bought -= amount;
                }
            }
        }
        (sold, bought)
    }

    /// How many lots the company holds in a town, and what they are assessed at.
    pub(crate) fn lots_held(&self, town: TownId) -> (usize, Money) {
        let held: Vec<Money> =
            self.towns.plots_of(town).filter(|p| p.owner == PLAYER && p.zone != Zone::Railway).map(|p| p.assessed).collect();
        (held.len(), held.into_iter().sum())
    }

    fn own_lot(&self, plot: PlotId) -> Outcome<&logistically_towns::Plot> {
        let p = self.towns.plot(plot).ok_or_else(|| Refusal::new("There is no such lot."))?;
        if p.owner != PLAYER {
            return Err(Refusal::new("The company does not own that lot."));
        }
        if p.zone == Zone::Railway {
            return Err(Refusal::new("That is the railway's own ground: the station and its yard stand on it."));
        }
        if p.building.is_some() {
            return Err(Refusal::new("Something stands on that lot; only vacant lots are sold."));
        }
        if self.station_of(p.town).is_none() {
            let name = self.towns.town(p.town).map_or_else(String::new, |t| t.name.clone());
            return Err(Refusal::new(format!(
                "Nobody will buy railway lots at {name} until the line reaches it with a terminal."
            )));
        }
        Ok(p)
    }

    /// Puts a lot on the price list: settlers buy it at the asking price when they
    /// want a lot. Returns the asking price.
    pub fn list_plot(&mut self, plot: PlotId) -> Outcome<Money> {
        self.refuse_if_bankrupt()?;
        self.own_lot(plot)?;
        self.towns.list_plot(plot, PLAYER).map_err(|e| Refusal::new(format!("The lot cannot be listed: {e:?}")))
    }

    /// Takes a lot off the price list: the company holds it.
    pub fn hold_plot(&mut self, plot: PlotId) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        self.own_lot(plot)?;
        self.towns.unlist_plot(plot);
        Ok(())
    }

    /// Puts every vacant lot the company holds in a town on the price list. Returns how
    /// many were listed.
    pub fn list_town_lots(&mut self, town: TownId) -> Outcome<usize> {
        self.refuse_if_bankrupt()?;
        if self.station_of(town).is_none() {
            return Err(Refusal::new("Nobody will buy railway lots there until the line reaches it with a terminal."));
        }
        let lots: Vec<PlotId> = self
            .towns
            .plots_of(town)
            .filter(|p| p.owner == PLAYER && p.zone != Zone::Railway && p.building.is_none())
            .filter(|p| !self.towns.is_listed(p.id))
            .map(|p| p.id)
            .collect();
        if lots.is_empty() && self.lots_held(town).0 == 0 {
            return Err(Refusal::new("The company holds no lots there."));
        }
        let mut listed = 0;
        for plot in lots {
            if self.towns.list_plot(plot, PLAYER).is_ok() {
                listed += 1;
            }
        }
        Ok(listed)
    }

    /// Auctions a lot now to local bidders, with a reserve of a share of its assessed
    /// value. Returns the price; the money is the company's at once.
    pub fn sell_plot(&mut self, plot: PlotId) -> Outcome<Money> {
        self.refuse_if_bankrupt()?;
        let assessed = self.own_lot(plot)?.assessed;
        let reserve = assessed.scaled(self.rules.land_sale_reserve);
        let sale = self.towns.auction_own_plot(plot, PLAYER, reserve).map_err(|e| match e {
            logistically_towns::TownError::ReserveNotMet { best } => Refusal::new(format!(
                "Nobody would pay the reserve of {reserve}; the best bid was {best}. The town may want lots more when it has grown."
            )),
            other => Refusal::new(format!("The lot could not be sold: {other:?}")),
        })?;
        self.take_town_sales();
        Ok(sale.price)
    }

    /// Buys a lot a townsite company has on its price list, at the asking price: land
    /// bought ahead of the line, to sell when the station has raised its value.
    pub fn buy_plot(&mut self, plot: PlotId) -> Outcome<Money> {
        self.refuse_if_bankrupt()?;
        let asking = self
            .towns
            .asking_price(plot)
            .ok_or_else(|| Refusal::new("That lot is not on any price list."))?;
        let p = self.towns.plot(plot).ok_or_else(|| Refusal::new("There is no such lot."))?;
        if p.owner == PLAYER {
            return Err(Refusal::new("The company already owns that lot."));
        }
        self.can_pay(asking)?;
        self.towns.buy_plot(plot, PLAYER, asking).map_err(|e| Refusal::new(format!("The lot could not be bought: {e:?}")))?;
        self.take_town_sales();
        Ok(asking)
    }

    /// Books sales just made by the company's own orders, so the money is there at once.
    fn take_town_sales(&mut self) {
        for event in self.towns.take_events() {
            self.town_event(event);
        }
    }

    /// A lot changed hands: if the company sold or bought it, the money moves.
    pub(crate) fn plot_sold(&mut self, event: &TownEvent) {
        let TownEvent::PlotSold { town, plot, seller, buyer, price, method } = *event else {
            return;
        };
        if price <= Money::ZERO || method == SaleMethod::Gift {
            return;
        }
        let market = self.market_of(town);
        let name = self.towns.town(town).map_or_else(String::new, |t| t.name.clone());
        if seller == PLAYER {
            let _ = self.economy.book(None, Some(PLAYER), price, Category::Land);
            self.record(About::Site(market), Category::Land, price);
            self.land_sales.push((town, price));
            let how = if method == SaleMethod::Auction { "at auction" } else { "to a settler" };
            self.note(format!("Sold lot {} at {name} {how} for {price}.", plot.0));
        } else if buyer == PLAYER {
            let _ = self.economy.book(Some(PLAYER), None, price, Category::Land);
            self.record(About::Site(market), Category::Land, -price);
            self.land_sales.push((town, -price));
            self.note(format!("Bought lot {} at {name} for {price}.", plot.0));
        }
        self.sync_land_funds();
    }
}
