//! Who the holders are: every lot's chain of title, from the first grant to any day.
//!
//! No owner is stored. A lot's history is worked out from its number, the seed, the
//! province's law and the year it was taken up, one thing after another, and stops at the
//! day asked for; so it is the same however and whenever it is asked. A settler takes the
//! land, farms it, borrows on it, sells it or dies; the estate passes to heirs as the
//! province's custom has it, divided lengthwise between them where that is the custom;
//! in bad years the bank forecloses; and a neighbour buys up the lot next door, after which
//! both lots have the same owner. What the simulation has done with a lot
//! ([`Holdings::convey`]) stops all that on the day it was done.
//!
//! [`Holdings::claims`] asks this of everybody along a line, and says what each stands to
//! lose, what they would let a railway have, and for about how much. These are facts to
//! put before the player: the dealing and the money are the simulation's, which keeps a
//! [`Dealing`] for each one begun.
use glam::DVec2;
use logistically_core::{Money, PartyId, Rng};
use serde::{Deserialize, Serialize};

use crate::holdings::{Histories, Holder, Holding, Holdings, LotId, LotKind, When};
use crate::provinces::{Compulsion, Inheritance, shape};

/// Every tunable number of the owners. All are judgement unless marked.
#[derive(Clone, PartialEq, Debug)]
pub struct Rules {
    // Lives.
    /// Ages at which people take up or buy land, least and most.
    pub starts: (f64, f64),
    /// Chance of dying within a year at forty, and how fast it grows with each year of age.
    pub death_at_forty: f64,
    pub death_growth: f64,
    /// Years an estate is in the hands of executors, least and most.
    pub probate: (f64, f64),
    /// Metres across below which a lot is not divided again. The rule in New France from
    /// 1745 was an arpent and a half, 88 m (source); later custom went lower.
    pub narrowest: f64,
    /// Chance that one heir keeps the land whole where the shares are equal.
    pub heir_keeps: f64,

    // Dealings between owners, as chances within a year.
    pub sale: f64,
    /// Chance that whoever buys or inherits borrows on the land to do it.
    pub borrows: f64,
    pub foreclosed: f64,
    pub foreclosed_bad_year: f64,
    /// Years of hard times, first and last. Recalled: the panics of 1837, 1857, 1873 and
    /// 1893 and what followed. The simulation's own hard times are not known here.
    pub bad_years: Vec<(i32, i32)>,
    /// Years a bank keeps what it has foreclosed on, at most.
    pub bank_keeps: f64,
    /// Bought by whoever has the lot next to it; and by a land company.
    pub joined: f64,
    pub company_buys: f64,

    // Worth.
    /// Dollars a hectare for middling farmland with its buildings. Source: $18.26 an acre,
    /// the census of the United States for 1870.
    pub farm: f64,
    /// Dollars a hectare that a town of a thousand people adds at its edge.
    pub by_town: f64,
    /// Share added where a station draws at full strength.
    pub by_station: f64,
    /// Years in which about two thirds of a holding is cleared and built on.
    pub clearing: f64,
    /// Share of its worth that a part cut off from the rest of its holding loses.
    pub cut_off: f64,
    /// Square metres below which a part cut off is worth nothing to its owner.
    pub useless: f64,

    // Tempers.
    /// Share of owners who will hold out, and of buyers who live elsewhere.
    pub holdouts: f64,
    pub absentees: f64,
    /// How far askings vary either way about what is usual.
    pub vary: f64,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            starts: (22.0, 46.0),
            death_at_forty: 0.010,
            death_growth: 0.062,
            probate: (0.6, 1.4),
            narrowest: 58.0,
            heir_keeps: 0.65,
            sale: 0.022,
            borrows: 0.4,
            foreclosed: 0.004,
            foreclosed_bad_year: 0.045,
            bad_years: vec![(1837, 1842), (1857, 1859), (1873, 1878), (1893, 1897)],
            bank_keeps: 3.0,
            joined: 0.006,
            company_buys: 0.0015,
            farm: 45.0,
            by_town: 260.0,
            by_station: 0.5,
            clearing: 15.0,
            cut_off: 0.35,
            useless: 10_000.0,
            holdouts: 0.1,
            absentees: 0.15,
            vary: 0.2,
        }
    }
}

