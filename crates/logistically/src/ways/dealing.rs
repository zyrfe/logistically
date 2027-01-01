//! Dealing for the land under a line: how far the company has got with each owner, what is
//! still to pay, where the gangs would have to stop, and the orders that go with it. A plan
//! has it in the "Land" part of its ways to build, and a project under way on a tab of its
//! own.
use super::capital;
use crate::{
    projects::{Ask, ask, metres, plural},
    sheet::{self, Block, Entry, Tone, Words},
    sim::Sim,
    table::Column,
};
use logistically_core::Money;
use logistically_land::{EdgeId, ProjectId};
use logistically_sim::{LandState, LineDealt, LotStateView, ProjectLandView, RightView};
use std::time::Instant;

/// Real seconds between looks at how the dealings stand, and how many times as long as the
/// last look took to wait at the least.
const EVERY: f32 = 1.0;
const REST: f32 = 50.0;
/// Owners listed until all are asked for.
const FEW: usize = 6;
/// Points kept at the end of a line for the button that opens an owner, and for those that
/// put a thing to one.
const OWNER_ROOM: f32 = 84.0;
const TERMS_ROOM: f32 = 92.0;

/// How the dealings for one project's land stand, looked up now and then.
#[derive(Default)]
pub struct Dealing {
    looked: Option<(ProjectId, u64)>,
    again: f32,
    view: Option<ProjectLandView>,
    /// Every owner is listed, and the one whose terms are.
    pub all: bool,
    pub open: Option<u64>,
}

impl Dealing {
    /// Looks again if it is time to, or the plan is another than it was.
    pub fn look(&mut self, now: f32, sim: &Sim, project: ProjectId, plan: u64) {
        let same = self.looked == Some((project, plan));
        if same && now < self.again {
            return;
        }
        if self.looked.is_some_and(|(before, _)| before != project) {
            *self = Dealing::default();
        }
        let began = Instant::now();
        self.view = sim.project_land(project);
        self.looked = Some((project, plan));
        self.again = now + EVERY.max(began.elapsed().as_secs_f32() * REST);
    }

    /// Has it looked at again at once, after an order.
    pub fn stale(&mut self) {
        self.again = 0.0;
    }

    pub fn view(&self, project: ProjectId) -> Option<&ProjectLandView> {
        self.view.as_ref().filter(|_| self.looked.is_some_and(|(of, _)| of == project))
    }

    /// Everything about the dealings but what the provinces' laws are, which goes between:
    /// the first part, then the owners one by one. `opens` is the days until the line would
    /// be ready if the land were had, and `details` more to say of the owner looked at.
    pub fn blocks(
        &self,
        sim: &Sim,
        project: ProjectId,
        opens: Option<f64>,
        details: impl Fn(u64) -> Vec<Block>,
    ) -> Option<(Vec<Block>, Vec<Block>)> {
        let view = self.view(project)?;
        Some((standing(sim, project, view, opens), self.owners(project, view, details)))
    }

    fn owners(&self, project: ProjectId, view: &ProjectLandView, details: impl Fn(u64) -> Vec<Block>) -> Vec<Block> {
        let many = view.lots.len();
        let mut lots: Vec<&LotStateView> = view.lots.iter().collect();
        let all = self.all || many <= FEW;
        if !all {
            lots.sort_by(|a, b| urgency(b).partial_cmp(&urgency(a)).unwrap_or(std::cmp::Ordering::Equal));
            let picked = lots.iter().position(|l| Some(l.lot) == self.open).filter(|i| *i >= FEW).map(|i| lots[i]);
            lots.truncate(FEW);
            // The one looked at stays in sight.
            lots.extend(picked);
        }
        let mut out = vec![Block::head(if all { "Owners, in order along the line" } else { "Owners, the most pressing first" })];
        let mut opened = false;
        let lines = lots.iter().enumerate().map(|(i, lot)| {
            // A line may cross the same holding twice.
            let shown = !opened && self.open == Some(lot.lot);
            opened |= shown;
            let label = format!("{} {}", if shown { "Shut" } else { "Owner" }, i + 1);
            let button = ask(label, Ask::Owner((!shown).then_some(lot.lot))).chosen(shown);
            let mut under = Vec::new();
            if shown {
                under = details(lot.lot);
                under.extend(terms(project, lot));
            }
            (lot_entry(lot).buttons(vec![button]), under)
        });
        let columns = vec![Column::figure("Km", 4), Column::rest("Owner", 10), Column::figure("Price", 9)];
        out.extend(sheet::list(columns, OWNER_ROOM, lines.collect()));
        if many > FEW {
            out.push(Block::buttons(vec![if self.all {
                ask("Show only the pressing", Ask::Owners(false))
            } else {
                ask(format!("Show all {many} owners"), Ask::Owners(true))
            }]));
        }
        out
    }
}

