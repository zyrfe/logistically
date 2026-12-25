//! The first year of a company in a country, played by the simulation's own orders: a line
//! to the nearest business that sells at home, the land for it asked for on the first day,
//! a train on it as soon as it is open, and the year run out.
use super::plans::{keep_afloat, lengthen};
use super::*;
use logistically_land::ProjectId;
use logistically_sim::Stop;

/// Contract gangs taken on beside the company's own.
const GANGS: usize = 3;
/// Cash the company borrows to keep.
const FLOOR: f64 = 15_000.0;

/// What came of the year.
pub struct FirstYear {
    pub works: SiteId,
    /// Metres in a straight line from home.
    pub distance: f64,
    pub project: Option<ProjectId>,
    /// Days from the start of the game until the line was open and until the works sent
    /// something, if that came about in the year.
    pub open_after: Option<u32>,
    pub first_load_after: Option<u32>,
    pub carried: f64,
}

/// Plans a line toward a place as one project: false if no way on could be surveyed.
fn plan_line(sim: &mut Simulation, target: DVec2) -> (Option<ProjectId>, bool) {
    let mut project = None;
    for _ in 0..80 {
        let anchors = sim.land.anchors();
        let off = |p: DVec2| p.distance(target);
        let a = anchors.iter().min_by(|a, b| off(a.position).total_cmp(&off(b.position))).expect("the line has free ends");
        let left = off(a.position);
        if left < 700.0 {
            return (project, true);
        }
        let toward = (target - a.position).normalize();
        let mut best: Option<(f64, logistically_land::Proposal)> = None;
        for share in [1.0, 0.7, 0.4, 0.25] {
            for swing in [0.0f64, 0.25, -0.25, 0.5, -0.5, 0.8, -0.8] {
                for lift in [0.0f32, 3.0, -3.0, 6.0, -6.0, 12.0, -12.0] {
                    let aim = a.position + DVec2::from_angle(swing).rotate(toward) * left.min(1_200.0) * share;
                    let Some(p) = sim.land.propose(a.anchor, aim, lift) else { continue };
                    let gained = left - off(p.pieces.last().map_or(a.position, |x| x.segment.end()));
                    if p.problems.is_empty() && gained >= 40.0 {
                        let score = p.crew_days / gained;
                        if best.as_ref().is_none_or(|b| score < b.0) {
                            best = Some((score, p));
                        }
                    }
                }
            }
        }
        let Some((_, p)) = best else { return (project, false) };
        project = Some(sim.plan_proposal(project, &p).expect("a clean survey can be planned").project);
    }
    (project, false)
}

