//! Water in a game in a country: who draws it, from where, and what they get month by
//! month.
//!
//! Every simulated town, every works and every terminal's tank has one source: the river,
//! lake or well that serves it best of those in reach, found with
//! [`logistically_region::supply`]. That crate shares the water out: upstream first, and at
//! one place people, then locomotives, then works. What is here says how much each wants and
//! what it means to go short:
//!
//! - **A town** takes nobody in beyond the people its driest month can support. Nobody dies
//!   or leaves for want of water. A large town lays mains in time, and then wants more.
//! - **A works** makes no more than its water allows, and a business does not open where
//!   there is too little.
//! - **An engine** carries so much in its tender and fills it at the tank of each terminal it
//!   calls at. It does not set out without enough to reach the next tank that has any.
//!
//! A works or a tank on a well has one, dug by hand, which brings only so much. A town's
//! people have wells of their own and may use all the ground gives, but mains want a river
//! or a lake. So thirsty trades, busy lines and large towns depend on open water, and mind
//! when it runs dry.
//!
//! What everyone wants is reckoned at the turn of each month, and those who go short then
//! look about for something better. A bare game has no rivers to draw on: there nothing
//! here does anything, and water is not counted.
use super::Country;
use crate::finance::About;
use crate::map::SiteKind;
use crate::{Simulation, TerminalId};
use glam::DVec2;
use logistically_core::{GameTime, Money, SiteId, Span, TownId, TrainId};
use logistically_economy::{Category, Stage};
use logistically_rail::{Destination, Dir, EdgeId, EdgePass, Order};
use logistically_region::ByMonth;
use logistically_region::supply::{Carriage, Choice, Draw, DrawId, Origin, Priority, Supply};
use logistically_towns::MigrationDemand;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Sources looked at for each who needs one. More than are ever near, but for a delta.
const LOOKED_AT: usize = 12;
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Who draws water.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum WaterUser {
    Town(TownId),
    Works(SiteId),
    /// The tank at a terminal, for engines.
    Tank(TerminalId),
}

/// A source found for someone, and what it takes to bring its water.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Brought {
    from: Origin,
    at: DVec2,
    distance: f64,
    lift: f64,
    head: f64,
    /// Cubic metres a day it can bring, however much there is: a well is dug by hand.
    most: f32,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
struct Supplied {
    source: Option<Brought>,
    /// None for a business that has not built its works: it only looks.
    draw: Option<DrawId>,
    /// Cubic metres a day.
    want: ByMonth,
    /// What one that only looks could have had of that, when it last looked.
    hoped: ByMonth,
    /// The player has been told that it is short, this time.
    told: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
enum Mains {
    Laying(GameTime),
    Laid,
}

/// The tank at a terminal, in cubic metres.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
struct Tank {
    level: f64,
    /// Given to engines since the month began.
    taken: f64,
}

/// What a train's engines have in their tenders. A train not listed has them full.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct Tender {
    left: f64,
    /// It ran dry on the line, and its crew will have carried enough to go on by then.
    dry_until: Option<GameTime>,
    waits: Option<Thirst>,
}

/// Why a train does not set out for want of water.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct Thirst {
    since: GameTime,
    told: bool,
    words: String,
}

/// Who draws water and what of it there is. Empty in a bare game.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Water {
    #[serde(with = "standing")]
    supply: Supply,
    users: BTreeMap<WaterUser, Supplied>,
    mains: BTreeMap<TownId, Mains>,
    tanks: BTreeMap<TerminalId, Tank>,
    tenders: BTreeMap<TrainId, Tender>,
}