/// Somebody who owns land.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    pub born: i32,
    /// Children living who would inherit.
    pub heirs: u32,
    pub temper: Temper,
    /// Whether there is a mortgage on the land.
    pub owes: bool,
}

impl Person {
    pub fn age(&self, on: When) -> i32 {
        on.year - self.born
    }
}

/// How somebody is to deal with, whatever the day.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Temper {
    Easy,
    Holdout,
    /// Lives elsewhere, and is dealt with by letter.
    Absentee,
}

/// Whoever has title to a piece of land.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Owner {
    /// Public land, at the province's price.
    Crown,
    Person(Person),
    /// Somebody who has died, whose land is with executors until a day.
    Estate { of: Person, until: When },
    /// A bank that has foreclosed.
    Bank(String),
    LandCompany(String),
    /// Set apart, by its place in [`Holdings::blocks`].
    Reserve(u32),
    /// Somebody the simulation knows.
    Party(PartyId),
}

/// How an owner came by a piece of land.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum How {
    /// From the public domain, or set apart from it.
    Granted,
    Bought,
    /// The last owner died, and the executors have it.
    Died,
    /// Whole, from the estate.
    Inherited,
    /// A strip of it, divided among the heirs.
    Divided,
    Foreclosed,
    /// Bought by whoever already had the lot beside it.
    Joined,
    /// By the simulation's doing.
    Conveyed,
}

/// One step in a chain of title.
#[derive(Clone, PartialEq, Debug)]
pub struct Step {
    pub on: When,
    pub how: How,
    pub to: Owner,
}

/// A lot, or a strip of one that has been divided, with its chain of title.
#[derive(Clone, PartialEq, Debug)]
pub struct Title {
    /// The lot's number, or the strip's.
    pub id: LotId,
    /// The part of the lot's width this is, from one side to the other, 0 to 1.
    pub part: (f64, f64),
    /// The first grant first. Empty for land that was never granted.
    pub steps: Vec<Step>,
}

impl Title {
    pub fn owner(&self) -> Owner {
        self.steps.last().map_or(Owner::Crown, |s| s.to.clone())
    }
}

impl LotId {
    /// A strip of a divided lot, counted from 1.
    fn strip(self, number: u64) -> LotId {
        LotId(self.0 | number << 56)
    }

    /// The whole lot a strip is of.
    pub fn undivided(self) -> LotId {
        LotId(self.0 & ((1 << 56) - 1))
    }
}

/// What an owner is like to deal with on a day.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Disposition {
    /// Wants the railway, and will let it through cheaply.
    Glad,
    Fair,
    Holdout,
    Absentee,
    /// Cannot sell until probate ends.
    Probate,
    /// A bank that wants its money back.
    Seller,
    /// A company that would sooner have shares than cash.
    WantsShares,
    /// A government, at a set price.
    SetPrice,
    /// Lets nobody through.
    Closed,
    /// Somebody of the simulation's own: it knows best.
    Known,
}

/// A right to run a railway over land.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Right {
    /// The strip outright.
    Sale,
    /// The use of the strip for ever; the land stays the owner's.
    Way,
    /// The use of the strip by the year.
    Lease,
    /// The whole holding, for an owner who would sooner go than be cut in two.
    Whole,
}

/// What an owner would take for a right.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Offer {
    pub right: Right,
    /// The asking figure as a multiple of what the strip is worth with what its loss takes
    /// from the rest; of the whole holding's worth for `Right::Whole`; and each year for a
    /// lease.
    pub multiple: f64,
    pub figure: Money,
    /// Days the dealing is likely to take.
    pub days: f64,
}

/// One owner along a line, and what the line means to them.
#[derive(Clone, PartialEq, Debug)]
pub struct Claim {
    /// The holding, or the strip of it that this owner has.
    pub holding: Holding,
    pub owner: Owner,
    pub how: Option<How>,
    pub since: Option<When>,
    pub disposition: Disposition,
    /// Metres of the line inside it, square metres wanted, and metres along the line to
    /// where it begins.
    pub length: f64,
    pub area: f64,
    pub first: f64,
    /// Square metres of each part left, the largest first: more than one is a holding cut
    /// in two.
    pub left: Vec<f64>,
    /// What the whole holding is worth to its owner, and the strip wanted.
    pub worth: Money,
    pub strip_worth: Money,
    /// What the rest loses by being cut up.
    pub severance: Money,
    /// The rights on offer, cheapest first. None if the owner will not deal.
    pub offers: Vec<Offer>,
    /// What it would come to if the province let the railway take the strip, if it does.
    pub compelled: Option<Offer>,
}

