//! Playing the game from the command line, to check it with no one at the mouse.
//!
//! `--do` takes steps separated by commas, carried out one after another a few frames
//! apart, through the same inputs a player uses:
//!
//! - `key:T` presses and lets go of a key (a letter, `space`, `esc`, `back`, `enter`, `up`,
//!   `down`, `left`, `right`).
//! - `point:A:S` holds the pointer on the ground A metres ahead of and S metres to the
//!   left of the newest free end of track; `point:home:E:S` is E metres east and S
//!   metres south of where the company starts; `point:line:A:S` is A metres along the
//!   starting track from its middle and S metres to its left, which stays put however
//!   much track is added; `point:rail:A:S` is on whatever track lies nearest the spot A
//!   metres along from there, S metres to its left (on it, with S left out), for
//!   switches and loops on a line that has wandered; `point:off` gives the pointer back.
//!   `point:site:PLACE` holds it on a place (see below).
//!   `point:toward:N:PLACE` holds it N metres from where the company starts, on the way
//!   to a place.
//! - `click` presses the left button where the pointer is.
//! - `lift:N` holds the far end of the track being aimed N metres above the ground, as
//!   holding R or F would.
//! - `type:WORDS` types letters into whatever is taking them: a seed, or a saved game's
//!   name (which cannot hold a comma here).
//! - `save:NAME` saves the game under a name, over any of that name, and `load:NAME` loads
//!   the newest saved game whose name begins so (`load:autosave` for an autosave), without
//!   asking about unsaved play. Pressing the menu's own buttons does ask. Whenever a world
//!   is being made or read, the script waits for it, and for the map of a new game's seed.
//! - `shot:NAME` takes a picture there and then, called NAME.png and put beside the one
//!   the run ends with.
//! - `wait:N` lets N frames pass; `days:N` runs the simulation N days at once,
//!   and `until:YYYY-MM-DD` runs it to the start of a day.
//! - `notes` prints the company's whole log, and the state of every works and train, to
//!   the terminal, with how each train is timetabled, meets others and has kept time,
//!   and each construction project and gang.
//! - `select-train` (the works train; `select-train:N` for train N), `follow` and `close`
//!   are the inspector's acts; `select:PLACE` picks a place, and `look:PLACE` moves the
//!   camera to one (`look:end` to the newest free end of track, `look:at:E:S` to E metres
//!   east and S metres south of where the company starts, and `look:at:E:S:NAME` takes the
//!   picture NAME.png in the very frame the camera is put there). In a game played in a
//!   country `look:lake:N` goes to the shore of the Nth nearest lake to the company's home,
//!   `look:mouth:N` to a river's mouth at the sea, and `look:dry:N` to a river, seven metres
//!   wide or more, that has no water in it this month.
//! - `look:biome:NAME` puts the camera on the place nearest home of a kind of country, by its
//!   name in the simulation or on the map, in capitals or not: `look:biome:tallconifer`,
//!   `look:biome:oak savanna`. Only a game in a country has any.
//! - `fell:HECTARES` fells that much forest at once, the nearest first, round where the pointer
//!   is held (or where the camera looks, with the pointer off), as loggers would leave it, with
//!   no work done or paid for.
//! - `view:D:YAW:PITCH` puts the camera D metres off at these angles, as `--view` does.
//! - `jitter:N` moves the camera by a hair's breadth a frame for N frames and logs how far
//!   a fixed point on the ground jumps about on the screen meanwhile.
//! - `zoom:D:FRAMES` draws the camera in or out to D metres over that many frames (180 if
//!   not said), as the wheel would, and logs how long the frames took and what the slowest
//!   were spent on (`pace.rs`).
//! - `pan:E:S:FRAMES` moves the camera E metres east and S south over that many frames (180 if
//!   not said), at the height it is, and logs how long they took as `zoom` does.
//! - `clock:HH:MM` runs the simulation to the next time a clock shows that, so that a
//!   picture is taken at a known time of day.
//! - `diagram` opens the line diagram for the selected train, or puts it away, as V does;
//!   its buttons and the timetable page's are pressed by their words, as in
//!   `press:Timetable`, `press:2 a day`, `press:Set this`, `press:Show a week`.
//! - `press:WORDS` presses the button whose label begins with those words, wherever it
//!   is on screen. Where several do, it takes the first; `press-last:WORDS` takes the
//!   last, as for the newest of several offers: "Accept its terms (2)". Where no button
//!   does, it presses the first line of a table whose first words are those.
//! - `press-line:PLACE` presses the line of a table that has a place's name in its first
//!   column (see below).
//! - `country` lays a country over a bare game, which is what a scripted run plays unless it
//!   is given `--country` or starts its game from the title screen, and waits until it is
//!   there: a minute or so. In a game played in a country it does nothing. `country:preview`
//!   founds one at a coarse grain in some part of that, which is another country than the
//!   game's own and for quick checks only; `country:begin` does not wait. On the page for
//!   a new game `country` waits for the rivers and towns of the seed on show.
//! - `survey:PLACE` stands in for the clicks of the track tool, and for nothing else: it
//!   plans a line from the nearest free end to within reach of a place, choosing at each
//!   step the way on that takes least work, and opens the plan's panel. Nothing is
//!   ordered. `survey:PLACE:2.5%` plans one no steeper than that, which goes further
//!   round, and keeps it to the surface: no tunnel, and no cutting deeper than 8 m.
//! - `loop:N:PLACE` does as much for a passing loop: it plans one beside open track, as
//!   near as it can to N metres from where the company starts on the way to a place.
//! - `line-to:PLACE` is not play but a shortcut for setting a scene: it orders track
//!   from the nearest free end to within reach of a place and runs the clock until
//!   every piece is open, tipping spoil out of the way as it goes. It takes a steepest
//!   grade as `survey` does: `line-to:PLACE:2.5%`. `finish` does the
//!   second half alone, for track planned with the track tool: it starts any project that
//!   has not been started first, with every gang if none was assigned. Where there is a
//!   country it says what land the line is waiting for, and gives up at once if nobody is
//!   dealing for it.
//! - `deal` asks every owner along the project whose panel is open, or else the last begun,
//!   for the land, as "Deal for the whole line" does. `charter` asks every province on its
//!   way that has not been asked for its charter, and `charter:PROVINCE` only that one.
//! - `law` puts the land of every owner along that project who has refused, or whom `deal`
//!   left unasked, to the arbitrators, as "Take by law" does. An owner may think it over and
//!   refuse later, at which `finish` gives up: `law, finish` again then goes on. Only a chartered railway may, so it runs the clock
//!   until the charter is granted.
//! - `gangs` is another shortcut: it sets construction to be worked by gangs, by the clock, as
//!   `World::work_by_gangs` does, with one gang for each of the company's crews.
//! - `joint:N` picks the Nth joint of the plan whose panel is open, as its button does,
//!   and `joint:N:STEPS` then raises it that many half metres (lowers it, if negative);
//!   `joint:off` lets it go.
//! - `hover:WORDS` holds the pointer on the first button whose label begins with the words,
//!   to see its tip, and `hover:off` takes it away; `scroll:N` moves every panel that has
//!   more in it than can be seen N points down.
//! - `cover:STAGE:RADIUS` is another shortcut, for checking how clearing is drawn: it
//!   brings every tree or rock within RADIUS metres of where the pointer is held (or of
//!   where the camera looks, with the pointer off) to a stage at once, with no work done
//!   or paid for. STAGE is `felled`, `stump`, `drilled`, `blasted` or `gone`.
//!
//! A PLACE is `depot`, `home` (the home town), `terminal:N` (the Nth terminal built),
//! `business:N` (the Nth nearest business that wants a line to sell in the home town),
//! `what:WORDS` (the first site whose kind begins with those words, as in
//! `what:Logging`) or the first words of a site's name.
use crate::{
    Launch,
    camera::Rig,
    launcher::{Launcher, Order},
    origin::spot,
    sim::Sim,
    ui::{Act, Pick, Press},
    water::Sight,
};
use logistically_core::{GameTime, SiteId, Span};
use logistically_land::{Attach, End, ProjectId, Proposal};
use logistically_sim::{Grain, LandState, LotStateView, SiteRole, SiteView, Standing};
use bevy::{
    input::{
        ButtonState, InputSystems,
        keyboard::{Key, KeyboardInput, NativeKeyCode},
    },
    math::DVec2,
    prelude::*,
    window::PrimaryWindow,
};
use std::collections::VecDeque;

