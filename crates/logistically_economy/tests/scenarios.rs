//! Scenario tests: short stories of businesses, railways and towns, told through the
//! public API only.
use logistically_core::{Calendar, CommodityId, GameTime, Money, PartyId, SiteId, Span};
use logistically_economy::deal::{Clause, Condition, Side};
use logistically_economy::judge::Reason;
use logistically_economy::*;

const PLAYER: PartyId = PartyId(1);
const RIVAL: PartyId = PartyId(2);

const COAL: CommodityId = CommodityId(0);
const OIL: CommodityId = CommodityId(1);
const STONE: CommodityId = CommodityId(2);
const MAIL: CommodityId = CommodityId(3);

const CITY: SiteId = SiteId(1);
const PORT: SiteId = SiteId(2);
const TOWN: SiteId = SiteId(3);

fn world() -> Economy {
    let mut e = Economy::new(Calendar::new(1870), GameTime(0), Negotiation::Negotiable);
    e.add_railway(PLAYER, Money::dollars(1_000_000.0)).unwrap();
    e.add_railway(RIVAL, Money::dollars(1_000_000.0)).unwrap();
    e
}

fn spec(
    party: u32,
    site: SiteId,
    need: Need,
    fixed: f64,
    capital: f64,
    cash: f64,
    operating: bool,
) -> BusinessSpec {
    BusinessSpec {
        party: PartyId(party),
        name: format!("Business {party}"),
        site,
        needs: vec![need],
        fixed_per_month: Money::dollars(fixed),
        capital_required: Money::dollars(capital),
        cash: Money::dollars(cash),
        founder: PartyId(party + 1000),
        operating,
    }
}

/// Runs one month: the deliveries land a day into it, then the month is settled.
fn month(
    e: &mut Economy,
    alt: &dyn AltTransport,
    deliveries: &[(SiteId, SiteId, CommodityId, f64, PartyId)],
) -> Vec<Event> {
    let t = e.now() + Span::days(1);
    for &(from, to, commodity, quantity, carrier) in deliveries {
        e.record_delivery(Delivery {
            time: t,
            from,
            to,
            commodity,
            quantity,
            carrier,
        })
        .unwrap();
    }
    let end = e.next_settlement();
    e.advance(end, alt)
}

fn total_cost(e: &Economy, party: PartyId, category: Category) -> Money {
    e.ledger()
        .statements_for(party)
        .map(|s| s.totals.cost(category))
        .sum()
}

fn total_income(e: &Economy, party: PartyId, category: Category) -> Money {
    e.ledger()
        .statements_for(party)
        .map(|s| s.totals.income(category))
        .sum()
}