/// Everybody along a line.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Claims {
    /// In the order the line meets them.
    pub claims: Vec<Claim>,
    /// Metres of the line in unsurveyed country, and over water and strand. Both are public.
    pub unsurveyed: f64,
    pub water: f64,
}

impl Claims {
    /// Metres of the whole line.
    pub fn length(&self) -> f64 {
        self.claims.iter().map(|c| c.length).sum::<f64>() + self.unsurveyed + self.water
    }
}

/// How far a dealing has gone.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Stage {
    Asked,
    Refused,
    /// The owner is bound to deal at the figure until a day.
    Option { until: When },
    /// Before the arbitrators.
    Compelled,
    /// The railway has its right.
    Done,
}

/// A dealing the simulation has begun: saved with the game, and kept by the simulation.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Dealing {
    pub lot: LotId,
    pub with: PartyId,
    pub right: Right,
    pub figure: Money,
    pub stage: Stage,
    pub since: When,
}

const GIVEN: &[&str] = &[
    "Abel", "Ada", "Agnes", "Albert", "Alma", "Amos", "Anna", "Asa", "Caleb", "Clara", "Cora", "Daniel", "David", "Edith", "Eli",
    "Ellen", "Emil", "Esther", "Etta", "Ezra", "Felix", "Flora", "George", "Hannah", "Henry", "Hugh", "Ida", "Isaac", "Jacob",
    "James", "Jane", "John", "Joseph", "Julia", "Laura", "Levi", "Louis", "Lucy", "Martha", "Martin", "Mary", "Moses", "Nathan",
    "Nels", "Nora", "Olive", "Oscar", "Paul", "Peter", "Rachel", "Rose", "Ruth", "Samuel", "Sarah", "Silas", "Simon", "Susan",
    "Thomas", "Walter", "William",
];
const FAMILY: &[&str] = &[
    "Abbott", "Archer", "Barlow", "Beaulieu", "Becker", "Bell", "Bergstrom", "Boucher", "Brandt", "Burke", "Caron", "Carver",
    "Clarke", "Cote", "Crane", "Dahl", "Dawson", "Doyle", "Dubois", "Ellis", "Fischer", "Fletcher", "Fournier", "Gagnon", "Gibson",
    "Graham", "Hale", "Hansen", "Harper", "Hoffman", "Ingram", "Jensen", "Keller", "Kerr", "Lambert", "Larsen", "Lavoie", "Lowe",
    "Marsh", "McKay", "Mercer", "Moreau", "Murray", "Nash", "Nolan", "Olsen", "Parker", "Pelletier", "Pruitt", "Quinn", "Reid",
    "Rowan", "Schmidt", "Shaw", "Stone", "Tanner", "Thibault", "Turner", "Voss", "Walsh", "Weaver", "Wells", "Whitman", "Yates",
];
const BANKS: &[&str] = &["Farmers' Bank", "Merchants' Bank", "Provident Bank", "Planters' and Drovers' Bank", "Union Savings Bank"];
const COMPANIES: &[&str] = &["Valley Land Company", "Western Land and Loan", "Prairie Improvement Company", "Dominion Estates", "River Land Company"];

fn any(rng: &mut Rng, of: &[&str]) -> String {
    of[rng.below(of.len())].to_string()
}

fn between(rng: &mut Rng, range: (f64, f64)) -> f64 {
    rng.range(range.0, range.1)
}

/// Somebody alive in the course of a chain of title, with the day they will die on.
struct Life {
    person: Person,
    dies: f64,
}