/// Only the draws are saved. What each gets is worked out again when the country is back.
mod standing {
    use super::Supply;
    use logistically_region::supply::{Draws, Rules};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(supply: &Supply, to: S) -> Result<S::Ok, S::Error> {
        supply.draws().serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Supply, D::Error> {
        Ok(Supply::with_draws(Rules::default(), Draws::deserialize(from)?))
    }
}

/// What water is wanted for, to ask what there is at a place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WaterNeed {
    /// So many people, with mains or carrying it.
    Town { people: f64, mains: bool },
    /// The works of a business, at full work.
    Works(SiteId),
    /// A tank for engines, before any call at it.
    Tank,
    /// Cubic metres a day for a works not on the map yet.
    Daily(f64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WaterSourceKind {
    River,
    Lake,
    Well,
}

/// Somewhere water is or could be had.
#[derive(Clone, PartialEq, Debug)]
pub struct WaterSourceView {
    pub kind: WaterSourceKind,
    pub at: DVec2,
    /// Metres away, and metres up from the water to the place; negative if it is above it.
    pub distance: f64,
    pub lift: f64,
    /// It runs there by itself.
    pub by_gravity: bool,
    /// Kilowatts of pump for what is wanted, and what pump and pipe cost a month. Only a
    /// railway's tank is charged for.
    pub power_kw: f64,
    pub a_month: Money,
    /// Cubic metres a day it could give besides what is drawn already, January first.
    pub spare: [f32; 12],
    /// What that lacks of what is wanted.
    pub short: [f32; 12],
    /// "A river 1.2 km off, 14 m below; dry in Aug and Sep."
    pub words: String,
}

/// One who draws water. Amounts are cubic metres a day by month, January first.
#[derive(Clone, PartialEq, Debug)]
pub struct WaterUseView {
    pub user: WaterUser,
    pub name: String,
    pub at: DVec2,
    /// None if there is no water in reach.
    pub source: Option<WaterSourceView>,
    pub wanted: [f32; 12],
    pub given: [f32; 12],
    pub short: [f32; 12],
    /// A business that has not built yet: it draws nothing, and `given` is what it could have.
    pub hoped: bool,
    /// What the railway pays for it: only a tank costs it anything.
    pub a_month: Money,
    /// The most people a town's water supports in its driest month.
    pub supports: Option<f64>,
    /// Whether a town has mains.
    pub mains: bool,
    /// Cubic metres standing in a tank, and what it holds.
    pub tank: Option<(f64, f64)>,
    pub words: String,
}

/// Everyone who draws water, or would. Empty in a bare game.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct WaterView {
    /// The month now, 1 to 12.
    pub month: u32,
    pub towns: Vec<WaterUseView>,
    pub works: Vec<WaterUseView>,
    pub tanks: Vec<WaterUseView>,
}

/// What a user asks for.
struct Asked {
    at: DVec2,
    reach: f64,
    priority: Priority,
    want: ByMonth,
    returned: f32,
    /// Cubic metres a day that a well would bring it.
    well: f32,
    /// It draws the water, rather than only looking.
    draws: bool,
}

fn least_of(a: &ByMonth, b: &ByMonth) -> ByMonth {
    ByMonth(std::array::from_fn(|m| a.0[m].min(b.0[m])))
}

fn lacking(want: &ByMonth, have: &ByMonth) -> ByMonth {
    ByMonth(std::array::from_fn(|m| (want.0[m] - have.0[m]).max(0.0)))
}

/// What wells bring a town: all there is in the ground while each house has its own, but
/// mains want a river or a lake.
fn town_wells(mains: bool) -> f32 {
    if mains { 0.0 } else { f32::INFINITY }
}

/// "Aug and Sep", "Jan, Feb and Mar", "every month".
fn months_named(which: impl Fn(usize) -> bool) -> String {
    let names: Vec<&str> = (0..12).filter(|m| which(*m)).map(|m| MONTHS[m]).collect();
    match names.split_last() {
        Some(_) if names.len() == 12 => "every month".into(),
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.to_string(),
        None => String::new(),
    }
}

fn at_most(by: &ByMonth, most: f32) -> ByMonth {
    ByMonth(by.0.map(|q| q.min(most)))
}

fn kind_of(from: Origin) -> WaterSourceKind {
    match from {
        Origin::River { .. } => WaterSourceKind::River,
        Origin::Lake(_) => WaterSourceKind::Lake,
        Origin::Well { .. } => WaterSourceKind::Well,
    }
}

impl Brought {
    fn carriage(&self) -> Carriage {
        Carriage { distance: self.distance, lift: self.lift, head: self.head }
    }

    /// "a river 1.2 km off, 14 m below", "a well 12 m deep".
    fn words(&self) -> String {
        let what = match self.from {
            Origin::River { .. } => "a river",
            Origin::Lake(_) => "a lake",
            Origin::Well { .. } => return format!("a well {:.0} m deep", self.lift),
        };
        let off = if self.distance < 950.0 { format!("{:.0} m off", self.distance) } else { format!("{:.1} km off", self.distance / 1000.0) };
        let side = if self.lift >= 0.0 { "below" } else { "above" };
        format!("{what} {off}, {:.0} m {side}", self.lift.abs())
    }
}

/// Finding water and sharing it out.
impl Simulation {
    /// The country, if this game's water is to be counted.
    fn watered(&self) -> Option<Arc<Country>> {
        self.country.clone().filter(|_| self.is_in_country())
    }

    /// The sources in reach of a place, best first, with the lift measured on the ground as
    /// it lies: the survey's heights are a kilometre or two apart. A well there brings no
    /// more than `well` cubic metres a day, and with nothing is not thought of.
    fn sources_near(&self, country: &Country, at: DVec2, want: &ByMonth, reach: f64, well: f32) -> Vec<(Brought, Choice)> {
        let rules = &self.rules.water.supply;
        let surveyed = country.waters.heights().sample(at).map_or(0.0, f64::from);
        let stands = f64::from(self.land.terrain.height_at(at.x, at.y));
        let choices = self.water.supply.best_sources(&country.waters, at, want, reach, LOOKED_AT);
        let mut found: Vec<(Brought, Choice)> = choices
            .into_iter()
            .map(|c| {
                let (most, off) = if matches!(c.from, Origin::Well { .. }) { (well, 0.0) } else { (f32::INFINITY, stands - surveyed) };
                let lift = c.carriage.lift + off;
                let head = (lift + c.carriage.distance * rules.friction).max(0.0);
                let spare = at_most(&c.spare, most);
                let source = Brought { from: c.from, at: c.at, distance: c.carriage.distance, lift, head, most };
                (source, Choice { spare, shortfall: lacking(want, &spare), ..c })
            })
            .filter(|(source, _)| source.most > 0.0)
            .collect();
        // As the supply orders them, but by the lift found here.
        let grain = (want.mean() / 1000.0).max(1e-6);
        let short = |c: &Choice| (c.shortfall.mean() / grain).round() as i64;
        let effort = |b: &Brought| b.distance + b.head * rules.lift_worth;
        found.sort_by(|a, b| short(&a.1).cmp(&short(&b.1)).then(effort(&a.0).total_cmp(&effort(&b.0))));
        found
    }

    fn has_mains(&self, town: TownId) -> bool {
        self.water.mains.get(&town) == Some(&Mains::Laid)
    }

