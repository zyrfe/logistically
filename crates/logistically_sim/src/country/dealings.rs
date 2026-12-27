//! Dealing for the land under a line: asking its owners for a right over it, or taking it
//! by law from those who will not deal.
//!
//! What a player can count on:
//!
//! - An owner asked for a right takes some days to agree. Then they have signed, and are
//!   bound at the figure; the right is the company's when the papers are done, and is paid
//!   for then and not before, with the lawyers' fee.
//! - If the land changes hands before anybody has signed, the new owner is asked afresh,
//!   and names a figure of their own. Once signed, it binds whoever comes after. So is
//!   whoever comes after somebody who refused.
//! - If the company has not the money on the day, the owner waits so many days
//!   ([`CountryRules::option_days`](crate::rules::CountryRules::option_days)) and then is
//!   free of it.
//! - Somebody who will not deal refuses at once. A company with the province's charter may
//!   have the strip taken where the law allows: it takes the months the law takes, and the
//!   arbitrators' award is paid at the end.
//!
//! A strip bought, a way and a lease are the company's own record against the lot. Only a
//! holding bought whole changes hands in the country's books.
use super::land::RightView;
use super::possession::{Ground, Under, metres};
use super::{charters, words};
use crate::finance::About;
use crate::{Outcome, PLAYER, Refusal, Simulation};
use logistically_core::{GameTime, Money, Span, TimeOfDay, Weekday};
use logistically_economy::Category;
use logistically_land::{EdgeId, ProjectId};
use logistically_region::ProvinceId;
use logistically_region::holdings::{Deed, Holder, LotId, When};
use logistically_region::owners::{Disposition, How, Offer, Owner, Right, Stage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Who public land is had from, as the deals name them.
const GOVERNMENT: &str = "the government";
/// The hour at which the post is read.
const POST: TimeOfDay = TimeOfDay::hm(6, 0);

/// All that the company has to do with owners and governments: saved with the game, and
/// empty in one with no country.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Dealings {
    next: u32,
    /// Those under way, and those refused.
    pub deals: Vec<Deal>,
    pub rights: Vec<Held>,
    /// Whose land has been settled for since the player was last told, and for how much.
    settled: Vec<String>,
    settled_for: Money,
    pub charters: Vec<charters::Charter>,
    /// Track opened that the governments have not looked at yet.
    pub openings: Vec<EdgeId>,
    pub opened: Vec<charters::Opened>,
    pub aided: Vec<charters::Aided>,
    pub grants: charters::Grants,
    pub taxes: Vec<charters::TaxPaid>,
    pub laws: BTreeMap<(crate::TerminalId, crate::TerminalId), charters::PairLaw>,
    /// Trains the player has been told stand over a Sunday.
    pub told_sunday: BTreeSet<crate::TrainId>,
    /// The jobs whose closed ground has been marked, and whether all of it must be looked at
    /// again.
    pub marked: BTreeSet<EdgeId>,
    pub stale: bool,
}

/// One dealing.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Deal {
    pub id: u32,
    pub lot: LotId,
    /// "Long lot in the first row", and who has it.
    pub holding: String,
    pub owner: String,
    /// The last step in the owner's title: another means that the land has changed hands.
    title: Option<(When, How)>,
    /// Dealt with by executors, who sell for whoever inherits.
    estate: bool,
    pub right: Right,
    pub figure: Money,
    pub stage: Stage,
    pub since: GameTime,
    /// When the owner answers, or the papers or the arbitrators are done.
    next: GameTime,
    pub closes: GameTime,
    /// Told that the money is wanting.
    short: bool,
    pub ground: Ground,
}

/// A right the company has.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Held {
    pub lot: LotId,
    pub holding: String,
    pub from: String,
    pub right: Right,
    pub paid: Money,
    pub since: GameTime,
    /// What a lease costs each year, and when it is next due.
    pub rent: Option<(Money, GameTime)>,
    pub ground: Ground,
}

/// How things stand with one holding on a planned line.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LandState {
    /// Public land, which a chartered railway may enter without asking.
    Public,
    Held(Right),
    /// Nobody has asked for it.
    Unasked,
    /// The owner has been asked, and may be expected to be done in so many days.
    Asked { days: f64 },
    /// The owner has signed, and the right is the company's in so many days.
    Optioned { days: f64 },
    Refused,
    /// The arbitrators have it, for so many days more.
    Compelled { days: f64 },
}

