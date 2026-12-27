//! The company and the provinces: charters, what a government gives toward a line, the land
//! it grants and what becomes of that, taxes, fences, the most a fare may be, and Sundays.
//!
//! What a player can count on:
//!
//! - A charter is asked for by the province, costs a fee when it is asked for, and carries
//!   that province's law for as long as the company runs there. The company has one from the
//!   beginning where its line stands when the country is founded.
//! - Aid is for new line. A loop, a siding or a second track beside one earns nothing, and
//!   nor does track opened without a charter.
//! - Money is paid as track opens. Land is granted at the turn of the month, the nearest to
//!   the line first: never more than half of what lies within the province's distance on
//!   both sides of the line that is new. Only public land is granted. A lot that
//!   somebody has, or that the railway is on, is passed over, and nothing is given for it
//!   elsewhere.
//! - Granted land stands in the books at the province's price for public land, and the bank
//!   lends nothing on it. It sells itself, lot by lot, to settlers at the going price for raw
//!   land: the more of the country round about is taken up the faster, and faster still near
//!   a station. The company keeps the strip under track it has laid there since.
//! - Tax is charged at the new year for the year gone. No train sets out on a Sunday on a
//!   leg that touches a province that forbids it, and no timetable is taken that would have
//!   it do so. A turn begun on the Saturday is finished.
use super::dealings::Held;
use super::possession::{Ground, beside_another, chained, legs_in, nearest, points_of};
use crate::finance::About;
use crate::timetable::Timetable;
use crate::trains::thousands;
use crate::{Outcome, PLAYER, Refusal, Simulation, TerminalId, TrainId};
use glam::DVec2;
use logistically_core::{GameTime, Money, Rng, Span, Weekday, Weekdays};
use logistically_economy::Category;
use logistically_land::EdgeId;
use logistically_region::ProvinceId;
use logistically_region::holdings::{Deed, Holder, LotId, When};
use logistically_region::owners::Right;
use logistically_region::provinces::{Policies, RailwayAid, RailwayTax, Standing};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Leave to be a railway in a province.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Charter {
    pub province: ProvinceId,
    pub title: String,
    /// When it is, or was, granted, and whether it has been.
    pub due: GameTime,
    pub held: bool,
    pub terms: Policies,
}

/// Track opened in a year, in one province or in country that has none.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Opened {
    pub province: Option<ProvinceId>,
    pub year: i32,
    pub metres: f64,
}

/// New line that earns land from a province.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Aided {
    pub province: ProvinceId,
    pub line: Vec<DVec2>,
    /// Whether the land for it has been granted.
    pub granted: bool,
}

/// A lot granted to the company and not sold yet.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Granted {
    pub lot: LotId,
    pub province: ProvinceId,
    pub at: DVec2,
    /// Square metres.
    pub area: f64,
}

/// The land the company has been granted.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Grants {
    pub lots: Vec<Granted>,
    /// Square metres ever granted, and sold, and what they fetched.
    pub ever: f64,
    pub sold: f64,
    pub fetched: Money,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct TaxPaid {
    pub year: i32,
    pub province: ProvinceId,
    pub amount: Money,
}

/// What the law says of journeys between two stations.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub(crate) struct PairLaw {
    /// The share of the way under each limit on fares, in cents a kilometre.
    fares: Vec<(f64, Option<f64>)>,
    /// The province on the way that forbids trains on a Sunday.
    sunday: Option<String>,
}

/// A charter the company has or has asked for.
#[derive(Clone, PartialEq, Debug)]
pub struct CharterView {
    pub province: u32,
    pub title: String,
    pub held: bool,
    /// When it was granted, or will be.
    pub due: GameTime,
    /// "Granted", or "Waiting for the charter: 12 days more".
    pub words: String,
    /// What the province gives, charges and forbids, a sentence each.
    pub terms: Vec<String>,
    /// Metres of the company's open track in it.
    pub track: f64,
    /// Taxes paid to it, by year.
    pub taxes: Vec<(i32, Money)>,
}