    /// Cubic metres a day a works wants at full work, and the share of it that runs back.
    fn works_wants(&self, v: usize) -> (f64, f32) {
        let r = &self.rules.water;
        let venture = &self.ventures[v];
        let recipe = &self.industry.recipes[venture.recipe.index()];
        let tier = &self.industry.works[venture.works_kind.index()].tiers[venture.tier];
        let deposit = venture.works.as_ref().map_or(venture.deposit.as_ref(), |w| w.deposit());
        let grade = deposit.map_or(1.0, |d| d.grade);
        let runs = tier.capacity * venture.size() * grade / recipe.work.max(1e-9);
        let (litres, returned) = r.works.iter().find(|w| w.recipe == recipe.key).map_or((0.0, 0.0), |w| (w.litres, w.returned));
        let hands = f64::from(self.workers_wanted(v)) * r.hand_a_day;
        ((runs * litres + hands) / 1000.0, returned)
    }

    /// What a user wants as things stand. None if it wants nothing any more.
    fn asked_by(&self, user: WaterUser) -> Option<Asked> {
        let r = &self.rules.water;
        let steady = |daily: f64| ByMonth::steady(daily as f32);
        match user {
            WaterUser::Town(id) => {
                let town = self.towns.town(id).filter(|t| !t.abandoned)?;
                let mains = self.has_mains(id);
                Some(Asked {
                    at: DVec2::new(town.centre().x, town.centre().z),
                    reach: if mains { r.mains_reach } else { r.town_reach },
                    priority: Priority::People,
                    want: ByMonth::steady(r.needs.town(town.population() as f32, mains)),
                    returned: if mains { r.mains_returned } else { 0.0 },
                    well: town_wells(mains),
                    draws: true,
                })
            }
            WaterUser::Works(site) => {
                let v = self.ventures.iter().position(|v| v.site == site)?;
                let stage = self.economy.business(self.ventures[v].business)?.stage;
                if stage == Stage::Failed {
                    return None;
                }
                let (want, returned) = self.works_wants(v);
                Some(Asked {
                    at: self.site_at(site),
                    reach: r.works_reach,
                    priority: Priority::Works,
                    want: steady(want),
                    returned,
                    well: r.well_a_day as f32,
                    draws: self.ventures[v].works.is_some(),
                })
            }
            WaterUser::Tank(t) => Some(Asked {
                at: self.stations.get(t.index())?.at,
                reach: r.tank_reach,
                priority: Priority::Locomotives,
                want: self.water.users.get(&user).map_or(steady(r.tank_least), |u| u.want),
                returned: 0.0,
                well: r.well_a_day as f32,
                draws: true,
            }),
        }
    }

    fn water_users(&self) -> Vec<WaterUser> {
        let towns = self.towns.towns().map(|t| WaterUser::Town(t.id));
        let works = self.ventures.iter().map(|v| WaterUser::Works(v.site));
        let tanks = (0..self.stations.len()).map(|i| WaterUser::Tank(TerminalId(i as u32)));
        towns.chain(works).chain(tanks).collect()
    }

    /// Finds a user the best source in reach, giving up the one it has. The supply is
    /// settled before and after.
    fn find_water(&mut self, country: &Country, user: WaterUser) {
        let old = self.water.users.remove(&user).unwrap_or_default();
        if let Some(draw) = old.draw {
            self.water.supply.withdraw(draw);
            self.water.supply.settle(&country.waters);
        }
        let Some(asked) = self.asked_by_with(user, &old) else { return };
        // A town looks for room to grow.
        let room = if matches!(user, WaterUser::Town(_)) { self.rules.water.grows as f32 } else { 1.0 };
        let sought = ByMonth(asked.want.0.map(|w| w * room));
        let best = self.sources_near(country, asked.at, &sought, asked.reach, asked.well).into_iter().next();
        let mut new = Supplied { want: asked.want, told: old.told, ..Supplied::default() };
        if let Some((source, choice)) = best {
            new.source = Some(source);
            new.hoped = least_of(&asked.want, &choice.spare);
            if asked.draws {
                let draw = Draw { from: source.from, priority: asked.priority, want: asked.want, returned: asked.returned };
                new.draw = Some(self.water.supply.draw(draw));
                self.water.supply.settle(&country.waters);
            }
        }
        self.water.users.insert(user, new);
    }

    /// What a user wants, a tank still wanting what it did.
    fn asked_by_with(&self, user: WaterUser, old: &Supplied) -> Option<Asked> {
        let mut asked = self.asked_by(user)?;
        if matches!(user, WaterUser::Tank(_)) && old.want.most() > 0.0 {
            asked.want = old.want;
        }
        Some(asked)
    }

    /// Finds water for whoever has come since this was last called: towns taken in,
    /// businesses, works built and terminals opened.
    pub(crate) fn water_newcomers(&mut self) {
        if !self.is_in_country() {
            return;
        }
        let new: Vec<WaterUser> = self
            .water_users()
            .into_iter()
            .filter(|user| match self.water.users.get(user) {
                None => self.asked_by(*user).is_some(),
                // It only looked before, and has built since.
                Some(has) => has.draw.is_none() && has.source.is_some() && self.asked_by(*user).is_some_and(|a| a.draws),
            })
            .collect();
        if new.is_empty() {
            return;
        }
        let Some(country) = self.watered() else { return };
        for user in new {
            if let WaterUser::Town(town) = user {
                self.had_mains(&country, town);
            }
            self.find_water(&country, user);
            if let WaterUser::Tank(t) = user {
                // It is filled before it is opened, if there is anything to fill it with.
                let level = if self.gives_now(t) { self.rules.water.tank } else { 0.0 };
                self.water.tanks.insert(t, Tank { level, taken: 0.0 });
                self.tell_of_no_source(user);
            }
        }
    }