/// One holding on a planned line.
#[derive(Clone, PartialEq, Debug)]
pub struct LotStateView {
    pub lot: u64,
    pub holding: String,
    pub owner: String,
    pub who: String,
    pub temper: &'static str,
    /// Metres along the line to where it begins, and metres of the line on it.
    pub from: f64,
    pub length: f64,
    pub state: LandState,
    /// The same in a sentence: "Waiting for Ada Moss, who has been asked: 23 days more".
    pub words: String,
    /// The right being dealt for and its figure, if there is a dealing.
    pub deal: Option<(u32, Right, Money)>,
    pub offers: Vec<RightView>,
    /// What the arbitrators would award, where the law lets the strip be taken.
    pub award: Option<RightView>,
    /// What the lawyers would want for the cheapest offer that settles with the owner for
    /// good. Nothing if there is none, or for public land given for nothing.
    pub fees: Money,
}

/// Whose land a project needs and how far the company has got with them.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ProjectLandView {
    /// In the order the line meets them.
    pub lots: Vec<LotStateView>,
    /// The provinces it runs through whose charter the company has not got, and what is
    /// being done about each.
    pub charters: Vec<CharterWanted>,
    /// How many holdings the company may enter, has asked for and not got, has been refused,
    /// has before the arbitrators, and has not asked for.
    pub held: usize,
    pub asked: usize,
    pub refused: usize,
    pub compelled: usize,
    pub unasked: usize,
    /// Metres from the start of the line to the first ground no gang may touch. None if
    /// there is none.
    pub stops_at: Option<f64>,
    /// Days until the last of what is under way is done.
    pub days: f64,
    /// Still to be paid for what is under way, lawyers' fees with it.
    pub to_pay: Money,
    /// The board a day of the gangs assigned to the line while they stand idle, and what it
    /// would come to if they waited for the last of what is under way. Nothing if no ground
    /// is closed to them.
    pub board_a_day: Money,
    pub board_waiting: Money,
}

#[derive(Clone, PartialEq, Debug)]
pub struct CharterWanted {
    pub province: u32,
    pub title: String,
    /// "No charter in the Province of X: nobody has asked for one".
    pub words: String,
    pub asked: bool,
}

/// What came of asking everybody along a line.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct LineDealt {
    /// How many owners were asked now.
    pub asked: usize,
    /// What they ask between them, and what the lawyers will want.
    pub figures: Money,
    pub fees: Money,
    /// Days until the slowest is done.
    pub days: f64,
    /// Those who will not deal: the lot, who has it, and whether it may be taken by law.
    pub refused: Vec<(u64, String, bool)>,
    /// Provinces on the line whose charter has not been asked for.
    pub charters: Vec<String>,
}

/// A right the company has, or a dealing for one.
#[derive(Clone, PartialEq, Debug)]
pub struct DealingView {
    pub id: u32,
    pub lot: u64,
    pub holding: String,
    pub owner: String,
    pub right: Right,
    pub figure: Money,
    pub state: LandState,
    pub words: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RightHeldView {
    pub lot: u64,
    pub holding: String,
    pub from: String,
    pub right: Right,
    pub words: &'static str,
    pub paid: Money,
    pub since: GameTime,
    /// For a lease, what it costs each year and when that is next due.
    pub rent: Option<(Money, GameTime)>,
}

impl ProjectLandView {
    /// What it costs to keep the gangs assigned to the line while they wait for its land:
    /// "Its gangs' board will cost $80 each working day they wait, ...". None if none would.
    pub fn board_words(&self) -> Option<String> {
        Some(match (self.board_a_day, self.days) {
            (Money::ZERO, _) => return None,
            (a_day, 0.0) => format!("Its gangs' board will cost {a_day} each working day they wait: they can be paid off until the land is had."),
            (a_day, days) => format!(
                "Its gangs' board will cost {a_day} each working day they wait, up to {} in the {:.0} days until the last of what is asked for is had: they can be paid off until then.",
                self.board_waiting, days.ceil()
            ),
        })
    }
}

impl Dealings {
    pub fn charter(&self, province: ProvinceId) -> Option<&charters::Charter> {
        self.charters.iter().find(|c| c.province == province)
    }

    pub fn chartered(&self, province: ProvinceId) -> bool {
        self.charter(province).is_some_and(|c| c.held)
    }

