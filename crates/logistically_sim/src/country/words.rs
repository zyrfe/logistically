//! What governments do, how land was come by and what owners are like, in words.
use crate::rules::CountryRules;
use logistically_region::holdings::{Holding, LotKind, When};
use logistically_region::owners::{Disposition, How, Owner, Right};
use logistically_region::provinces::{Compulsion, Inheritance, Policies, Province, RailwayAid, RailwayTax, Standing};

pub(super) fn title(province: &Province) -> String {
    match province.standing {
        Standing::Province => format!("Province of {}", province.name),
        Standing::Territory => format!("{} Territory", province.name),
        Standing::Unorganised => format!("{} (not organised)", province.name),
    }
}

/// Up to one place after the point, and none if it is a whole number.
fn figure(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_string)
}

pub(super) fn aid(aid: &RailwayAid) -> String {
    match aid {
        RailwayAid::Nothing => "Gives nothing toward railways.".into(),
        RailwayAid::AlternateSections { each_side } => format!(
            "Gives a railway every other section of the public land within {:.0} km each side of its line.",
            each_side / 1_000.0
        ),
        RailwayAid::Cash { per_kilometre } => format!("Gives a railway {per_kilometre} for each kilometre opened."),
    }
}

pub(super) fn tax(tax: &RailwayTax) -> String {
    match tax {
        RailwayTax::Receipts(share) => format!("Taxes a railway {}% of what the line takes.", figure(share * 100.0)),
        RailwayTax::Property(share) => {
            format!("Taxes a railway {}% a year of what its line is worth.", figure(share * 100.0))
        }
        RailwayTax::Holiday { years, then } => format!(
            "Takes no tax from a railway for {years} years after a line opens, then {}% a year of what it is worth.",
            figure(then * 100.0)
        ),
    }
}

pub(super) fn compulsion(compulsion: Option<&Compulsion>) -> String {
    match compulsion {
        None => "Land may not be taken from an owner who will not sell.".into(),
        Some(c) => format!(
            "Land may be taken from an owner who will not sell, at about {} times its worth and in some {:.0} months{}.",
            figure(c.award),
            c.months,
            if c.counts_benefit { "; what the owner gains by the railway is set against it" } else { "" }
        ),
    }
}

pub(super) fn policies(p: &Policies, rules: &CountryRules) -> Vec<String> {
    let mut out = vec![format!("Public land is {} a hectare.", p.land_price.with_cents())];
    if let Some(hectares) = p.homestead {
        out.push(format!("A settler may have {hectares:.0} hectares for nothing by living on them."));
    }
    out.extend([aid(&p.aid), tax(&p.tax)]);
    if let Some(cents) = p.fare_ceiling {
        out.push(format!("Fares may be no more than {:.0}% of the usual.", 100.0 * rules.fare_share(cents)));
    }
    if !p.sunday_trains {
        out.push("No trains may run on a Sunday.".into());
    }
    if p.must_fence {
        out.push("A railway must fence its line.".into());
    }
    out.push(compulsion(p.compulsion.as_ref()));
    out.push(
        match p.inheritance {
            Inheritance::Divided => "Land is divided among the children when its owner dies.",
            Inheritance::EqualShares => "Children inherit in equal shares, and one buys out the rest or the land is sold.",
            Inheritance::Eldest => "The eldest child inherits the land whole.",
        }
        .into(),
    );
    out
}

/// "Long lot in the second row", "North-east quarter of section 9".
pub(super) fn lot(holding: &Holding) -> String {
    match holding.kind {
        LotKind::LongLot { row, .. } => match row {
            0 => "Long lot on the road".into(),
            1 => "Long lot in the first row".into(),
            2 => "Long lot in the second row".into(),
            3 => "Long lot in the third row".into(),
            _ => "Long lot in a back row".into(),
        },
        LotKind::Section { section, quarter, .. } => {
            let quarter = ["North-west", "North-east", "South-west", "South-east"][usize::from(quarter.min(3))];
            format!("{quarter} quarter of section {section}")
        }
        LotKind::Irregular => "Holding by metes and bounds".into(),
        LotKind::Block => "Block of land".into(),
    }
}

/// Who an owner is, and what more there is to say of them.
pub(super) fn owner(owner: &Owner, on: When, party: &dyn Fn(logistically_core::PartyId) -> String) -> (String, String) {
    match owner {
        Owner::Crown => ("Public land".into(), "The government's to sell".into()),
        Owner::Person(p) => {
            let owes = if p.owes { ", with a mortgage on the land" } else { "" };
            (p.name.clone(), format!("Aged {}{owes}", p.age(on)))
        }
        Owner::Estate { of, until } => {
            (format!("Estate of {}", of.name), format!("With the executors until {}", until.year))
        }
        Owner::Bank(name) => (name.clone(), "A bank".into()),
        Owner::LandCompany(name) => (name.clone(), "A land company".into()),
        Owner::Reserve(_) => ("Reserve".into(), "Land set apart".into()),
        Owner::Party(id) => (party(*id), String::new()),
    }
}

/// How the owner came by the land, in a sentence.
pub(super) fn came_by(how: Option<How>, since: Option<When>) -> String {
    let (Some(how), Some(When { year, .. })) = (how, since) else { return "Never granted to anybody.".into() };
    match how {
        How::Granted => format!("Had from the government in {year}."),
        How::Bought => format!("Bought in {year}."),
        How::Died => format!("The owner died in {year}, and the executors have it."),
        How::Inherited => format!("Inherited in {year}."),
        How::Divided => format!("A strip had when the land was divided among the heirs in {year}."),
        How::Foreclosed => format!("Foreclosed on in {year}."),
        How::Joined => format!("Bought in {year} to go with the lot beside it."),
        How::Conveyed => format!("Conveyed in {year}."),
    }
}

pub(super) fn disposition(disposition: Disposition) -> &'static str {
    match disposition {
        Disposition::Glad => "Wants the railway",
        Disposition::Fair => "Will deal at a fair price",
        Disposition::Holdout => "Will hold out",
        Disposition::Absentee => "Lives elsewhere, and is dealt with by letter",
        Disposition::Probate => "Cannot sell until the estate is settled",
        Disposition::Seller => "Wants its money back",
        Disposition::WantsShares => "Would sooner have shares than cash",
        Disposition::SetPrice => "Sells at a set price",
        Disposition::Closed => "Lets nobody through",
        Disposition::Known => "To be asked directly",
    }
}

pub(super) fn right(right: Right) -> &'static str {
    match right {
        Right::Sale => "Buy the strip",
        Right::Way => "A right of way for ever",
        Right::Lease => "Lease the strip by the year",
        Right::Whole => "Buy the whole holding",
    }
}