#[test]
fn a_coal_claim_holder_accepts_a_siding_cost_split_with_a_five_year_guarantee_and_the_mine_opens() {
    let mut e = world();
    let no_road = AltTable::new();
    const CLAIM: SiteId = SiteId(10);
    // A claim with money for the pit but none for a line: no road out, so no market.
    let need = Need::output(COAL, CITY, 1000.0, Money::dollars(6.0), Money::dollars(2.0));
    let mine = e
        .add_business(spec(100, CLAIM, need, 500.0, 20_000.0, 25_000.0, false))
        .unwrap();
    e.report_site(SiteStatus::new(CLAIM, 0.9)).unwrap();

    let events = month(&mut e, &no_road, &[]);
    let b = e.business(mine).unwrap();
    assert_eq!(b.stage, Stage::Prospect);
    assert!(
        b.missing.contains(&Requirement::Transport(0)),
        "{:?}",
        b.missing
    );
    // Lacking transport, the claimant goes looking for a railway.
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, Event::ProposalPosted(_)))
    );

    // The railway builds the siding; the claimant advances 40% of it, repaid as a
    // fifth of every freight bill, and guarantees 600 tonnes a month for five years.
    let flow = Flow::new(COAL, Some(CLAIM), Some(CITY));
    let terms = shapes::private_siding(
        flow,
        Money::dollars(1.5),
        Money::dollars(10_000.0),
        0.4,
        0.2,
        60,
    )
    .with(Clause::TrafficGuarantee {
        flow,
        per_month: 600.0,
        shortfall_per_unit: Money::dollars(0.75),
    });
    let (_, verdict) = e
        .propose(PLAYER, Counterparty::Business(mine), terms)
        .unwrap();
    assert_eq!(verdict, Verdict::Accept);

    let events = month(&mut e, &no_road, &[]);
    assert!(events.contains(&Event::BusinessFounded(mine)));
    assert_eq!(e.business(mine).unwrap().stage, Stage::Operating);

    for _ in 0..12 {
        month(&mut e, &no_road, &[(CLAIM, CITY, COAL, 900.0, PLAYER)]);
    }
    let b = e.business(mine).unwrap();
    assert_eq!(b.stage, Stage::Operating);
    assert!(
        e.cash(b.party) > Money::dollars(1_000.0),
        "{}",
        e.cash(b.party)
    );
    assert_eq!(total_cost(&e, b.party, Category::Penalty), Money::ZERO);
    assert!(total_income(&e, PLAYER, Category::Freight) >= Money::dollars(1.5 * 900.0 * 12.0));
    // The claimant's advance is coming back as freight credit.
    let deal = e.active_deals().next().unwrap();
    let advance = deal
        .terms
        .clauses
        .iter()
        .position(|c| matches!(c, Clause::Advance { .. }))
        .unwrap();
    assert!(deal.outstanding(advance) < Money::dollars(4_000.0));
    assert!(deal.outstanding(advance) > Money::ZERO);
    // And its founder is being paid.
    assert!(total_income(&e, PartyId(1100), Category::Dividend) > Money::ZERO);
}

/// A railway with contracts and no track.
struct NoTrack;

impl AltTransport for NoTrack {
    fn cost_per_unit(&self, _: SiteId, _: SiteId, _: CommodityId) -> Option<Money> {
        None
    }
    fn joined_by_rail(&self, _: SiteId, _: SiteId) -> bool {
        false
    }
}

#[test]
fn a_contract_with_a_railway_that_has_no_line_there_opens_nothing() {
    let mut e = world();
    const CLAIM: SiteId = SiteId(10);
    let need = Need::output(COAL, CITY, 1000.0, Money::dollars(6.0), Money::dollars(2.0));
    let mine = e.add_business(spec(100, CLAIM, need, 500.0, 10_000.0, 60_000.0, false)).unwrap();
    e.report_site(SiteStatus::new(CLAIM, 0.9)).unwrap();
    let flow = Flow::new(COAL, Some(CLAIM), Some(CITY));
    let rate = Terms::new(60).with(Clause::Rate { flow, per_unit: Money::dollars(1.5) });
    let (_, verdict) = e.propose(PLAYER, Counterparty::Business(mine), rate).unwrap();
    assert_eq!(verdict, Verdict::Accept);
    for _ in 0..3 {
        let events = month(&mut e, &NoTrack, &[]);
        assert!(!events.iter().any(|ev| matches!(ev, Event::ProposalPosted(_))), "it has its rate and asks nobody else");
    }
    let b = e.business(mine).unwrap();
    assert_eq!((b.stage, &b.missing[..]), (Stage::Prospect, &[Requirement::Transport(0)][..]));
    // The day the line is there, so is the mine.
    month(&mut e, &AltTable::new(), &[]);
    assert_ne!(e.business(mine).unwrap().stage, Stage::Prospect);
}