/// The land the company has had from governments.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct GrantsView {
    /// Hectares and lots still held, hectares ever granted, and sold.
    pub hectares: f64,
    pub lots: usize,
    pub ever: f64,
    pub sold: f64,
    /// What the sales have fetched, and what is left stands at in the books: the price of
    /// public land.
    pub fetched: Money,
    pub worth: Money,
}

const SQUARE_METRES: f64 = 1e4;

/// How far from a line land is granted, so that a line with round ends gets no more than a
/// long one would for each kilometre.
fn reach(each_side: f64, length: f64) -> f64 {
    use std::f64::consts::PI;
    (((length * length) + 2.0 * PI * each_side * length).sqrt() - length) / PI
}

impl Simulation {
    // ---- Charters --------------------------------------------------------------------

    /// Asks a province for a charter to build in it. The fee is paid now.
    pub fn ask_for_charter(&mut self, province: u32) -> Outcome<()> {
        let id = ProvinceId(province);
        let Some(country) = self.country() else { return Err(Refusal::new("There is no government to ask yet.")) };
        let Some(found) = country.holdings.provinces().get(id) else { return Err(Refusal::new("There is no such province.")) };
        if found.standing == Standing::Unorganised {
            return Err(Refusal::new("Nobody governs there: no charter is needed."));
        }
        let (title, terms) = (super::words::title(found), found.policies);
        if let Some(charter) = self.dealings.charter(id) {
            let why = if charter.held { "has given the company its charter" } else { "has been asked" };
            return Err(Refusal::new(format!("The {title} {why} already.")));
        }
        let r = &self.rules.country;
        let (fee, wait) = (Money::dollars(r.charter_fee), r.charter_days);
        self.can_pay(fee)?;
        self.charge_for(fee, Category::Capital, About::Line);
        let due = self.now() + Span((wait * 86_400.0) as i64);
        self.note(format!("The {title} has been asked for a charter, for {fee}. It should be granted in {wait:.0} days."));
        self.dealings.charters.push(Charter { province: id, title, due, held: false, terms });
        Ok(())
    }

    pub(super) fn grant_charters(&mut self, now: GameTime) {
        let mut granted = Vec::new();
        for charter in self.dealings.charters.iter_mut().filter(|c| !c.held && c.due <= now) {
            charter.held = true;
            granted.push(charter.title.clone());
        }
        for title in granted {
            self.dealings.stale = true;
            self.note(format!("The {title} has granted the company its charter."));
        }
    }

    /// What the company has on the day a country is first founded round it: a charter
    /// wherever its track stands, and that track in the governments' books.
    pub(super) fn charter_what_stands(&mut self) {
        let now = self.now();
        let year = self.calendar().date(now).year;
        let open: Vec<EdgeId> = self.land.track.edges().filter(|(_, e)| e.is_open()).map(|(id, _)| id).collect();
        for edge in open {
            for (province, metres) in self.count_opened(edge, year) {
                let Some(id) = province.filter(|p| metres > 0.0 && self.dealings.charter(*p).is_none()) else { continue };
                let Some(found) = self.country().and_then(|c| c.holdings.provinces().get(id)) else { continue };
                let (title, terms) = (super::words::title(found), found.policies);
                self.dealings.charters.push(Charter { province: id, title, due: now, held: true, terms });
            }
        }
        self.dealings.stale = true;
    }

    // ---- New track -------------------------------------------------------------------

    /// Enters a piece of open track in the books, and says how much is in which province.
    fn count_opened(&mut self, edge: EdgeId, year: i32) -> Vec<(Option<ProvinceId>, f64)> {
        let (Some(points), Some(country)) = (self.track_points(edge), self.country()) else { return Vec::new() };
        let mut sums: BTreeMap<Option<ProvinceId>, f64> = BTreeMap::new();
        for (leg, province) in points.windows(2).zip(country.governed(&points)) {
            *sums.entry(province).or_default() += leg[0].distance(leg[1]);
        }
        for (&province, &metres) in &sums {
            match self.dealings.opened.iter_mut().find(|o| o.province == province && o.year == year) {
                Some(opened) => opened.metres += metres,
                None => self.dealings.opened.push(Opened { province, year, metres }),
            }
        }
        sums.into_iter().collect()
    }