    /// A town large enough when it is first met has had its mains for years.
    fn had_mains(&mut self, country: &Country, town: TownId) {
        let people = self.towns.town(town).map_or(0.0, |t| t.population());
        if people >= self.rules.water.mains_from_start && self.mains_would_do(country, town) {
            self.water.mains.insert(town, Mains::Laid);
        }
    }

    /// Whether some source within reach of a town would fill mains all year, with room to
    /// grow.
    fn mains_would_do(&self, country: &Country, town: TownId) -> bool {
        let r = &self.rules.water;
        let Some(t) = self.towns.town(town).filter(|t| !t.abandoned) else { return false };
        let want = ByMonth::steady(r.needs.town(t.population() as f32, true) * r.grows as f32);
        let at = DVec2::new(t.centre().x, t.centre().z);
        self.sources_near(country, at, &want, r.mains_reach, town_wells(true)).first().is_some_and(|(_, c)| c.shortfall.most() <= 0.0)
    }

    /// Settles what everyone gets, from the draws as they were saved: a loaded game's
    /// country has been founded again.
    pub(crate) fn settle_water(&mut self) {
        let Some(country) = self.watered() else { return };
        self.water.supply = Supply::with_draws(self.rules.water.supply.clone(), self.water.supply.draws().clone());
        self.water.supply.settle(&country.waters);
    }

    // ---- The month's turn --------------------------------------------------------------

    /// Reckons what everyone wants afresh, finds something better for those who go short,
    /// carries the towns' mains on, and tells of new shortages.
    pub(crate) fn water_new_month(&mut self, month: GameTime) {
        let Some(country) = self.watered() else { return };
        self.water_newcomers();
        self.lay_mains(&country, month);
        self.reckon_tanks();
        let users: Vec<WaterUser> = self.water.users.keys().copied().collect();
        for &user in &users {
            let old = self.water.users[&user].clone();
            let Some(asked) = self.asked_by(user) else {
                if let Some(draw) = old.draw {
                    self.water.supply.withdraw(draw);
                }
                self.water.users.remove(&user);
                continue;
            };
            if let Some(draw) = old.draw {
                self.water.supply.change(draw, asked.want);
            }
            self.water.users.get_mut(&user).expect("just read").want = asked.want;
        }
        self.water.supply.settle(&country.waters);
        for &user in &users {
            if self.water.users.get(&user).is_some_and(|u| self.goes_short(user, u)) {
                self.find_water(&country, user);
            }
        }
        // Finding one a source may have left another with less.
        self.water.supply.settle(&country.waters);
        let gone: Vec<TrainId> = self.water.tenders.keys().copied().filter(|t| self.line.railway.train_vehicles(*t).is_none()).collect();
        for train in gone {
            self.water.tenders.remove(&train);
        }
        self.tell_of_water(month);
    }

    /// Whether a user should look about for something better: it lacks a share of what it
    /// wants over the year, only looks and so may find things changed, or has no room to grow.
    fn goes_short(&self, user: WaterUser, has: &Supplied) -> bool {
        if has.draw.is_none() {
            return true;
        }
        let short = lacking(&has.want, &self.had_by(has)).mean() > has.want.mean() * self.rules.water.short_from as f32;
        let cramped = match user {
            WaterUser::Town(id) => {
                let people = self.towns.town(id).map_or(0.0, |t| t.population());
                self.people_supported(id).is_some_and(|n| n < people * self.rules.water.grows)
            }
            _ => false,
        };
        short || cramped
    }

    /// Towns past a size with a river, lake or wells that would do begin their waterworks,
    /// and those begun are finished in time. The town pays, which is not entered anywhere.
    fn lay_mains(&mut self, country: &Country, now: GameTime) {
        let r = self.rules.water.clone();
        let towns: Vec<TownId> = self.towns.towns().filter(|t| !t.abandoned && t.housed_for().is_none()).map(|t| t.id).collect();
        for id in towns {
            let people = self.towns.town(id).map_or(0.0, |t| t.population());
            match self.water.mains.get(&id) {
                None if people >= r.mains_people && self.mains_would_do(country, id) => {
                    // Not every town at once: each takes its own time about it.
                    let (least, most) = r.mains_days;
                    let days = least + u64::from(id.0).wrapping_mul(7_919).rem_euclid((most - least).max(1) as u64) as i64;
                    self.water.mains.insert(id, Mains::Laying(now + Span::days(days)));
                    self.note_of_town(id, |name| format!("{name} has voted to lay water mains, at its own cost."));
                }
                Some(Mains::Laying(ready)) if *ready <= now => {
                    self.water.mains.insert(id, Mains::Laid);
                    self.find_water(country, WaterUser::Town(id));
                    self.note_of_town(id, |name| format!("{name} has its water mains, and uses far more water than when it was carried."));
                }
                _ => {}
            }
        }
    }

    /// Whether a town's affairs are news to the company: it has a station there, or lives there.
    fn is_known(&self, town: TownId) -> bool {
        town == self.home_town || self.station_of(town).is_some()
    }

    fn note_of_town(&mut self, town: TownId, words: impl Fn(&str) -> String) {
        if self.is_known(town)
            && let Some(name) = self.towns.town(town).map(|t| t.name.clone())
        {
            self.note(words(&name));
        }
    }

    /// Each tank is to be kept filled at the rate engines emptied it last month, with some
    /// to spare.
    fn reckon_tanks(&mut self) {
        let r = &self.rules.water;
        let (least, most, spare, days) = (r.tank_least, r.tank_most, r.tank_spare, self.rules.days_per_month);
        for (t, tank) in &mut self.water.tanks {
            let want = (tank.taken / days * spare).clamp(least, most);
            tank.taken = 0.0;
            if let Some(user) = self.water.users.get_mut(&WaterUser::Tank(*t)) {
                user.want = ByMonth::steady(want as f32);
            }
        }
    }

