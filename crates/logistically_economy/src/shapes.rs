//! Ready-made deal shapes, each a plain combination of [`Clause`]s and each loosely based
//! on a real arrangement, named in its comment. A shape is only a starting point: the
//! result is ordinary [`Terms`] that can be edited, countered or combined.
use crate::deal::{Clause, Condition, Flow, ShareBase, Side, Terms};
use logistically_core::{GameTime, Money, PartyId, SiteId};

/// A plain freight rate for a term, and nothing else.
pub fn rate_contract(flow: Flow, per_unit: Money, months: u32) -> Terms {
    Terms::new(months).with(Clause::Rate { flow, per_unit })
}

/// The shipper guarantees a tonnage a month in return for a rate (or for the line being
/// built at all), paying for any shortfall.
///
/// Precedent: tonnage guarantees from collieries, quarries and mills that underwrote
/// branch lines in Britain and North America through the nineteenth century.
pub fn traffic_guarantee(
    flow: Flow,
    per_unit: Money,
    per_month: f64,
    shortfall_per_unit: Money,
    months: u32,
) -> Terms {
    rate_contract(flow, per_unit, months).with(Clause::TrafficGuarantee {
        flow,
        per_month,
        shortfall_per_unit,
    })
}

/// A siding into the shipper's premises with its cost split. The railway builds it;
/// the shipper's share is advanced to the railway and paid back as a share of each
/// freight bill, so the siding pays for itself out of the traffic it brings.
///
/// Precedent: British private siding agreements (trader builds on own land, railway the
/// connection) and American industry-track agreements refunding the shipper's outlay
/// per car shipped.
pub fn private_siding(
    flow: Flow,
    per_unit: Money,
    siding_cost: Money,
    shipper_share: f64,
    credit_share: f64,
    months: u32,
) -> Terms {
    let shipper = siding_cost.scaled(shipper_share.clamp(0.0, 1.0));
    rate_contract(flow, per_unit, months)
        .with(Clause::Capital {
            from: Side::Railway,
            to: None,
            amount: siding_cost,
            on: Condition::AtSigning,
        })
        .with(Clause::Advance {
            lender: Side::Counterparty,
            borrower: Side::Railway,
            amount: shipper,
            credit_share,
        })
}

/// A large shipper guarantees volume and receives a secret share of its own freight
/// back. Add [`with_drawback`] to also pay it a share of its rivals' freight.
///
/// Precedent: the Lake Shore Railroad's 1867 rebate to Rockefeller, Andrews & Flagler
/// against a guarantee of sixty carloads of oil a day.
pub fn volume_rebate(
    flow: Flow,
    per_unit: Money,
    guarantee_per_month: f64,
    rebate_share: f64,
    months: u32,
) -> Terms {
    traffic_guarantee(
        flow,
        per_unit,
        guarantee_per_month,
        per_unit.scaled(0.5),
        months,
    )
    .with(Clause::VolumeRebate {
        flow,
        threshold_per_month: guarantee_per_month,
        share: rebate_share,
    })
}

/// Adds a drawback: the railway pays the favoured shipper so much per unit of a rival's
/// traffic it carries.
///
/// Precedent: the South Improvement Company contracts of 1872, which paid the refiners'
/// combine drawbacks on oil shipped by refiners outside it.
pub fn with_drawback(terms: Terms, rival_flow: Flow, per_unit: Money) -> Terms {
    terms.with(Clause::PerUnit {
        payer: Side::Railway,
        payee: Side::Counterparty,
        flow: rival_flow,
        per_unit,
    })
}

/// The railway puts up the capital to open a mine and takes control of it; the mine
/// ships only by the railway.
///
/// Precedent: the Philadelphia & Reading Coal & Iron Company (1871), and the anthracite
/// collieries of the Lehigh Valley and Lackawanna railroads, until the Hepburn Act's
/// commodities clause (1906).
pub fn captive_mine(
    flow: Flow,
    per_unit: Money,
    capital: Money,
    shares: u32,
    months: u32,
) -> Terms {
    rate_contract(flow, per_unit, months)
        .with(Clause::Capital {
            from: Side::Railway,
            to: Some(Side::Counterparty),
            amount: capital,
            on: Condition::AtSigning,
        })
        .with(Clause::Equity {
            to: Side::Railway,
            shares,
        })
        .with(Clause::Exclusive { flow })
}

/// The railway finances the venture without taking shares and takes a share of its
/// profit for the term instead.
///
/// Precedent: loosely, coal royalties and wayleave rents paid out of earnings in the
/// northern English coalfields, and railway-promoted ventures repaid from profits.
pub fn revenue_share_venture(
    flow: Flow,
    per_unit: Money,
    capital: Money,
    profit_share: f64,
    months: u32,
) -> Terms {
    rate_contract(flow, per_unit, months)
        .with(Clause::Capital {
            from: Side::Railway,
            to: Some(Side::Counterparty),
            amount: capital,
            on: Condition::AtSigning,
        })
        .with(Clause::RevenueShare {
            payer: Side::Counterparty,
            payee: Side::Railway,
            share: profit_share,
            base: ShareBase::Profit,
        })
}