impl Rules {
    fn life(&self, rng: &mut Rng, family: Option<&str>, at: f64, age: f64, absentees: f64) -> Life {
        let name = format!("{} {}", any(rng, GIVEN), family.map_or_else(|| any(rng, FAMILY), str::to_string));
        // Gompertz's law of mortality, from the age already reached.
        let at_birth = self.death_at_forty * (-40.0 * self.death_growth).exp();
        let end = (((self.death_growth * age).exp() - (1.0 - rng.unit()).ln() * self.death_growth / at_birth).ln() / self.death_growth).min(97.0);
        let most = ((end - 23.0) / 3.0).clamp(0.0, 7.0);
        let heirs = (most * rng.unit().sqrt()).round() as u32;
        let temper = rng.unit();
        let temper = if temper < self.holdouts {
            Temper::Holdout
        } else if temper < self.holdouts + absentees {
            Temper::Absentee
        } else {
            Temper::Easy
        };
        let owes = rng.chance(self.borrows);
        Life { person: Person { name, born: (at - age).floor() as i32, heirs, temper, owes }, dies: at + (end - age).max(0.05) }
    }

    fn hard(&self, year: i32) -> bool {
        self.bad_years.iter().any(|(from, to)| (*from..=*to).contains(&year))
    }
}

/// What a lot's history depends on besides chance.
struct Case<'a> {
    rules: &'a Rules,
    custom: Inheritance,
    /// Metres across, if it can be divided lengthwise.
    width: Option<f64>,
    /// The owner of the lot next door on a day and after, if that lot may buy this one.
    beside: &'a dyn Fn(When) -> Vec<Step>,
}

/// Follows a chain of title from its last step to a day. Strips made on the way are followed
/// too; each is given the number that `strips` has come to.
fn follow(case: &Case, rng: &mut Rng, mut title: Title, mut life: Life, until: When, stop: &dyn Fn(LotId) -> Option<When>, out: &mut Vec<Title>) {
    let rules = case.rules;
    let end = stop(title.id).map_or(until, |s| s.min(until));
    // Whatever happens on the last day itself has happened.
    let push = |title: &mut Title, at: f64, how: How, to: Owner| {
        let on = When::from_years(at);
        let in_time = if end == until { on <= end } else { on < end };
        if in_time {
            title.steps.push(Step { on, how, to });
        }
        in_time
    };
    let mut at = title.steps.last().map_or(0.0, |s| s.on.years());
    loop {
        // The first thing to befall this owner while alive.
        let mut met: Option<(f64, How)> = None;
        let mut year = at.floor() as i32 + 1;
        while f64::from(year) < life.dies && met.is_none() {
            let day = f64::from(year) + rng.unit() * 0.999;
            let draw = rng.unit();
            let foreclosed = if !life.person.owes { 0.0 } else if rules.hard(year) { rules.foreclosed_bad_year } else { rules.foreclosed };
            let joined = foreclosed + rules.joined;
            let company = joined + rules.company_buys;
            if draw < company + rules.sale {
                met = Some((day, if draw < foreclosed { How::Foreclosed } else if draw < joined { How::Joined } else if draw < company { How::Granted } else { How::Bought }));
            }
            // No need to look past the day asked for.
            if year > until.year {
                break;
            }
            year += 1;
        }
        let new = |rng: &mut Rng, at: f64| {
            let age = between(rng, rules.starts);
            rules.life(rng, None, at, age, rules.absentees)
        };
        match met.filter(|m| m.0 < life.dies) {
            Some((day, How::Foreclosed)) => {
                if !push(&mut title, day, How::Foreclosed, Owner::Bank(any(rng, BANKS))) {
                    break;
                }
                at = day + rng.range(0.3, rules.bank_keeps);
                life = new(rng, at);
            }
            Some((day, How::Joined)) => {
                let steps = (case.beside)(When::from_years(day));
                let Some(first) = steps.first() else {
                    // Nobody next door to buy it: it goes to a stranger.
                    at = day;
                    life = new(rng, at);
                    if !push(&mut title, at, How::Bought, Owner::Person(life.person.clone())) {
                        break;
                    }
                    continue;
                };
                if push(&mut title, day, How::Joined, first.to.clone()) {
                    for step in &steps[1..] {
                        push(&mut title, step.on.years() + 1e-4, step.how, step.to.clone());
                    }
                }
                break;
            }
            // A land company, for some years.
            Some((day, How::Granted)) => {
                if !push(&mut title, day, How::Bought, Owner::LandCompany(any(rng, COMPANIES))) {
                    break;
                }
                at = day + rng.range(3.0, 25.0);
                life = new(rng, at);
            }
            Some((day, _)) => {
                at = day;
                life = new(rng, at);
            }
            None => {
                if f64::from(year) < life.dies && year > until.year {
                    break;
                }
                let over = life.dies + between(rng, rules.probate);
                let estate = Owner::Estate { of: life.person.clone(), until: When::from_years(over) };
                if !push(&mut title, life.dies, How::Died, estate) {
                    break;
                }
                at = over;
                let family = life.person.name.split_once(' ').map_or("", |n| n.1).to_string();
                let born = life.person.born;
                let oldest = (at - f64::from(born) - 26.0).clamp(18.0, 62.0);
                let child = |rng: &mut Rng, nth: usize| rules.life(rng, Some(&family), at, (oldest - 2.5 * nth as f64).max(16.0), 0.5 * rules.absentees);
                let heirs = life.person.heirs as usize;
                let width = case.width.map(|w| w * (title.part.1 - title.part.0));
                let strips = width.map_or(1, |w| ((w / rules.narrowest) as usize).min(heirs).min(8));
                if case.custom == Inheritance::Divided && strips > 1 && title.id == title.id.undivided() {
                    for n in 0..strips {
                        let mut rng = rng.fork(n as u64);
                        let life = child(&mut rng, n);
                        let mut strip = Title {
                            id: title.id.strip(n as u64 + 1),
                            part: (n as f64 / strips as f64, (n + 1) as f64 / strips as f64),
                            steps: title.steps.clone(),
                        };
                        if !push(&mut strip, at, How::Divided, Owner::Person(life.person.clone())) {
                            // Still with the executors, and whole.
                            break;
                        }
                        follow(case, &mut rng, strip, life, until, stop, out);
                        if n + 1 == strips {
                            return;
                        }
                    }
                    break;
                }
                let kept = heirs > 0 && (case.custom != Inheritance::EqualShares || rng.chance(rules.heir_keeps));
                if kept {
                    life = child(rng, 0);
                    // Buying out the others is done with borrowed money.
                    life.person.owes |= heirs > 1 && case.custom == Inheritance::EqualShares;
                    if !push(&mut title, at, How::Inherited, Owner::Person(life.person.clone())) {
                        break;
                    }
                    continue;
                }
                life = new(rng, at);
            }
        }
        if !push(&mut title, at, How::Bought, Owner::Person(life.person.clone())) {
            break;
        }
    }
    out.push(title);
}