    /// Carries track not yet looked at across a split.
    pub fn follow_split(&mut self, edge: EdgeId, second: EdgeId) {
        if self.openings.contains(&edge) {
            self.openings.push(second);
        }
    }
}

fn days(days: f64) -> Span {
    Span((days * 86_400.0) as i64)
}

pub(super) fn day_count(days: f64) -> String {
    match days.ceil().max(0.0) as i64 {
        1 => "1 day more".into(),
        n => format!("{n} days more"),
    }
}

/// "A", "A and B", "A, B and 7 more".
fn some_of(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

/// The cheapest right that settles with an owner once for all.
fn cheapest(offers: &[Offer]) -> Option<&Offer> {
    offers.iter().filter(|o| o.right != Right::Lease).min_by_key(|o| o.figure)
}

impl Simulation {
    // ---- Orders ----------------------------------------------------------------------

    /// Deals for the whole of a project's line: asks every owner the company has no right
    /// from, all at once, for the cheapest right that settles with them for good. Says who
    /// will not deal.
    pub fn deal_for_project(&mut self, project: ProjectId) -> Outcome<LineDealt> {
        let pieces = self.pieces_of(project).ok_or_else(|| Refusal::new("There is no such project."))?;
        self.deal_for_pieces(&pieces)
    }

    /// The same for track planned or ordered piece by piece.
    pub fn deal_for_pieces(&mut self, pieces: &[EdgeId]) -> Outcome<LineDealt> {
        self.refuse_if_bankrupt()?;
        self.need_country()?;
        let mut dealt = LineDealt::default();
        let wanted = self.wanted(pieces);
        for line in self.lines_of(pieces) {
            for province in self.country().expect("checked").governed(&line).into_iter().flatten() {
                let title = self.province_title(province);
                if self.dealings.charter(province).is_none() && !dealt.charters.contains(&title) {
                    dealt.charters.push(title);
                }
            }
        }
        let mut asked_any = false;
        for (under, ground) in wanted {
            if self.dealt_over(&under, &ground).is_some_and(|d| d.stage != Stage::Refused) {
                asked_any = true;
                continue;
            }
            match cheapest(&under.claim.offers).copied() {
                Some(offer) => {
                    dealt.asked += 1;
                    dealt.figures += offer.figure;
                    dealt.fees += self.lawyers(&self.name_in_deals(&under.claim.owner), offer.figure);
                    dealt.days = dealt.days.max(offer.days);
                    self.open_deal(&under, ground, Some(offer), Stage::Asked);
                }
                None => {
                    let (owner, _) = self.owner_words(&under.claim.owner);
                    dealt.refused.push((under.claim.holding.id.0, owner, under.claim.compelled.is_some()));
                    self.open_deal(&under, ground, None, Stage::Refused);
                }
            }
        }
        if dealt.asked == 0 && dealt.refused.is_empty() {
            let why = if asked_any { "Everybody on that line has been asked already." } else { "The company needs nothing more from anybody on that line." };
            return Err(Refusal::new(why));
        }
        if dealt.asked > 0 {
            let owners = if dealt.asked == 1 { "One owner has".into() } else { format!("{} owners have", dealt.asked) };
            let sum = match (dealt.figures, dealt.fees) {
                (Money::ZERO, Money::ZERO) => "for nothing".into(),
                (figures, Money::ZERO) => format!("for {figures} in all"),
                (figures, fees) => format!("for {figures} in all and {fees} to the lawyers"),
            };
            self.note(format!("{owners} been asked for land, {sum}: {:.0} days for the slowest.", dealt.days));
        }
        if !dealt.refused.is_empty() {
            let names: Vec<String> = dealt.refused.iter().map(|r| r.1.clone()).collect();
            self.note(format!("No land is to be had from {}.", some_of(&names)));
        }
        Ok(dealt)
    }

    /// Asks one owner on a planned line for one of the rights they offer
    /// ([`LotStateView::offers`]).
    pub fn ask_for_land(&mut self, pieces: &[EdgeId], lot: u64, right: Right) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        for (under, ground) in self.wanted_of(pieces, lot)? {
            let Some(offer) = under.claim.offers.iter().find(|o| o.right == right).copied() else {
                let (owner, _) = self.owner_words(&under.claim.owner);
                return Err(Refusal::new(match under.claim.disposition {
                    Disposition::Closed => format!("{owner}: nobody is let through. The line must go round."),
                    _ => format!("{owner} does not offer that."),
                }));
            };
            let (owner, _) = self.owner_words(&under.claim.owner);
            self.open_deal(&under, ground, Some(offer), Stage::Asked);
            let what = words::right(right).to_lowercase();
            self.note(format!("{owner} has been asked, {what}: {}, in about {:.0} days.", offer.figure, offer.days));
        }
        Ok(())
    }

    /// Has the strip over one holding on a planned line taken by law. The company must
    /// have the province's charter.
    pub fn take_by_law(&mut self, pieces: &[EdgeId], lot: u64) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        for (under, ground) in self.wanted_of(pieces, lot)? {
            let province = under.claim.holding.province;
            let title = self.province_title(province);
            if !self.dealings.chartered(province) {
                return Err(Refusal::new(format!("Only a railway with the charter of the {title} may have land taken there.")));
            }
            let Some(award) = under.claim.compelled else {
                return Err(Refusal::new(match under.claim.owner {
                    Owner::Crown => "It is public land: there is nobody to take it from.",
                    _ => "The law does not let that land be taken. The line must go round.",
                }));
            };
            let (owner, _) = self.owner_words(&under.claim.owner);
            self.open_deal(&under, ground, Some(award), Stage::Compelled);
            self.note(format!(
                "The company has asked for the land of {owner} to be taken: about {} to pay, in some {:.0} days.",
                award.figure, award.days
            ));
        }
        Ok(())
    }