#[test]
fn a_railway_that_keeps_missing_its_service_level_loses_an_exclusive_contract() {
    let mut e = world();
    const PIT: SiteId = SiteId(11);
    let mut teams = AltTable::new();
    teams.set(PIT, CITY, COAL, Money::dollars(3.0));
    let need = Need::output(COAL, CITY, 1000.0, Money::dollars(6.0), Money::dollars(2.0));
    let pit = e
        .add_business(spec(101, PIT, need, 500.0, 0.0, 5_000.0, true))
        .unwrap();
    e.advance(GameTime(0), &teams);

    let flow = Flow::new(COAL, Some(PIT), Some(CITY));
    let terms = shapes::exclusive_service(
        flow,
        Money::dollars(1.5),
        800.0,
        Money::dollars(400.0),
        3,
        36,
    )
    .with(Clause::Termination {
        exit_fee: Money::dollars(5_000.0),
    });
    let (_, verdict) = e
        .propose(PLAYER, Counterparty::Business(pit), terms.clone())
        .unwrap();
    assert_eq!(verdict, Verdict::Accept);

    // Coal piles up at the pit while the railway moves 300 tonnes a month.
    e.report_site(SiteStatus::new(PIT, 1.0).with_stock(COAL, 5_000.0, 8_000.0))
        .unwrap();
    let mut breached = false;
    for _ in 0..3 {
        let events = month(&mut e, &teams, &[(PIT, CITY, COAL, 300.0, PLAYER)]);
        breached |= events
            .iter()
            .any(|ev| matches!(ev, Event::DealBreached { by, .. } if *by == PLAYER));
    }
    assert!(breached);
    let party = e.business(pit).unwrap().party;
    assert_eq!(
        total_income(&e, party, Category::Penalty),
        Money::dollars(3.0 * 400.0 + 5_000.0)
    );
    let b = e.business(pit).unwrap();
    assert!(b.reliability_of(PLAYER) < b.reliability_of(RIVAL));

    // The rival gets the same contract; the player, now distrusted, does not.
    let (_, verdict) = e
        .propose(RIVAL, Counterparty::Business(pit), terms.clone())
        .unwrap();
    assert_eq!(verdict, Verdict::Accept);
    let (_, verdict) = e
        .propose(PLAYER, Counterparty::Business(pit), terms)
        .unwrap();
    assert_ne!(verdict, Verdict::Accept);
}

/// Two refineries ship oil to the same port; the railway gives one of them `deal`.
fn refinery_war(favoured_deal: impl Fn(Flow, Flow) -> Terms) -> (Economy, BusinessId, BusinessId) {
    let mut e = world();
    const A: SiteId = SiteId(30);
    const B: SiteId = SiteId(31);
    let mut teams = AltTable::new();
    teams.set_any(A, PORT, Money::dollars(3.0));
    teams.set_any(B, PORT, Money::dollars(3.0));
    let oil = |_| Need::output(OIL, PORT, 2000.0, Money::dollars(10.0), Money::dollars(4.0));
    let a = e
        .add_business(spec(110, A, oil(()), 2500.0, 0.0, 5_000.0, true))
        .unwrap();
    let b = e
        .add_business(spec(111, B, oil(()), 2500.0, 0.0, 5_000.0, true))
        .unwrap();
    e.advance(GameTime(0), &teams);
    let (fa, fb) = (
        Flow::new(OIL, Some(A), Some(PORT)),
        Flow::new(OIL, Some(B), Some(PORT)),
    );
    let (_, v) = e
        .propose(PLAYER, Counterparty::Business(a), favoured_deal(fa, fb))
        .unwrap();
    assert_eq!(v, Verdict::Accept);
    let (_, v) = e
        .propose(
            PLAYER,
            Counterparty::Business(b),
            shapes::rate_contract(fb, Money::dollars(1.5), 120),
        )
        .unwrap();
    assert_eq!(v, Verdict::Accept);
    for _ in 0..24 {
        let mut loads = vec![(A, PORT, OIL, 2000.0, PLAYER)];
        if e.business(b).unwrap().is_open() {
            loads.push((B, PORT, OIL, 2000.0, PLAYER));
        }
        month(&mut e, &teams, &loads);
    }
    (e, a, b)
}

#[test]
fn equal_terms_leave_two_refineries_both_in_business() {
    let (e, a, b) = refinery_war(|fa, _| shapes::rate_contract(fa, Money::dollars(1.5), 120));
    assert_eq!(e.business(a).unwrap().stage, Stage::Operating);
    assert_eq!(e.business(b).unwrap().stage, Stage::Operating);
}

