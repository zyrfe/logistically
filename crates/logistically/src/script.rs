//! Playing the game from the command line, to check it with no one at the mouse.
//!
//! `--do` takes steps separated by commas, carried out one after another a few frames
//! apart, through the same inputs a player uses:
//!
//! - `key:T` presses and lets go of a key (a letter, `space`, `esc`, `back`).
//! - `point:A:S` holds the pointer on the ground A metres ahead of and S metres to the
//!   left of the newest free end of track; `point:home:E:S` is E metres east and S
//!   metres south of where the company starts; `point:line:A:S` is A metres along the
//!   starting track from its middle and S metres to its left, which stays put however
//!   much track is added; `point:rail:A:S` is on whatever track lies nearest the spot A
//!   metres along from there, S metres to its left (on it, with S left out), for
//!   switches and loops on a line that has wandered; `point:off` gives the pointer back.
//!   `point:site:PLACE` holds it on a place (see below).
//! - `click` presses the left button where the pointer is.
//! - `lift:N` holds the far end of the track being aimed N metres above the ground, as
//!   holding R or F would.
//! - `wait:N` lets N frames pass; `days:N` runs the simulation N days at once.
//! - `notes` prints the company's whole log, and the state of every works and train, to
//!   the terminal.
//! - `select-train`, `follow` and `close` are the inspector's acts; `select:PLACE` picks
//!   a place, and `look:PLACE` moves the camera to one (`look:end` to the newest free
//!   end of track).
//! - `press:WORDS` presses the button whose label begins with those words, wherever it
//!   is on screen.
//! - `line-to:PLACE` is not play but a shortcut for setting a scene: it orders track
//!   from the nearest free end to within reach of a place and runs the clock until
//!   every piece is open, tipping spoil out of the way as it goes. `finish` does the
//!   second half alone, for track ordered with the track tool.
//!
//! A PLACE is `depot`, `home` (the home town), `terminal:N` (the Nth terminal built),
//! `what:WORDS` (the first site whose kind begins with those words, as in
//! `what:Logging`) or the first words of a site's name.
use crate::{
    Launch,
    camera::Rig,
    sim::Sim,
    ui::{Act, Pick, Press},
};
use logistically_sim::{SiteRole, SiteView, Standing};
use bevy::{input::InputSystems, math::DVec2, prelude::*};
use std::collections::VecDeque;

/// Frames before the first step, and between steps.
const START: u32 = 20;
const GAP: u32 = 3;

/// A point on the ground the pointer is held on, instead of where the mouse is.
#[derive(Resource, Default)]
pub struct ScriptedPointer(pub Option<DVec2>);

#[derive(Resource)]
struct Script {
    steps: VecDeque<String>,
    wait: u32,
    held_key: Option<KeyCode>,
    held_button: bool,
}

pub struct ScriptPlugin;

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        let launch = app.world().resource::<Launch>();
        let mut steps: VecDeque<String> = launch.acts.iter().cloned().collect();
        if launch.at == Some(crate::LookAt::Train) {
            steps.push_front("follow".into());
            steps.push_front("select-train".into());
        }
        app.init_resource::<ScriptedPointer>()
            .insert_resource(Script { steps, wait: START, held_key: None, held_button: false })
            .add_systems(PreUpdate, play.after(InputSystems));
    }
}

/// Frames the whole script takes, so a screenshot can wait for it.
pub fn length(launch: &Launch) -> u32 {
    let waits: u32 = launch
        .acts
        .iter()
        .filter_map(|step| step.strip_prefix("wait:")?.parse::<u32>().ok())
        .sum();
    START + launch.acts.len() as u32 * (GAP + 1) + waits
}

fn key_named(name: &str) -> Option<KeyCode> {
    Some(match name.to_ascii_lowercase().as_str() {
        "space" => KeyCode::Space,
        "esc" => KeyCode::Escape,
        "back" => KeyCode::Backspace,
        "enter" => KeyCode::Enter,
        "b" => KeyCode::KeyB,
        "c" => KeyCode::KeyC,
        "p" => KeyCode::KeyP,
        "l" => KeyCode::KeyL,
        "t" => KeyCode::KeyT,
        "g" => KeyCode::KeyG,
        "r" => KeyCode::KeyR,
        "f" => KeyCode::KeyF,
        "1" => KeyCode::Digit1,
        "2" => KeyCode::Digit2,
        "3" => KeyCode::Digit3,
        "4" => KeyCode::Digit4,
        _ => return None,
    })
}