    /// Gives up a dealing. An owner who has signed is free again, and one before the
    /// arbitrators is left in peace.
    pub fn withdraw_dealing(&mut self, dealing: u32) -> Outcome<()> {
        let found = self.dealings.deals.iter().position(|d| d.id == dealing);
        let deal = self.dealings.deals.remove(found.ok_or_else(|| Refusal::new("There is no such dealing."))?);
        self.note(format!("The company no longer asks for the land of {}.", deal.owner));
        Ok(())
    }

    // ---- What is under way -----------------------------------------------------------

    fn need_country(&self) -> Outcome<()> {
        match (&self.country, &self.country_record) {
            (Some(_), _) => Ok(()),
            (None, Some(_)) => Err(Refusal::new("The land office has not found its books yet. Ask again shortly.")),
            (None, None) => Err(Refusal::new("There is nobody to ask: the country has not been surveyed.")),
        }
    }

    /// What the lawyers ask for a dealing: nothing where the government gives the land, for
    /// that is a form to fill in and no title to search.
    fn lawyers(&self, owner: &str, figure: Money) -> Money {
        if figure == Money::ZERO && owner == GOVERNMENT { Money::ZERO } else { Money::dollars(self.rules.country.conveyancing) }
    }

    /// Every holding under some pieces of track that the company has not the right to, and
    /// the ground wanted on it.
    fn wanted(&self, pieces: &[EdgeId]) -> Vec<(Under, Ground)> {
        let Some(country) = self.country() else { return Vec::new() };
        let mut wanted = Vec::new();
        for points in self.lines_of(pieces) {
            for under in country.under(&points, self.today()) {
                let legs = self.wanting(&under, &points);
                if !legs.is_empty() {
                    wanted.push((under, Ground::of(&points, &legs)));
                }
            }
        }
        wanted
    }

    /// One holding on a planned line, to begin a dealing over.
    fn wanted_of(&self, pieces: &[EdgeId], lot: u64) -> Outcome<Vec<(Under, Ground)>> {
        self.need_country()?;
        let wanted: Vec<_> = self.wanted(pieces).into_iter().filter(|(u, _)| u.claim.holding.id.0 == lot).collect();
        if wanted.is_empty() {
            return Err(Refusal::new("The company needs nothing there, or has it already."));
        }
        let signed = |(u, g): &(Under, Ground)| {
            self.dealt_over(u, g).is_some_and(|d| matches!(d.stage, Stage::Option { .. } | Stage::Compelled))
        };
        if wanted.iter().any(signed) {
            return Err(Refusal::new("That is as good as settled. Withdraw from it first."));
        }
        Ok(wanted)
    }

    /// The dealing over a holding for this same ground.
    fn dealt_over(&self, under: &Under, ground: &Ground) -> Option<&Deal> {
        let slack = self.rules.country.right_slack;
        let middle = |leg: &[glam::DVec2]| leg[0].midpoint(leg[1]);
        // By the ground, not the number: strips are numbered afresh when one is divided.
        let lot = under.claim.holding.id.undivided();
        self.dealings.deals.iter().find(|d| {
            d.lot.undivided() == lot
                && ground.runs.iter().flat_map(|run| run.windows(2)).all(|leg| d.ground.covers(middle(leg), slack))
        })
    }