/// Plays the opening and the rest of the year, telling `say` what is done.
pub fn play(sim: &mut Simulation, say: &mut dyn FnMut(&Simulation, String)) -> FirstYear {
    let start = sim.now();
    let year = sim.calendar().date(start).year;
    let home = sim.home();
    let market = sim.market(home.town);
    let sells_at_home = |s: &logistically_sim::SiteView| s.needs.iter().any(|n| !n.inbound && n.other_end == market);
    let nearest = sim
        .sites()
        .into_iter()
        .filter(|s| s.business.is_some() && sells_at_home(s))
        .min_by(|a, b| a.at.distance(home.at).total_cmp(&b.at.distance(home.at)))
        .expect("some business wants a line to home");
    let distance = nearest.at.distance(home.at);
    say(sim, format!("The company begins at {} in the {}. The nearest business that would sell there is {}, {:.1} km off.",
        home.name, home.province.clone().unwrap_or_default(), nearest.name, distance / 1e3));
    let mut told = FirstYear { works: nearest.id, distance, project: None, open_after: None, first_load_after: None, carried: 0.0 };
    let (project, whole) = plan_line(sim, nearest.at);
    told.project = project;
    let Some(project) = project.filter(|_| whole) else {
        say(sim, "No way could be surveyed all the way there.".into());
        return told;
    };
    sim.land.rename_project(project, "First line");
    let pieces = sim.land.project(project).expect("just planned").pieces().to_vec();
    // What water lies across it.
    let across = |p: &logistically_land::EdgeId| sim.land.terrain.waters_across(&sim.land.track.edge(*p).expect("planned").segment);
    let mut waters: Vec<f64> = pieces.iter().flat_map(across).map(|c| c.width).collect();
    let length: f64 = pieces.iter().map(|p| sim.land.track.edge(*p).expect("planned").segment.length).sum();
    waters.sort_by(|a, b| b.total_cmp(a));
    say(sim, format!("{:.1} km of line are planned in {} pieces, over {} waters, the widest {:.0} m.",
        length / 1e3, pieces.len(), waters.len(), waters.first().copied().unwrap_or(0.0)));
    let view = sim.project_land(project).expect("there is a country");
    let public = view.lots.iter().filter(|l| l.state == logistically_sim::LandState::Public).count();
    say(sim, format!("It crosses {} holdings, {public} of them public land.", view.lots.len()));
    for charter in view.charters.iter().filter(|c| !c.asked) {
        sim.ask_for_charter(charter.province).expect("it can be asked for");
    }
    let mut to_take = Vec::new();
    match sim.deal_for_project(project) {
        Ok(dealt) => {
            for (lot, who, lawful) in dealt.refused {
                if lawful {
                    say(sim, format!("{who} will not deal, and the arbitrators must settle it."));
                    to_take.push(lot);
                } else {
                    say(sim, format!("{who} will not deal, and no law can make them: the line should have gone round."));
                }
            }
        }
        Err(why) => say(sim, format!("There was nobody to deal with: {why}")),
    }
    hire_gangs(sim, GANGS);
    let gangs: Vec<GangId> = sim.land.gangs().iter().map(|g| g.id).collect();
    sim.land.assign_gangs(project, &gangs);
    assert!(sim.start_project(project), "there is a gang to do it");

    let days_from = |sim: &Simulation| (sim.now() - start).as_days().round() as u32;
    let this_year = |sim: &Simulation| sim.calendar().date(sim.now()).year == year;
    while this_year(sim) && pieces.iter().any(|p| !sim.land.track.edge(*p).expect("ordered").is_open()) {
        // Only a chartered railway may ask, and a province takes its time over a charter.
        to_take.retain(|lot| sim.take_by_law(&pieces, *lot).is_err());
        keep_afloat(sim, Money::dollars(FLOOR));
        sim.run_for(Span::DAY);
        for heap in 0..50 {
            if sim.land.company.spoil <= sim.land.rules.spoil_limit / 2.0 {
                break;
            }
            sim.land.tip_spoil(sim.land.home + DVec2::new(900.0 + 40.0 * f64::from(heap % 5), 40.0 * f64::from(heap / 5)));
        }
        if days_from(sim) % 30 == 0 {
            let open = pieces.iter().filter(|p| sim.land.track.edge(**p).expect("ordered").is_open()).count();
            let waits = pieces.iter().find_map(|p| sim.awaited(*p)).unwrap_or_else(|| "Nobody is waited for".into());
            say(sim, format!("{open} of {} pieces open. {waits}. {} in hand.", pieces.len(), sim.cash()));
        }
    }
    if !this_year(sim) {
        say(sim, "The line was not open by the end of the year.".into());
        return told;
    }
    told.open_after = Some(days_from(sim));
    say(sim, format!("The line is open. {} in hand.", sim.cash()));
    let own: Vec<GangId> = sim.land.gangs().iter().map(|g| g.id).collect();
    pay_off(sim, own);

    let there = terminal_near(sim, nearest.at);
    let at_home = terminal_near(sim, home.at + (nearest.at - home.at).normalize() * 90.0);
    let out = nearest.needs.iter().position(|n| !n.inbound && n.other_end == market).expect("it sells at home");
    let goods = nearest.needs[out].commodity;
    agree_rate(sim, nearest.id, out);
    // Men for the works, if none live near it.
    let hours = sim.now() + Span::hours(2);
    while sim.now() < hours {
        sim.run_for(Span::HOUR);
    }
    let site = sim.site_view(nearest.id).expect("it is there");
    say(sim, format!("{}: {} ({}).", site.name, site.state, site.why.join("; ")));
    if site.why.iter().any(|w| w.contains("workers")) {
        match sim.build_company_town(nearest.id, 30) {
            Ok(_) => say(sim, "Thirty company houses are put up beside it.".into()),
            Err(why) => say(sim, format!("No houses could be built there: {why}")),
        }
    }
    let train = sim.line.works_train.expect("the company has its first train");
    sim.set_service(train, vec![Stop::load_at(there, &[goods], true).at_most(Span::hours(24)), Stop::unload_at(at_home)])
        .expect("it can run");
    if nearest.what.to_lowercase().contains("logging") {
        lengthen(sim, train, &["log_car", "log_car", "log_car", "log_car"]);
    }
    let came = |sim: &Simulation| sim.traffic().iter().filter(|f| f.commodity == goods).map(|f| f.ever.quantity).sum::<f64>();
    let mut looked = String::new();
    while this_year(sim) {
        keep_afloat(sim, Money::dollars(5_000.0));
        sim.run_for(Span::DAY);
        if told.first_load_after.is_none() && came(sim) > 0.0 {
            told.first_load_after = Some(days_from(sim));
        }
        let Some(site) = sim.site_view(nearest.id) else { continue };
        if site.state != looked {
            say(sim, format!("{}: {} ({}).", site.name, site.state, site.why.join("; ")));
            looked = site.state;
        }
    }
    told.carried = came(sim);
    told
}
