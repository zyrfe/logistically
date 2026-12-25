//! Keeping what is built: what the banks, cuttings, bridges and works of the open line cost
//! by the month, and renewing what wears out.
//!
//! The land says what each thing costs a year, how long it lasts and what renewing it costs
//! ([`logistically_land::World::keeping`]). At the turn of each month the company pays a
//! twelfth of a year, and each structure's age is looked at. One that will be worn out soon
//! is told of. One that is worn out has trains slowed over it, and long after that it is
//! shut; a fence or a wall beside the line slows nobody, and at last guards nothing. An
//! order renews it: it is paid for at once and the line is shut there for some days. The
//! company may have everything renewed as it falls due.
use crate::country::{ClosureCause, ClosureView, Reach};
use crate::finance::About;
use crate::{Money, Outcome, Refusal, Simulation};
use glam::DVec2;
use logistically_core::{GameTime, Span};
use logistically_economy::Category;
use logistically_land::{Design, EdgeId, Keeping, Kept, LineWork, WorkKind};
use serde::{Deserialize, Serialize};

const DAYS_A_YEAR: f64 = 365.25;

/// How far gone a structure is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Wear {
    Sound,
    /// To be renewed within some months.
    DueSoon,
    /// Worn out: trains go slowly over it.
    Overdue,
    /// Past use: the line is shut there, or what stood beside it guards it no longer.
    Spent,
}

/// A structure that is not sound, as the month found it.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Worn {
    edge: EdgeId,
    from: f64,
    to: f64,
    what: Keeping,
    wear: Wear,
}

/// A structure being renewed.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Renewing {
    edge: EdgeId,
    from: f64,
    to: f64,
    what: Keeping,
    since: GameTime,
    until: GameTime,
    cost: Money,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Upkeep {
    renew_as_due: bool,
    worn: Vec<Worn>,
    renewing: Vec<Renewing>,
    /// Trains are to be told of new speeds at the next hour.
    changed: bool,
}

impl Upkeep {
    /// Whether a protection no longer guards anything.
    pub fn is_spent(&self, edge: EdgeId, work: &LineWork) -> bool {
        self.worn.iter().any(|w| {
            w.wear == Wear::Spent && w.edge == edge && w.what == Keeping::Work(work.kind) && (w.from - work.from).abs() < 0.01
        })
    }

    pub fn follow_split(&mut self, edge: EdgeId, at: f64, second: EdgeId) {
        let worn = self.worn.iter_mut().map(|w| (&mut w.edge, &mut w.from, &mut w.to));
        let renewing = self.renewing.iter_mut().map(|w| (&mut w.edge, &mut w.from, &mut w.to));
        for (e, from, to) in worn.chain(renewing) {
            if *e == edge && 0.5 * (*from + *to) > at {
                (*e, *from, *to) = (second, (*from - at).max(0.0), *to - at);
            }
        }
    }

    /// Whether anything shuts the line.
    pub fn any_shut(&self) -> bool {
        self.track().any(|(_, shut)| shut)
    }

    /// The pieces of track that are not as they should be, and whether they are shut and not only slowed.
    pub fn track(&self) -> impl Iterator<Item = (EdgeId, bool)> + '_ {
        let renewing = self.renewing.iter().filter(|r| bears_trains(r.what)).map(|r| (r.edge, true));
        let worn = self.worn.iter().filter(|w| w.wear >= Wear::Overdue && bears_trains(w.what));
        renewing.chain(worn.map(|w| (w.edge, w.wear == Wear::Spent)))
    }

    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

/// Whether trains run over, through or close under it, so that they are in danger if it
/// fails.
fn bears_trains(what: Keeping) -> bool {
    match what {
        Keeping::Bridge(_) | Keeping::Tunnel => true,
        Keeping::Level | Keeping::Bank | Keeping::Cutting => false,
        Keeping::Work(kind) => match kind {
            WorkKind::TimberCulvert
            | WorkKind::StoneCulvert
            | WorkKind::LargerWaterway
            | WorkKind::SnowShed
            | WorkKind::RockGallery
            | WorkKind::RetainingWall
            | WorkKind::ToeWall
            | WorkKind::Mattress => true,
            WorkKind::FlatterSlopes
            | WorkKind::Benching
            | WorkKind::Drain
            | WorkKind::Riprap
            | WorkKind::SnowFence
            | WorkKind::DeflectingWall
            | WorkKind::RockCatch => false,
        },
    }
}