#[test]
fn a_volume_rebate_and_drawback_make_a_refinerys_rival_uncompetitive() {
    let (e, a, b) = refinery_war(|fa, fb| {
        shapes::with_drawback(
            shapes::volume_rebate(fa, Money::dollars(1.5), 1800.0, 0.4, 120),
            fb,
            Money::dollars(0.3),
        )
    });
    assert!(e.business(a).unwrap().is_open());
    assert_eq!(e.business(b).unwrap().stage, Stage::Failed);
    let favoured = e.business(a).unwrap().party;
    assert!(total_income(&e, favoured, Category::Rebate) > Money::ZERO);
    assert!(total_income(&e, favoured, Category::Drawback) > Money::ZERO);
    // With its rival gone the survivor has the port to itself, at the full price.
    assert_eq!(e.market_price(PORT, OIL), Some(Money::dollars(10.0)));
}

#[test]
fn the_player_buys_a_failed_quarry_and_its_policy_changes() {
    let mut e = world();
    const QUARRY: SiteId = SiteId(50);
    let mut teams = AltTable::new();
    teams.set(QUARRY, TOWN, STONE, Money::dollars(2.0));
    let need = Need::output(STONE, TOWN, 500.0, Money::dollars(8.0), Money::dollars(3.0));
    let quarry = e
        .add_business(spec(120, QUARRY, need, 1500.0, 40_000.0, 2_000.0, true))
        .unwrap();
    e.advance(GameTime(0), &teams);
    let before = e
        .offers()
        .iter()
        .find(|o| o.business == quarry)
        .unwrap()
        .clone();
    assert_eq!(before.only_carrier, None);

    // Nobody will work out there: the quarry struggles, then fails.
    e.report_site(SiteStatus::new(QUARRY, 0.2)).unwrap();
    let mut failed = false;
    for _ in 0..10 {
        failed |= month(&mut e, &teams, &[]).contains(&Event::BusinessFailed(quarry));
    }
    assert!(failed);
    assert_eq!(e.liquidation_price(quarry), Some(Money::dollars(14_000.0)));
    assert!(e.set_policy(PLAYER, quarry, Policy::default()).is_err());

    // The player buys it, builds a company town, and ships only with itself, paying its
    // own railway over the odds.
    let old_owner = PartyId(1120);
    let paid = e.buy_failed(PLAYER, quarry).unwrap();
    assert_eq!(e.cash(old_owner), paid);
    e.set_policy(
        PLAYER,
        quarry,
        Policy {
            carrier: Some(PLAYER),
            rate_factor: 1.3,
        },
    )
    .unwrap();
    e.report_site(SiteStatus::new(QUARRY, 1.0)).unwrap();
    let events = month(&mut e, &teams, &[]);
    assert!(events.contains(&Event::BusinessFounded(quarry)));

    let after = e.offers().iter().find(|o| o.business == quarry).unwrap();
    assert_eq!(after.only_carrier, Some(PLAYER));
    assert_eq!(after.per_unit, Money::dollars(1.43));
    assert_eq!(
        e.offers_for(RIVAL).filter(|o| o.business == quarry).count(),
        0
    );
    let flow = Flow::new(STONE, Some(QUARRY), Some(TOWN));
    let (_, verdict) = e
        .propose(
            RIVAL,
            Counterparty::Business(quarry),
            shapes::rate_contract(flow, Money::dollars(1.0), 12),
        )
        .unwrap();
    assert!(
        matches!(verdict, Verdict::Reject { ref objections } if matches!(objections[0].reason, Reason::PolicyForbids { .. }))
    );
}

fn hope() -> PublicBody {
    PublicBody {
        party: PartyId(400),
        name: "Hope".into(),
        site: Some(TOWN),
        budget: Money::dollars(100_000.0),
        pays_on_arrival_only: true,
    }
}