impl Holdings {
    /// The chain of title to a lot up to a day: one for the whole lot, or one for each
    /// strip if it has been divided by then. Days after the year the country stands at are
    /// answered as if nobody took up any more land.
    pub fn title(&self, holding: &Holding, on: When, rules: &Rules) -> Vec<Title> {
        self.title_with(holding, on, rules, &mut Histories::new())
    }

    fn title_with(&self, holding: &Holding, on: When, rules: &Rules, known: &mut Histories) -> Vec<Title> {
        let lot = holding.id.undivided();
        let whole = |steps| vec![Title { id: lot, part: (0.0, 1.0), steps }];
        if let Holder::Reserve(i) = holding.holder {
            let since = When::start_of(holding.taken.unwrap_or(0));
            return whole(if since <= on { vec![Step { on: since, how: How::Granted, to: Owner::Reserve(i) }] } else { Vec::new() });
        }
        let settled = self.settled(holding, known);
        let deeds: Vec<(Holder, When)> = self.conveyed(lot).iter().copied().filter(|d| d.1 <= on).collect();
        let first_deed = deeds.first().map(|d| d.1);
        let mut titles = whole(Vec::new());
        // A land company's block was the company's before any settler's.
        if let Some(i) = self.blocks().iter().position(|b| !b.reserve && b.contains(holding.middle())) {
            let since = When::start_of(self.blocks()[i].year);
            if since <= on && settled.is_none_or(|y| y >= since.year) && first_deed.is_none_or(|d| since < d) {
                titles[0].steps.push(Step { on: since, how: How::Granted, to: Owner::LandCompany(COMPANIES[i % COMPANIES.len()].to_string()) });
            }
        }
        if let Some(year) = settled {
            titles = self.since_settled(holding, titles.remove(0), f64::from(year), first_deed, on, rules, None, true);
        }
        for (k, (to, when)) in deeds.iter().enumerate() {
            // What went before is told by the first strip, if it had been divided.
            let mut steps = titles.swap_remove(0).steps;
            steps.retain(|s| s.on < *when || matches!(s.how, How::Conveyed));
            let title = |steps| Title { id: lot, part: (0.0, 1.0), steps };
            let next = deeds.get(k + 1).map(|d| d.1);
            let owner = match to {
                Holder::Settler => {
                    titles = self.since_settled(holding, title(steps), when.years(), next, on, rules, Some(k as u64), false);
                    continue;
                }
                Holder::Crown => Owner::Crown,
                Holder::LandCompany(i) => Owner::LandCompany(COMPANIES[*i as usize % COMPANIES.len()].to_string()),
                Holder::Reserve(i) => Owner::Reserve(*i),
                Holder::Party(party) => Owner::Party(*party),
            };
            steps.push(Step { on: *when, how: How::Conveyed, to: owner });
            titles = vec![title(steps)];
        }
        // A strip that the simulation has dealt with by itself.
        for title in &mut titles {
            if title.id != lot {
                for (to, when) in self.conveyed(title.id).iter().filter(|d| d.1 <= on) {
                    let owner = match to {
                        Holder::Party(party) => Owner::Party(*party),
                        Holder::Reserve(i) => Owner::Reserve(*i),
                        _ => Owner::Crown,
                    };
                    title.steps.push(Step { on: *when, how: How::Conveyed, to: owner });
                }
            }
        }
        titles
    }