/// One structure, for a list of them.
#[derive(Clone, PartialEq, Debug)]
pub struct StructureUpkeepView {
    /// These three name it to [`Simulation::renew_structure`].
    pub edge: EdgeId,
    pub what: Keeping,
    pub from: f64,
    pub to: f64,
    pub name: &'static str,
    pub at: DVec2,
    /// "2.4 km from Thornhurst".
    pub place: String,
    pub first_cost: Money,
    /// What it costs a year to keep.
    pub a_year: Money,
    /// When it was built or last renewed, and years since. None if it was always there.
    pub since: Option<GameTime>,
    pub age: Option<f64>,
    /// Years it lasts, when it is to be renewed and when, if it is not, it is past use.
    /// None if it lasts for ever.
    pub lasts: Option<f64>,
    pub due: Option<GameTime>,
    pub spent: Option<GameTime>,
    pub wear: Wear,
    /// What renewing it costs, and the days it shuts the line.
    pub renewal: Money,
    pub shut_days: f64,
    /// When the work now going on will be done.
    pub renewing_until: Option<GameTime>,
}

/// What the line costs to keep, the track itself apart.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct UpkeepView {
    /// The first to fall due first.
    pub structures: Vec<StructureUpkeepView>,
    /// Dollars a year now: all together, and of that the banks and cuttings.
    pub a_year: Money,
    pub earthworks: Money,
    /// Everything is renewed as it falls due.
    pub renew_as_due: bool,
}

fn is_structure(what: Keeping) -> bool {
    matches!(what, Keeping::Bridge(_) | Keeping::Tunnel | Keeping::Work(_))
}

fn years_after(since: GameTime, years: f64) -> GameTime {
    since + Span((years * DAYS_A_YEAR * 86_400.0) as i64)
}

impl Simulation {
    fn wear_of(&self, kept: &Kept, now: GameTime) -> Wear {
        let r = &self.rules.upkeep;
        let Some(since) = kept.since.filter(|_| kept.lasts > 0.0) else { return Wear::Sound };
        let after = |years: f64| now >= years_after(since, years);
        if after(kept.lasts * (1.0 + r.spent_after)) {
            Wear::Spent
        } else if after(kept.lasts) {
            Wear::Overdue
        } else if after(kept.lasts - r.warned_before) {
            Wear::DueSoon
        } else {
            Wear::Sound
        }
    }

    /// Days the line is shut to renew something.
    fn renewal_days(&self, kept: &Kept) -> f64 {
        if !bears_trains(kept.what) {
            return 0.0;
        }
        let r = &self.rules.upkeep;
        let (days, metres_a_day) = match kept.what {
            Keeping::Bridge(Design::Timber) => r.timber_bridge_days,
            Keeping::Bridge(_) => r.other_bridge_days,
            Keeping::Tunnel => r.tunnel_days,
            Keeping::Work(WorkKind::SnowShed) => r.shed_days,
            Keeping::Work(WorkKind::TimberCulvert | WorkKind::StoneCulvert | WorkKind::LargerWaterway) => {
                return r.culvert_days;
            }
            _ => r.wall_days,
        };
        days + (kept.to - kept.from) / metres_a_day
    }

    /// What the banks, cuttings and structures cost for a month.
    pub(crate) fn charge_structures(&mut self) {
        let now = self.now();
        let year: f64 = self.land.keeping().iter().map(|k| k.a_year_at(now).as_dollars()).sum();
        self.charge_for(Money::dollars(year / 12.0), Category::Maintenance, About::Line);
    }

    /// Looks at the age of everything, at the turn of a month: tells of what is newly due,
    /// overdue or past use, and renews it if that is the standing order.
    pub(crate) fn look_over_structures(&mut self, now: GameTime) {
        let kept = self.land.keeping();
        let mut worn: Vec<(Kept, Wear)> = Vec::new();
        for k in kept.into_iter().filter(|k| is_structure(k.what)) {
            let wear = self.wear_of(&k, now);
            if wear > Wear::Sound {
                worn.push((k, wear));
            }
        }
        if self.upkeep.renew_as_due {
            worn.retain(|(k, wear)| *wear < Wear::Overdue || self.renew_kept(k).is_err());
        }
        let old = std::mem::take(&mut self.upkeep.worn);
        let was = |k: &Kept| {
            let same = old.iter().find(|w| w.edge == k.edge && w.what == k.what && (w.from - k.from).abs() < 0.01);
            same.map_or(Wear::Sound, |w| w.wear)
        };
        let news: Vec<(Kept, Wear)> = worn.iter().filter(|(k, wear)| *wear > was(k)).copied().collect();
        self.upkeep.worn =
            worn.iter().map(|(k, wear)| Worn { edge: k.edge, from: k.from, to: k.to, what: k.what, wear: *wear }).collect();
        if news.iter().any(|(_, wear)| *wear >= Wear::Overdue) {
            self.upkeep.changed = true;
        }
        if news.iter().any(|(k, wear)| *wear == Wear::Spent && matches!(k.what, Keeping::Work(_))) {
            self.strikes.line_changed();
        }
        for wear in [Wear::DueSoon, Wear::Overdue, Wear::Spent] {
            for bears in [true, false] {
                let these: Vec<&Kept> =
                    news.iter().filter(|(k, w)| *w == wear && bears_trains(k.what) == bears).map(|(k, _)| k).collect();
                self.tell_of_wear(wear, bears, &these);
            }
        }
    }