#[test]
fn a_towns_bond_subscription_is_paid_when_the_line_arrives_in_time() {
    let mut e = world();
    e.add_public_body(hope()).unwrap();
    let by = GameTime(0) + Span::days(365);
    let terms = shapes::town_bond_subscription(TOWN, by, Money::dollars(50_000.0), 0.06, 120);
    let (_, verdict) = e
        .propose(PLAYER, Counterparty::Public(PartyId(400)), terms)
        .unwrap();
    assert_eq!(verdict, Verdict::Accept);
    assert_eq!(e.cash(PLAYER), Money::dollars(1_000_000.0));

    e.report_line_arrival(PLAYER, TOWN, GameTime(0) + Span::days(200))
        .unwrap();
    assert_eq!(e.cash(PLAYER), Money::dollars(1_050_000.0));
    month(&mut e, &AltTable::new(), &[]);
    // The railway now pays the town its coupon.
    assert_eq!(
        total_income(&e, PartyId(400), Category::Coupon),
        Money::dollars(250.0)
    );
}

#[test]
fn a_towns_bond_subscription_lapses_when_the_line_is_late() {
    let mut e = world();
    e.add_public_body(hope()).unwrap();
    let by = GameTime(0) + Span::days(365);
    let terms = shapes::town_bond_subscription(TOWN, by, Money::dollars(50_000.0), 0.06, 120);
    e.propose(PLAYER, Counterparty::Public(PartyId(400)), terms)
        .unwrap();
    let events = e.advance(GameTime(0) + Span::days(400), &AltTable::new());
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, Event::ConditionLapsed { .. }))
    );
    e.report_line_arrival(PLAYER, TOWN, GameTime(0) + Span::days(420))
        .unwrap();
    assert_eq!(e.cash(PLAYER), Money::dollars(1_000_000.0));
    assert_eq!(e.cash(PartyId(400)), Money::ZERO);
}

#[test]
fn a_careful_town_counters_an_unconditional_subscription() {
    let mut e = world();
    e.add_public_body(hope()).unwrap();
    let terms = Terms::new(120).with(Clause::Capital {
        from: Side::Counterparty,
        to: Some(Side::Railway),
        amount: Money::dollars(20_000.0),
        on: Condition::AtSigning,
    });
    let (id, verdict) = e
        .propose(PLAYER, Counterparty::Public(PartyId(400)), terms)
        .unwrap();
    let Verdict::Counter { objections, .. } = verdict else {
        panic!("expected a counter")
    };
    assert_eq!(
        objections[0].describe(),
        "We pay when the line arrives, not before."
    );
    let ProposalStatus::Countered(counter) = e.proposal(id).unwrap().status else {
        panic!("the proposal should be countered")
    };
    e.accept(PLAYER, counter).unwrap();
    assert_eq!(e.cash(PLAYER), Money::dollars(1_000_000.0));
    e.report_line_arrival(PLAYER, TOWN, GameTime(0) + Span::days(30))
        .unwrap();
    assert_eq!(e.cash(PLAYER), Money::dollars(1_020_000.0));
}

#[test]
fn with_negotiation_switched_off_offers_are_taken_or_left() {
    let mut e = world();
    e.set_negotiation(Negotiation::TakeItOrLeaveIt);
    const PIT: SiteId = SiteId(12);
    let mut teams = AltTable::new();
    teams.set(PIT, CITY, COAL, Money::dollars(3.0));
    let need = Need::output(COAL, CITY, 1000.0, Money::dollars(6.0), Money::dollars(2.0));
    let pit = e
        .add_business(spec(130, PIT, need, 500.0, 0.0, 5_000.0, true))
        .unwrap();
    e.advance(GameTime(0), &teams);
    let flow = Flow::new(COAL, Some(PIT), Some(CITY));
    let (id, verdict) = e
        .propose(
            PLAYER,
            Counterparty::Business(pit),
            shapes::rate_contract(flow, Money::dollars(3.5), 12),
        )
        .unwrap();
    assert!(matches!(verdict, Verdict::Reject { .. }));
    assert_eq!(e.proposal(id).unwrap().status, ProposalStatus::Rejected);
    assert_eq!(e.open_proposals().count(), 0);
}