    /// A chain of title from the day a settler has the land.
    #[allow(clippy::too_many_arguments)]
    fn since_settled(&self, holding: &Holding, mut title: Title, from: f64, stop: Option<When>, on: When, rules: &Rules, again: Option<u64>, first: bool) -> Vec<Title> {
        let lot = title.id;
        let mut rng = Rng::new(self.seed() ^ 0x6F77_6E65_7273).fork(lot.whole_number()).fork(again.map_or(0, |k| k + 1));
        // The day in the year it was taken; a deed gives its own.
        let from = if first { from + rng.unit() * 0.999 } else { from };
        let begun = When::from_years(from);
        if begun > on || (first && stop.is_some_and(|s| begun >= s)) {
            return vec![title];
        }
        let age = between(&mut rng, rules.starts);
        let life = rules.life(&mut rng, None, from, age, 0.3 * rules.absentees);
        title.steps.push(Step { on: begun, how: if !first { How::Conveyed } else if title.steps.is_empty() { How::Granted } else { How::Bought }, to: Owner::Person(life.person.clone()) });
        let province = &self.provinces().all()[holding.province.0 as usize];
        let width = match holding.kind {
            LotKind::LongLot { .. } => Some(self.rules().lot_width),
            _ => None,
        };
        let beside = |day: When| -> Vec<Step> {
            // Of two lots side by side only the one taken up first may buy the other, so
            // that neither history waits upon the other's.
            let Some(other) = first.then(|| lot.partner(holding.kind)).flatten().filter(|o| self.turn_of(*o) < self.turn_of(lot)) else { return Vec::new() };
            let Some(next) = self.lot(other) else { return Vec::new() };
            let mut known = Histories::new();
            let Some(year) = self.settled(&next, &mut known) else { return Vec::new() };
            let blank = Title { id: other, part: (0.0, 1.0), steps: Vec::new() };
            let titles = self.since_settled(&next, blank, f64::from(year), None, on, rules, None, true);
            let steps = &titles[0].steps;
            let Some(k) = steps.iter().rposition(|s| s.on <= day).filter(|k| matches!(steps[*k].to, Owner::Person(_))) else { return Vec::new() };
            // When the neighbour's own land is divided, this goes whole to the first of the heirs.
            steps[k..].iter().map(|s| Step { how: if s.how == How::Divided { How::Inherited } else { s.how }, ..s.clone() }).collect()
        };
        let case = Case { rules, custom: province.policies.inheritance, width, beside: &beside };
        let mut out = Vec::new();
        let stops = |id: LotId| [stop, if id == lot { None } else { self.conveyed(id).first().map(|d| d.1) }].into_iter().flatten().min();
        follow(&case, &mut rng, title, life, on, &stops, &mut out);
        out
    }