    /// Tells of those who are short this month and were not when last looked at.
    fn tell_of_water(&mut self, now: GameTime) {
        let month = self.calendar().date(now).month;
        let from = self.rules.water.short_from;
        let users: Vec<WaterUser> = self.water.users.keys().copied().collect();
        for user in users {
            let has = &self.water.users[&user];
            // A business that has not built has it said among its reasons.
            if matches!(user, WaterUser::Works(_)) && has.draw.is_none() && self.asked_by(user).is_some_and(|a| !a.draws) {
                continue;
            }
            let share = self.share_in(has, month);
            let short = share < 1.0 - from;
            if short == has.told {
                continue;
            }
            self.water.users.get_mut(&user).expect("just read").told = short;
            if !short || self.tell_of_no_source(user) {
                continue;
            }
            let source = self.source_words(user);
            let percent = share * 100.0;
            match user {
                WaterUser::Town(id) => {
                    let people = self.towns.town(id).map_or(0.0, |t| t.population());
                    self.note_of_town(id, |name| {
                        format!("{name} is short of water: {source} gives {percent:.0}% of what its {people:.0} people want this month. No more can settle there until there is more.")
                    });
                }
                WaterUser::Works(site) => {
                    let name = self.site(site).name.clone();
                    self.note(format!("{name} is held back for want of water: {source} gives {percent:.0}% of what it could use this month."));
                }
                WaterUser::Tank(t) => {
                    let name = self.stations[t.index()].name.clone();
                    let what = if share <= 0.0 { "is not being filled".to_string() } else { format!("gets {percent:.0}% of what engines use") };
                    self.note(format!("The tank at {name} {what} this month: {source} is low or dry."));
                }
            }
        }
    }

    /// Tells of one who draws and has nothing in reach to draw on; false if it has.
    fn tell_of_no_source(&mut self, user: WaterUser) -> bool {
        if self.water.users.get(&user).is_none_or(|u| u.source.is_some()) {
            return false;
        }
        self.water.users.get_mut(&user).expect("just read").told = true;
        match user {
            WaterUser::Town(id) => self.note_of_town(id, |name| {
                format!("{name} is short of water: there is none in reach, and no more can settle there.")
            }),
            WaterUser::Works(site) => {
                let name = self.site(site).name.clone();
                self.note(format!("{name} is held back for want of water: there is none in reach."));
            }
            WaterUser::Tank(t) => {
                let name = self.stations[t.index()].name.clone();
                let reach = self.rules.water.tank_reach / 1000.0;
                self.note(format!("The tank at {name} stands empty: there is no water within {reach:.0} km of it."));
            }
        }
        true
    }

    /// The source a user has, for the middle of a sentence.
    fn source_words(&self, user: WaterUser) -> String {
        let source = self.water.users.get(&user).and_then(|u| u.source);
        source.map_or_else(|| "no source in reach".into(), |s| s.words())
    }

    // ---- What it comes to --------------------------------------------------------------

    /// What a user gets, or one that only looks could have.
    fn had_by(&self, has: &Supplied) -> ByMonth {
        let most = has.source.map_or(0.0, |s| s.most);
        has.draw.map_or(has.hoped, |d| at_most(&self.water.supply.given(d), most))
    }

    /// The share of what it wants that a user gets in a month.
    fn share_in(&self, has: &Supplied, month: u32) -> f64 {
        let want = f64::from(has.want.month(month));
        if want <= 0.0 { 1.0 } else { (f64::from(self.had_by(has).month(month)) / want).clamp(0.0, 1.0) }
    }

    fn month_now(&self) -> u32 {
        self.calendar().date(self.now()).month
    }

    /// The share of its plant a works has water for now, 0 to 1. All of it in a bare game.
    pub(crate) fn works_water(&self, site: SiteId) -> f64 {
        self.water.users.get(&WaterUser::Works(site)).map_or(1.0, |has| self.share_in(has, self.month_now()))
    }

    /// The share of a year's work a prospect would have water for, 0 to 1. All of it in a
    /// bare game.
    pub(crate) fn prospect_water(&self, site: SiteId) -> f64 {
        let has = self.water.users.get(&WaterUser::Works(site));
        has.map_or(1.0, |has| if has.want.mean() > 0.0 { (f64::from(self.had_by(has).mean()) / f64::from(has.want.mean())).clamp(0.0, 1.0) } else { 1.0 })
    }

    /// Why a business does not build, or its works does less than it could, for the list of
    /// its reasons.
    pub(crate) fn dry_words(&self, site: SiteId) -> String {
        let Some(has) = self.water.users.get(&WaterUser::Works(site)) else { return "short of water".into() };
        let Some(source) = has.source else {
            return format!("no water to be had within {:.0} km", self.rules.water.works_reach / 1000.0);
        };
        let had = self.had_by(has);
        let dry = months_named(|m| had.0[m] < has.want.0[m] * 0.5);
        if dry.is_empty() {
            format!("short of water: {} gives {:.0}% of what it could use", source.words(), self.prospect_water(site) * 100.0)
        } else {
            format!("short of water: {} gives less than half of what it could use in {dry}", source.words())
        }
    }