#[test]
fn a_state_land_grant_pays_out_per_kilometre_until_its_date() {
    let mut e = world();
    e.add_public_body(PublicBody {
        party: PartyId(500),
        name: "The State".into(),
        site: None,
        budget: Money::ZERO,
        pays_on_arrival_only: false,
    })
    .unwrap();
    let by = GameTime(0) + Span::days(100);
    let (_, verdict) = e
        .propose(
            PLAYER,
            Counterparty::Public(PartyId(500)),
            shapes::land_grant(1600.0, 50.0, by, 120),
        )
        .unwrap();
    assert_eq!(verdict, Verdict::Accept);
    e.report_track_built(PLAYER, 30.0, GameTime(10)).unwrap();
    e.report_track_built(PLAYER, 30.0, GameTime(20)).unwrap();
    e.report_track_built(PLAYER, 30.0, by + Span::days(1))
        .unwrap();
    let granted: f64 = e
        .take_events()
        .iter()
        .filter_map(|ev| match ev {
            Event::LandGranted { to, hectares, .. } if *to == PLAYER => Some(*hectares),
            _ => None,
        })
        .sum();
    assert_eq!(granted, 1600.0 * 50.0);
}

#[test]
fn a_mail_contract_pays_only_in_months_the_mails_run() {
    let mut e = world();
    let post = PartyId(600);
    e.add_public_body(PublicBody {
        party: post,
        name: "Post Office".into(),
        site: None,
        budget: Money::dollars(100_000.0),
        pays_on_arrival_only: false,
    })
    .unwrap();
    let mail = Flow::new(MAIL, Some(CITY), Some(TOWN));
    let (_, verdict) = e
        .propose(
            PLAYER,
            Counterparty::Public(post),
            shapes::mail_contract(mail, Money::dollars(300.0), 8.0, 2, 24),
        )
        .unwrap();
    assert_eq!(verdict, Verdict::Accept);
    let alt = AltTable::new();
    month(&mut e, &alt, &[(CITY, TOWN, MAIL, 10.0, PLAYER)]);
    month(&mut e, &alt, &[(CITY, TOWN, MAIL, 3.0, PLAYER)]);
    assert_eq!(
        total_income(&e, PLAYER, Category::Subsidy),
        Money::dollars(300.0)
    );
    let events = month(&mut e, &alt, &[]);
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, Event::DealBreached { by, .. } if *by == PLAYER))
    );
}

#[test]
fn the_player_founds_a_mill_and_its_profits_flow_to_them() {
    let mut e = world();
    const MILL: SiteId = SiteId(80);
    let mut teams = AltTable::new();
    teams.set(MILL, CITY, CommodityId(5), Money::dollars(4.0));
    let need = Need::output(
        CommodityId(5),
        CITY,
        1000.0,
        Money::dollars(9.0),
        Money::dollars(3.0),
    );
    let mut s = spec(140, MILL, need, 800.0, 30_000.0, 0.0, false);
    s.founder = PLAYER;
    let mill = e.found_business(s, Money::dollars(40_000.0)).unwrap();
    assert_eq!(e.cash(PLAYER), Money::dollars(960_000.0));
    e.report_site(SiteStatus::new(MILL, 1.0)).unwrap();
    assert!(month(&mut e, &teams, &[]).contains(&Event::BusinessFounded(mill)));
    for _ in 0..6 {
        month(
            &mut e,
            &teams,
            &[(MILL, CITY, CommodityId(5), 1000.0, PLAYER)],
        );
    }
    assert!(total_income(&e, PLAYER, Category::Dividend) > Money::ZERO);
    assert!(total_income(&e, PLAYER, Category::Freight) > Money::ZERO);
    let statement = e
        .ledger()
        .last_statement(e.business(mill).unwrap().party)
        .unwrap();
    assert!(statement.profit() > Money::ZERO);
    assert!(!statement.income_lines().is_empty());
}