    /// Begins a dealing in place of any there was over the same ground.
    fn open_deal(&mut self, under: &Under, ground: Ground, offer: Option<Offer>, stage: Stage) {
        if let Some(old) = self.dealt_over(under, &ground).map(|d| d.id) {
            self.dealings.deals.retain(|d| d.id != old);
        }
        let now = self.now();
        let claim = &under.claim;
        let takes = offer.map_or(0.0, |o| o.days);
        let answers = if stage == Stage::Asked { takes * self.rules.country.agree_share } else { takes };
        let deal = Deal {
            id: self.dealings.next,
            lot: claim.holding.id,
            holding: words::lot(&claim.holding),
            owner: self.name_in_deals(&claim.owner),
            title: claim.since.zip(claim.how),
            estate: matches!(claim.owner, Owner::Estate { .. }),
            right: offer.map_or(Right::Way, |o| o.right),
            figure: offer.map_or(Money::ZERO, |o| o.figure),
            stage,
            since: now,
            next: now + days(answers),
            closes: now + days(takes),
            short: false,
            ground,
        };
        self.dealings.next += 1;
        self.dealings.deals.push(deal);
    }

    /// The land office's hour: charters granted, track opened reported to the governments,
    /// answers read, papers done and rents paid. Nothing in a game without a country.
    pub(crate) fn run_land_office(&mut self, now: GameTime) {
        if self.country_record.is_none() {
            return;
        }
        self.grant_charters(now);
        self.pay_rents(now);
        if self.country.is_none() {
            return;
        }
        self.report_openings();
        self.learn_laws();
        self.read_post(now);
        self.close_dealings(now);
        self.tell_of_settled(now);
    }

    fn pay_rents(&mut self, now: GameTime) {
        let mut rent = Money::ZERO;
        for (yearly, due) in self.dealings.rights.iter_mut().filter_map(|r| r.rent.as_mut()) {
            while *due <= now {
                rent += *yearly;
                *due += Span::days(365);
            }
        }
        self.charge_for(rent, Category::Operating, About::Line);
    }

    /// Reads the answers that have come. On Mondays it is looked into whether the others
    /// still have their land.
    fn read_post(&mut self, now: GameTime) {
        let date = self.calendar().date(now);
        let monday = date.weekday == Weekday::Monday && date.time_of_day() == POST;
        let waits = |d: &&Deal| match d.stage {
            Stage::Asked => monday || d.next <= now,
            // Whoever comes after somebody who would not deal may think otherwise.
            Stage::Refused => monday,
            _ => false,
        };
        let waiting = self.dealings.deals.iter().filter(waits);
        for id in waiting.map(|d| d.id).collect::<Vec<_>>() {
            if self.changed_hands(id) {
                continue;
            }
            let option = days(self.rules.country.option_days);
            let calendar = self.calendar();
            let Some(deal) = self.dealings.deals.iter_mut().find(|d| d.id == id && d.stage == Stage::Asked && d.next <= now) else { continue };
            deal.stage = Stage::Option { until: (&calendar.date(deal.closes + option)).into() };
            deal.next = deal.closes;
        }
    }

    /// Asks afresh if the land has another owner than the one first asked.
    fn changed_hands(&mut self, id: u32) -> bool {
        let Some(deal) = self.dealings.deals.iter().find(|d| d.id == id && !d.estate).cloned() else { return false };
        let now_there = self.now_there(&deal);
        // The same owner by the same title, though the strip may have another number now.
        let same = |u: &Under| u.claim.since.zip(u.claim.how) == deal.title && self.name_in_deals(&u.claim.owner) == deal.owner;
        if let Some(lot) = now_there.iter().find(|(u, _)| same(u)).map(|(u, _)| u.claim.holding.id) {
            self.dealings.deals.iter_mut().filter(|d| d.id == id).for_each(|d| d.lot = lot);
            return false;
        }
        self.dealings.deals.retain(|d| d.id != id);
        for (under, ground) in now_there.into_iter().filter(|(_, g)| !g.runs.is_empty()) {
            // The end of the ground may be a neighbour's too, who has been asked already.
            if self.dealt_over(&under, &ground).is_some() {
                continue;
            }
            let alike = under.claim.offers.iter().find(|o| o.right == deal.right).copied();
            let offer = alike.or_else(|| cheapest(&under.claim.offers).copied());
            let (owner, _) = self.owner_words(&under.claim.owner);
            let was = &deal.owner;
            let news = match (under.claim.how, offer) {
                (Some(How::Died), Some(o)) => {
                    format!("{was} has died before signing. The executors ask {} for the company's right, in about {:.0} days.", o.figure, o.days)
                }
                (_, Some(o)) if deal.stage == Stage::Refused => {
                    format!("The land of {was}, who would not deal, is now that of {owner}, who asks {} for the company's right.", o.figure)
                }
                (_, Some(o)) => {
                    format!("The land of {was} is now that of {owner}, who asks {} for the company's right where {} was asked before.", o.figure, deal.figure)
                }
                (_, None) => format!("The land of {was} is now that of {owner}, who will not deal."),
            };
            self.note(news);
            let stage = if offer.is_some() { Stage::Asked } else { Stage::Refused };
            self.open_deal(&under, ground, offer, stage);
        }
        true
    }

