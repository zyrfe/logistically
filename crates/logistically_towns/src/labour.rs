//! Labour: employers post jobs at a wage and a place; workers take the jobs they can
//! reach. The result is a staffing fraction per employer, which other subsystems use
//! to scale production.
//!
//! A worker can reach a job three ways: housed at it (company housing or a camp built
//! for that employer), walking to it from a town within [`WALK_RADIUS_M`], or commuting
//! where the caller says a trip takes no more than [`MAX_COMMUTE_MINUTES`]. Commuting
//! eats into the wage; a worker only takes a job whose wage, after commuting, meets
//! the reservation wage for their class.
//!
//! [`WALK_RADIUS_M`]: crate::tuning::WALK_RADIUS_M
//! [`MAX_COMMUTE_MINUTES`]: crate::tuning::MAX_COMMUTE_MINUTES
use crate::geom::P2;
use crate::tuning as t;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use logistically_core::{Money, SiteId, TownId};

/// Classes of worker.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Skill {
    Unskilled = 0,
    Skilled = 1,
}

impl Skill {
    pub const ALL: [Skill; 2] = [Skill::Unskilled, Skill::Skilled];

    pub fn index(self) -> usize {
        self as usize
    }

    /// The least a worker of this class will take, a month.
    pub fn reservation_wage(self) -> f64 {
        match self {
            Skill::Unskilled => t::RESERVATION_WAGE_UNSKILLED,
            Skill::Skilled => t::RESERVATION_WAGE_SKILLED,
        }
    }
}

/// Jobs an employer offers this month. Wages are per month. Index the arrays by
/// [`Skill::index`].
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct JobPosting {
    pub site: SiteId,
    pub at: P2,
    pub openings: [u32; 2],
    pub wage: [Money; 2],
}

/// A daily trip the caller knows about: from a town to a site, door to door, one way.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Commute {
    pub town: TownId,
    pub site: SiteId,
    pub minutes: f64,
}

/// Why an employer is short of workers.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Shortfall {
    /// No town within walking distance or commute, and no housing at the site.
    NoReachableWorkers,
    /// Workers are in reach but none will work for the wage.
    WageTooLow,
    /// Workers are in reach and willing, but not enough of them.
    NotEnoughWorkers,
    /// The employer's housed workers are on strike.
    Strike,
}

/// How well an employer is staffed this month.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Staffing {
    pub site: SiteId,
    pub wanted: [f64; 2],
    pub filled: [f64; 2],
    /// Filled, split by how workers get there.
    pub housed: f64,
    pub walking: f64,
    pub commuting: f64,
    /// Share of wanted jobs worked, 0 to 1. One when nothing is wanted; zero on strike.
    pub fraction: f64,
    pub on_strike: bool,
    pub shortfall: Option<Shortfall>,
}

/// Workers in one town available to take jobs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pool {
    pub town: TownId,
    pub at: P2,
    pub available: [f64; 2],
    /// The employer this town houses workers for, if it is a company town or camp.
    pub housed_for: Option<SiteId>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reach {
    Housed,
    Walk,
    Commute(f64),
}

impl Reach {
    /// Share of the wage left after the journey.
    pub fn wage_share(self) -> f64 {
        match self {
            Reach::Housed | Reach::Walk => 1.0,
            Reach::Commute(min) => (1.0 - min / t::COMMUTE_ZERO_WAGE_MINUTES).max(0.0),
        }
    }

    fn rank(self) -> (u8, f64) {
        match self {
            Reach::Housed => (0, 0.0),
            Reach::Walk => (1, 0.0),
            Reach::Commute(m) => (2, m),
        }
    }
}

/// Commute times by town and site, keeping the shortest when several are given.
pub fn commute_table(commutes: &[Commute]) -> HashMap<(TownId, SiteId), f64> {
    let mut table = HashMap::with_capacity(commutes.len());
    for c in commutes {
        if c.minutes.is_finite() && c.minutes >= 0.0 {
            let e = table.entry((c.town, c.site)).or_insert(f64::INFINITY);
            *e = c.minutes.min(*e);
        }
    }
    table
}

/// How, if at all, workers living in `town` at `home` reach a job at `site`.
pub fn reach(
    town: TownId,
    home: P2,
    housed_for: Option<SiteId>,
    site: SiteId,
    at: P2,
    commutes: &HashMap<(TownId, SiteId), f64>,
) -> Option<Reach> {
    // Housing only helps if it is near the work: a camp the railhead has left far
    // behind houses no one for it.
    if home.distance(at) <= t::WALK_RADIUS_M {
        return Some(if housed_for == Some(site) { Reach::Housed } else { Reach::Walk });
    }
    match commutes.get(&(town, site)) {
        Some(&m) if m <= t::MAX_COMMUTE_MINUTES => Some(Reach::Commute(m)),
        _ => None,
    }
}