    /// Who has a place on a day, and how they came by it. `None` where there is no lot.
    pub fn owner_at(&self, at: DVec2, on: When, rules: &Rules) -> Option<Title> {
        let holding = self.at(at)?;
        self.divided(&holding, on, rules, &mut Histories::new()).into_iter().find(|(h, _)| h.contains(at)).map(|t| t.1)
    }

    /// Every holding that meets a rectangle on a day with its title, divided lots strip by
    /// strip.
    pub fn owned_within(&self, low: DVec2, high: DVec2, on: When, rules: &Rules) -> Vec<(Holding, Title)> {
        let mut known = Histories::new();
        self.within(low, high).iter().flat_map(|h| self.divided(h, on, rules, &mut known)).collect()
    }

    /// A holding cut into the strips it has been divided into by a day.
    fn divided(&self, holding: &Holding, on: When, rules: &Rules, known: &mut Histories) -> Vec<(Holding, Title)> {
        let titles = self.title_with(holding, on, rules, known);
        if titles.len() == 1 {
            return titles.into_iter().map(|t| (holding.clone(), t)).collect();
        }
        let across = holding.depth.perp();
        let (low, high) = holding.outline.iter().map(|p| p.dot(across)).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
        titles
            .into_iter()
            .filter_map(|title| {
                let line = |share: f64| across * (low + (high - low) * share);
                let ring = shape::clip(&shape::clip(&holding.outline, line(title.part.0), across), line(title.part.1), -across);
                (shape::area(&ring) >= shape::NOTHING).then(|| (Holding { id: title.id, outline: ring, ..holding.clone() }, title))
            })
            .collect()
    }

    /// What a hectare is worth to whoever has it, dollars: raw land at the public price, and
    /// more as it is cleared, near a town and near a station.
    pub fn worth_per_hectare(&self, holding: &Holding, on: When, rules: &Rules) -> f64 {
        let price = self.provinces().all()[holding.province.0 as usize].policies.land_price.as_dollars();
        let Some(taken) = holding.taken.filter(|_| holding.holder != Holder::Crown) else { return price };
        let [good, town, drawn] = self.standing_at(holding.middle());
        let cleared = if holding.holder == Holder::Settler { 1.0 - (-(on.years() - f64::from(taken)).max(0.0) / rules.clearing).exp() } else { 0.0 };
        let farm = rules.farm * (0.4 + 1.2 * good);
        (price + (farm - price).max(0.0) * cleared + rules.by_town * town) * (1.0 + rules.by_station * drawn.min(1.0))
    }