    /// Everybody who now has some of the ground of a dealing, and what is wanted of each.
    fn now_there(&self, deal: &Deal) -> Vec<(Under, Ground)> {
        let Some(country) = self.country() else { return Vec::new() };
        let mut found = Vec::new();
        for run in &deal.ground.runs {
            let theirs = country.under(run, self.today()).into_iter();
            for under in theirs.filter(|u| u.claim.holding.id.undivided() == deal.lot.undivided()) {
                let legs = self.wanting(&under, run);
                found.push((under, Ground::of(run, &legs)));
            }
        }
        found
    }

    fn name_in_deals(&self, owner: &Owner) -> String {
        if *owner == Owner::Crown { GOVERNMENT.into() } else { self.owner_words(owner).0 }
    }

    /// Pays for whatever is ready, and takes it.
    fn close_dealings(&mut self, now: GameTime) {
        let ready = |d: &&Deal| d.next <= now && matches!(d.stage, Stage::Option { .. } | Stage::Compelled);
        let ready: Vec<u32> = self.dealings.deals.iter().filter(ready).map(|d| d.id).collect();
        let today = self.today();
        for id in ready {
            let i = self.dealings.deals.iter().position(|d| d.id == id).expect("just found");
            let deal = self.dealings.deals[i].clone();
            let lawyers = self.lawyers(&deal.owner, deal.figure);
            let cost = deal.figure + lawyers;
            if self.can_pay(cost).is_err() {
                let lapsed = matches!(deal.stage, Stage::Option { until } if today > until);
                if lapsed {
                    self.dealings.deals.remove(i);
                    self.note(format!("{} has waited long enough for {cost}, and is bound no longer.", deal.owner));
                } else {
                    let waiting = &mut self.dealings.deals[i];
                    waiting.next = now + Span::DAY;
                    if !std::mem::replace(&mut waiting.short, true) {
                        self.note(format!("The company cannot pay {} the {cost} that would settle for the land.", deal.owner));
                    }
                }
                continue;
            }
            self.dealings.deals.remove(i);
            let lease = deal.right == Right::Lease;
            if lease {
                self.charge_for(deal.figure, Category::Operating, About::Line);
                self.charge_for(lawyers, Category::Capital, About::Line);
            } else {
                self.charge_for(cost, Category::Capital, About::Line);
            }
            if deal.right == Right::Whole {
                let most = self.now_there(&deal).into_iter().max_by_key(|(u, _)| u.legs.len());
                let lot = most.map_or(deal.lot, |(u, _)| u.claim.holding.id);
                self.convey(Deed { lots: vec![lot], to: Holder::Party(PLAYER), on: today });
            }
            self.dealings.settled_for += cost;
            if !self.dealings.settled.contains(&deal.owner) {
                self.dealings.settled.push(deal.owner.clone());
            }
            self.dealings.rights.push(Held {
                lot: deal.lot,
                holding: deal.holding,
                from: deal.owner,
                right: deal.right,
                paid: cost,
                since: now,
                rent: lease.then_some((deal.figure, now + Span::days(365))),
                ground: deal.ground,
            });
            self.dealings.stale = true;
        }
    }

    /// Says on a Monday, or once there is nobody left, whom the company has settled with.
    fn tell_of_settled(&mut self, now: GameTime) {
        let left = self.dealings.deals.iter().filter(|d| d.stage != Stage::Refused).count();
        let date = self.calendar().date(now);
        let monday = date.weekday == Weekday::Monday && date.time_of_day() == POST;
        if self.dealings.settled.is_empty() || !(monday || left == 0) {
            return;
        }
        let from = std::mem::take(&mut self.dealings.settled);
        let paid = std::mem::take(&mut self.dealings.settled_for);
        let rest = match left {
            0 => String::new(),
            1 => " One more is still to be settled with.".into(),
            n => format!(" {n} more are still to be settled with."),
        };
        let paid = if paid == Money::ZERO { "nothing".into() } else { paid.to_string() };
        self.note(format!("The company has its right over the land of {}, for {paid}.{rest}", some_of(&from)));
    }