    /// The most people a town's water would support in its driest month, those who are there
    /// already among them. None if water is not counted there.
    fn people_supported(&self, town: TownId) -> Option<f64> {
        let r = &self.rules.water;
        let has = self.water.users.get(&WaterUser::Town(town))?;
        let country = self.country.as_ref()?;
        let head = f64::from(r.needs.town(1.0, self.has_mains(town)));
        let given = self.had_by(has);
        let spare = match (has.source, has.draw) {
            (Some(s), Some(_)) => self.water.supply.spare(&country.waters, s.from),
            _ => ByMonth::ZERO,
        };
        let least = (0..12).map(|m| given.0[m] + spare.0[m]).fold(f32::INFINITY, f32::min);
        Some(f64::from(least) / head)
    }

    /// Those who want to settle, less those the towns have no water for.
    pub(crate) fn held_to_water(&self, demand: &[MigrationDemand]) -> Vec<MigrationDemand> {
        let mut room: BTreeMap<TownId, u32> = BTreeMap::new();
        demand
            .iter()
            .map(|d| {
                let left = room.entry(d.to).or_insert_with(|| {
                    let people = self.towns.town(d.to).map_or(0.0, |t| t.population());
                    self.people_supported(d.to).map_or(u32::MAX, |n| (n - people).max(0.0) as u32)
                });
                let people = d.people.min(*left);
                *left -= people;
                MigrationDemand { people, ..*d }
            })
            .collect()
    }
}

/// Tanks and tenders.
impl Simulation {
    /// Whether anything runs into a terminal's tank this month.
    fn gives_now(&self, t: TerminalId) -> bool {
        let has = self.water.users.get(&WaterUser::Tank(t));
        has.is_some_and(|has| self.had_by(has).month(self.month_now()) > 0.0)
    }

    /// The tanks' hour: each fills, and one that engines empty faster than was reckoned is
    /// pumped harder. Crews that ran dry and have carried enough water go on.
    pub(crate) fn run_water(&mut self, now: GameTime) {
        if !self.is_in_country() {
            return;
        }
        let (full, most) = (self.rules.water.tank, self.rules.water.tank_most as f32);
        let month = self.month_now();
        let mut raised = false;
        let tanks: Vec<TerminalId> = self.water.tanks.keys().copied().collect();
        for t in tanks {
            let Some(has) = self.water.users.get(&WaterUser::Tank(t)) else { continue };
            let (want, gets, draw) = (has.want, self.had_by(has).month(month), has.draw);
            let tank = self.water.tanks.get_mut(&t).expect("listed");
            tank.level = (tank.level + f64::from(gets) / 24.0).min(full);
            let low = tank.level < full / 2.0 && want.month(month) < most && gets >= want.month(month);
            if let Some(draw) = draw.filter(|_| low) {
                let more = ByMonth(want.0.map(|w| (w * 2.0).min(most)));
                self.water.supply.change(draw, more);
                self.water.users.get_mut(&WaterUser::Tank(t)).expect("read above").want = more;
                raised = true;
            }
        }
        if raised && let Some(country) = self.watered() {
            self.water.supply.settle(&country.waters);
        }
        let ready: Vec<TrainId> = self.water.tenders.iter().filter(|(_, t)| t.dry_until.is_some_and(|at| at <= now)).map(|(id, _)| *id).collect();
        for train in ready {
            self.go_on_with_bailed_water(train);
        }
    }

    /// What a tank's pump and pipe cost a month, giving so many cubic metres a day. Water
    /// that runs there by itself costs only the pipe.
    fn tank_cost(&self, source: &Brought, daily: f64) -> Money {
        let r = &self.rules.water;
        let pipe = source.distance / 1000.0 * r.pipe_km_month;
        let hours = self.rules.days_per_month * 24.0;
        let pump = if source.carriage().by_gravity() {
            0.0
        } else {
            r.pump_month + source.carriage().power(daily as f32, &r.supply) * hours * r.pump_kwh
        };
        Money::dollars(pipe + pump)
    }

    /// Pays for the month's pumping.
    pub(crate) fn charge_tanks(&mut self) {
        let days = self.rules.days_per_month;
        let owed: Vec<(SiteId, Money)> = self
            .water
            .tanks
            .iter()
            .filter_map(|(t, tank)| {
                let source = self.water.users.get(&WaterUser::Tank(*t))?.source?;
                Some((self.stations.get(t.index())?.site, self.tank_cost(&source, tank.taken / days)))
            })
            .collect();
        for (site, cost) in owed {
            self.charge_for(cost, Category::Operating, About::Site(site));
        }
    }

    /// Cubic metres a train's tenders hold, and what it uses in a kilometre.
    fn tender_of(&self, train: TrainId) -> (f64, f64) {
        let r = &self.rules.water;
        let engines = self.consist(train).0.max(1.0);
        (engines * r.tender, engines * f64::from(r.needs.light_engine) / 1000.0)
    }

    fn tender_mut(&mut self, train: TrainId) -> &mut Tender {
        let full = self.tender_of(train).0;
        self.water.tenders.entry(train).or_insert(Tender { left: full, dry_until: None, waits: None })
    }

    /// Water boiled off by a train that has run so far. One that has none left stops where it
    /// can.
    pub(crate) fn burn_water(&mut self, train: TrainId, km: f64) {
        if !self.is_in_country() {
            return;
        }
        let used = km * self.tender_of(train).1;
        let hours = self.rules.water.bail_hours;
        let until = self.now() + Span((hours * 3600.0) as i64);
        let tender = self.tender_mut(train);
        tender.left = (tender.left - used).max(0.0);
        if tender.left > 0.0 || tender.dry_until.is_some() {
            return;
        }
        tender.dry_until = Some(until);
        let _ = self.line.order(train, Vec::new(), false);
        self.note(format!(
            "Train {} has run out of water on the line. Its crew are carrying some by the bucket, which will take about {hours:.0} hours.",
            train.0 + 1
        ));
    }