/// The outcome of matching.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct MatchResult {
    /// One per posting, in posting order.
    pub staffing: Vec<Staffing>,
    /// Workers employed, per pool, by class.
    pub employed: Vec<[f64; 2]>,
    /// Wages earned by each pool's workers this month, dollars, after commuting.
    pub earnings: Vec<f64>,
}

/// Matches workers to jobs. Housed workers fill their own employer first; then, class
/// by class, the best-paying employers hire first, from the nearest willing workers
/// (housed, then walking, then the shortest commute). Last, skilled workers still out
/// of work take unskilled jobs that pay enough. `striking` employers keep their
/// workers but get no work from them.
pub fn match_labour(
    pools: &[Pool],
    jobs: &[JobPosting],
    commutes: &HashMap<(TownId, SiteId), f64>,
    striking: &[SiteId],
) -> MatchResult {
    let mut left: Vec<[f64; 2]> = pools.iter().map(|p| p.available.map(|a| a.max(0.0))).collect();
    let mut employed = vec![[0.0; 2]; pools.len()];
    let mut earnings = vec![0.0; pools.len()];
    let mut staffing: Vec<Staffing> = jobs
        .iter()
        .map(|j| Staffing {
            site: j.site,
            wanted: j.openings.map(f64::from),
            filled: [0.0; 2],
            housed: 0.0,
            walking: 0.0,
            commuting: 0.0,
            fraction: 1.0,
            on_strike: false,
            shortfall: None,
        })
        .collect();
    // Which pools can reach which job, nearest first. Computed once.
    let reachable: Vec<Vec<(usize, Reach)>> = jobs
        .iter()
        .map(|j| {
            let mut r: Vec<(usize, Reach)> = pools
                .iter()
                .enumerate()
                .filter_map(|(n, p)| reach(p.town, p.at, p.housed_for, j.site, j.at, commutes).map(|r| (n, r)))
                .collect();
            r.sort_by(|a, b| a.1.rank().partial_cmp(&b.1.rank()).unwrap_or(std::cmp::Ordering::Equal));
            r
        })
        .collect();
    let mut wage_refused = vec![false; jobs.len()];

    // One hiring pass for a job and a class of job, drawing on a class of worker.
    let mut hire = |job: usize, job_class: Skill, worker: Skill, housed_only: bool, staffing: &mut [Staffing]| {
        let wage = jobs[job].wage[job_class.index()].as_dollars();
        let floor = match (job_class, worker) {
            (Skill::Unskilled, Skill::Skilled) => worker.reservation_wage() * t::SKILLED_DOWNGRADE_SHARE,
            _ => worker.reservation_wage(),
        };
        for &(pool, how) in &reachable[job] {
            let st = &mut staffing[job];
            let need = st.wanted[job_class.index()] - st.filled[job_class.index()];
            if need <= 1e-9 {
                break;
            }
            if housed_only && how != Reach::Housed {
                continue;
            }
            let have = left[pool][worker.index()];
            if have <= 1e-9 {
                continue;
            }
            let take_home = wage * how.wage_share();
            if take_home < floor {
                wage_refused[job] = true;
                continue;
            }
            let n = need.min(have);
            left[pool][worker.index()] -= n;
            employed[pool][worker.index()] += n;
            earnings[pool] += n * take_home;
            st.filled[job_class.index()] += n;
            match how {
                Reach::Housed => st.housed += n,
                Reach::Walk => st.walking += n,
                Reach::Commute(_) => st.commuting += n,
            }
        }
    };

    for job in 0..jobs.len() {
        for class in Skill::ALL {
            hire(job, class, class, true, &mut staffing);
        }
    }
    for class in Skill::ALL {
        let mut order: Vec<usize> = (0..jobs.len()).collect();
        order.sort_by_key(|&j| std::cmp::Reverse(jobs[j].wage[class.index()]));
        for &job in &order {
            hire(job, class, class, false, &mut staffing);
        }
    }
    let mut order: Vec<usize> = (0..jobs.len()).collect();
    order.sort_by_key(|&j| std::cmp::Reverse(jobs[j].wage[Skill::Unskilled.index()]));
    for &job in &order {
        hire(job, Skill::Unskilled, Skill::Skilled, false, &mut staffing);
    }

    for (n, st) in staffing.iter_mut().enumerate() {
        let wanted = st.wanted[0] + st.wanted[1];
        let filled = st.filled[0] + st.filled[1];
        st.fraction = if wanted > 0.0 { (filled / wanted).min(1.0) } else { 1.0 };
        if filled + 1e-9 < wanted {
            st.shortfall = Some(if reachable[n].is_empty() {
                Shortfall::NoReachableWorkers
            } else if wage_refused[n] && filled <= 1e-9 {
                Shortfall::WageTooLow
            } else {
                Shortfall::NotEnoughWorkers
            });
        }
        if striking.contains(&st.site) {
            st.on_strike = true;
            st.fraction = 0.0;
            st.shortfall = Some(Shortfall::Strike);
        }
    }
    MatchResult {
        staffing,
        employed,
        earnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(site: u32, at: P2, unskilled: u32, wage: f64) -> JobPosting {
        JobPosting {
            site: SiteId(site),
            at,
            openings: [unskilled, 0],
            wage: [Money::dollars(wage), Money::dollars(60.0)],
        }
    }

    fn pool(town: u32, at: P2, unskilled: f64) -> Pool {
        Pool {
            town: TownId(town),
            at,
            available: [unskilled, 0.0],
            housed_for: None,
        }
    }

    #[test]
    fn workers_within_walking_distance_fill_jobs() {
        let jobs = [job(1, P2::new(1000.0, 0.0), 10, 40.0)];
        let pools = [pool(0, P2::new(0.0, 0.0), 50.0)];
        let r = match_labour(&pools, &jobs, &HashMap::new(), &[]);
        assert_eq!(r.staffing[0].fraction, 1.0);
        assert_eq!(r.staffing[0].walking, 10.0);
        assert_eq!(r.employed[0][0], 10.0);
    }

    #[test]
    fn a_job_out_of_reach_goes_unfilled_and_says_why() {
        let jobs = [job(1, P2::new(20_000.0, 0.0), 10, 40.0)];
        let pools = [pool(0, P2::new(0.0, 0.0), 50.0)];
        let r = match_labour(&pools, &jobs, &HashMap::new(), &[]);
        assert_eq!(r.staffing[0].fraction, 0.0);
        assert_eq!(r.staffing[0].shortfall, Some(Shortfall::NoReachableWorkers));
    }

    #[test]
    fn a_commute_the_caller_supplies_makes_a_job_reachable() {
        let jobs = [job(1, P2::new(20_000.0, 0.0), 10, 40.0)];
        let pools = [pool(0, P2::new(0.0, 0.0), 50.0)];
        let commutes = commute_table(&[Commute {
            town: TownId(0),
            site: SiteId(1),
            minutes: 30.0,
        }]);
        let r = match_labour(&pools, &jobs, &commutes, &[]);
        assert_eq!(r.staffing[0].commuting, 10.0);
        // Commuting costs: they take home less than the posted wage.
        assert!(r.earnings[0] < 400.0);
    }

    #[test]
    fn the_better_paying_employer_hires_first() {
        let jobs = [
            job(1, P2::new(100.0, 0.0), 10, 30.0),
            job(2, P2::new(200.0, 0.0), 10, 50.0),
        ];
        let pools = [pool(0, P2::new(0.0, 0.0), 12.0)];
        let r = match_labour(&pools, &jobs, &HashMap::new(), &[]);
        assert_eq!(r.staffing[1].fraction, 1.0);
        assert!((r.staffing[0].fraction - 0.2).abs() < 1e-9);
    }

    #[test]
    fn nobody_works_below_the_reservation_wage() {
        let jobs = [job(1, P2::new(100.0, 0.0), 10, 10.0)];
        let pools = [pool(0, P2::new(0.0, 0.0), 50.0)];
        let r = match_labour(&pools, &jobs, &HashMap::new(), &[]);
        assert_eq!(r.staffing[0].shortfall, Some(Shortfall::WageTooLow));
    }

    #[test]
    fn housed_workers_serve_their_own_employer_first() {
        let site = P2::new(100.0, 0.0);
        let jobs = [job(1, site, 10, 40.0), job(2, site, 10, 80.0)];
        let mut camp = pool(0, site, 10.0);
        camp.housed_for = Some(SiteId(1));
        let r = match_labour(&[camp], &jobs, &HashMap::new(), &[]);
        assert_eq!(r.staffing[0].housed, 10.0);
        assert_eq!(r.staffing[1].fraction, 0.0);
    }
}