fn play(
    mut script: ResMut<Script>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut pointer: ResMut<ScriptedPointer>,
    mut sim: ResMut<Sim>,
    mut acts: MessageWriter<Act>,
    mut rig: ResMut<Rig>,
    mut tool: ResMut<crate::tool::Tool>,
    pressable: Query<(&Press, &Children)>,
    labels: Query<&Text>,
) {
    // Let go of whatever the last step pressed.
    if let Some(key) = script.held_key.take() {
        keys.release(key);
    }
    if std::mem::take(&mut script.held_button) {
        buttons.release(MouseButton::Left);
    }
    if script.wait > 0 {
        script.wait -= 1;
        return;
    }
    let Some(step) = script.steps.pop_front() else {
        return;
    };
    script.wait = GAP;
    let parts: Vec<&str> = step.split(':').collect();
    let number = |i: usize| parts.get(i).and_then(|p| p.parse::<f64>().ok());
    match parts[0] {
        "key" => match parts.get(1).and_then(|name| key_named(name)) {
            Some(key) => {
                keys.press(key);
                script.held_key = Some(key);
            }
            None => warn!("--do: no key in {step:?}"),
        },
        "click" => {
            buttons.press(MouseButton::Left);
            script.held_button = true;
        }
        "point" if parts.get(1) == Some(&"off") => pointer.0 = None,
        "point" if parts.get(1) == Some(&"site") => match find_site(&sim, &parts[2..]) {
            Some(site) => pointer.0 = Some(site.at),
            None => warn!("--do: no place for {step:?}"),
        },
        "point" if parts.get(1) == Some(&"home") => match (number(2), number(3)) {
            (Some(east), Some(south)) => pointer.0 = Some(sim.land.home + DVec2::new(east, south)),
            _ => warn!("--do: {step:?} should be point:home:E:S"),
        },
        "point" if parts.get(1) == Some(&"line") => {
            let heading = sim.land.track.edges().next().map(|(_, edge)| edge.segment.heading);
            match (number(2), number(3), heading) {
                (Some(ahead), Some(aside), Some(heading)) => {
                    let forward = DVec2::new(heading.cos(), heading.sin());
                    let left = DVec2::new(-forward.y, forward.x);
                    pointer.0 = Some(sim.land.home + forward * ahead + left * aside);
                }
                _ => warn!("--do: {step:?} should be point:line:AHEAD:ASIDE"),
            }
        }
        "point" if parts.get(1) == Some(&"rail") => {
            let heading = sim.land.track.edges().next().map(|(_, edge)| edge.segment.heading);
            match (number(2), heading) {
                (Some(ahead), Some(heading)) => {
                    let forward = DVec2::new(heading.cos(), heading.sin());
                    match sim.land.track_near(sim.land.home + forward * ahead, 400.0) {
                        Some(on) => {
                            // To the left of the track as the starting track runs.
                            let mut along = DVec2::new(on.heading.cos(), on.heading.sin());
                            if along.dot(forward) < 0.0 {
                                along = -along;
                            }
                            let left = DVec2::new(-along.y, along.x);
                            pointer.0 = Some(on.position + left * number(3).unwrap_or(0.0));
                        }
                        None => warn!("--do: {step:?}: there is no track near there"),
                    }
                }
                _ => warn!("--do: {step:?} should be point:rail:AHEAD or point:rail:AHEAD:ASIDE"),
            }
        }
        "point" => match (number(1), number(2), sim.land.anchors().last()) {
            (Some(ahead), Some(aside), Some(end)) => {
                let forward = DVec2::new(end.heading.cos(), end.heading.sin());
                let left = DVec2::new(-forward.y, forward.x);
                pointer.0 = Some(end.position + forward * ahead + left * aside);
            }
            _ => warn!("--do: {step:?} should be point:AHEAD:ASIDE, and needs a free end of track"),
        },
        "wait" => script.wait += number(1).unwrap_or(0.0) as u32,
        "days" => {
            let until = sim.seconds() + number(1).unwrap_or(0.0) * 86_400.0;
            sim.advance(until);
        }
        "notes" => {
            for line in sim.log() {
                println!("{} {}", sim.calendar().date(line.time), line.text);
            }
            for site in sim.sites().into_iter().filter(|s| s.role == SiteRole::Works) {
                let holds: Vec<String> = site.holds.iter().map(|h| format!("{:.0} {}", h.quantity, h.name)).collect();
                println!("{}: {} {:?} holds {}", site.name, site.state, site.why, holds.join(", "));
            }
            for train in sim.trains() {
                let loads: Vec<String> = train
                    .vehicles
                    .iter()
                    .flat_map(|v| v.load.iter().map(move |l| format!("{} {:.0} {}", v.kind, l.quantity, l.name)))
                    .collect();
                println!("{}: {}, next stop {:?}, carrying {}", train.name, train.status, train.next_stop, loads.join(", "));
            }
        }
        "select-train" => {
            acts.write_batch(sim.line.works_train.map(|id| Act::Select(Pick::Train(id))));
        }
        "select" => match find_site(&sim, &parts[1..]) {
            Some(site) => {
                acts.write(Act::Select(Pick::Site(site.id)));
            }
            None => warn!("--do: no place for {step:?}"),
        },
        "lift" => tool.lift = number(1).unwrap_or(0.0) as f32,
        "look" if parts.get(1) == Some(&"end") => {
            if let Some(end) = sim.land.anchors().last() {
                rig.focus = Vec3::new(end.position.x as f32, end.height, end.position.y as f32);
            }
        }
        "look" => match find_site(&sim, &parts[1..]) {
            Some(site) => {
                let height = sim.land.terrain.height_at(site.at.x, site.at.y);
                rig.focus = Vec3::new(site.at.x as f32, height, site.at.y as f32);
            }
            None => warn!("--do: no place for {step:?}"),
        },
        "press" => {
            let wanted = parts[1..].join(":").to_lowercase();
            let label = |children: &Children| {
                children.iter().find_map(|child| labels.get(child).ok()).map(|text| text.to_lowercase())
            };
            let found = pressable
                .iter()
                .find(|(_, children)| label(children).is_some_and(|text| text.starts_with(&wanted)));
            match found {
                Some((press, _)) => {
                    acts.write(press.0);
                }
                None => {
                    let there: Vec<String> = pressable.iter().filter_map(|(_, children)| label(children)).collect();
                    warn!("--do: no button begins {wanted:?}; there are {there:?}");
                }
            }
        }
        "line-to" => match find_site(&sim, &parts[1..]) {
            Some(site) => {
                if let Err(why) = line_to(&mut sim, site.at) {
                    warn!("--do: {step:?}: {why}");
                }
            }
            None => warn!("--do: no place for {step:?}"),
        },
        "finish" => {
            if let Err(why) = finish(&mut sim) {
                warn!("--do: {step:?}: {why}");
            }
        }
        "follow" => {
            acts.write(Act::Follow(true));
        }
        "close" => {
            acts.write(Act::Deselect);
        }
        _ => warn!("--do does not know {step:?}"),
    }
}