/// The cheapest right that settles with an owner for good.
fn cheapest(lot: &LotStateView) -> Option<&RightView> {
    lot.offers.iter().filter(|o| !o.yearly).min_by_key(|o| o.figure)
}

/// Whether the company may go on the land, or need not ask.
fn is_clear(state: LandState) -> bool {
    matches!(state, LandState::Public | LandState::Held(_))
}

/// Those who refuse first, then those not asked, then those waited for, the longest first.
fn urgency(lot: &LotStateView) -> (u8, f64) {
    match lot.state {
        LandState::Refused => (4, lot.award.as_ref().map_or(f64::MAX, |a| a.figure.as_dollars())),
        LandState::Unasked if cheapest(lot).is_none() => (4, lot.award.as_ref().map_or(f64::MAX, |a| a.figure.as_dollars())),
        LandState::Unasked => (3, cheapest(lot).map_or(0.0, |o| o.figure.as_dollars())),
        LandState::Compelled { days } | LandState::Asked { days } | LandState::Optioned { days } => (2, days),
        LandState::Held(_) => (1, -lot.from),
        LandState::Public => (0, -lot.from),
    }
}

/// What is left to be asked for: how many would deal, their figures and the days of the
/// slowest; how many could only be compelled, the awards and the days; and how many cannot
/// be passed at all.
#[derive(Default, PartialEq, Debug)]
struct Left {
    willing: usize,
    figures: Money,
    days: f64,
    compel: usize,
    awards: Money,
    award_days: f64,
    barred: usize,
    /// Lots of public land, which may be entered as they are, but which the government would
    /// give a right over before a settler has them; and what it asks.
    public: usize,
    public_figures: Money,
    /// What the lawyers want for all who would deal, the government with them.
    fees: Money,
}

fn left(view: &ProjectLandView) -> Left {
    let mut left = Left::default();
    for (lot, offer) in view.lots.iter().filter(|l| l.state == LandState::Public).filter_map(|l| Some((l, cheapest(l)?))) {
        left.public += 1;
        left.public_figures += offer.figure;
        left.fees += lot.fees;
    }
    for lot in view.lots.iter().filter(|l| matches!(l.state, LandState::Unasked | LandState::Refused)) {
        match (cheapest(lot).filter(|_| lot.state == LandState::Unasked), &lot.award) {
            (Some(offer), _) => {
                left.willing += 1;
                left.figures += offer.figure;
                left.fees += lot.fees;
                left.days = left.days.max(offer.days);
            }
            (None, Some(award)) => {
                left.compel += 1;
                left.awards += award.figure;
                left.award_days = left.award_days.max(award.days);
            }
            (None, None) => left.barred += 1,
        }
    }
    left
}

/// Days until all of the land could be had, if whatever has not been asked for were asked
/// for now.
fn days_needed(view: &ProjectLandView, left: &Left, charter: f64) -> f64 {
    // Land can only be taken by a company with its charter.
    let charter = if view.charters.iter().any(|c| !c.asked) { charter } else { 0.0 };
    let award = if left.compel > 0 { left.award_days + charter } else { 0.0 };
    [view.days.ceil(), left.days, charter, award].into_iter().fold(0.0, f64::max)
}