    fn go_on_with_bailed_water(&mut self, train: TrainId) {
        let bailed = self.rules.water.bailed.min(self.tender_of(train).0);
        let tender = self.tender_mut(train);
        tender.left = bailed;
        tender.dry_until = None;
        if let Some(wagons) = self.couplings.get(&train).copied() {
            let _ = self.line.order(train, vec![Order::GoTo(Destination::Couple(wagons))], false);
        } else if self.services.contains_key(&train) {
            let _ = self.apply_orders(train);
        }
    }

    /// Metres a train runs from a stop of its service to the next.
    fn leg_length(&self, train: TrainId, leg: usize) -> f64 {
        let service = &self.services[&train];
        let net = self.line.railway.network();
        let at = |i: usize| self.stations[service.stops[i % service.stops.len()].terminal.index()].at;
        let crow = at(leg).distance(at(leg + 1));
        // Where the railway cannot say, by the crow and a fifth.
        let Some(plan) = service.legs.get(leg).and_then(|l| l.plan.as_ref()) else { return crow * 1.2 };
        // How far along an edge the train reaches, the way it runs.
        let along = |held: &[(EdgeId, f64, f64)], pass: &EdgePass, length: f64| {
            let (_, a, b) = held.iter().find(|h| h.0 == pass.edge)?;
            Some(if pass.dir == Dir::Forward { *b } else { length - *a })
        };
        let run = plan.passes.iter().map(|pass| {
            let length = net.edge(pass.edge).map_or(0.0, |e| e.length());
            let from = if pass.enter <= 0.0 { along(&plan.starts, pass, length) } else { None };
            let to = if pass.clear.is_none() { along(&plan.stands, pass, length) } else { None };
            (to.unwrap_or(length) - from.unwrap_or(0.0)).max(0.0)
        });
        run.sum::<f64>().max(crow)
    }

    /// Kilometres from the stop a train is at to the first tank on its round that is being
    /// filled, or all the way round if none is.
    fn km_to_water(&self, train: TrainId) -> f64 {
        let service = &self.services[&train];
        let (stops, from) = (&service.stops, service.next);
        let mut metres = 0.0;
        for i in 0..stops.len() {
            metres += self.leg_length(train, (from + i) % stops.len());
            if self.gives_now(stops[(from + i + 1) % stops.len()].terminal) {
                break;
            }
        }
        metres / 1000.0
    }

    /// Fills the tender of a train that stands ready to leave its stop, and says whether it
    /// has the water to go. Always so in a bare game.
    pub(crate) fn takes_water(&mut self, train: TrainId, now: GameTime) -> bool {
        if !self.is_in_country() {
            return true;
        }
        let Some(service) = self.services.get(&train) else { return true };
        let here = service.stops[service.next].terminal;
        let (holds, a_km) = self.tender_of(train);
        let km = self.km_to_water(train);
        let need = km * a_km * (1.0 + self.rules.water.kept);
        // An engine may have been taken off, and its tender with it.
        let tender = self.tender_mut(train);
        tender.left = tender.left.min(holds);
        let room = holds - tender.left;
        let taken = self.water.tanks.get_mut(&here).map_or(0.0, |tank| {
            let taken = room.min(tank.level);
            tank.level -= taken;
            tank.taken += taken;
            taken
        });
        let tender = self.tender_mut(train);
        tender.left += taken;
        let left = tender.left;
        if left + 1e-9 >= need {
            tender.waits = None;
            return true;
        }
        let reach = |water: f64| water / a_km;
        let at = &self.stations[here.index()].name;
        let hopeless = need > holds;
        let words = if hopeless {
            format!("Its tender takes it {:.0} km, and it has {km:.0} km to run from {at} to the next water, with some to be kept back", reach(holds))
        } else {
            let tank = if self.gives_now(here) { "is still filling" } else { "is dry" };
            format!("It has water for {:.0} km and needs enough for {:.0}, and the tank at {at} {tank}", reach(left), reach(need))
        };
        let long = Span((self.rules.water.told_after * 3600.0) as i64);
        let at = at.clone();
        let tender = self.tender_mut(train);
        let thirst = tender.waits.get_or_insert(Thirst { since: now, told: false, words: String::new() });
        thirst.words = words;
        if !thirst.told && (hopeless || now - thirst.since >= long) {
            thirst.told = true;
            let words = thirst.words.clone();
            self.note(format!("Train {} has stood at {at} for want of water. {words}.", train.0 + 1));
        }
        false
    }

    /// What want of water has a train doing, if anything.
    pub(crate) fn thirst_of(&self, train: TrainId) -> Option<String> {
        let tender = self.water.tenders.get(&train)?;
        if let Some(until) = tender.dry_until {
            return Some(format!("Out of water; goes on at {}", self.calendar().time_of_day(until)));
        }
        // Kept from its stop: gone again as soon as it sets out.
        tender.waits.as_ref().map(|t| format!("Waiting for water. {}", t.words))
    }
}

/// What the game shows.
impl Simulation {
    /// Every town, works and tank that draws water, and every business that would, with
    /// where from, what each wants and gets, and what the railway pays for it. Empty in a
    /// bare game, where water is not counted, and until a loaded game's country is back.
    pub fn water(&self) -> WaterView {
        let mut view = WaterView { month: self.month_now(), ..WaterView::default() };
        if self.watered().is_none() {
            return view;
        }
        for (user, has) in &self.water.users {
            let Some(one) = self.water_use_view(*user, has) else { continue };
            match user {
                WaterUser::Town(_) => view.towns.push(one),
                WaterUser::Works(_) => view.works.push(one),
                WaterUser::Tank(_) => view.tanks.push(one),
            }
        }
        view
    }