    fn track_points(&self, edge: EdgeId) -> Option<Vec<DVec2>> {
        Some(points_of(&self.land.track.edge(edge)?.segment, self.rules.country.leg))
    }

    /// Reports track newly opened to the governments: fences are paid for, and aid in money
    /// is paid out.
    pub(super) fn report_openings(&mut self) {
        let year = self.calendar().date(self.now()).year;
        for edge in std::mem::take(&mut self.dealings.openings) {
            let Some(points) = self.track_points(edge) else { continue };
            self.count_opened(edge, year);
            let governed = self.country().expect("asked by the land office").governed(&points);
            let others: Vec<Vec<DVec2>> = self
                .land
                .track
                .edges()
                .filter(|(id, e)| *id != edge && e.is_open() && !self.dealings.openings.contains(id))
                .filter(|(_, e)| nearest(&points, e.segment.point(e.segment.length / 2.0)).is_some_and(|(off, _)| off < e.segment.length + 100.0))
                .map(|(_, e)| points_of(&e.segment, self.rules.country.leg))
                .collect();
            // Of the line that is new, how much is in which province.
            let mut fresh: BTreeMap<ProvinceId, Vec<usize>> = BTreeMap::new();
            for (leg, province) in governed.into_iter().enumerate() {
                let Some(province) = province.filter(|p| self.dealings.chartered(*p)) else { continue };
                if !beside_another(points[leg].midpoint(points[leg + 1]), &others, &self.rules.country) {
                    fresh.entry(province).or_default().push(leg);
                }
            }
            for (province, legs) in fresh {
                let km = super::possession::metres(&points, &legs) / 1_000.0;
                let charter = self.dealings.charter(province).expect("chartered").clone();
                if charter.terms.must_fence {
                    self.charge_for(Money::dollars(km * self.rules.country.fence_per_km), Category::Capital, About::Line);
                }
                match charter.terms.aid {
                    RailwayAid::Nothing => {}
                    RailwayAid::Cash { per_kilometre } => {
                        let aid = per_kilometre.scaled(km);
                        let _ = self.economy.book(None, Some(PLAYER), aid, Category::Aid);
                        self.record(About::Line, Category::Aid, aid);
                        self.sync_land_funds();
                        self.note(format!("The {} has paid {aid} for {km:.1} km of line.", charter.title));
                    }
                    RailwayAid::AlternateSections { .. } => {
                        let runs = Ground::of(&points, &legs).runs;
                        self.dealings.aided.extend(runs.into_iter().map(|line| Aided { province, line, granted: false }));
                    }
                }
            }
        }
    }

    // ---- Granted land ----------------------------------------------------------------

    /// The land office's month: land granted for the line opened, and granted land sold.
    /// After it the land under planned lines is looked into again, for settlers may have
    /// taken up what was public.
    pub(crate) fn land_office_month(&mut self, month: GameTime) {
        self.dealings.stale = self.country_record.is_some();
        if self.country.is_none() {
            return;
        }
        self.report_openings();
        self.grant_land();
        self.sell_granted(month);
    }

    fn grant_land(&mut self) {
        let due: BTreeSet<ProvinceId> = self.dealings.aided.iter().filter(|a| !a.granted).map(|a| a.province).collect();
        let on = self.today();
        for province in due {
            let charter = self.dealings.charter(province).expect("it earned aid under one").clone();
            let RailwayAid::AlternateSections { each_side } = charter.terms.aid else { continue };
            let lines = chained(self.dealings.aided.iter().filter(|a| a.province == province).map(|a| a.line.clone()));
            let length = |line: &[DVec2]| line.windows(2).map(|l| l[0].distance(l[1])).sum::<f64>();
            // Half of both sides of the line that is new. The lots may be anywhere beside the
            // whole of it, for what is nearest to the new part may have gone with the old.
            let new = self.dealings.aided.iter().filter(|a| a.province == province && !a.granted);
            let most = each_side * new.map(|a| length(&a.line)).sum::<f64>();
            let found = self.grantable(&lines, |line| reach(each_side, length(line)), province, most, on);
            for aided in self.dealings.aided.iter_mut().filter(|a| a.province == province) {
                aided.granted = true;
            }
            let area: f64 = found.iter().map(|g| g.area).sum();
            if found.is_empty() {
                continue;
            }
            self.note(format!(
                "The {} has granted the company {} hectares beside its line, in {} lots.",
                charter.title,
                thousands(area / SQUARE_METRES),
                found.len()
            ));
            self.convey(Deed { lots: found.iter().map(|g| g.lot).collect(), to: Holder::Party(PLAYER), on });
            self.dealings.grants.ever += area;
            self.dealings.grants.lots.extend(found);
        }
    }