    /// Puts land in somebody's name, in the country and in what is saved of it.
    pub(super) fn convey(&mut self, deed: Deed) {
        if let Some(record) = &mut self.country_record {
            record.holdings.deeds.push(deed.clone());
        }
        if let Some(country) = self.country_mut() {
            country.holdings.convey(deed);
        }
    }

    // ---- How things stand ------------------------------------------------------------

    pub(super) fn days_until(&self, time: GameTime) -> f64 {
        (time - self.now()).as_days().max(0.0)
    }

    pub(super) fn days_until_words(&self, time: GameTime) -> String {
        day_count(self.days_until(time))
    }

    fn state_of(&self, deal: &Deal) -> LandState {
        let days = self.days_until(deal.closes);
        match deal.stage {
            Stage::Asked => LandState::Asked { days },
            Stage::Option { .. } | Stage::Done => LandState::Optioned { days },
            Stage::Compelled => LandState::Compelled { days },
            Stage::Refused => LandState::Refused,
        }
    }

    pub(super) fn deal_words(&self, deal: &Deal, owner: &str) -> String {
        let left = self.days_until_words(deal.closes);
        match deal.stage {
            _ if deal.short => format!("Waiting for the money to pay {owner}"),
            Stage::Asked => format!("Waiting for {owner}, who has been asked: {left}"),
            Stage::Option { .. } | Stage::Done => format!("Waiting for the papers of {owner}, who has signed: {left}"),
            Stage::Compelled => format!("Waiting for the arbitrators, over the land of {owner}: {left}"),
            Stage::Refused => format!("{owner} will not let the line through"),
        }
    }

    /// Whose land a project needs, how far the company has got with each, and how far along
    /// the line its gangs may work. None if there is no such project, or no country.
    pub fn project_land(&self, project: ProjectId) -> Option<ProjectLandView> {
        let mut view = self.pieces_land(&self.pieces_of(project)?)?;
        if let (Some(_), Some(p), Some(labour)) = (view.stops_at, self.land.project(project), &self.land.rules.labour) {
            let pattern = self.land.company.pattern;
            let men: u32 = self.land.gangs().iter().filter(|g| p.gangs().contains(&g.id)).map(|g| g.men()).sum();
            view.board_a_day = Money::dollars(f64::from(men * pattern.shifts.clamp(1, 3)) * labour.board);
            view.board_waiting = view.board_a_day.scaled((view.days * f64::from(pattern.days.count()) / 7.0).ceil());
        }
        Some(view)
    }

    /// The same for any pieces of track.
    pub fn pieces_land(&self, pieces: &[EdgeId]) -> Option<ProjectLandView> {
        let country = self.country()?;
        let party = |p| self.land_owner_name(p);
        let mut view = ProjectLandView::default();
        let mut before = 0.0;
        let mut counted = BTreeSet::new();
        for points in self.lines_of(pieces) {
            let to = |leg: usize| points[..=leg].windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
            let mut stops = |leg: usize| {
                let at = before + to(leg);
                view.stops_at = Some(view.stops_at.map_or(at, |s| s.min(at)));
            };
            let governed = country.governed(&points);
            let mut wanted: Vec<ProvinceId> = Vec::new();
            for (leg, province) in governed.iter().enumerate() {
                let Some(province) = province.filter(|p| !self.dealings.chartered(*p)) else { continue };
                if !wanted.contains(&province) {
                    wanted.push(province);
                    stops(leg);
                }
            }
            let mut lots = Vec::new();
            for under in country.under(&points, self.today()) {
                let legs = self.wanting(&under, &points);
                let claim = &under.claim;
                let deal = legs.first().and_then(|k| self.deal_over(claim, points[*k].midpoint(points[*k + 1])));
                let public = claim.owner == Owner::Crown;
                let state = match deal {
                    _ if legs.is_empty() => {
                        let held = self.dealings.rights.iter().rev().find(|r| r.lot.undivided() == claim.holding.id.undivided());
                        LandState::Held(held.map_or(Right::Whole, |r| r.right))
                    }
                    _ if public => LandState::Public,
                    Some(deal) => self.state_of(deal),
                    None => LandState::Unasked,
                };
                if !legs.is_empty() && !public {
                    stops(legs[0]);
                }
                let mut lot = claim_state(claim, &party, self.today());
                lot.fees = cheapest(&claim.offers).map_or(Money::ZERO, |o| self.lawyers(&self.name_in_deals(&claim.owner), o.figure));
                lot.words = match (deal, state) {
                    (Some(deal), _) => self.deal_words(deal, &deal.owner),
                    (None, LandState::Held(right)) => format!("The company's: {}", held_words(right)),
                    (None, LandState::Public) => "Public land, which a chartered railway may enter".into(),
                    (None, _) => format!("{} has not been asked", lot.owner),
                };
                if let Some(deal) = deal.filter(|d| counted.insert(d.id) && d.stage != Stage::Refused) {
                    view.to_pay += deal.figure + self.lawyers(&deal.owner, deal.figure);
                    view.days = view.days.max(self.days_until(deal.closes));
                }
                lot.deal = deal.filter(|d| d.stage != Stage::Refused).map(|d| (d.id, d.right, d.figure));
                lot.state = state;
                lot.from = before + to(under.legs[0]);
                lot.length = metres(&points, &under.legs);
                lots.push(lot);
            }
            before += to(points.len() - 1);
            for lot in &lots {
                match lot.state {
                    LandState::Public | LandState::Held(_) => view.held += 1,
                    LandState::Asked { .. } | LandState::Optioned { .. } => view.asked += 1,
                    LandState::Refused => view.refused += 1,
                    LandState::Compelled { .. } => view.compelled += 1,
                    LandState::Unasked => view.unasked += 1,
                }
            }
            view.lots.extend(lots);
            for province in wanted {
                if view.charters.iter().any(|c| c.province == province.0) {
                    continue;
                }
                let charter = self.dealings.charter(province);
                view.days = charter.map_or(view.days, |c| view.days.max(self.days_until(c.due)));
                view.charters.push(CharterWanted {
                    province: province.0,
                    title: self.province_title(province),
                    words: self.bar_words(&super::possession::Bar::Charter(province)),
                    asked: charter.is_some(),
                });
            }
        }
        Some(view)
    }