/// Frames before the first step, and between steps.
const START: u32 = 20;
const GAP: u32 = 3;

/// A point on the ground the pointer is held on, instead of where the mouse is.
#[derive(Resource, Default)]
pub struct ScriptedPointer(pub Option<DVec2>);

/// The steps still to be played.
#[derive(Resource)]
pub struct Script {
    steps: VecDeque<String>,
    wait: u32,
    /// Frames since the last step was carried out and its wait was over.
    done_for: u32,
    /// Nothing more is done until the country is founded.
    awaits_country: bool,
    held_key: Option<KeyCode>,
    held_button: bool,
    /// How far the camera is still to be moved each frame, and for how many.
    pan: (DVec2, u32),
}

impl Script {
    /// Frames gone by since the script had nothing left to do.
    pub fn done_for(&self) -> u32 {
        self.done_for
    }
}

/// The playing of a step, before anything reads what it pressed.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Played;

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
            .insert_resource(Script { steps, wait: START, done_for: 0, awaits_country: false, held_key: None, held_button: false, pan: default() })
            .add_systems(crate::sim::Replaced, |mut pointer: ResMut<ScriptedPointer>| pointer.0 = None)
            .add_systems(PreUpdate, play.in_set(Played).after(InputSystems))
            .add_systems(PreUpdate, pan.after(Played).before(crate::origin::Followed));
    }
}

