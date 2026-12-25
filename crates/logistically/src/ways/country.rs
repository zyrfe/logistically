//! Whose land a planned line takes and what threatens it: two parts of the tab that weighs
//! the ways to build it, and what is drawn of them on the ground.
use super::{Around, Section, Ways, cannot, heading, offered, quiet, warn};
use crate::{
    palette,
    projects::{Ask, ask, metres, plural},
    sheet::{Block, Tone, Words},
    sim::Sim,
    tool::thousands,
};
use bevy::{math::DVec2, prelude::*};
use logistically_core::Money;
use logistically_land::{EdgeId, WorkKind, World};
use logistically_sim::{ClaimView, HazardKind, HazardView, ProjectAnswer, RemedyView, RightView};

/// Owners listed until all are asked for: those who will not deal, then the dearest.
const FEW: usize = 6;
/// Metres between two drifts for them to be told of apart.
const DRIFTS_APART: f64 = 600.0;
/// Metres between the points at which an outline is laid on the ground, and how far over it.
const DRAPE: f64 = 40.0;
const LIFT: f32 = 2.5;

/// A hazard as the player picked it. The list changes with the plan, so it is found again
/// by what it is and where.
#[derive(Clone, Copy)]
pub struct Struck {
    kind: HazardKind,
    at: DVec2,
}

/// A line of the list of hazards: one hazard, or all the drifts of a stretch of plain.
struct Threat<'a> {
    /// Metres from the start of the project.
    from: f64,
    to: f64,
    /// With what would lessen each.
    members: Vec<(&'a HazardView, &'a [RemedyView])>,
}

impl<'a> Threat<'a> {
    fn hours(&self) -> f64 {
        self.members.iter().map(|(h, _)| h.a_year * h.damage.hours).sum()
    }

    /// The one that comes most often, or costs most.
    fn worst(&self) -> &'a HazardView {
        let weight = |h: &HazardView| (h.a_year * h.damage.hours, h.a_year);
        let mut worst = self.members[0].0;
        for (h, _) in &self.members {
            if weight(h) > weight(worst) {
                worst = h;
            }
        }
        worst
    }

    fn is(&self, struck: &Struck) -> bool {
        self.members.iter().any(|(h, _)| h.kind == struck.kind && h.at.distance(struck.at) < 1.0)
    }
}