    fn tell_of_wear(&mut self, wear: Wear, bears: bool, these: &[&Kept]) {
        let Some(first) = these.first() else { return };
        let r = &self.rules.upkeep;
        let place = self.beside(self.middle_of(first.edge, first.from, first.to));
        let mut what = format!("{} {place}", first.what.name());
        if these.len() > 1 {
            what += &format!(" and {} more such", these.len() - 1);
        }
        let cost: Money = these.iter().map(|k| k.renewal).sum();
        let text = match wear {
            Wear::Sound => return,
            Wear::DueSoon => {
                let due = first.since.map_or(self.now(), |since| years_after(since, first.lasts));
                format!("{what}: to be renewed from {}, for {cost}.", self.calendar().date(due))
            }
            Wear::Overdue if bears => format!(
                "{what}: now due for renewal, which would cost {cost}. Until that is done trains are held to {:.0} km/h there.",
                r.worn_speed * 3.6
            ),
            Wear::Overdue => format!("{what}: now due for renewal, which would cost {cost}."),
            Wear::Spent if bears => {
                format!("{what}: past use, and the line is shut there. Renewal would cost {cost}.")
            }
            Wear::Spent => format!("{what}: past use, and no guard to the line any longer. Renewal would cost {cost}."),
        };
        self.note(text);
    }

    fn middle_of(&self, edge: EdgeId, from: f64, to: f64) -> DVec2 {
        self.land.track.edge(edge).map_or(self.land.home, |e| e.segment.point(0.5 * (from + to)))
    }

    /// Opens the line where a renewal is finished.
    pub(crate) fn finish_renewals(&mut self, now: GameTime) {
        let (done, left): (Vec<Renewing>, Vec<Renewing>) =
            std::mem::take(&mut self.upkeep.renewing).into_iter().partition(|r| r.until <= now);
        self.upkeep.renewing = left;
        for r in done {
            let place = self.beside(self.middle_of(r.edge, r.from, r.to));
            self.note(format!("{} {place}: renewed, and the line is open there.", r.what.name()));
        }
    }

    fn renew_kept(&mut self, kept: &Kept) -> Outcome<Money> {
        self.can_pay(kept.renewal)?;
        let days = self.renewal_days(kept);
        let gone = || Refusal::new(format!("{}: it is not there any more.", kept.what.name()));
        let cost = self.land.renew(kept).ok_or_else(gone)?;
        self.charge_for(cost, Category::Maintenance, About::Line);
        let now = self.now();
        let same = |w: &Worn| w.edge == kept.edge && w.what == kept.what && (w.from - kept.from).abs() < 0.01;
        if self.upkeep.worn.iter().any(|w| same(w) && w.wear == Wear::Spent) {
            self.strikes.line_changed();
        }
        self.upkeep.worn.retain(|w| !same(w));
        self.upkeep.changed = true;
        let place = self.beside(self.middle_of(kept.edge, kept.from, kept.to));
        let name = kept.what.name();
        if days > 0.0 {
            let until = now + Span((days * 86_400.0) as i64);
            let Kept { edge, from, to, what, .. } = *kept;
            self.upkeep.renewing.push(Renewing { edge, from, to, what, since: now, until, cost });
            let took = crate::country::time_words(days * 24.0);
            self.note(format!("Renewing {} {place} for {cost}: the line is shut there for {took}.", name.to_lowercase()));
        } else {
            self.note(format!("{name} {place}: renewed for {cost}."));
        }
        Ok(cost)
    }