    fn water_use_view(&self, user: WaterUser, has: &Supplied) -> Option<WaterUseView> {
        let country = self.country.as_ref()?;
        let (name, at) = match user {
            WaterUser::Town(id) => {
                let town = self.towns.town(id)?;
                (town.name.clone(), DVec2::new(town.centre().x, town.centre().z))
            }
            WaterUser::Works(site) => (self.site(site).name.clone(), self.site_at(site)),
            WaterUser::Tank(t) => (self.stations.get(t.index())?.name.clone(), self.stations[t.index()].at),
        };
        let given = self.had_by(has);
        let short = lacking(&has.want, &given);
        let tank = match user {
            WaterUser::Tank(t) => self.water.tanks.get(&t).map(|t| (t.level, self.rules.water.tank)),
            _ => None,
        };
        let source = has.source.map(|s| {
            let spare = self.water.supply.spare(&country.waters, s.from);
            self.source_view(&s, &has.want, at_most(&spare, s.most), short)
        });
        let a_month = match (user, has.source) {
            (WaterUser::Tank(_), Some(s)) => self.tank_cost(&s, f64::from(has.want.mean())),
            _ => Money::ZERO,
        };
        let supports = match user {
            WaterUser::Town(id) => self.people_supported(id),
            _ => None,
        };
        let limit = 1.0 - self.rules.water.short_from as f32;
        let dry = months_named(|m| given.0[m] < has.want.0[m] * limit);
        // A business that has not built yet only looks.
        let draws = if has.draw.is_none() { "Would draw on" } else { "Draws on" };
        let mut words = match has.source {
            None => "No water in reach.".to_string(),
            Some(s) if dry.is_empty() => format!("{draws} {}: enough all year.", s.words()),
            Some(s) => format!("{draws} {}: short in {dry}.", s.words()),
        };
        if let Some(n) = supports {
            words += &format!(" It supports {} people in its driest month.", crate::trains::thousands(n));
        }
        match user {
            WaterUser::Town(id) => match self.water.mains.get(&id) {
                Some(Mains::Laid) => words += " It has mains.",
                Some(Mains::Laying(ready)) => words += &format!(" It is laying mains, ready by {}.", self.calendar().date(*ready)),
                None => words += " Its water is carried.",
            },
            WaterUser::Tank(_) if a_month > Money::ZERO => words += &format!(" Pump and pipe cost {a_month} a month."),
            _ => {}
        }
        Some(WaterUseView {
            user,
            name,
            at,
            source,
            wanted: has.want.0,
            given: given.0,
            short: short.0,
            hoped: has.draw.is_none(),
            a_month,
            supports,
            mains: matches!(user, WaterUser::Town(id) if self.has_mains(id)),
            tank,
            words,
        })
    }

    fn source_view(&self, source: &Brought, want: &ByMonth, spare: ByMonth, short: ByMonth) -> WaterSourceView {
        let words = source.words();
        let dry = months_named(|m| short.0[m] > want.0[m] * self.rules.water.short_from as f32);
        let mut said = words[..1].to_uppercase() + &words[1..];
        if !dry.is_empty() {
            said += &format!("; short in {dry}");
        }
        WaterSourceView {
            kind: kind_of(source.from),
            at: source.at,
            distance: source.distance,
            lift: source.lift,
            by_gravity: source.carriage().by_gravity(),
            power_kw: source.carriage().power(want.mean(), &self.rules.water.supply),
            a_month: self.tank_cost(source, f64::from(want.mean())),
            spare: spare.0,
            short: short.0,
            words: said + ".",
        }
    }

    /// What water could be had at a place, best source first, after what is drawn already:
    /// for a player choosing where a terminal or a works should stand. Empty if there is
    /// none in reach, in a bare game, where water is not counted, and until a loaded game's
    /// country is back.
    pub fn water_sources(&self, at: DVec2, need: WaterNeed) -> Vec<WaterSourceView> {
        let Some(country) = self.watered() else { return Vec::new() };
        let r = &self.rules.water;
        let one_well = r.well_a_day as f32;
        let (daily, reach, well) = match need {
            WaterNeed::Town { people, mains } => {
                let reach = if mains { r.mains_reach } else { r.town_reach };
                (f64::from(r.needs.town(people as f32, mains)), reach, town_wells(mains))
            }
            WaterNeed::Works(site) => match self.sites.get(site.index()).map(|s| s.kind) {
                Some(SiteKind::Works(v)) => (self.works_wants(v).0, r.works_reach, one_well),
                _ => return Vec::new(),
            },
            WaterNeed::Tank => (r.tank_least, r.tank_reach, one_well),
            WaterNeed::Daily(daily) => (daily, r.works_reach, one_well),
        };
        let want = ByMonth::steady(daily.max(0.0) as f32);
        let found = self.sources_near(&country, at, &want, reach, well);
        found.into_iter().map(|(source, c)| self.source_view(&source, &want, c.spare, c.shortfall)).collect()
    }

    /// A town's water in a line, for its panel. Empty in a bare game.
    pub(crate) fn town_water_words(&self, town: TownId) -> String {
        let user = WaterUser::Town(town);
        let has = self.water.users.get(&user).filter(|_| self.country.is_some());
        has.and_then(|has| self.water_use_view(user, has)).map_or_else(String::new, |v| v.words)
    }
}