fn day_words(days: f64) -> String {
    plural(days.round().max(0.0) as usize, "day")
}

/// Whether to deal for the whole line is the next thing to do: some of it is wanted, and
/// its owners would deal.
pub fn dealing_leads(view: &ProjectLandView) -> bool {
    view.stops_at.is_some() && left(view).willing > 0
}

fn standing(sim: &Sim, project: ProjectId, view: &ProjectLandView, opens: Option<f64>) -> Vec<Block> {
    let mut out = vec![Block::head("Land for the line")];
    let rules = &sim.rules.country;
    let (left, funds) = (left(view), sim.land.company.funds);
    let deal = ask("Deal for the whole line", Ask::Deal(project));
    if view.stops_at.is_none() {
        out.push(Block::text(Words::toned("The company may build on all of it.", Tone::Good)));
        if left.public > 0 {
            let cost = match left.public_figures + left.fees {
                Money::ZERO => "costs nothing".to_string(),
                cost => format!("is {cost}"),
            };
            let words = format!("{} of public land on it might be taken up by settlers first. A right over them all {cost}.", plural(left.public, "lot"));
            out.push(Block::row(Words::toned(words, Tone::Quiet), vec![deal]));
        }
        return out;
    }
    let mut facts = vec![("May be built on", Words::new(format!("{} of {}", view.held, plural(view.lots.len(), "holding"))))];
    for (n, what, tone) in [
        (view.asked, "Asked for", Tone::Plain),
        (view.compelled, "Before the arbitrators", Tone::Plain),
        (view.refused, "Refused", Tone::Warn),
        (view.unasked, "Not asked for", Tone::Plain),
    ] {
        if n > 0 {
            facts.push((what, Words::toned(n.to_string(), tone)));
        }
    }
    if view.to_pay > Money::ZERO {
        let words = if view.to_pay > funds {
            Words::toned(format!("{}, more than the {funds} in hand", view.to_pay), Tone::Warn)
        } else {
            Words::new(view.to_pay.to_string())
        };
        facts.push(("Still to pay for what is asked", words.then(", as each is settled", Tone::Quiet)));
    }
    let land = days_needed(view, &left, rules.charter_days);
    if left.barred == 0 && land > 0.0 {
        facts.push(("The land needs", Words::new(format!("about {}", day_words(land)))));
        if let Some(days) = opens {
            facts.push(("Ready to open", Words::new(format!("in {} once the land is had", day_words(days)))));
        }
    }
    out.push(Block::facts(facts));
    if let Some(stop) = stop_words(view) {
        out.push(Block::warn(stop));
    }
    if left.willing > 0 {
        let public = if left.public > 0 { format!(", and {} of public land", plural(left.public, "lot")) } else { String::new() };
        let price = price_words(left.figures + left.public_figures, left.fees);
        out.push(Block::row(
            Words::new(format!("{} would deal{public}: {price}", plural(left.willing, "owner")))
                .then(format!(", {} for the slowest. Each is paid when it is settled.", day_words(left.days)), Tone::Quiet),
            vec![deal.lead()],
        ));
    }
    if left.compel > 0 {
        out.push(Block::warn(format!(
            "{} will not deal. The law would take the strip for about {}, in {}.",
            plural(left.compel, "owner"),
            left.awards,
            day_words(left.award_days)
        )));
    }
    if left.barred > 0 {
        out.push(Block::warn(format!("{} cannot be passed at all: the line must go round.", plural(left.barred, "owner"))));
    }
    for charter in &view.charters {
        let words = Words::toned(charter.words.clone(), if charter.asked { Tone::Plain } else { Tone::Warn });
        out.push(if charter.asked {
            Block::text(words)
        } else {
            let terms = format!("\n{}, and {}", Money::dollars(rules.charter_fee), day_words(rules.charter_days));
            Block::row(words.then(terms, Tone::Quiet), vec![ask("Ask for the charter", Ask::Charter(charter.province))])
        });
    }
    out
}