/// Everything that threatens the line, the worst first.
fn threats(answer: &ProjectAnswer) -> Vec<Threat<'_>> {
    let mut out: Vec<Threat> = Vec::new();
    for line in &answer.lines {
        let mut drifts: Option<Threat> = None;
        for (hazard, remedies) in line.hazards.hazards.iter().zip(&line.remedies) {
            let (from, to) = (line.starts + hazard.from, line.starts + hazard.to);
            let one = Threat { from, to, members: vec![(hazard, remedies)] };
            if hazard.kind != HazardKind::Drift {
                out.push(one);
                continue;
            }
            match &mut drifts {
                Some(run) if from - run.to <= DRIFTS_APART => {
                    run.to = run.to.max(to);
                    run.members.extend(one.members);
                }
                _ => out.extend(drifts.replace(one)),
            }
        }
        out.extend(drifts);
    }
    out.sort_by(|a, b| (b.hours(), b.worst().a_year).partial_cmp(&(a.hours(), a.worst().a_year)).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Something that would lessen a threat.
struct Cure {
    words: String,
    price: Option<Money>,
    /// What to have built, and where: nothing if it is the line that must move.
    guards: Vec<(EdgeId, WorkKind, f64, f64)>,
}

fn cures(threat: &Threat) -> Vec<Cure> {
    if let [(_, remedies)] = threat.members[..] {
        return remedies.iter().map(|r| Cure { words: r.words.clone(), price: r.price, guards: r.guards.clone() }).collect();
    }
    // The same thing for every drift of the stretch.
    let places = threat.members.len();
    let mut out: Vec<(WorkKind, usize, f64, Cure)> = Vec::new();
    let mut raised: Vec<f64> = Vec::new();
    for remedy in threat.members.iter().flat_map(|(_, remedies)| *remedies) {
        raised.extend(remedy.raises);
        let (Some(first), Some(price)) = (remedy.guards.first(), remedy.price) else { continue };
        match out.iter_mut().find(|(kind, ..)| *kind == first.1) {
            Some((_, at, least, cure)) => {
                *at += 1;
                *least = least.min(remedy.removes);
                cure.price = Some(cure.price.unwrap_or(Money::ZERO) + price);
                cure.guards.extend(&remedy.guards);
            }
            None => {
                out.push((first.1, 1, remedy.removes, Cure { words: String::new(), price: Some(price), guards: remedy.guards.clone() }));
            }
        }
    }
    let mut cures: Vec<Cure> = Vec::new();
    if let (Some(low), Some(high)) =
        (raised.iter().copied().min_by(f64::total_cmp), raised.iter().copied().max_by(f64::total_cmp))
    {
        let by = if low == high { format!("{low}") } else { format!("{low} to {high}") };
        cures.push(Cure {
            words: format!("Raise the line by {by} m, at {} of the {places} places", raised.len()),
            price: None,
            guards: Vec::new(),
        });
    }
    cures.extend(out.into_iter().map(|(kind, at, least, cure)| Cure {
        words: format!("{} at {at} of the {places} places: stops {:.0}% of them", kind.name(), least * 100.0),
        ..cure
    }));
    cures
}

/// Whether all of it is in the plan already.
fn is_planned(land: &World, guards: &[(EdgeId, WorkKind, f64, f64)]) -> bool {
    !guards.is_empty()
        && guards.iter().all(|(edge, kind, from, to)| {
            let there = |w: &logistically_land::LineWork| w.asked && w.kind == *kind && w.from < *to && w.to > *from;
            land.track.edge(*edge).is_some_and(|e| e.works.iter().any(there))
        })
}

/// How many owners and threats an answer tells of.
pub fn counts(answer: &ProjectAnswer) -> (usize, usize) {
    (answer.lines.iter().map(|l| l.land.claims.len()).sum(), threats(answer).len())
}

/// What stands where the land and the hazards would, until the country is founded.
pub fn unsurveyed(around: &Around) -> Vec<Block> {
    match &around.founding {
        Some(stage) => vec![
            Block::Text(Words::toned(format!("The country is still being surveyed. {stage}"), Tone::Good)),
            quiet("Whose land this is, and what threatens the line, are told of when it is done."),
        ],
        None => vec![Block::Row(
            Words::new("The country has not been surveyed: nobody knows whose land this is, or what threatens the line."),
            vec![ask("Survey the country", Ask::Survey)],
        )],
    }
}

/// "Buy the strip: $74 in 36 days".
fn right_words(right: &RightView) -> String {
    let each = if right.yearly { " a year" } else { "" };
    format!("{}: {}{each}, {:.0} days", right.words, right.figure, right.days.ceil())
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

fn owner_words(from: f64, claim: &ClaimView) -> Words {
    let mut words = Words::new(format!("km {:.1}  {}", from / 1000.0, claim.owner));
    words = match claim.cheapest() {
        _ if claim.ours => words.then("  ours", Tone::Good),
        Some(way) if claim.will_not_deal() => words.then(format!("  {} by award", way.figure), Tone::Warn),
        Some(way) => words.then(format!("  {}", way.figure), Tone::Plain),
        None => words.then("  cannot be passed", Tone::Warn),
    };
    words.then(format!("\n  {}. {}", claim.holding, claim.temper), Tone::Quiet)
}

/// All there is to say of one owner.
fn owner_details(claim: &ClaimView) -> Vec<Block> {
    let who = if claim.who.is_empty() { String::new() } else { format!("{}. ", claim.who) };
    let hectares = |area: f64| format!("{:.1} ha", area / 10_000.0);
    let left = match claim.left.len() {
        0 => "nothing is left over".to_string(),
        1 => format!("{} left in one piece", hectares(claim.left[0])),
        n => format!("cut into {n}, of {}", claim.left.iter().map(|a| hectares(*a)).collect::<Vec<_>>().join(" and ")),
    };
    let mut out = vec![quiet(&format!(
        "  {who}{}\n  Holding worth {}. Wanted {}, worth {}; {left}; the rest loses {}.",
        claim.came_by,
        claim.worth,
        hectares(claim.area),
        claim.strip_worth,
        claim.severance
    ))];
    let mut lines: Vec<String> = claim.offers.iter().map(|o| format!("  {}", capital(&right_words(o)))).collect();
    if lines.is_empty() && !claim.ours {
        lines.push("  Offers nothing.".into());
    }
    if let Some(award) = &claim.award {
        lines.push(format!("  {}", capital(&right_words(award))));
    }
    out.push(Block::Text(Words::new(lines.join("\n"))));
    out
}

impl Ways {
    pub fn list_owners(&mut self, all: bool) {
        self.all_owners = all;
    }

    /// Picks an owner to look at, or lets go. Gives the place to look at.
    pub fn pick_owner(&mut self, lot: Option<u64>) -> Option<DVec2> {
        self.owner = lot;
        self.changes += 1;
        let claim = self.answer()?.lines.iter().flat_map(|l| &l.land.claims).find(|c| Some(c.lot) == lot)?;
        Some(claim.outline.iter().sum::<DVec2>() / claim.outline.len().max(1) as f64)
    }

    /// Picks a hazard to look at, or lets go. Gives the place to look at.
    pub fn pick_threat(&mut self, threat: Option<usize>) -> Option<DVec2> {
        let picked = threat.and_then(|i| {
            let worst = threats(self.answer()?).get(i)?.worst();
            Some(Struck { kind: worst.kind, at: worst.at })
        });
        self.threat = picked;
        self.changes += 1;
        Some(picked?.at)
    }

    /// Puts a remedy into the plan, or takes it out, everywhere along the hazard. Says what
    /// came of it if that needs saying.
    pub fn cure(&mut self, land: &mut World, threat: usize, cure: usize, build: bool) -> Option<String> {
        let answer = self.answer()?;
        let guards = cures(threats(answer).get(threat)?).get(cure)?.guards.clone();
        let mut refused = Vec::new();
        for (edge, kind, from, to) in &guards {
            let done = if build { land.protect(*edge, *kind, *from, *to) } else { land.unprotect(*edge, *kind, *from, *to) };
            if let Err(why) = done {
                refused.push(cannot(land, &why));
            }
        }
        let first = refused.first()?;
        Some(if refused.len() == guards.len() {
            first.clone()
        } else {
            format!("Not at {} of the {} places: {first}", refused.len(), guards.len())
        })
    }

    pub(super) fn land(&self, answer: &ProjectAnswer, around: &Around) -> Vec<Block> {
        let mut out = vec![heading("LAND FOR THE LINE")];
        let sum = |of: fn(&logistically_sim::LineLandView) -> Money| answer.lines.iter().map(|l| of(&l.land)).sum::<Money>();
        let total = |of: fn(&logistically_sim::LineLandView) -> f64| answer.lines.iter().map(|l| of(&l.land)).sum::<f64>();
        let (unwilling, barred) =
            answer.lines.iter().fold((0, 0), |sum, l| (sum.0 + l.land.unwilling, sum.1 + l.land.barred));
        let days = answer.lines.iter().map(|l| l.land.days).fold(0.0, f64::max);
        let mut owners: Vec<(f64, &ClaimView)> =
            answer.lines.iter().flat_map(|l| l.land.claims.iter().map(|c| (l.starts + c.from, c))).collect();
        let awards = sum(|l| l.awards);
        out.push(Block::Text(
            Words::new(format!("{} for the cheapest way through, {:.0} days for the slowest", sum(|l| l.cheapest), days.ceil()))
                .then(if awards > Money::ZERO { format!("; {awards} of it awards") } else { String::new() }, Tone::Quiet),
        ));
        out.push(quiet("The company cannot buy land yet: these are the terms to be had, and are not in the cost."));
        if unwilling > 0 {
            let how = if barred == 0 {
                "their land would have to be taken by law".to_string()
            } else {
                format!("{barred} cannot be passed at all")
            };
            out.push(warn(&format!("{} will not deal: {how}.", plural(unwilling, "owner"))));
        }
        let (wild, water) = (total(|l| l.unsurveyed), total(|l| l.water));
        let public: Vec<String> = [(wild, "in country nobody has surveyed"), (water, "over water")]
            .into_iter()
            .filter(|(length, _)| *length >= 1.0)
            .map(|(length, what)| format!("{} {what}", metres(length)))
            .collect();
        if !public.is_empty() {
            out.push(quiet(&format!("Public, and free to cross: {}.", public.join(" and "))));
        }
        for line in &answer.lines {
            for province in &line.land.provinces {
                out.push(Block::Text(Words::new(format!("{}, {:.1} km", province.title, province.length / 1000.0))));
                let known = around.country.and_then(|c| c.provinces.iter().find(|p| p.id == province.id));
                let mut laws = match known {
                    Some(known) if !known.policies.is_empty() => known.policies.join(" "),
                    _ => [&province.aid, &province.tax, &province.taking].map(String::as_str).join(" ").trim().to_string(),
                };
                if laws.is_empty() {
                    laws = "Not organised: there is nobody to grant, tax or forbid anything.".into();
                }
                out.push(quiet(&laws));
                let mut gifts = Vec::new();
                if province.cash > Money::ZERO {
                    gifts.push(province.cash.to_string());
                }
                if province.hectares >= 1.0 {
                    gifts.push(format!("about {} hectares of land", thousands(province.hectares)));
                }
                if !gifts.is_empty() {
                    let words = format!("For this line it would give {}.", gifts.join(" and "));
                    out.push(Block::Text(Words::toned(words, Tone::Good)));
                }
            }
        }
        let many = owners.len();
        out.push(heading(if self.all_owners || many <= FEW { "OWNERS, IN ORDER ALONG THE LINE" } else { "HOLDOUTS AND THE DEAREST" }));
        if !self.all_owners && many > FEW {
            let figure = |c: &ClaimView| c.cheapest().map_or(Money(i64::MAX), |w| w.figure);
            owners.sort_by_key(|(_, c)| (!c.will_not_deal(), std::cmp::Reverse(figure(c))));
            // The one looked at stays in sight.
            let picked = owners.iter().position(|(_, c)| Some(c.lot) == self.owner).filter(|i| *i >= FEW).map(|i| owners[i]);
            owners.truncate(FEW);
            owners.extend(picked);
        }
        for (i, (from, claim)) in owners.iter().enumerate() {
            let shown = self.owner == Some(claim.lot);
            let label = format!("{} {}", if shown { "Shut" } else { "Owner" }, i + 1);
            let button = ask(label, Ask::Owner((!shown).then_some(claim.lot))).chosen(shown);
            out.push(Block::Row(owner_words(*from, claim), vec![button]));
            if shown {
                out.extend(owner_details(claim));
            }
        }
        if many > FEW {
            out.push(Block::Buttons(vec![if self.all_owners {
                ask("Show only the awkward", Ask::Owners(false))
            } else {
                ask(format!("Show all {many} owners"), Ask::Owners(true))
            }]));
        }
        out
    }

    pub(super) fn hazards(&self, sim: &Sim, answer: &ProjectAnswer, fresh: bool) -> Vec<Block> {
        let mut out = vec![heading("HAZARDS, THE WORST FIRST")];
        let shut: f64 = answer.lines.iter().map(|l| l.hazards.shut_hours).sum();
        let threats = threats(answer);
        if threats.is_empty() {
            out.push(quiet("Nothing is known to threaten this line."));
            return out;
        }
        out.push(quiet(&format!("The line would be shut {:.0} hours in a usual year at the most, snow on the rails apart.", shut.ceil())));
        out.push(quiet("A surveyor's advice: nothing strikes the line in the game yet."));
        for (i, threat) in threats.iter().enumerate() {
            let shown = self.threat.as_ref().is_some_and(|picked| threat.is(picked));
            let label = format!("{} {}", if shown { "Shut" } else { "Hazard" }, i + 1);
            let button = ask(label, Ask::Threat((!shown).then_some(i))).chosen(shown);
            let worst = threat.worst();
            let places = threat.members.len();
            let often = if places > 1 { format!("{places} places, the worst {}", worst.how_often) } else { worst.how_often.clone() };
            let hours = match threat.hours() {
                hours if hours >= 1.0 => format!("; {hours:.0} hours a year"),
                _ => String::new(),
            };
            let words = Words::new(format!(
                "km {:.1} to {:.1}  {}",
                threat.from / 1000.0,
                threat.to / 1000.0,
                capital(worst.name)
            ))
            .then(format!("\n  {}{hours}\n  {}", capital(&often), worst.when), Tone::Quiet);
            out.push(Block::Row(words, vec![button]));
            if !shown {
                continue;
            }
            out.push(Block::Text(Words::new(worst.advice.clone())));
            let cures = cures(threat);
            if cures.is_empty() {
                out.push(quiet("Nothing is known that would lessen it."));
            }
            for (n, cure) in cures.iter().enumerate() {
                let planned = is_planned(&sim.land, &cure.guards);
                let price = cure.price.map_or(String::new(), |price| format!("\n  {price} to build"));
                let mut words = Words::new(format!("- {}", cure.words)).then(price, Tone::Quiet);
                if planned {
                    words = words.then("  in the plan", Tone::Good);
                }
                let label = if planned { "Take away" } else { "Add it" };
                let buttons = if cure.guards.is_empty() { Vec::new() } else { offered(fresh, ask(label, Ask::Cure(i, n, !planned))) };
                out.push(Block::Row(words, buttons));
            }
        }
        out
    }
}

/// What is drawn on the ground of the land and the hazards, laid on it once and kept until
/// something changes.
#[derive(Default)]
pub struct Marks {
    drawn_for: Option<u64>,
    lines: Vec<(Vec<Vec3>, Color)>,
}

impl Marks {
    pub fn draw(&mut self, gizmos: &mut Gizmos, land: &World, ways: &Ways) {
        if self.drawn_for != Some(ways.changes) {
            self.drawn_for = Some(ways.changes);
            self.lines = lines(land, ways);
        }
        for (points, colour) in &self.lines {
            gizmos.linestrip(points.iter().copied(), *colour);
        }
    }
}

fn lines(land: &World, ways: &Ways) -> Vec<(Vec<Vec3>, Color)> {
    let Some(answer) = ways.answer() else { return Vec::new() };
    let mut out = Vec::new();
    match ways.section {
        Section::Works => {}
        Section::Land => {
            let claims = || answer.lines.iter().flat_map(|l| &l.land.claims);
            for claim in claims().filter(|c| Some(c.lot) != ways.owner) {
                let colour = if claim.will_not_deal() { palette::WARN } else { palette::PAPER.with_alpha(0.55) };
                out.push((draped(land, &claim.outline, true), colour));
            }
            // The one looked at goes over its neighbours.
            for claim in claims().filter(|c| Some(c.lot) == ways.owner) {
                out.push((draped(land, &claim.outline, true), palette::OURS));
            }
        }
        Section::Hazards => {
            for threat in threats(answer).iter().filter(|t| ways.threat.as_ref().is_some_and(|picked| t.is(picked))) {
                for (hazard, _) in &threat.members {
                    out.push((draped(land, &hazard.outline, true), palette::WRONG));
                    out.push((draped(land, &hazard.path, false), palette::WARN));
                }
            }
        }
    }
    out.retain(|(points, _)| points.len() > 1);
    out
}

/// Points laid on the ground, close enough together to follow it.
fn draped(land: &World, points: &[DVec2], closed: bool) -> Vec<Vec3> {
    let mut out = Vec::new();
    let round = if closed { points.first() } else { None };
    let ends: Vec<DVec2> = points.iter().chain(round).copied().collect();
    for leg in ends.windows(2) {
        let steps = (leg[0].distance(leg[1]) / DRAPE).ceil().max(1.0) as usize;
        for i in 0..=steps {
            let at = leg[0].lerp(leg[1], i as f64 / steps as f64);
            out.push(Vec3::new(at.x as f32, land.terrain.height_at(at.x, at.y).max(0.0) + LIFT, at.y as f32));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_land::{Terms, alignment::direction};
    use logistically_sim::{Grain, Simulation};

    #[test]
    fn drifts_are_told_of_by_the_stretch_and_everything_named_can_be_built() {
        let mut sim = Simulation::new(1870, 1870);
        sim.land.work_by_gangs();
        sim.survey_country(Grain::Preview, &mut |_| {}).unwrap();
        let mut project = None;
        for _ in 0..4 {
            let end = *sim.land.anchors().last().unwrap();
            let target = end.position + direction(end.heading) * 900.0;
            let lifts = [0.0f32, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0];
            let clean = lifts.into_iter().filter_map(|l| sim.land.propose(end.anchor, target, l)).find(|p| p.problems.is_empty());
            project = Some(sim.land.plan_proposal(project, &clean.unwrap()).unwrap().project);
        }
        let project = project.unwrap();
        let answer = sim.appraise_project(project, &Terms::default()).unwrap();
        let told = threats(&answer);
        let members: usize = told.iter().map(|t| t.members.len()).sum();
        assert_eq!(members, answer.lines.iter().map(|l| l.hazards.hazards.len()).sum::<usize>());
        for pair in told.windows(2) {
            assert!(pair[0].hours() >= pair[1].hours());
        }
        let drifts: Vec<&Threat> = told.iter().filter(|t| t.worst().kind == HazardKind::Drift).collect();
        for (i, a) in drifts.iter().enumerate() {
            assert!(drifts[..i].iter().all(|b| a.from > b.to + DRIFTS_APART || b.from > a.to + DRIFTS_APART));
        }
        // Each remedy with a button can be put in the plan and taken out again.
        let buildable: Vec<Cure> = told.iter().flat_map(cures).filter(|c| !c.guards.is_empty()).collect();
        let cheap = buildable.iter().min_by_key(|c| c.price).expect("something can be built against something");
        for (edge, kind, from, to) in &cheap.guards {
            sim.land.protect(*edge, *kind, *from, *to).unwrap();
        }
        assert!(is_planned(&sim.land, &cheap.guards));
        for (edge, kind, from, to) in &cheap.guards {
            sim.land.unprotect(*edge, *kind, *from, *to).unwrap();
        }
        assert!(!is_planned(&sim.land, &cheap.guards));
    }
}