    /// Everybody along a line of a given width on a day: what is wanted of each, what it
    /// does to them, what they would let the railway have and for how much. Cheap enough to
    /// ask again each time the line moves.
    pub fn claims(&self, line: &[DVec2], width: f64, on: When, rules: &Rules) -> Claims {
        let mut known = Histories::new();
        let passage = self.passage(line, width);
        let mut out = Claims { claims: Vec::new(), unsurveyed: passage.unsurveyed, water: passage.water };
        for taking in passage.takings {
            let strips = self.divided(&taking.holding, on, rules, &mut known);
            let whole = strips.len() == 1;
            for (holding, title) in strips {
                let (length, area, first, left) = if whole {
                    (taking.length, taking.area, taking.first, taking.left.clone())
                } else {
                    let Some(part) = crate::holdings::taken_from(&holding.outline, line, width) else { continue };
                    part
                };
                out.claims.push(self.claim(holding, &title, length, area, first, left, on, rules));
            }
        }
        out.claims.sort_by(|a, b| a.first.total_cmp(&b.first).then(a.holding.id.cmp(&b.holding.id)));
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn claim(&self, holding: Holding, title: &Title, length: f64, area: f64, first: f64, left: Vec<f64>, on: When, rules: &Rules) -> Claim {
        let owner = title.owner();
        let policies = &self.provinces().all()[holding.province.0 as usize].policies;
        let public = owner == Owner::Crown;
        let hectare = if public { policies.land_price.as_dollars() } else { self.worth_per_hectare(&holding, on, rules) } * 1e-4;
        let strip = hectare * area;
        let lost: f64 = left.iter().skip(1).map(|a| if *a < rules.useless { *a } else { rules.cut_off * a }).sum::<f64>()
            + left.first().filter(|a| **a < rules.useless).copied().unwrap_or(0.0);
        let severance = if public { 0.0 } else { hectare * lost };
        let whole = hectare * holding.area();
        let mut rng = Rng::new(self.seed() ^ 0x6465_616C).fork(holding.id.0).fork(title.steps.len() as u64);
        let vary = 1.0 + rules.vary * rng.range(-1.0, 1.0);
        let drawn = self.standing_at(holding.middle())[2];
        let disposition = match &owner {
            Owner::Crown => Disposition::SetPrice,
            Owner::Reserve(i) => if self.blocks()[*i as usize].admits_way { Disposition::Fair } else { Disposition::Closed },
            Owner::Bank(_) => Disposition::Seller,
            Owner::LandCompany(_) => Disposition::WantsShares,
            Owner::Party(_) => Disposition::Known,
            Owner::Estate { .. } => Disposition::Probate,
            Owner::Person(p) => match p.temper {
                Temper::Holdout => Disposition::Holdout,
                Temper::Absentee => Disposition::Absentee,
                // The nearer a station, the more of them see what it is worth to them.
                Temper::Easy if rng.chance(0.25 + 0.6 * drawn.min(1.0)) => Disposition::Glad,
                Temper::Easy => Disposition::Fair,
            },
        };
        // Multiples for the strip, a way over it and a year's lease; and days to agree.
        let wait = if let Owner::Estate { until, .. } = &owner { 366.0 * (until.years() - on.years()).max(0.0) } else { 0.0 };
        let (sale, way, lease, days) = match disposition {
            Disposition::Glad => (Some(1.1), Some(0.5), Some(0.06), 20.0),
            Disposition::Fair => (Some(1.5), Some(0.8), Some(0.09), 40.0),
            // Some will name a figure and some will not hear of it.
            Disposition::Holdout => (rng.chance(0.6).then_some(3.5), None, None, 180.0),
            Disposition::Absentee => (Some(1.3), Some(0.8), Some(0.08), 120.0),
            Disposition::Probate => (Some(1.4), Some(0.9), None, 30.0 + wait),
            Disposition::Seller => (Some(1.0), None, None, 25.0),
            Disposition::WantsShares => (Some(1.25), Some(0.5), None, 60.0),
            // A government asks its price for the land and nothing for a way over it.
            Disposition::SetPrice => (Some(1.0), Some(0.0), None, 30.0),
            Disposition::Closed | Disposition::Known => (None, None, None, 0.0),
        };
        let vary = if disposition == Disposition::SetPrice { 1.0 } else { vary };
        let days = days * vary;
        let base = strip + severance;
        let offer = |right, multiple: f64, of: f64| Offer { right, multiple: multiple * vary, figure: Money::dollars(multiple * vary * of), days };
        let mut offers: Vec<Offer> = [(Right::Lease, lease), (Right::Way, way), (Right::Sale, sale)].into_iter().filter_map(|(right, m)| m.map(|m| offer(right, m, base))).collect();
        // Rather than keep the pieces some would sell the lot.
        if let Some(sale) = sale.filter(|_| lost + area > 0.3 * holding.area() || matches!(disposition, Disposition::Seller | Disposition::WantsShares)) {
            offers.push(offer(Right::Whole, 0.5 + 0.5 * sale, whole));
        }
        let compelled = policies.compulsion.filter(|_| !public && !matches!(disposition, Disposition::Closed | Disposition::Known)).map(|c: Compulsion| {
            // Arbitrators who count the benefit set it against what the rest loses.
            let figure = c.award * strip + if c.counts_benefit { 0.5 } else { 1.0 } * severance;
            Offer { right: Right::Sale, multiple: figure / base.max(1e-9), figure: Money::dollars(figure), days: 30.4 * c.months }
        });
        let last = title.steps.last();
        Claim {
            how: last.map(|s| s.how),
            since: last.map(|s| s.on),
            holding,
            owner,
            disposition,
            length,
            area,
            first,
            left,
            worth: Money::dollars(whole),
            strip_worth: Money::dollars(strip),
            severance: Money::dollars(severance),
            offers,
            compelled,
        }
    }
}