/// Where the gangs would have to stop, and for what: "Gangs must stop at 420 m: ...".
pub fn stop_words(view: &ProjectLandView) -> Option<String> {
    let at = view.stops_at?;
    let first = view.lots.iter().filter(|l| !is_clear(l.state)).min_by(|a, b| a.from.total_cmp(&b.from));
    // The charter is wanted at the same place or before, or else it is the owner.
    let owner = first.filter(|l| l.from <= at + 1.0).map(|l| l.words.clone());
    let why = owner.or_else(|| view.charters.first().map(|c| c.words.clone())).unwrap_or_default();
    let place = if at < 50.0 { "No gang may begin".to_string() } else { format!("Gangs must stop at {}", metres(at)) };
    Some(format!("{place}: {why}."))
}

/// Where it is, whose and how they stand, and what it costs.
fn lot_entry(lot: &LotStateView) -> Entry {
    let tone = match lot.state {
        LandState::Public | LandState::Held(_) => Tone::Good,
        LandState::Refused => Tone::Warn,
        LandState::Unasked if cheapest(lot).is_none() => Tone::Warn,
        _ => Tone::Plain,
    };
    let price = match (&lot.deal, lot.state) {
        (Some((_, _, figure)), _) => Words::new(figure.to_string()),
        (None, LandState::Unasked | LandState::Refused) => match (cheapest(lot), &lot.award) {
            (Some(offer), _) => Words::new(offer.figure.to_string()),
            (None, Some(award)) => Words::new(award.figure.to_string()).then("\nby award", Tone::Quiet),
            (None, None) => Words::toned("no passing", Tone::Warn),
        },
        _ => Words::default(),
    };
    let owner = Words::new(lot.owner.clone());
    let owner = if lot.state == LandState::Public {
        owner.then("\nFree to enter", tone).then(format!("\n{}", lot.holding), Tone::Quiet)
    } else {
        owner.then(format!("\n{}", lot.words), tone).then(format!("\n{}. {}", lot.holding, lot.temper), Tone::Quiet)
    };
    Entry::new(vec![Words::new(format!("{:.1}", lot.from / 1000.0)), owner, price])
}

/// The law is for those who will not deal.
fn will_not_deal(lot: &LotStateView) -> bool {
    lot.state == LandState::Refused || (lot.state == LandState::Unasked && lot.offers.is_empty())
}

/// What an owner offers and what the law would do, each with its button.
fn terms(project: ProjectId, lot: &LotStateView) -> Vec<Block> {
    if is_clear(lot.state) {
        return Vec::new();
    }
    let settled = matches!(lot.state, LandState::Optioned { .. } | LandState::Compelled { .. });
    let dealt = lot.deal.map(|(_, right, _)| right).filter(|_| !matches!(lot.state, LandState::Compelled { .. }));
    let mut lines = Vec::new();
    for offer in &lot.offers {
        let this = dealt == Some(offer.right);
        let mut words = Words::new(offer_words(offer));
        if this {
            words = words.then("  asked", Tone::Good);
        }
        let button = ask(if dealt.is_some() { "Ask this instead" } else { "Ask" }, Ask::AskOwner(project, lot.lot, offer.right));
        lines.push(Entry::new(vec![words]).buttons(if this || settled { Vec::new() } else { vec![button] }));
    }
    if lot.offers.is_empty() {
        lines.push(Entry::new(vec![Words::toned("Offers nothing.", Tone::Quiet)]));
    }
    if let Some(award) = lot.award.as_ref().filter(|_| will_not_deal(lot)) {
        let words = format!("The arbitrators would award {}, in {}", award.figure, day_words(award.days));
        lines.push(Entry::new(vec![Words::new(words)]).buttons(vec![ask("Take by law", Ask::TakeByLaw(project, lot.lot))]));
    }
    if let Some((dealing, ..)) = lot.deal {
        let what = if matches!(lot.state, LandState::Compelled { .. }) { "Leave the owner in peace." } else { "Ask no longer." };
        lines.push(Entry::new(vec![Words::toned(what, Tone::Quiet)]).buttons(vec![ask("Withdraw", Ask::Withdraw(dealing))]));
    }
    let lines = lines.into_iter().map(|entry| (entry, Vec::new())).collect();
    sheet::list(vec![Column::rest("", 10)], TERMS_ROOM, lines)
}