fn pan(mut script: ResMut<Script>, sim: Res<Sim>, mut rig: ResMut<Rig>) {
    let (by, left) = script.pan;
    if left > 0 {
        script.pan.1 -= 1;
        let at = rig.plan() + by;
        rig.focus = spot(at, sim.land.terrain.height_at(at.x, at.y).max(0.0));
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
        "up" => KeyCode::ArrowUp,
        "down" => KeyCode::ArrowDown,
        "left" => KeyCode::ArrowLeft,
        "right" => KeyCode::ArrowRight,
        "b" => KeyCode::KeyB,
        "h" => KeyCode::KeyH,
        "i" => KeyCode::KeyI,
        "k" => KeyCode::KeyK,
        "m" => KeyCode::KeyM,
        "n" => KeyCode::KeyN,
        "o" => KeyCode::KeyO,
        "u" => KeyCode::KeyU,
        "x" => KeyCode::KeyX,
        "?" => KeyCode::Slash,
        "c" => KeyCode::KeyC,
        "p" => KeyCode::KeyP,
        "l" => KeyCode::KeyL,
        "t" => KeyCode::KeyT,
        "v" => KeyCode::KeyV,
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
    selection: Res<crate::inspect::Selection>,
    pressable: Query<(Entity, &Press, &Children)>,
    (labels, within): (Query<&Text>, Query<&Children, Without<Text>>),
    mut launcher: ResMut<Launcher>,
    mut typing: MessageWriter<KeyboardInput>,
    window: Single<Entity, With<PrimaryWindow>>,
    mut panels: (ResMut<crate::shell::ScriptedHover>, MessageWriter<crate::shell::Wheel>),
    (mut pictures, mut founding, mut watch, mut pace): (
        ResMut<crate::shot::Asked>,
        ResMut<crate::founding::Founding>,
        ResMut<crate::steady::Watch>,
        ResMut<crate::pace::Pace>,
    ),
) {
    // Let go of whatever the last step pressed.
    if let Some(key) = script.held_key.take() {
        keys.release(key);
    }
    if std::mem::take(&mut script.held_button) {
        buttons.release(MouseButton::Left);
    }
    // What comes next is meant for the world, or the country, that is on its way.
    if launcher.is_busy() || (script.awaits_country && founding.is_busy()) {
        script.done_for = 0;
        return;
    }
    if script.wait > 0 {
        script.wait -= 1;
        return;
    }
    let Some(step) = script.steps.pop_front() else {
        script.done_for += 1;
        return;
    };
    script.wait = GAP;
    script.awaits_country = false;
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
        "point" if parts.get(1) == Some(&"toward") => match (number(2), parts.get(3..).and_then(|spec| find_site(&sim, spec))) {
            (Some(away), Some(site)) => {
                let home = sim.land.home;
                pointer.0 = Some(home + (site.at - home).normalize_or_zero() * away);
            }
            _ => warn!("--do: {step:?} should be point:toward:METRES:PLACE"),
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
        "type" => {
            for letter in parts[1..].join(":").chars() {
                let text = letter.to_string();
                for state in [ButtonState::Pressed, ButtonState::Released] {
                    typing.write(KeyboardInput {
                        key_code: KeyCode::Unidentified(NativeKeyCode::Unidentified),
                        logical_key: Key::Character(text.as_str().into()),
                        state,
                        text: (state == ButtonState::Pressed).then(|| text.as_str().into()),
                        repeat: false,
                        window: *window,
                    });
                }
            }
        }
        "shot" if parts.len() > 1 => pictures.0.push(parts[1..].join(":")),
        "save" if parts.len() > 1 => launcher.order(Order::Save(parts[1..].join(":"))),
        "load" if parts.len() > 1 => launcher.order(Order::Load(parts[1..].join(":"))),
        // On the page for a new game it is the towns of the seed on show that are waited for.
        "country" if launcher.at_title() => launcher.await_towns(),
        "country" => {
            let coarse = parts.contains(&"preview");
            founding.ask(if coarse { Grain::Preview } else { Grain::Full });
            script.awaits_country = !parts.contains(&"begin");
        }
        "wait" => script.wait += number(1).unwrap_or(0.0) as u32,
        "days" => {
            let until = sim.seconds() + number(1).unwrap_or(0.0) * 86_400.0;
            sim.advance(until);
        }
        "until" => match parts.get(1).and_then(|day| day_named(&sim, day)) {
            Some(at) if at > sim.now() => sim.advance(at.0 as f64),
            Some(_) => warn!("--do: {step:?} has gone by: it is {}", sim.calendar().date(sim.now())),
            None => warn!("--do: {step:?} should be until:YYYY-MM-DD"),
        },
        "clock" => match (number(1), number(2)) {
            (Some(hour), Some(minute)) if hour < 24.0 && minute < 60.0 => {
                let at = logistically_core::TimeOfDay::hm(hour as u32, minute as u32);
                let until = sim.calendar().next_at(sim.now() + logistically_core::Span::SECOND, at);
                sim.advance(until.0 as f64);
            }
            _ => warn!("--do: {step:?} should be clock:HH:MM"),
        },
        "diagram" => {
            keys.press(KeyCode::KeyV);
            script.held_key = Some(KeyCode::KeyV);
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
            for service in sim.services() {
                let kept = service.punctuality.map(|p| p.words).unwrap_or_default();
                println!("{}: runs {}. {kept}", service.name, service.runs);
                if let Some(booked) = sim.train_bookings(service.train) {
                    println!("  {} sections of track booked", booked.bookings.len());
                    booked.meetings.iter().for_each(|words| println!("  {words}"));
                    booked.conflicts.iter().for_each(|conflict| println!("  CONFLICT: {}", conflict.words));
                }
            }
            for line in crate::projects::notes(&sim) {
                println!("{line}");
            }
        }
        "select-train" if parts.len() > 1 => {
            let named = number(1).and_then(|n| sim.trains().into_iter().find(|t| f64::from(t.id.0 + 1) == n));
            match named {
                Some(train) => {
                    acts.write(Act::Select(Pick::Train(train.id)));
                }
                None => warn!("--do: no train for {step:?}"),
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
                rig.focus = spot(end.position, end.height);
            }
        }
        "look" if parts.get(1) == Some(&"at") => match (number(2), number(3)) {
            (Some(east), Some(south)) => {
                let at = sim.land.home + DVec2::new(east, south);
                rig.focus = spot(at, sim.land.terrain.height_at(at.x, at.y).max(0.0));
                pictures.0.extend(parts.get(4).map(|name| (*name).to_owned()));
            }
            _ => warn!("--do: {step:?} should be look:at:E:S"),
        },
        "look" if parts.get(1) == Some(&"biome") => match crate::cover_view::biomes::nearest(&sim.land, &parts[2..].join(":")) {
            Ok(at) => {
                info!("--do: {step:?} is at {at:.0}, {:.1} km from home", at.distance(sim.land.home) / 1_000.0);
                rig.focus = spot(at, sim.land.terrain.height_at(at.x, at.y).max(0.0));
            }
            Err(why) => warn!("--do: {step:?}: {why}"),
        },
        "fell" => match number(1) {
            Some(hectares) => {
                let middle = pointer.0.unwrap_or(rig.plan());
                let land = &mut sim.land;
                let year = land.cover.year();
                let want = logistically_land::Want::Hectares(hectares);
                let cut = land.cover.fell(&land.terrain, middle, FELL_WITHIN, want, year, false);
                info!("--do: {step:?}: {:.1} ha felled, {:.0} cubic metres", cut.hectares, cut.timber);
            }
            None => warn!("--do: {step:?} should be fell:HECTARES"),
        },
        "look" if parts.get(1).and_then(|what| Sight::named(what)).is_some() => {
            let sight = parts.get(1).and_then(|what| Sight::named(what));
            let month = sim.calendar().date(sim.now()).month;
            let waters = founding.drawn().and_then(|drawn| drawn.waterways.as_ref());
            let nth = number(2).unwrap_or(1.0).max(1.0) as usize - 1;
            match sight.zip(waters).and_then(|(sight, waters)| waters.nearest(sight, sim.land.home, month as usize - 1, nth)) {
                Some(at) => {
                    info!("--do: {step:?} is at {at:.0}, {:.1} km from home", at.distance(sim.land.home) / 1_000.0);
                    rig.focus = spot(at, sim.land.terrain.height_at(at.x, at.y).max(0.0));
                }
                None => warn!("--do: there is nothing to see for {step:?}"),
            }
        }
        "view" => match (number(1), number(2), number(3)) {
            (Some(distance), Some(yaw), Some(pitch)) => {
                (rig.distance, rig.yaw, rig.pitch) =
                    (distance as f32, (yaw as f32).to_radians(), (pitch as f32).to_radians());
            }
            _ => warn!("--do: {step:?} should be view:DISTANCE:YAW:PITCH"),
        },
        "zoom" => match number(1) {
            Some(to) => script.wait += pace.begin(rig.distance, to as f32, number(2).unwrap_or(180.0) as u32),
            None => warn!("--do: {step:?} should be zoom:DISTANCE or zoom:DISTANCE:FRAMES"),
        },
        "pan" => match (number(1), number(2)) {
            (Some(east), Some(south)) => {
                let frames = number(3).unwrap_or(180.0).max(1.0) as u32;
                script.wait += pace.begin(rig.distance, rig.distance, frames);
                script.pan = (DVec2::new(east, south) / f64::from(frames), frames);
            }
            _ => warn!("--do: {step:?} should be pan:EAST:SOUTH or pan:EAST:SOUTH:FRAMES"),
        },
        "jitter" => {
            let frames = number(1).unwrap_or(120.0) as u32;
            let focus = rig.plan();
            watch.begin(frames, focus, &sim);
            script.wait += frames + 60;
        }
        "look" => match find_site(&sim, &parts[1..]) {
            Some(site) => {
                let height = sim.land.terrain.height_at(site.at.x, site.at.y);
                rig.focus = spot(site.at, height);
            }
            None => warn!("--do: no place for {step:?}"),
        },
        "scroll" => {
            panels.1.write(crate::shell::Wheel(number(1).unwrap_or(0.0) as f32));
        }
        "hover" if parts.get(1) == Some(&"off") => panels.0.0 = None,
        "hover" => {
            let wanted = parts[1..].join(":").to_lowercase();
            panels.0.0 = pressable
                .iter()
                .find(|(.., children)| {
                    let label = children.iter().find_map(|child| labels.get(child).ok());
                    label.is_some_and(|text| text.to_lowercase().starts_with(&wanted))
                })
                .map(|(button, ..)| button);
            if panels.0.0.is_none() {
                warn!("--do: no button begins {wanted:?}");
            }
        }
        "press" | "press-last" => {
            let wanted = parts[1..].join(":").to_lowercase();
            let label = |children: &Children| {
                children.iter().find_map(|child| labels.get(child).ok()).map(|text| text.to_lowercase())
            };
            let mut begins =
                pressable.iter().filter(|(.., children)| label(children).is_some_and(|text| text.starts_with(&wanted)));
            let found = if parts[0] == "press" { begins.next() } else { begins.last() };
            // A line of a table is pressed by the words in its first column.
            let first_cell = |children: &Children| children.iter().filter_map(|child| within.get(child).ok()).find_map(&label);
            let found = found.or_else(|| {
                pressable.iter().find(|(.., children)| first_cell(children).is_some_and(|text| text.starts_with(&wanted)))
            });
            match found {
                Some((_, press, _)) => {
                    acts.write(press.0);
                }
                None => {
                    let there: Vec<String> = pressable.iter().filter_map(|(.., children)| label(children)).collect();
                    warn!("--do: no button begins {wanted:?}; there are {there:?}");
                }
            }
        }
        "press-line" => {
            let named = find_site(&sim, &parts[1..]).map(|site| site.name.to_lowercase());
            let first_cell = |children: &Children| {
                children.iter().filter_map(|child| within.get(child).ok()).find_map(|cells| {
                    cells.iter().find_map(|child| labels.get(child).ok()).map(|text| text.to_lowercase())
                })
            };
            match pressable.iter().find(|(.., children)| named.is_some() && first_cell(children) == named) {
                Some((_, press, _)) => {
                    acts.write(press.0);
                }
                None => warn!("--do: {step:?}: no line of a table is of that place"),
            }
        }
        "survey" | "line-to" => {
            let (grade, spec) = match parts.split_last() {
                Some((last, rest)) if last.ends_with('%') => (last.trim_end_matches('%').parse::<f64>().ok(), rest),
                _ => (None, &parts[..]),
            };
            let grade = grade.map(|percent| percent / 100.0);
            match find_site(&sim, &spec[1..]) {
                Some(site) if parts[0] == "survey" => {
                    // As much of the way as could be planned is still a plan to look at.
                    let mut plan = None;
                    if let Err(why) = survey(&mut sim, site.at, grade, &mut Lay::Plan(&mut plan)) {
                        warn!("--do: {step:?}: {why}");
                    }
                    acts.write_batch(plan.map(|id| Act::Select(Pick::Project(id))));
                }
                Some(site) => {
                    let ordered = survey(&mut sim, site.at, grade, &mut Lay::Order).and_then(|()| finish(&mut sim));
                    if let Err(why) = ordered {
                        warn!("--do: {step:?}: {why}");
                    }
                }
                None => warn!("--do: no place for {step:?}"),
            }
        }
        "loop" => match (number(1), find_site(&sim, parts.get(2..).unwrap_or_default())) {
            (Some(metres), Some(site)) => {
                let home = sim.land.home;
                match plan_loop(&mut sim, home + (site.at - home).normalize_or_zero() * metres) {
                    Ok(id) => {
                        acts.write(Act::Select(Pick::Project(id)));
                    }
                    Err(why) => warn!("--do: {step:?}: {why}"),
                }
                sim.take_up_track();
            }
            _ => warn!("--do: {step:?} should be loop:METRES:PLACE"),
        },
        "gangs" => sim.land.work_by_gangs(),
        "joint" => match (parts.get(1).copied(), crate::projects::open_joints(&sim, &selection)) {
            (Some("off"), _) => {
                acts.write(Act::Project(crate::projects::Ask::Joint(None)));
            }
            (_, joints) => match number(1).and_then(|n| joints.get((n as usize).checked_sub(1)?)) {
                Some(node) => {
                    acts.write(Act::Project(crate::projects::Ask::Joint(Some(*node))));
                    let steps = number(2).unwrap_or(0.0);
                    for _ in 0..steps.abs() as u32 {
                        acts.write(Act::Project(crate::projects::Ask::Raise(if steps > 0.0 { 1 } else { -1 })));
                    }
                }
                None => warn!("--do: {step:?}: the open plan has {} joints", joints.len()),
            },
        },
        "deal" | "charter" => {
            let open = match selection.pick {
                Some(Pick::Project(id)) => Some(id),
                _ => sim.land.projects.last().map(|p| p.id()),
            };
            let Some(id) = open else {
                warn!("--do: {step:?}: there is no project");
                return;
            };
            let said = if parts[0] == "deal" {
                vec![sim.deal_for_project(id).map(|dealt| crate::ways::dealt_words(&dealt))]
            } else {
                let named = parts.get(1).map(|name| name.to_lowercase());
                let wanted = sim.project_land(id).map_or(Vec::new(), |land| land.charters);
                let wanted = wanted.into_iter().filter(|c| match &named {
                    Some(name) => c.title.to_lowercase().contains(name),
                    None => !c.asked,
                });
                wanted.map(|c| sim.ask_for_charter(c.province).map(|()| format!("The {} is asked for its charter.", c.title))).collect()
            };
            if said.is_empty() {
                info!("--do: {step:?}: no charter is wanted");
            }
            for said in said {
                match said {
                    Ok(words) => info!("--do: {step:?}: {words}"),
                    Err(why) => warn!("--do: {step:?}: {}", why.0),
                }
            }
        }
        "law" => {
            let open = match selection.pick {
                Some(Pick::Project(id)) => Some(id),
                _ => sim.land.projects.last().map(|p| p.id()),
            };
            match open.map(|id| take_by_law(&mut sim, id)) {
                Some(Ok(words)) => info!("--do: {step:?}: {words}"),
                Some(Err(why)) => warn!("--do: {step:?}: {why}"),
                None => warn!("--do: {step:?}: there is no project"),
            }
        }
        "finish" => {
            crate::projects::start_all(&mut sim);
            if let Err(why) = finish(&mut sim) {
                warn!("--do: {step:?}: {why}");
            }
        }
        "cover" => {
            use logistically_land::{Patch, Stage};
            let stages: &[Stage] = match parts.get(1).copied() {
                Some("felled") => &[Stage::FELLED],
                Some("stump") => &[Stage::STUMP],
                Some("drilled") => &[Stage::DRILLED],
                Some("blasted") => &[Stage::BLASTED],
                Some("gone") => &[Stage::TREE_GONE, Stage::ROCK_GONE],
                _ => &[],
            };
            match number(2) {
                Some(radius) if !stages.is_empty() => {
                    let focus = rig.plan();
                    let middle = pointer.0.unwrap_or(focus);
                    let patch = Patch { middle, heading: 0.0, half: DVec2::splat(radius) };
                    let land = &mut sim.land;
                    let mut things = land.cover.within(&land.terrain, &patch);
                    things.retain(|thing| thing.at.distance(middle) <= radius);
                    for thing in things {
                        for stage in stages {
                            land.cover.advance(&land.terrain, thing.id, *stage);
                        }
                    }
                }
                _ => warn!("--do: {step:?} should be cover:STAGE:RADIUS"),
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

/// How far off `fell` looks for forest, in metres.
const FELL_WITHIN: f64 = 5_000.0;

/// The nth nearest business that wants a line to sell in the home town.
fn find_business(sim: &Sim, n: usize) -> Option<SiteId> {
    let home = sim.home();
    let market = sim.market(home.town);
    let sells = |s: &SiteView| s.business.is_some() && s.needs.iter().any(|need| !need.inbound && need.other_end == market);
    let mut found: Vec<SiteView> = sim.sites().into_iter().filter(sells).collect();
    found.sort_by(|a, b| a.at.distance(home.at).total_cmp(&b.at.distance(home.at)));
    found.get(n.checked_sub(1)?).map(|site| site.id)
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
        ["business", n] => sites.iter().find(|s| Some(s.id) == n.parse().ok().and_then(|n| find_business(sim, n))),
        ["what", words] => sites.iter().find(|s| begins(&s.what, words)),
        [words] => sites.iter().find(|s| begins(&s.name, words)),
        _ => None,
    };
    found.cloned()
}

/// Midnight at the start of the day "1871-4-1" names.
fn day_named(sim: &Sim, name: &str) -> Option<GameTime> {
    let mut parts = name.split('-').map(|part| part.parse::<i64>().ok());
    let wanted = (parts.next()??, parts.next()??, parts.next()??);
    let calendar = sim.calendar();
    let mut at = calendar.midnight(sim.now());
    let read = |at| {
        let date = calendar.date(at);
        (i64::from(date.year), i64::from(date.month), i64::from(date.day))
    };
    while read(at) < wanted {
        at += Span::DAY;
    }
    // A day that does not exist, like 31 April, is nobody's meaning; one gone by is.
    (read(at) == wanted || read(calendar.midnight(sim.now())) > wanted).then_some(at)
}

/// What becomes of the track a survey finds.
enum Lay<'a> {
    /// It is added to a plan, begun with the first piece, for the player to look over.
    Plan(&'a mut Option<ProjectId>),
    /// It is put on order as it is found.
    Order,
}

/// Lays track from the free end nearest `target` until the line ends within reach of it.
/// With a steepest grade given it looks at more ways on, and keeps to the surface: one
/// long hole in the way of the rails holds up everything beyond it.
fn survey(sim: &mut Sim, target: DVec2, grade: Option<f64>, lay: &mut Lay) -> Result<(), String> {
    let usual = sim.land.rules.clone();
    if let Some(grade) = grade {
        let rules = &mut sim.land.rules;
        rules.max_grade = grade;
        rules.max_tunnel_length = 0.0;
        rules.max_cut = DEEPEST_CUT;
        rules.tunnel_below = DEEPEST_CUT;
    }
    let done = survey_by_the_rules(sim, target, grade.is_some(), lay);
    sim.land.rules = usual;
    sim.take_up_track();
    done
}

/// The deepest cutting a survey to a set grade allows, in metres.
const DEEPEST_CUT: f32 = 8.0;

fn survey_by_the_rules(sim: &mut Sim, target: DVec2, gently: bool, lay: &mut Lay) -> Result<(), String> {
    // The line stops this close to the place, in metres: near enough for a terminal at
    // its end to serve it.
    let near = if gently { 800.0 } else { 600.0 };
    let (shares, swings, lifts): (&[f64], &[f64], &[f32]) = if gently {
        (
            &[1.0, 0.7, 0.4, 0.25],
            &[0.0, 0.25, -0.25, 0.5, -0.5, 0.8, -0.8],
            &[0.0, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0, 18.0, -18.0, 25.0, -25.0],
        )
    } else {
        (&[1.0, 0.7, 0.4], &[0.0, 0.25, -0.25, 0.5, -0.5], &[0.0, 4.0, -4.0, 8.0, -8.0, 12.0, -12.0])
    };
    loop {
        let land = &sim.land;
        let anchors = land.anchors();
        let Some(from) = anchors
            .iter()
            .min_by(|a, b| a.position.distance(target).total_cmp(&b.position.distance(target)))
        else {
            return Err("the line has no free end".into());
        };
        let left = from.position.distance(target);
        if left < near {
            return Ok(());
        }
        let step = left.min(1500.0);
        let toward = (target - from.position).normalize();
        // Of the ways on that can be built, the one that takes least work for the
        // ground it gains.
        let mut best: Option<(f64, Proposal)> = None;
        for &share in shares {
            for &swing in swings {
                for &lift in lifts {
                    let aim = from.position + DVec2::from_angle(swing).rotate(toward) * step * share;
                    let Some(proposal) = land.propose(from.anchor, aim, lift) else {
                        continue;
                    };
                    let end = proposal.pieces.last().map_or(from.position, |piece| piece.segment.end());
                    let gained = left - end.distance(target);
                    // A piece may end on a trestle over water, with no way on from there.
                    let wet = land.terrain.water_at(end.x, end.y).is_some();
                    if !proposal.problems.is_empty() || gained < 40.0 || wet {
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
        let laid = match lay {
            Lay::Plan(plan) => sim.plan_proposal(**plan, &proposal).map(|planned| **plan = Some(planned.project)).is_some(),
            Lay::Order => sim.land.commit(from.anchor, &proposal).is_some(),
        };
        if !laid {
            return Err("a clean survey was refused".into());
        }
    }
}

/// The shortest open track a passing loop is put beside, and how far from `about` its
/// middle may be, in metres.
const LOOP_BESIDE: f64 = 1200.0;
const LOOP_WITHIN: f64 = 2500.0;

/// Plans a passing loop beside open track, as near `about` as one can be had: out from
/// part-way along a long piece, a few metres aside, and back in further on. The tests of
/// the simulation look for one in the same way (`lay_loop`).
fn plan_loop(sim: &mut Sim, about: DVec2) -> Result<ProjectId, String> {
    const SHARES: [f64; 3] = [0.3, 0.2, 0.4];
    let mut places: Vec<_> = sim
        .land
        .track
        .edges()
        .filter(|(_, edge)| edge.is_open() && edge.segment.length > LOOP_BESIDE)
        .flat_map(|(id, edge)| SHARES.map(|share| (id, edge.segment, edge.segment.length * share)))
        .filter(|(_, segment, at)| segment.point(*at).distance(about) < LOOP_WITHIN)
        .collect();
    places.sort_by(|a, b| a.1.point(a.2).distance(about).total_cmp(&b.1.point(b.2).distance(about)));
    for (edge, segment, at) in places {
        let along = DVec2::from_angle(segment.heading_at(at));
        for aside in [8.0, -8.0, 10.0, -10.0] {
            for lift in [0.0, 1.0, -1.0, 2.0, -2.0] {
                let target = segment.point(at) + along * 200.0 + along.perp() * aside;
                let out = sim.land.propose_from(Attach::Along { edge, at, toward: End::B }, target, lift);
                let Some(planned) = out.filter(|p| p.problems.is_empty()).and_then(|p| sim.plan_proposal(None, &p)) else {
                    continue;
                };
                if let Some(free) = planned.built.end
                    && let Some(start) = sim.land.track.node(free.node).map(|node| node.position)
                {
                    for back in [450.0, 550.0, 650.0, 800.0] {
                        let join = sim
                            .land
                            .track_near(segment.point(at + back), 1.0)
                            .and_then(|rejoin| sim.land.propose_join(Attach::Node(free), rejoin.arriving_from(start)));
                        if let Some(join) = join.filter(|p| p.problems.is_empty())
                            && sim.plan_proposal(Some(planned.project), &join).is_some()
                        {
                            return Ok(planned.project);
                        }
                    }
                }
                if sim.land.discard_project(planned.project).is_err() {
                    return Err("a way out was planned but no way back in".into());
                }
            }
        }
    }
    Err("no passing loop could be surveyed near there".into())
}

/// The longest a script waits for a charter, in days.
const CHARTER_DAYS: usize = 240;

/// Has the arbitrators asked for the land of every owner along a project who has refused, or
/// was not asked: once all have been, those are the ones who offer nothing that would do.
/// Only a chartered railway may, so the clock is run until it is one.
fn take_by_law(sim: &mut Sim, project: ProjectId) -> Result<String, String> {
    let pieces = sim.land.project(project).map_or(Vec::new(), |p| p.pieces().to_vec());
    let mut left: Vec<u64> = sim.project_land(project).map_or(Vec::new(), |land| {
        let unsettled = |lot: &&LotStateView| matches!(lot.state, LandState::Unasked | LandState::Refused);
        land.lots.iter().filter(unsettled).filter(|lot| lot.award.is_some()).map(|lot| lot.lot).collect()
    });
    let (all, mut why) = (left.len(), String::new());
    for _ in 0..CHARTER_DAYS {
        left.retain(|lot| sim.take_by_law(&pieces, *lot).map_err(|refusal| why = refusal.0).is_err());
        if left.is_empty() {
            return Ok(format!("{all} owners' land is before the arbitrators on {}", sim.date()));
        }
        let until = sim.seconds() + 86_400.0;
        sim.advance(until);
    }
    Err(format!("{} of {all} owners' land could not be put to the arbitrators: {why}", left.len()))
}

/// Runs the clock until every piece of track on order is open. What is only planned is
/// not waited for.
fn finish(sim: &mut Sim) -> Result<(), String> {
    let mut waited_for = String::new();
    for _ in 0..600 {
        if !sim.land.jobs.iter().any(|job| job.is_ordered()) {
            return Ok(());
        }
        if matches!(sim.standing(), Standing::Receivership { .. }) {
            return Err("the company went into receivership before the line was finished".into());
        }
        let ordered: Vec<_> = sim.land.jobs.iter().filter(|job| job.is_ordered()).map(|job| job.edge).collect();
        if let Some(land) = sim.pieces_land(&ordered).filter(|land| land.stops_at.is_some()) {
            let why = crate::ways::stop_words(&land).unwrap_or_default();
            if land.unasked + land.refused > 0 || land.charters.iter().any(|c| !c.asked) {
                let what = "the line is waiting for land that is not being dealt for (see `deal`, `charter` and Take by law)";
                return Err(format!("{what}. {why}"));
            }
            // Told once for each owner, and not each day.
            let who = why.split(": ").nth(1).unwrap_or_default().split(',').next().unwrap_or_default().to_string();
            if who != waited_for {
                info!("--do: {}: waiting for land. {why}", sim.date());
                waited_for = who;
            }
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
    Err(match waited_for.as_str() {
        "" => "the line was not finished in 600 days".into(),
        who => format!("the line was not finished in 600 days: last {}", who.to_lowercase()),
    })
}