#[test]
fn a_shipper_that_uses_another_carrier_breaks_its_exclusive_contract() {
    let mut e = world();
    const PIT: SiteId = SiteId(13);
    let mut teams = AltTable::new();
    teams.set(PIT, CITY, COAL, Money::dollars(3.0));
    let need = Need::output(COAL, CITY, 1000.0, Money::dollars(6.0), Money::dollars(2.0));
    let pit = e
        .add_business(spec(150, PIT, need, 500.0, 0.0, 5_000.0, true))
        .unwrap();
    e.advance(GameTime(0), &teams);
    let flow = Flow::new(COAL, Some(PIT), Some(CITY));
    let terms = shapes::exclusive_service(
        flow,
        Money::dollars(1.5),
        800.0,
        Money::dollars(400.0),
        3,
        36,
    )
    .with(Clause::Termination {
        exit_fee: Money::dollars(2_000.0),
    });
    e.propose(PLAYER, Counterparty::Business(pit), terms)
        .unwrap();
    let events = month(&mut e, &teams, &[(PIT, CITY, COAL, 200.0, RIVAL)]);
    let party = e.business(pit).unwrap().party;
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, Event::DealBreached { by, .. } if *by == party))
    );
    assert_eq!(
        total_income(&e, PLAYER, Category::Penalty),
        Money::dollars(2_000.0)
    );
}

#[test]
fn hundreds_of_businesses_and_thousands_of_deals_settle_a_month_quickly() {
    let mut e = world();
    let mut teams = AltTable::new();
    let n = 300;
    for i in 0..n {
        let site = SiteId(1000 + i);
        teams.set(site, CITY, COAL, Money::dollars(3.0));
        let need = Need::output(COAL, CITY, 1000.0, Money::dollars(6.0), Money::dollars(2.0));
        let b = e
            .add_business(spec(2000 + i, site, need, 500.0, 0.0, 5_000.0, true))
            .unwrap();
        let flow = Flow::new(COAL, Some(site), Some(CITY));
        for _ in 0..10 {
            let terms = shapes::traffic_guarantee(
                flow,
                Money::dollars(1.0),
                100.0,
                Money::dollars(0.1),
                600,
            )
            .with(Clause::VolumeRebate {
                flow,
                threshold_per_month: 50.0,
                share: 0.1,
            });
            assert_eq!(
                e.propose(PLAYER, Counterparty::Business(b), terms)
                    .unwrap()
                    .1,
                Verdict::Accept
            );
        }
    }
    assert_eq!(e.active_deals().count(), 3000);
    let loads: Vec<_> = (0..n)
        .map(|i| (SiteId(1000 + i), CITY, COAL, 900.0, PLAYER))
        .collect();
    month(&mut e, &teams, &loads);
    let start = std::time::Instant::now();
    month(&mut e, &teams, &loads);
    let took = start.elapsed();
    println!("one month of 300 businesses and 3000 deals: {took:?}");
    assert!(took.as_millis() < 200, "{took:?}");
}

#[test]
fn a_works_keeps_its_working_capital_in_hand_when_it_opens() {
    let mut e = world();
    let mut teams = AltTable::new();
    const MILL: SiteId = SiteId(20);
    teams.set(MILL, CITY, STONE, Money::dollars(0.5));
    let need = Need::output(STONE, CITY, 500.0, Money::dollars(6.0), Money::dollars(2.0));
    // $10,000 to raise, of which $4,000 is to pay hands and bills before the first
    // stone is sold.
    let works = e
        .add_business(spec(300, MILL, need, 800.0, 10_000.0, 10_000.0, false))
        .unwrap();
    e.set_working_capital(works, Money::dollars(4_000.0)).unwrap();
    assert!(e.set_working_capital(works, Money::dollars(20_000.0)).is_err(), "no more than the capital");
    e.report_site(SiteStatus::new(MILL, 0.9)).unwrap();
    assert!(month(&mut e, &teams, &[]).contains(&Event::BusinessFounded(works)));
    let b = e.business(works).unwrap();
    assert_eq!(b.invested, Money::dollars(6_000.0), "only the works is sunk");
    assert_eq!(total_cost(&e, b.party, Category::Capital), Money::dollars(6_000.0));
}