    /// The lots a province gives for its lines, the nearest first, up to `most` square metres:
    /// alternate sections of public land with no railway on them.
    fn grantable(&self, lines: &[Vec<DVec2>], reach: impl Fn(&[DVec2]) -> f64, province: ProvinceId, most: f64, on: When) -> Vec<Granted> {
        let (Some(country), r) = (self.country(), &self.rules.country) else { return Vec::new() };
        // Which lots are alternate only the land office's own books say, so a copy is marked.
        let mut books = country.holdings.clone();
        let mut lots = BTreeSet::new();
        for line in lines {
            lots.extend(books.grant_alternate(line, reach(line), province, PLAYER, on).lots);
        }
        let open = self.land.track.edges().filter(|(_, e)| e.is_open());
        let rails: Vec<Vec<DVec2>> = open.map(|(_, e)| points_of(&e.segment, r.leg)).collect();
        let off = |at: DVec2| lines.iter().filter_map(|line| Some(nearest(line, at)?.0)).fold(f64::INFINITY, f64::min);
        let mut found: Vec<(f64, Granted)> = lots
            .into_iter()
            .filter_map(|id| books.lot(id))
            .filter(|h| !rails.iter().any(|points| !legs_in(&h.outline, points, r.right_of_way, r.sliver).is_empty()))
            .map(|h| (off(h.middle()), Granted { lot: h.id, province, at: h.middle(), area: h.area() }))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.lot.cmp(&b.1.lot)));
        let within = found.iter().scan(0.0, |sum, (_, lot)| {
            *sum += lot.area;
            (*sum <= most).then_some(())
        });
        let within = within.count();
        found.into_iter().take(within).map(|f| f.1).collect()
    }

    /// Dollars a hectare of a province's public land.
    fn public_price(&self, province: ProvinceId) -> f64 {
        self.dealings.charter(province).map_or(0.0, |c| c.terms.land_price.as_dollars())
    }

    fn sell_granted(&mut self, month: GameTime) {
        if self.dealings.grants.lots.is_empty() {
            return;
        }
        let Some(country) = self.country() else { return };
        let (r, on) = (&self.rules.country, self.today());
        // Chances of its own, so that the rest of the game's are as they would have been.
        let mut rng = Rng::new(u64::from(country.seed()) ^ 0x6772_616E).fork(month.0 as u64);
        let mut sold: BTreeMap<LotId, Money> = BTreeMap::new();
        let mut reserved = Vec::new();
        for granted in &self.dealings.grants.lots {
            let turn = rng.unit();
            let Some(coarse) = country.holdings.coarse(granted.at).filter(|c| c.surveyed.is_some()) else { continue };
            let drawn = country.holdings.standing_at(granted.at)[2].min(1.0);
            let demand = r.grant_floor + f64::from(coarse.taken) + r.grant_by_station * drawn;
            if turn >= r.grant_sales_a_year / 12.0 * demand {
                continue;
            }
            let Some(holding) = country.holdings.lot(granted.lot) else { continue };
            let hectares = granted.area / SQUARE_METRES;
            let public = self.public_price(granted.province);
            let most = public * if drawn > 0.0 { r.grant_price_by_station } else { r.grant_price };
            let price = country.holdings.worth_per_hectare(&holding, on, &country.owners).min(most);
            sold.insert(granted.lot, Money::dollars(price * hectares));
            for (_, edge) in self.land.track.edges() {
                let points = points_of(&edge.segment, r.leg);
                let legs = legs_in(&holding.outline, &points, r.right_of_way, r.sliver);
                if !legs.is_empty() {
                    reserved.push((granted.lot, super::words::lot(&holding), Ground::of(&points, &legs)));
                }
            }
        }
        if sold.is_empty() {
            return;
        }
        let now = self.now();
        self.convey(Deed { lots: sold.keys().copied().collect(), to: Holder::Settler, on });
        for (lot, holding, ground) in reserved {
            let from = "Kept when the lot was sold".into();
            self.dealings.rights.push(Held { lot, holding, from, right: Right::Way, paid: Money::ZERO, since: now, rent: None, ground });
        }
        let grants = &mut self.dealings.grants;
        let area: f64 = grants.lots.iter().filter(|g| sold.contains_key(&g.lot)).map(|g| g.area).sum();
        grants.lots.retain(|g| !sold.contains_key(&g.lot));
        let fetched: Money = sold.values().copied().sum();
        grants.sold += area;
        grants.fetched += fetched;
        let _ = self.economy.book(None, Some(PLAYER), fetched, Category::Land);
        self.record(About::Line, Category::Land, fetched);
        self.sync_land_funds();
        let lots = if sold.len() == 1 { "One lot".into() } else { format!("{} lots", sold.len()) };
        self.note(format!("{lots} of the land granted to the company, {} hectares, sold to settlers for {fetched}.", thousands(area / SQUARE_METRES)));
    }

    // ---- Taxes -----------------------------------------------------------------------

    /// Charges each province's tax for a year that has just ended.
    pub(crate) fn charge_taxes(&mut self, year: i32) {
        let metres = |of: &dyn Fn(&Opened) -> bool| {
            self.dealings.opened.iter().filter(|o| o.year <= year && of(o)).map(|o| o.metres).sum::<f64>()
        };
        let all = metres(&|_| true);
        if self.finance.receivership.is_some() || all <= 0.0 {
            return;
        }
        let calendar = self.calendar();
        let entries = self.economy.ledger().entries().iter();
        let takings: Money = entries
            .filter(|e| e.to == Some(PLAYER) && e.from != Some(PLAYER) && calendar.date(e.time).year == year)
            .filter(|e| matches!(e.category, Category::Freight | Category::Fares | Category::Subsidy))
            .map(|e| e.amount)
            .sum();
        let line = self.track_and_works();
        let mut due = Vec::new();
        for charter in self.dealings.charters.iter().filter(|c| c.held) {
            let here = |since: i32| metres(&|o| o.province == Some(charter.province) && o.year <= since) / all;
            let tax = match charter.terms.tax {
                RailwayTax::Receipts(share) => takings.scaled(share * here(year)),
                RailwayTax::Property(share) => line.scaled(share * here(year)),
                RailwayTax::Holiday { years, then } => line.scaled(then * here(year - years as i32)),
            };
            if tax > Money::ZERO {
                due.push((charter.province, charter.title.clone(), tax));
            }
        }
        for (province, title, amount) in due {
            self.charge_for(amount, Category::Tax, About::Line);
            self.note(format!("The {title} has charged {amount} in tax for {year}."));
            self.dealings.taxes.push(TaxPaid { year, province, amount });
        }
    }

    // ---- Fares and Sundays -----------------------------------------------------------

    /// What the law says of the way between two stations, which is measured straight. None
    /// without a country.
    fn law_between(&self, a: TerminalId, b: TerminalId) -> Option<PairLaw> {
        self.country_record.as_ref()?;
        let pair = (a.min(b), a.max(b));
        if let Some(known) = self.dealings.laws.get(&pair) {
            return Some(known.clone());
        }
        let governments = self.country()?.holdings.provinces();
        let line = [self.stations.get(pair.0.index())?.at, self.stations.get(pair.1.index())?.at];
        let whole = line[0].distance(line[1]).max(1e-9);
        let mut law = PairLaw::default();
        for (id, metres) in governments.along(&line) {
            let province = governments.get(id).filter(|p| p.standing != Standing::Unorganised);
            law.fares.push((metres / whole, province.and_then(|p| p.policies.fare_ceiling)));
            if let Some(p) = province.filter(|p| !p.policies.sunday_trains) {
                law.sunday.get_or_insert_with(|| super::words::title(p));
            }
        }
        Some(law)
    }

    /// Keeps the law between the stations the trains run between, for a loaded game to go by
    /// while its country is founded again.
    pub(super) fn learn_laws(&mut self) {
        let mut pairs = BTreeSet::new();
        for service in self.services.values() {
            let stops: Vec<TerminalId> = service.stops.iter().map(|s| s.terminal).collect();
            for (k, a) in stops.iter().enumerate() {
                pairs.extend(stops[k + 1..].iter().filter(|b| *b != a).map(|b| (*a.min(b), *a.max(b))));
            }
        }
        for pair in pairs {
            if !self.dealings.laws.contains_key(&pair)
                && let Some(law) = self.law_between(pair.0, pair.1)
            {
                self.dealings.laws.insert(pair, law);
            }
        }
    }

    /// Dollars a traveller pays from one station to another: the company's fare, or as much
    /// of it as the law allows for each part of the way.
    pub fn fare_between(&self, a: TerminalId, b: TerminalId) -> f64 {
        let usual = self.rules.fare;
        let Some(law) = self.law_between(a, b).filter(|l| l.fares.iter().any(|f| f.1.is_some())) else { return usual };
        let allowed = |cents| self.rules.country.fare_share(cents);
        law.fares.iter().map(|(share, most)| usual * share * most.map_or(1.0, allowed)).sum()
    }

    /// The province that would forbid a leg of a train's service on a Sunday.
    fn sunday_law(&self, train: TrainId, leg: Option<usize>) -> Option<String> {
        let stops = &self.services.get(&train)?.stops;
        let legs = leg.map_or(0..stops.len(), |l| l..l + 1);
        legs.into_iter().find_map(|k| {
            let (a, b) = (stops[k].terminal, stops[(k + 1) % stops.len()].terminal);
            (a != b).then(|| self.law_between(a, b)?.sunday).flatten()
        })
    }

    /// Refuses a timetable that has a train set out on a Sunday where that is forbidden.
    pub(crate) fn refuse_sundays(&self, train: TrainId, timetable: &Timetable) -> Outcome<()> {
        if timetable.departures.iter().any(|d| d.days.contains(Weekday::Sunday))
            && let Some(title) = self.sunday_law(train, None)
        {
            return Err(Refusal::new(format!("No train may run on a Sunday in the {title}. Leave Sundays out.")));
        }
        Ok(())
    }

    /// The days of a set that a train may lawfully run on.
    pub(crate) fn lawful_days(&self, train: TrainId, days: Weekdays) -> Weekdays {
        if days.contains(Weekday::Sunday) && self.sunday_law(train, None).is_some() { days.without(Weekday::Sunday) } else { days }
    }

    /// Whether a train ready to set out must stand over a Sunday. One on a turn that was
    /// booked to begin on another day goes on.
    pub(crate) fn keeps_sunday(&mut self, train: TrainId, now: GameTime) -> bool {
        let calendar = self.calendar();
        if self.country_record.is_none() || calendar.weekday(now) != Weekday::Sunday {
            return false;
        }
        let Some(service) = self.services.get(&train) else { return false };
        let away = service.next != 0;
        let booked = service.running().and_then(|t| t.booked);
        if away && booked.is_some_and(|b| calendar.weekday(b) != Weekday::Sunday) {
            return false;
        }
        let Some(title) = self.sunday_law(train, Some(service.next)) else { return false };
        if self.dealings.told_sunday.insert(train) {
            self.note(format!("Train {} stands until Monday: no train may run on a Sunday in the {title}.", train.0 + 1));
        }
        true
    }

    // ---- How things stand ------------------------------------------------------------

    /// The charters the company has and has asked for, with each province's terms.
    pub fn charters(&self) -> Vec<CharterView> {
        let view = |c: &Charter| CharterView {
            province: c.province.0,
            title: c.title.clone(),
            held: c.held,
            due: c.due,
            words: if c.held { "Granted".into() } else { format!("Waiting for the charter: {}", self.days_until_words(c.due)) },
            terms: super::words::policies(&c.terms, &self.rules.country),
            track: self.dealings.opened.iter().filter(|o| o.province == Some(c.province)).map(|o| o.metres).sum(),
            taxes: self.dealings.taxes.iter().filter(|t| t.province == c.province).map(|t| (t.year, t.amount)).collect(),
        };
        self.dealings.charters.iter().map(view).collect()
    }

    /// The land the company has been granted, held and sold.
    pub fn land_grants(&self) -> GrantsView {
        let grants = &self.dealings.grants;
        let book = grants.lots.iter().fold(0.0, |sum, g| sum + self.public_price(g.province) * g.area) / SQUARE_METRES;
        GrantsView {
            hectares: grants.lots.iter().fold(0.0, |sum, g| sum + g.area) / SQUARE_METRES,
            lots: grants.lots.len(),
            ever: grants.ever / SQUARE_METRES,
            sold: grants.sold / SQUARE_METRES,
            fetched: grants.fetched,
            worth: Money::dollars(book),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn land_is_granted_in_proportion_to_the_line() {
        for (side, length) in [(9_656.0, 500.0), (9_656.0, 30_000.0), (32_187.0, 5_000.0)] {
            let r = reach(side, length);
            let round = 2.0 * r * length + std::f64::consts::PI * r * r;
            assert!((round / (2.0 * side * length) - 1.0).abs() < 1e-9, "{r}");
            assert!(r < side);
        }
    }

    /// Reports line opened as if by magic, has the land for it granted, and says how many
    /// hectares came.
    fn granted(sim: &mut Simulation, line: [DVec2; 2]) -> f64 {
        let before = sim.land_grants().ever;
        let province = sim.dealings.charters[0].province;
        sim.dealings.aided.push(Aided { province, line: line.to_vec(), granted: false });
        sim.grant_land();
        sim.land_grants().ever - before
    }

    #[test]
    fn a_grant_is_half_of_the_public_land_beside_the_line_and_no_more() {
        // Home is in a territory that gives alternate sections six miles deep on each side.
        let mut sim = Simulation::new(1873, 1870);
        sim.lay_country_over(crate::Grain::Preview, &mut |_| {}).unwrap();
        let RailwayAid::AlternateSections { each_side } = sim.dealings.charters[0].terms.aid else { panic!("it gives land") };
        assert!((each_side - 9_656.0).abs() < 1.0, "{each_side}");
        let (home, on) = (sim.land.home, sim.today());
        let public = |sim: &Simulation, line: [DVec2; 2]| {
            let mut books = sim.country().unwrap().holdings.clone();
            let deed = books.grant_strip(&line, each_side, PLAYER, on);
            // What lies past the ends is beside no line.
            let beside = |at: DVec2| nearest(&line, at).is_some_and(|(_, past)| !past);
            let area: f64 = deed.lots.iter().map(|id| books.lot(*id).unwrap()).filter(|h| beside(h.middle())).map(|h| h.area()).sum();
            (deed.lots, area / SQUARE_METRES)
        };

        // Three kilometres from home, of 2,897 ha at the most, less what settlers have.
        let near = granted(&mut sim, [home, home + DVec2::X * 3_000.0]);
        assert!((500.0..=2_897.0).contains(&near), "{near}");
        // The same line has had its land.
        sim.dealings.aided[0].granted = false;
        sim.grant_land();
        assert_eq!(sim.land_grants().ever, near);

        // Where everything is taken, nothing: nor is anything given further off for it.
        let far = home - DVec2::X * 40_000.0;
        let taken = [far, far + DVec2::Y * 3_000.0];
        let (lots, _) = public(&sim, taken);
        sim.convey(Deed { lots, to: Holder::Settler, on });
        assert_eq!(granted(&mut sim, taken), 0.0);

        // Fifty kilometres through country still mostly open.
        let long = [home + DVec2::Y * 12_000.0, home + DVec2::Y * 62_000.0];
        let (_, open) = public(&sim, long);
        let given = granted(&mut sim, long);
        assert!((0.4..=0.55).contains(&(given / open)) && given <= 50.0 * each_side / 10.0, "{given} of {open}");
    }
}