fn offer_words(offer: &RightView) -> String {
    let each = if offer.yearly { " a year" } else { "" };
    format!("{}: {}{each}, {}", capital(offer.words), offer.figure, day_words(offer.days))
}

/// Carries out an order about land, and says what came of it.
pub fn order(ask: Ask, sim: &mut Sim) -> Option<String> {
    let pieces = |sim: &Sim, id: ProjectId| -> Vec<EdgeId> { sim.land.project(id).map_or(Vec::new(), |p| p.pieces().to_vec()) };
    let said = |done: Result<(), logistically_sim::Refusal>, words: &str| Some(done.map_or_else(|why| why.0, |()| words.to_string()));
    match ask {
        Ask::Deal(project) => Some(sim.deal_for_project(project).map_or_else(|why| why.0, |dealt| dealt_words(&dealt))),
        Ask::AskOwner(project, lot, right) => {
            let pieces = pieces(sim, project);
            said(sim.ask_for_land(&pieces, lot, right), "Asked. It is paid for when the papers are done.")
        }
        Ask::TakeByLaw(project, lot) => {
            let pieces = pieces(sim, project);
            said(sim.take_by_law(&pieces, lot), "The arbitrators have it. The award is paid when they are done.")
        }
        Ask::Withdraw(dealing) => said(sim.withdraw_dealing(dealing), "Withdrawn."),
        Ask::Charter(province) => said(sim.ask_for_charter(province), "The charter is asked for, and its fee paid."),
        _ => None,
    }
}

/// "$300 and $25 to the lawyers", "$300", "for nothing".
fn price_words(figures: Money, fees: Money) -> String {
    match (figures, fees) {
        (Money::ZERO, Money::ZERO) => "for nothing".into(),
        (figures, Money::ZERO) => figures.to_string(),
        (figures, fees) => format!("{figures} and {fees} to the lawyers"),
    }
}

