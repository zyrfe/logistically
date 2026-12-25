//! What a government does about land and railways, as plain data. The simulation acts on it.
use logistically_core::{Money, Rng};
use serde::{Deserialize, Serialize};

/// How a government has its land laid out for holding.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum LandSystem {
    /// Narrow lots from the rivers and lakes, and behind them more of the same in ranges
    /// along ruled roads.
    LongLots,
    /// Square townships of 36 sections.
    Sections,
    /// Holdings of any shape, taken first and described afterwards (metes and bounds).
    Irregular,
    /// Long lots along the first rivers, and sections behind them.
    LongLotsThenSections,
}

impl LandSystem {
    /// Whether river banks are divided into long lots.
    pub fn fronts_rivers(self) -> bool {
        matches!(self, LandSystem::LongLots | LandSystem::LongLotsThenSections)
    }

    pub fn name(self) -> &'static str {
        match self {
            LandSystem::LongLots => "Long lots",
            LandSystem::Sections => "Sections",
            LandSystem::Irregular => "Metes and bounds",
            LandSystem::LongLotsThenSections => "Long lots on the rivers, sections behind",
        }
    }
}

/// What a government gives toward a railway built in it.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum RailwayAid {
    Nothing,
    /// Every other section of the public land within so many metres of the line.
    AlternateSections { each_side: f64 },
    /// A sum for each kilometre opened.
    Cash { per_kilometre: Money },
}

/// How a government taxes a railway.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum RailwayTax {
    /// A share of what the line takes in the province.
    Receipts(f64),
    /// A share each year of what the line in the province is worth.
    Property(f64),
    /// Nothing for so many years after a line opens, then a share of its worth.
    Holiday { years: u32, then: f64 },
}

/// What becomes of land when its owner dies.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Inheritance {
    /// The land itself is divided among the children, a long lot along its length, until
    /// the strips are too narrow to divide again.
    Divided,
    /// The children have equal shares, and one buys out the rest or the land is sold.
    EqualShares,
    /// The eldest child has it whole.
    Eldest,
}

/// What a chartered railway may do when an owner will not deal.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Compulsion {
    /// What arbitrators award, as a multiple of what the land is worth.
    pub award: f64,
    /// Months from notice to possession.
    pub months: f64,
    /// Whether what the rest of the holding gains by the railway is taken off the award.
    pub counts_benefit: bool,
}

/// Everything about a government that makes a railway care which side of a border it is on.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Policies {
    /// Price of public land, for a hectare.
    pub land_price: Money,
    /// Hectares a settler may have for nothing by living on them.
    pub homestead: Option<f64>,
    pub aid: RailwayAid,
    pub tax: RailwayTax,
    /// The most a railway may charge a passenger, cents a kilometre, if there is a limit.
    pub fare_ceiling: Option<f64>,
    /// Whether trains may run on a Sunday.
    pub sunday_trains: bool,
    /// Whether the railway must fence its line.
    pub must_fence: bool,
    pub inheritance: Inheritance,
    /// How land may be taken from an owner who will not sell; `None` where it may not be.
    pub compulsion: Option<Compulsion>,
}

/// The figures policies are drawn from. "Recalled" marks a figure that is published but
/// was written down from memory and not looked up again.
#[derive(Clone, PartialEq, Debug)]
pub struct LawRules {
    /// Dollars a hectare for public land in a new country. Recalled: $1.25 an acre, the
    /// American minimum from 1820.
    pub new_price: f64,
    /// The same in an old province, least and most. Judgement.
    pub old_price: (f64, f64),
    /// Hectares of a free homestead. Recalled: 160 acres, the American act of 1862 and the
    /// Canadian of 1872.
    pub homestead: f64,
    /// Metres each side of the line in which alternate sections are given. Source: six
    /// miles, the Illinois Central grant of 1850. Recalled: 20 miles for the Pacific roads
    /// from 1864 (the source confirms 20 sections a mile on each side).
    pub grant_reach: (f64, f64),
    /// Dollars a kilometre given in cash, least and most. Recalled: Ontario gave $2,000 to
    /// $4,000 a mile from 1871. Not confirmed when looked for.
    pub cash_aid: (f64, f64),
    /// Share of receipts taken. Recalled: 3 in 100 in several western states of the 1870s.
    pub receipts_tax: f64,
    /// Share of a line's worth taken each year. Judgement.
    pub property_tax: f64,
    /// Years without tax offered by a country that wants railways. Judgement.
    pub holiday: u32,
    /// Cents a kilometre. Recalled: 3 to 4 cents a mile in the Granger laws of 1871 to 1874
    /// (that they fixed greatest fares is from a source; the figures are not).
    pub fare_ceiling: (f64, f64),
    /// What arbitrators award as a multiple of worth, least and most. Judgement.
    pub award: (f64, f64),
    /// Months a taking lasts, least and most. Judgement.
    pub taking_months: (f64, f64),
}

impl Default for LawRules {
    fn default() -> LawRules {
        LawRules {
            new_price: 3.09,
            old_price: (4.0, 10.0),
            homestead: 64.75,
            grant_reach: (9_656.0, 32_187.0),
            cash_aid: (1_240.0, 2_490.0),
            receipts_tax: 0.03,
            property_tax: 0.01,
            holiday: 10,
            fare_ceiling: (1.86, 2.49),
            award: (1.2, 2.0),
            taking_months: (3.0, 9.0),
        }
    }
}

impl Policies {
    /// What a government of this kind would have settled on. `age` runs from 0 for the
    /// oldest province to 1 for the newest territory.
    pub(crate) fn drawn(system: LandSystem, age: f64, rng: &mut Rng, rules: &LawRules) -> Policies {
        let between = |rng: &mut Rng, range: (f64, f64)| rng.range(range.0, range.1);
        let new = age > 0.5;
        let square = system == LandSystem::Sections;
        let old_price = between(rng, rules.old_price);
        let aid = {
            let reach = if age > 0.75 { rules.grant_reach.1 } else { rules.grant_reach.0 };
            let cash = Money::dollars((between(rng, rules.cash_aid) / 10.0).round() * 10.0);
            if new && square {
                RailwayAid::AlternateSections { each_side: reach }
            } else if rng.chance(0.6) {
                RailwayAid::Cash { per_kilometre: cash }
            } else {
                RailwayAid::Nothing
            }
        };
        let tax = if new {
            RailwayTax::Holiday { years: rules.holiday, then: rules.property_tax }
        } else if rng.chance(0.5) {
            RailwayTax::Receipts(rules.receipts_tax)
        } else {
            RailwayTax::Property(rules.property_tax)
        };
        let fare = between(rng, rules.fare_ceiling);
        let limited = rng.chance(if new { 0.2 } else { 0.5 });
        let sunday_trains = rng.chance(if new { 0.95 } else { 0.5 });
        let award = between(rng, rules.award);
        let months = between(rng, rules.taking_months).round();
        Policies {
            land_price: Money::dollars(if new { rules.new_price } else { old_price }),
            homestead: new.then_some(rules.homestead),
            aid,
            tax,
            fare_ceiling: limited.then_some((fare * 100.0).round() / 100.0),
            sunday_trains,
            must_fence: !new || rng.chance(0.3),
            inheritance: match system {
                LandSystem::LongLots | LandSystem::LongLotsThenSections => Inheritance::Divided,
                LandSystem::Irregular if rng.chance(0.4) => Inheritance::Eldest,
                _ => Inheritance::EqualShares,
            },
            compulsion: Some(Compulsion { award: (award * 20.0).round() / 20.0, months, counts_benefit: rng.chance(0.4) }),
        }
    }
}