    /// Renews one structure, named as [`Simulation::upkeep`] lists it, whatever its age. It
    /// is paid for at once, and the line is shut there while it is done.
    pub fn renew_structure(&mut self, edge: EdgeId, what: Keeping, from: f64) -> Outcome<Money> {
        self.refuse_if_bankrupt()?;
        let kept = self.land.keeping().into_iter();
        let kept = kept.filter(|k| is_structure(k.what)).find(|k| k.edge == edge && k.what == what && (k.from - from).abs() < 0.01);
        let kept = kept.ok_or_else(|| Refusal::new("There is no such structure on the open line."))?;
        if kept.renewal <= Money::ZERO || kept.lasts <= 0.0 {
            return Err(Refusal::new(format!("{}: it never needs renewing.", what.name())));
        }
        if self.upkeep.renewing.iter().any(|r| r.edge == edge && r.what == what && (r.from - from).abs() < 0.01) {
            return Err(Refusal::new(format!("{}: it is being renewed already.", what.name())));
        }
        self.renew_kept(&kept)
    }

    /// Whether everything is to be renewed as it falls due, as long as there is money.
    /// Given, the order covers what is overdue already.
    pub fn set_renew_as_due(&mut self, on: bool) -> Outcome<()> {
        self.refuse_if_bankrupt()?;
        self.upkeep.renew_as_due = on;
        if on {
            self.look_over_structures(self.now());
            self.look_over_line();
        }
        Ok(())
    }

    /// What the line costs to keep, structure by structure. Asks the land about all of the
    /// line: ask when a panel opens, not every frame.
    pub fn upkeep(&self) -> UpkeepView {
        let now = self.now();
        let mut out = UpkeepView { renew_as_due: self.upkeep.renew_as_due, ..UpkeepView::default() };
        for k in self.land.keeping() {
            let a_year = k.a_year_at(now);
            out.a_year += a_year;
            if !is_structure(k.what) {
                out.earthworks += a_year;
                continue;
            }
            let at = self.middle_of(k.edge, k.from, k.to);
            let lasting = k.since.filter(|_| k.lasts > 0.0);
            let renewing = self.upkeep.renewing.iter();
            let renewing = renewing.filter(|r| r.edge == k.edge && r.what == k.what && (r.from - k.from).abs() < 0.01);
            out.structures.push(StructureUpkeepView {
                edge: k.edge,
                what: k.what,
                from: k.from,
                to: k.to,
                name: k.what.name(),
                at,
                place: self.beside(at),
                first_cost: k.first_cost,
                a_year,
                since: k.since,
                age: k.since.map(|since| (now - since).as_days() / DAYS_A_YEAR),
                lasts: (k.lasts > 0.0).then_some(k.lasts),
                due: lasting.map(|since| years_after(since, k.lasts)),
                spent: lasting.map(|since| years_after(since, k.lasts * (1.0 + self.rules.upkeep.spent_after))),
                wear: self.wear_of(&k, now),
                renewal: k.renewal,
                shut_days: self.renewal_days(&k),
                renewing_until: renewing.map(|r| r.until).next(),
            });
        }
        out.structures.sort_by_key(|s| (s.due.is_none(), s.due));
        out
    }

    /// Track shut or slowed by what is worn or being renewed.
    pub(crate) fn worn_track(&self) -> Vec<ClosureView> {
        let view = |cause, reach: Reach, words| ClosureView {
            cause,
            at: self.middle_of(reach.0, reach.1, reach.2),
            reaches: vec![reach],
            since: None,
            until: None,
            limit: None,
            cost: Money::ZERO,
            words,
        };
        let mut out = Vec::new();
        for r in self.upkeep.renewing.iter().filter(|r| bears_trains(r.what)) {
            let words = format!("{} being renewed until {}", r.what.name(), self.calendar().date(r.until));
            let shut = view(ClosureCause::Renewing(r.what), (r.edge, r.from, r.to), words);
            out.push(ClosureView { since: Some(r.since), until: Some(r.until), cost: r.cost, ..shut });
        }
        for w in self.upkeep.worn.iter().filter(|w| w.wear >= Wear::Overdue && bears_trains(w.what)) {
            let limit = (w.wear == Wear::Overdue).then_some(self.rules.upkeep.worn_speed);
            let words = match limit {
                Some(speed) => format!("{} worn out: trains held to {:.0} km/h", w.what.name(), speed * 3.6),
                None => format!("{} past use: shut until it is renewed", w.what.name()),
            };
            out.push(ClosureView { limit, ..view(ClosureCause::WornOut(w.what), (w.edge, w.from, w.to), words) });
        }
        out
    }

    /// Whether anything at all shuts some of the line.
    pub(crate) fn line_is_shut(&self) -> bool {
        self.weather.any_shut() || self.strikes.any_shut() || self.upkeep.any_shut()
    }
}