/// Exclusive carriage against a service guarantee: the shipper gives all its traffic;
/// the railway pays for each month it fails to move the agreed volume and loses the
/// contract if it keeps failing.
///
/// Precedent: long-term bulk haulage contracts with guaranteed service, such as the
/// Central Electricity Generating Board's merry-go-round coal contracts with British
/// Rail in the 1960s.
pub fn exclusive_service(
    flow: Flow,
    per_unit: Money,
    per_month: f64,
    penalty: Money,
    strikes_to_breach: u32,
    months: u32,
) -> Terms {
    rate_contract(flow, per_unit, months)
        .with(Clause::Exclusive { flow })
        .with(Clause::ServiceLevel {
            flow,
            per_month,
            penalty,
            strikes_to_breach,
        })
}

/// A town or county buys the railway's bonds, but only if the line reaches it by the
/// agreed date. The railway pays the coupon and redeems them at the end.
///
/// Precedent: municipal and county railroad-aid bonds voted across the American Midwest
/// in the 1850s to 1870s, typically conditional on the line arriving by a set date.
pub fn town_bond_subscription(
    town_site: SiteId,
    by: GameTime,
    face: Money,
    annual_coupon: f64,
    months: u32,
) -> Terms {
    Terms::new(months).with(Clause::Bond {
        issuer: Side::Railway,
        holder: Side::Counterparty,
        face,
        annual_coupon,
        months,
        on: Condition::LineArrives {
            site: town_site,
            by,
        },
    })
}

/// A state grants land for each kilometre of line built by a date.
///
/// Precedent: the Illinois Central grant of 1850 and the Pacific Railway Acts of 1862
/// and 1864 (alternate sections either side of the line per mile built). Ten sections
/// a mile is about 1,600 hectares per kilometre.
pub fn land_grant(hectares_per_km: f64, max_km: f64, by: GameTime, months: u32) -> Terms {
    Terms::new(months).with(Clause::LandGrant {
        grantor: Side::Counterparty,
        grantee: Side::Railway,
        hectares_per_km,
        max_km,
        by,
    })
}

/// The railway pays an agency a bounty for each settler it brings to a place; the agency
/// commits to a number a month. Settlers are labour and custom for the line's businesses.
///
/// Precedent: the land and immigration departments of the Illinois Central (1850s) and
/// the Burlington & Missouri River Railroad (1870s), and the Canadian Pacific's
/// colonisation department, with agents recruiting in Europe.
pub fn colonisation_agency(
    agency: PartyId,
    settlers: Flow,
    bounty: Money,
    per_month: f64,
    months: u32,
) -> Terms {
    Terms::new(months)
        .with(Clause::PerUnit {
            payer: Side::Railway,
            payee: Side::Other(agency),
            flow: settlers,
            per_unit: bounty,
        })
        .with(Clause::TrafficGuarantee {
            flow: settlers,
            per_month,
            shortfall_per_unit: Money::ZERO,
        })
}

/// The post office pays a monthly sum for carrying the mails at a minimum frequency;
/// the payment is withheld in months the service falls short, and repeated failure ends
/// the contract.
///
/// Precedent: the US Act of 1838 making railroads post routes, and Britain's Railways
/// (Conveyance of Mails) Act of 1838.
pub fn mail_contract(
    mail: Flow,
    per_month: Money,
    min_per_month: f64,
    strikes_to_breach: u32,
    months: u32,
) -> Terms {
    Terms::new(months)
        .with(Clause::Subsidy {
            payer: Side::Counterparty,
            payee: Side::Railway,
            per_month,
            flow: Some(mail),
            min_per_month,
        })
        .with(Clause::ServiceLevel {
            flow: mail,
            per_month: min_per_month,
            penalty: Money::ZERO,
            strikes_to_breach,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_core::CommodityId;

    fn flow() -> Flow {
        Flow::new(CommodityId(0), Some(SiteId(1)), Some(SiteId(2)))
    }

    #[test]
    fn every_shape_produces_valid_terms() {
        let m = Money::dollars(1000.0);
        let shapes = [
            rate_contract(flow(), m, 12),
            traffic_guarantee(flow(), m, 100.0, m, 60),
            private_siding(flow(), m, m, 0.5, 0.2, 60),
            with_drawback(volume_rebate(flow(), m, 100.0, 0.3, 24), flow(), m),
            captive_mine(flow(), m, m, 1500, 120),
            revenue_share_venture(flow(), m, m, 0.25, 60),
            exclusive_service(flow(), m, 100.0, m, 3, 36),
            town_bond_subscription(SiteId(3), GameTime(10), m, 0.06, 240),
            land_grant(1600.0, 200.0, GameTime(10), 120),
            colonisation_agency(PartyId(9), flow(), m, 50.0, 24),
            mail_contract(flow(), m, 4.0, 3, 48),
        ];
        for terms in shapes {
            assert!(terms.validate().is_ok(), "{terms:?}");
        }
    }

    #[test]
    fn a_private_siding_advances_only_the_shippers_share() {
        let terms = private_siding(
            flow(),
            Money::dollars(1.0),
            Money::dollars(10_000.0),
            0.4,
            0.25,
            60,
        );
        let advanced = terms.clauses.iter().find_map(|c| match c {
            Clause::Advance { amount, .. } => Some(*amount),
            _ => None,
        });
        assert_eq!(advanced, Some(Money::dollars(4_000.0)));
    }
}