/// A colliery that guaranteed the railway 600 tonnes a month to the city.
fn guaranteed_colliery() -> (Economy, SiteId) {
    let mine = SiteId(10);
    let mut e = world();
    let need = Need::output(COAL, CITY, 1000.0, Money::dollars(4.0), Money::dollars(1.0));
    let id = e.add_business(spec(10, mine, need, 100.0, 0.0, 50_000.0, true)).unwrap();
    e.report_site(SiteStatus::new(mine, 1.0).with_stock(COAL, 0.0, 400.0)).unwrap();
    e.refresh_offers(&AltTable::new());
    let terms = shapes::traffic_guarantee(Flow::new(COAL, Some(mine), Some(CITY)), Money::dollars(1.0), 600.0, Money::dollars(0.5), 24);
    let (_, verdict) = e.propose(PLAYER, Counterparty::Business(id), terms).unwrap();
    assert_eq!(verdict, Verdict::Accept);
    month(&mut e, &AltTable::new(), &[(mine, CITY, COAL, 600.0, PLAYER)]);
    (e, mine)
}

#[test]
fn a_shipper_pays_no_penalty_for_goods_the_railway_carried_to_another_customer() {
    let (mut e, mine) = guaranteed_colliery();
    month(&mut e, &AltTable::new(), &[(mine, TOWN, COAL, 700.0, PLAYER)]);
    assert_eq!(total_income(&e, PLAYER, Category::Penalty), Money::ZERO);
    // It does pay when it had nothing to send anywhere.
    month(&mut e, &AltTable::new(), &[(mine, TOWN, COAL, 100.0, PLAYER)]);
    assert_eq!(total_income(&e, PLAYER, Category::Penalty), Money::dollars(250.0));
}

#[test]
fn a_shipper_whose_store_the_railway_let_fill_up_pays_no_penalty() {
    let (mut e, mine) = guaranteed_colliery();
    e.report_site(SiteStatus::new(mine, 1.0).with_stock(COAL, 400.0, 400.0)).unwrap();
    month(&mut e, &AltTable::new(), &[]);
    assert_eq!(total_income(&e, PLAYER, Category::Penalty), Money::ZERO);
    // Nor for what it carted to the station and no train took.
    e.report_site(SiteStatus::new(mine, 1.0).with_stock(COAL, 100.0, 400.0).with_goods_at_station(COAL, 500.0)).unwrap();
    month(&mut e, &AltTable::new(), &[]);
    assert_eq!(total_income(&e, PLAYER, Category::Penalty), Money::ZERO);
}

#[test]
fn goods_sold_where_the_dealers_have_too_many_fetch_less() {
    let (mut e, mine) = guaranteed_colliery();
    let party = PartyId(10);
    let full = total_income(&e, party, Category::Sales);
    e.set_price_share(CITY, COAL, 0.5);
    month(&mut e, &AltTable::new(), &[(mine, CITY, COAL, 600.0, PLAYER)]);
    assert_eq!(total_income(&e, party, Category::Sales) - full, full.scaled(0.5));
}

#[test]
fn a_business_that_enlarges_pays_for_it_and_needs_more_moved() {
    let (mut e, mine) = guaranteed_colliery();
    let id = e.business_at(mine).unwrap().id;
    let cash = e.cash(PartyId(10));
    e.resize_business(id, 1.25, Money::dollars(125.0), Money::dollars(3_000.0)).unwrap();
    assert_eq!(e.cash(PartyId(10)), cash - Money::dollars(3_000.0));
    let b = e.business(id).unwrap();
    assert_eq!(b.needs[0].per_month, 1250.0);
    assert_eq!(b.fixed_per_month, Money::dollars(125.0));
}