/// What came of asking everybody.
pub fn dealt_words(dealt: &LineDealt) -> String {
    let mut out = Vec::new();
    if dealt.asked > 0 {
        out.push(format!(
            "{} asked: {}, {} for the slowest.",
            plural(dealt.asked, "owner"),
            price_words(dealt.figures, dealt.fees),
            day_words(dealt.days)
        ));
    }
    if !dealt.refused.is_empty() {
        let lawful = dealt.refused.iter().filter(|r| r.2).count();
        let law = if lawful > 0 { format!("; the law would take the land of {lawful}") } else { String::new() };
        out.push(format!("{} will not deal{law}.", plural(dealt.refused.len(), "owner")));
    }
    if !dealt.charters.is_empty() {
        out.push(format!("No charter has been asked for in the {}.", dealt.charters.join(" or the ")));
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Part;
    use logistically_sim::LandRight;

    fn right(right: LandRight, figure: f64, days: f64) -> RightView {
        RightView { right, words: "Buy the strip", figure: Money::dollars(figure), yearly: right == LandRight::Lease, days }
    }

    fn lot(state: LandState, offers: Vec<RightView>, award: Option<RightView>) -> LotStateView {
        LotStateView {
            lot: 1,
            holding: "Long lot on the road".into(),
            owner: "Ada Moss".into(),
            who: String::new(),
            temper: "Will hold out",
            from: 0.0,
            length: 100.0,
            state,
            words: "Ada Moss has not been asked".into(),
            deal: None,
            offers,
            award,
            fees: Money::dollars(25.0),
        }
    }

    #[test]
    fn what_is_left_to_ask_for_is_summed_by_how_it_can_be_had() {
        let award = Some(right(LandRight::Sale, 300.0, 210.0));
        let willing = vec![right(LandRight::Lease, 5.0, 10.0), right(LandRight::Way, 80.0, 47.0), right(LandRight::Sale, 100.0, 30.0)];
        let mut view = ProjectLandView {
            lots: vec![
                lot(LandState::Public, Vec::new(), None),
                lot(LandState::Asked { days: 20.0 }, willing.clone(), None),
                lot(LandState::Unasked, willing, award.clone()),
                lot(LandState::Refused, Vec::new(), award),
                lot(LandState::Unasked, Vec::new(), None),
            ],
            days: 20.0,
            ..ProjectLandView::default()
        };
        let left = left(&view);
        assert_eq!((left.willing, left.figures, left.days), (1, Money::dollars(80.0), 47.0), "a lease settles nothing for good");
        assert_eq!(left.fees, Money::dollars(25.0), "the lawyers' figure is the simulation's, and only for those who would deal");
        assert_eq!((left.compel, left.awards, left.award_days, left.barred), (1, Money::dollars(300.0), 210.0, 1));
        assert_eq!(days_needed(&view, &left, 60.0), 210.0);
        view.charters.push(logistically_sim::CharterWanted { province: 0, title: String::new(), words: String::new(), asked: false });
        assert_eq!(days_needed(&view, &left, 60.0), 270.0, "the law helps only a company with its charter");
    }

    #[test]
    fn nobody_is_told_of_a_fee_of_nothing() {
        let told = |figures, fees| {
            let (figures, fees) = (Money::dollars(figures), Money::dollars(fees));
            dealt_words(&LineDealt { asked: 2, figures, fees, days: 30.0, ..LineDealt::default() })
        };
        assert_eq!(told(80.0, 50.0), "2 owners asked: $80 and $50 to the lawyers, 30 days for the slowest.");
        assert_eq!(told(80.0, 0.0), "2 owners asked: $80, 30 days for the slowest.");
        assert_eq!(told(0.0, 0.0), "2 owners asked: for nothing, 30 days for the slowest.");
    }

    #[test]
    fn a_line_into_another_province_offers_to_ask_for_its_charter_once() {
        let sim = Sim::new(logistically_sim::Simulation::new(7, 1870), crate::sim::Speed::Paused);
        let wanted = |asked| logistically_sim::CharterWanted {
            province: 4,
            title: "Province of Norreach".into(),
            words: "No charter in the Province of Norreach: nobody has asked for one".into(),
            asked,
        };
        let view = |asked| ProjectLandView { charters: vec![wanted(asked)], stops_at: Some(1_234.0), ..ProjectLandView::default() };
        let row = |asked| {
            let blocks = standing(&sim, ProjectId(0), &view(asked), Some(90.0));
            blocks.into_iter().find_map(|b| match b {
                Block::Part(Part::Row(words, buttons)) if !buttons.is_empty() => Some(words.text()),
                _ => None,
            })
        };
        let words = row(false).expect("a button to ask with");
        assert!(words.contains("$1,000, and 60 days"), "{words}");
        assert_eq!(row(true), None);
        assert_eq!(
            stop_words(&view(false)).as_deref(),
            Some("Gangs must stop at 1,234 m: No charter in the Province of Norreach: nobody has asked for one.")
        );
    }

    #[test]
    fn only_those_who_refuse_can_be_compelled_and_what_is_signed_can_only_be_given_up() {
        let buttons = |lot: &LotStateView| sheet::buttons_in(&terms(ProjectId(0), lot));
        let award = || Some(right(LandRight::Sale, 300.0, 210.0));
        let offers = || vec![right(LandRight::Way, 80.0, 47.0), right(LandRight::Sale, 100.0, 30.0)];
        assert_eq!(buttons(&lot(LandState::Unasked, offers(), award())), 2);
        assert_eq!(buttons(&lot(LandState::Refused, Vec::new(), award())), 1);
        let signed = LotStateView { deal: Some((3, LandRight::Way, Money::dollars(80.0))), ..lot(LandState::Optioned { days: 9.0 }, offers(), award()) };
        assert_eq!(buttons(&signed), 1);
        assert_eq!(buttons(&lot(LandState::Held(LandRight::Way), offers(), award())), 0);
    }
}