/// The site a PLACE names.
fn find_site(sim: &Sim, spec: &[&str]) -> Option<SiteView> {
    let sites = sim.sites();
    let begins = |text: &str, with: &str| text.to_lowercase().starts_with(&with.to_lowercase());
    let found = match spec {
        ["depot"] => sites.iter().find(|s| s.role == SiteRole::Depot),
        ["home"] => sites.iter().find(|s| s.role == SiteRole::Market(sim.home_town())),
        ["terminal", n] => {
            let n: u32 = n.parse().ok()?;
            sites.iter().find(|s| matches!(s.role, SiteRole::Terminal(id) if id.0 + 1 == n))
        }
        ["what", words] => sites.iter().find(|s| begins(&s.what, words)),
        [words] => sites.iter().find(|s| begins(&s.name, words)),
        _ => None,
    };
    found.cloned()
}

/// Orders track from the free end nearest `target` until the line ends within reach of
/// it, then runs the clock until all of it is open.
fn line_to(sim: &mut Sim, target: DVec2) -> Result<(), String> {
    /// The line stops this close to the place, in metres: near enough for a terminal at
    /// its end to serve it.
    const NEAR: f64 = 600.0;
    loop {
        let anchors = sim.land.anchors();
        let Some(from) = anchors
            .iter()
            .min_by(|a, b| a.position.distance(target).total_cmp(&b.position.distance(target)))
        else {
            return Err("the line has no free end".into());
        };
        let left = from.position.distance(target);
        if left < NEAR {
            break;
        }
        let step = left.min(1500.0);
        let toward = (target - from.position).normalize();
        // Of the ways on that can be built, the one that takes least work for the
        // ground it gains.
        let mut best: Option<(f64, logistically_land::Proposal)> = None;
        for share in [1.0, 0.7, 0.4] {
            for swing in [0.0f64, 0.25, -0.25, 0.5, -0.5] {
                for lift in [0.0f32, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0] {
                    let aim = from.position + DVec2::from_angle(swing).rotate(toward) * step * share;
                    let Some(proposal) = sim.land.propose(from.anchor, aim, lift) else {
                        continue;
                    };
                    let end = proposal.pieces.last().map_or(from.position, |piece| piece.segment.end());
                    let gained = left - end.distance(target);
                    if !proposal.problems.is_empty() || gained < 40.0 {
                        continue;
                    }
                    let score = proposal.crew_days / gained;
                    if best.as_ref().is_none_or(|b| score < b.0) {
                        best = Some((score, proposal));
                    }
                }
            }
        }
        let Some((_, proposal)) = best else {
            return Err(format!("no way on could be surveyed, {left:.0} m short"));
        };
        if sim.land.commit(from.anchor, &proposal).is_none() {
            return Err("a clean survey was refused".into());
        }
    }
    finish(sim)
}

/// Runs the clock until every piece of track on order is open.
fn finish(sim: &mut Sim) -> Result<(), String> {
    for _ in 0..600 {
        if sim.land.track.edges().all(|(_, edge)| edge.is_open()) {
            return Ok(());
        }
        if matches!(sim.standing(), Standing::Receivership { .. }) {
            return Err("the company went into receivership before the line was finished".into());
        }
        let until = sim.seconds() + 86_400.0;
        sim.advance(until);
        // Cuttings make spoil faster than embankments use it; tip the rest off the line.
        let mut heap = 0;
        while sim.land.company.spoil > sim.land.rules.spoil_limit / 2.0 && heap < 50 {
            let side = sim.land.home + DVec2::new(900.0 + 40.0 * f64::from(heap % 5), 40.0 * f64::from(heap / 5));
            sim.land.tip_spoil(side);
            heap += 1;
        }
    }
    Err("the line was not finished in 600 days".into())
}
