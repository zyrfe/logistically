//! What each works did with its time, month by month: how much of what its plant could do
//! was done, and what the rest was lost to.
use crate::Simulation;
use logistically_core::{GameTime, SiteId};
use logistically_industry::{Cause, Report, add_lost};
use serde::{Deserialize, Serialize};

/// A works' month.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct WorkMonth {
    pub start: GameTime,
    /// Days so far, days of the whole plant's work done in them, and days of it lost.
    pub days: f64,
    pub ran: f64,
    pub lost: Vec<(Cause, f64)>,
    /// Units made of its main product.
    pub made: f64,
}

impl WorkMonth {
    pub fn new(start: GameTime) -> WorkMonth {
        WorkMonth { start, days: 0.0, ran: 0.0, lost: Vec::new(), made: 0.0 }
    }

    /// Adds an hour's production. A store that is full because the customers will take no
    /// more is put down to them, not to the railway.
    pub fn add(&mut self, report: &Report, made: f64, customers_full: bool) {
        self.days += report.days;
        self.ran += report.ran;
        self.made += made;
        for &(cause, days) in &report.lost {
            let cause = if customers_full && matches!(cause, Cause::StoreFull(_)) { Cause::Orders } else { cause };
            add_lost(&mut self.lost, cause, days);
        }
    }

    /// The share of its time lost to causes that pass.
    pub fn share_lost(&self, to: impl Fn(Cause) -> bool) -> f64 {
        if self.days <= 0.0 {
            return 0.0;
        }
        self.lost.iter().filter(|(c, _)| to(*c)).fold(0.0, |sum, (_, d)| sum + d) / self.days
    }

    pub fn share_ran(&self) -> f64 {
        if self.days > 0.0 { self.ran / self.days } else { 0.0 }
    }
}

/// What held a works back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Limit {
    /// Nothing: it ran at the limit of its plant.
    Plant,
    Hands,
    /// It ran short of something it uses. More trains may bring it, if there is any.
    Inputs,
    /// Its goods were not taken away fast enough. More trains would help.
    Transport,
    /// Its customers would take no more. More trains would not help.
    Customers,
    /// Its deposit is worked out or grows back too slowly.
    Deposit,
    /// Its river, lake or well gives less than it could use. More trains would not help.
    Water,
}

/// A share of a works' time lost, and to what.
#[derive(Clone, PartialEq, Debug)]
pub struct LostView {
    pub limit: Limit,
    /// 0 to 1, of the time in the month so far.
    pub share: f64,
    /// "outbound store full", "short of logs".
    pub what: String,
}

/// A works' month.
#[derive(Clone, PartialEq, Debug)]
pub struct WorkMonthView {
    pub start: GameTime,
    /// "June 1871".
    pub month: String,
    pub days: f64,
    /// Share of its plant's full output it reached, 0 to 1.
    pub ran: f64,
    /// Units made of its main product.
    pub made: f64,
    /// What it lost the rest to, greatest first.
    pub lost: Vec<LostView>,
    /// What cost it most, or its plant if it lost next to nothing.
    pub limit: Limit,
    /// "Ran at 74%: outbound store full 20% of the time, short of logs 6%."
    pub words: String,
}

impl Simulation {
    /// What a works did with its time, oldest month first, the one now running last.
    /// Empty until the works is built.
    pub fn works_record(&self, site: SiteId) -> Vec<WorkMonthView> {
        let venture = self.ventures.iter().find(|v| v.site == site);
        venture.into_iter().flat_map(|v| &v.record).map(|m| self.work_month_view(m)).collect()
    }

    pub(crate) fn work_month_view(&self, m: &WorkMonth) -> WorkMonthView {
        let mut lost: Vec<LostView> = m
            .lost
            .iter()
            .filter(|_| m.days > 0.0)
            .map(|&(cause, days)| {
                let name = |c| self.catalog.get(c).name.to_lowercase();
                let (limit, what) = match cause {
                    Cause::Hands => (Limit::Hands, "short of hands".into()),
                    Cause::Input(c) => (Limit::Inputs, format!("short of {}", name(c))),
                    Cause::StoreFull(c) => (Limit::Transport, format!("outbound store full of {}", name(c))),
                    Cause::Orders => (Limit::Customers, "customers taking no more".into()),
                    Cause::Deposit => (Limit::Deposit, "deposit cut or worked out".into()),
                    Cause::NoRecipe => (Limit::Plant, "plant with nothing to make".into()),
                    Cause::Water => (Limit::Water, "short of water".into()),
                };
                LostView { limit, share: days / m.days, what }
            })
            .collect();
        lost.sort_by(|a, b| b.share.total_cmp(&a.share));
        let date = self.calendar().date(m.start);
        let mut words = format!("Ran at {:.0}%", m.share_ran() * 100.0);
        let told: Vec<String> = lost
            .iter()
            .filter(|l| l.share >= 0.005)
            .enumerate()
            .map(|(i, l)| format!("{} {:.0}%{}", l.what, l.share * 100.0, if i == 0 { " of the time" } else { "" }))
            .collect();
        if !told.is_empty() {
            words += &format!(": {}", told.join(", "));
        }
        let limit = lost.first().filter(|l| l.share >= self.rules.limit_shown_from).map_or(Limit::Plant, |l| l.limit);
        WorkMonthView {
            start: m.start,
            month: format!("{} {}", date.month_name(), date.year),
            days: m.days,
            ran: m.share_ran(),
            made: m.made,
            lost,
            limit,
            words: words + ".",
        }
    }

    /// Begins a new month in every works' record.
    pub(crate) fn turn_records(&mut self, month: GameTime) {
        let keep = self.rules.record_months;
        for venture in self.ventures.iter_mut().filter(|v| v.works.is_some()) {
            venture.record.push_back(WorkMonth::new(month));
            while venture.record.len() > keep {
                venture.record.pop_front();
            }
        }
    }
}