    /// Every dealing under way or refused, the first begun first.
    pub fn dealings(&self) -> Vec<DealingView> {
        let view = |d: &Deal| DealingView {
            id: d.id,
            lot: d.lot.0,
            holding: d.holding.clone(),
            owner: d.owner.clone(),
            right: d.right,
            figure: d.figure,
            state: self.state_of(d),
            words: self.deal_words(d, &d.owner),
        };
        self.dealings.deals.iter().map(view).collect()
    }

    /// Every right over land that the company has, the first had first.
    pub fn land_rights(&self) -> Vec<RightHeldView> {
        let view = |r: &Held| RightHeldView {
            lot: r.lot.0,
            holding: r.holding.clone(),
            from: r.from.clone(),
            right: r.right,
            words: held_words(r.right),
            paid: r.paid,
            since: r.since,
            rent: r.rent,
        };
        self.dealings.rights.iter().map(view).collect()
    }

    /// Tells the player, once work is ordered, how far it can go.
    pub(crate) fn tell_of_closed_ground(&mut self, project: ProjectId) {
        let Some(view) = self.project_land(project) else { return };
        let Some(at) = view.stops_at else { return };
        let name = self.land.project(project).map(|p| p.name().to_string()).unwrap_or_default();
        let charter = view.charters.first().map(|c| c.words.clone());
        let owner = view.lots.iter().filter(|l| !matches!(l.state, LandState::Held(_) | LandState::Public));
        let why = charter.or_else(|| owner.min_by(|a, b| a.from.total_cmp(&b.from)).map(|l| l.words.clone())).unwrap_or_default();
        let far = if at < 50.0 { "no gang may begin".into() } else { format!("no gang may work past {:.1} km", at / 1_000.0) };
        let board = view.board_words().map_or(String::new(), |words| format!(" {words}"));
        self.note(format!("{name}: {far}. {why}.{board}"));
    }
}

fn held_words(right: Right) -> &'static str {
    match right {
        Right::Sale => "the strip, bought",
        Right::Way => "a right of way for ever",
        Right::Lease => "the strip, leased by the year",
        Right::Whole => "the whole holding",
    }
}

fn claim_state(
    claim: &logistically_region::owners::Claim,
    party: &dyn Fn(logistically_core::PartyId) -> String,
    on: When,
) -> LotStateView {
    let (owner, who) = words::owner(&claim.owner, on, party);
    LotStateView {
        lot: claim.holding.id.0,
        holding: words::lot(&claim.holding),
        owner,
        who,
        temper: words::disposition(claim.disposition),
        from: 0.0,
        length: 0.0,
        state: LandState::Unasked,
        words: String::new(),
        deal: None,
        offers: claim.offers.iter().map(super::land::right_view).collect(),
        award: claim.compelled.as_ref().map(super::land::right_view),
        fees: Money::ZERO,
    }
}
