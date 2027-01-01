//! Pointing at things: a click on the world or on a caption selects what is there, and
//! a panel on the right says what it is and offers what can be done with it. The acts
//! its buttons send are carried out here, by asking the simulation.
use crate::{
    camera::{MainCamera, Rig},
    origin::{Origin, Pencil, spot},
    palette, projects,
    reports::{self, Report, held_by, water},
    served::Served,
    shell::{Filling, Shell, scrolling},
    sheet::{Tone, Words},
    sim::Sim,
    table::{self, Button, Column, Line, Look, Part, Stack, cell, toned},
    timetable,
    tool::{Mode, Route, Tool},
    ui::{Act, Deed, Page, Pick, PointerOnUi, panel, panel_node},
};
use bevy::{
    math::{DVec2, DVec3},
    prelude::*,
    window::PrimaryWindow,
};
use logistically_core::{Money, SiteId, TrainId};
use logistically_rail::{TrainStatus, Whereabouts};
use logistically_sim::{AccountView, AidState, AidView, Amount, Answer, Bought, SiteRole, SiteView, Standing, TownId, WaterUser};
use std::cmp::Ordering;

/// A click this close to something, in pixels, picks it even when it is drawn small.
const REACH: f32 = 16.0;
/// Vehicles are picked as if they were balls of this radius, in metres.
const VEHICLE_RADIUS: f32 = 5.0;
/// Sites are picked as if they were at least this big across, in metres.
const SITE_RADIUS: f64 = 30.0;
/// Seconds between fresh looks at what is selected.
const EVERY: f32 = 0.2;
/// Months a rate agreed from the panel runs for.
const RATE_MONTHS: u32 = 36;
/// Per cent more than a business offers that the panel can ask for.
const ASK_MORE: u8 = 15;
/// Journeys to other towns told of on a town's card.
const MOST_TOLD: usize = 4;
/// Company houses offered where those there are hold every hand, and how many more or fewer
/// one press of a button makes it.
const COMPANY_HOUSES: u32 = 10;
const MORE_HOUSES: u32 = 5;

#[derive(Resource, Default)]
pub struct Selection {
    pub pick: Option<Pick>,
    /// Whether the camera stays on what is picked.
    pub follow: bool,
    /// Something dear the player has asked for and not yet confirmed.
    pub asking: Option<Deed>,
    /// Which page of the company's panel is open.
    pub page: Page,
}

/// Rolling stock the player has chosen and not yet ordered, by place in the rules' list.
#[derive(Resource, Default)]
pub struct OrderForm(pub Vec<usize>);

#[derive(Component)]
struct Inspector;

/// What the panel shows, from the top: its name, which stays; what there is to know, which
/// moves under it; and a question or a form being filled in, which stays in reach.
#[derive(Component)]
struct Top;

#[derive(Component)]
struct Body;

#[derive(Component)]
struct Foot;

/// What the panel shows for one thing.
struct Card {
    name: String,
    /// What kind of thing it is, on the line under its name with the buttons that go
    /// somewhere and change nothing.
    about: String,
    beside: Vec<Button>,
    parts: Vec<Part>,
    foot: Vec<Part>,
}

impl From<String> for Words {
    fn from(text: String) -> Words {
        Words::new(text)
    }
}

impl From<&str> for Words {
    fn from(text: &str) -> Words {
        Words::new(text)
    }
}

/// Letters across for the names in a card's tables, and for sums of money.
const STOP_LETTERS: usize = 14;
const SUM_LETTERS: usize = 10;

/// How wide the panel is.
const WIDTH: f32 = 420.0;

pub struct InspectPlugin;

impl Plugin for InspectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Selection>()
            .init_resource::<OrderForm>()
            .add_systems(Startup, spawn)
            .add_systems(crate::sim::Replaced, |mut selection: ResMut<Selection>, mut form: ResMut<OrderForm>| {
                *selection = Selection::default();
                form.0.clear();
            })
            .add_systems(Update, (keys, click, act, follow, describe, mark).chain().after(crate::sim::tick));
    }
}

fn spawn(mut commands: Commands, shell: Res<Shell>) {
    let panel = commands.spawn((
        Name::new("Inspector"),
        Inspector,
        ChildOf(shell.right),
        panel_node(Node {
            max_height: percent(100),
            width: px(WIDTH),
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            display: Display::None,
            ..default()
        }),
        panel(),
    ))
    .id();
    commands.spawn((Top, Stack::default(), table::column(), ChildOf(panel)));
    let inside = scrolling(&mut commands, panel);
    commands.spawn((Body, Stack::default(), table::column(), ChildOf(inside)));
    commands.spawn((Foot, Stack::default(), table::column(), ChildOf(panel)));
}

/// C opens the company's own panel from anywhere.
fn keys(keys: Res<ButtonInput<KeyCode>>, sim: Res<Sim>, mut acts: MessageWriter<Act>) {
    if keys.just_pressed(KeyCode::KeyC)
        && let Some(depot) = sim.sites().into_iter().find(|site| site.role == SiteRole::Depot)
    {
        acts.write(Act::Select(Pick::Site(depot.id)));
        // Its first page, whichever was open.
        acts.write(Act::Page(Page::default()));
    }
}

/// A left click on the world picks the nearest thing under the pointer, or nothing.
fn click(
    buttons: Res<ButtonInput<MouseButton>>,
    on_ui: Res<PointerOnUi>,
    tool: Res<Tool>,
    selection: Res<Selection>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    sim: Res<Sim>,
    scripted: Res<crate::script::ScriptedPointer>,
    cursor: Res<crate::tool::Cursor>,
    (rig, origin): (Res<Rig>, Res<Origin>),
    mut acts: MessageWriter<Act>,
) {
    if !buttons.just_pressed(MouseButton::Left) || on_ui.0 || tool.mode != Mode::Look {
        return;
    }
    let (camera, eye) = *camera;
    let scripted = scripted.0.and_then(|at| {
        let height = sim.land.terrain.height_at(at.x, at.y);
        camera.world_to_viewport(eye, origin.shown(spot(at, height))).ok()
    });
    let Some(pointer) = scripted.or_else(|| window.cursor_position()) else {
        return;
    };
    // How far outside a ball of `radius` metres at `at` the pointer is, in pixels.
    let miss = |at: DVec3, radius: f32| {
        let at = origin.shown(at);
        let centre = camera.world_to_viewport(eye, at).ok()?;
        let edge = camera.world_to_viewport(eye, at + eye.right() * radius).ok()?;
        Some(centre.distance(pointer) - centre.distance(edge).max(REACH))
    };
    let mut best: Option<(f32, Pick)> = None;
    let mut consider = |missed: Option<f32>, pick: Pick| {
        if let Some(missed) = missed
            && missed <= 0.0
            && best.is_none_or(|(least, _)| missed < least)
        {
            best = Some((missed, pick));
        }
    };
    for (vehicle, at, _) in sim.line.vehicles(&sim.land) {
        if let Some(Whereabouts::Train(train)) = sim.line.railway.vehicle(vehicle).map(|v| v.whereabouts) {
            // A train in front of a building is the one meant.
            consider(miss(at, VEHICLE_RADIUS).map(|m| m - 1000.0), Pick::Train(train));
        }
    }
    for site in sim.sites() {
        let radius = site.half_size.max_element().max(SITE_RADIUS) as f32;
        consider(miss(ground(&sim, site.at), radius), Pick::Site(site.id));
    }
    acts.write(match best {
        Some((_, pick)) => Act::Select(pick),
        None => projects::under(&sim, &selection, &cursor, rig.distance).unwrap_or(Act::Deselect),
    });
}

fn ground(sim: &Sim, at: DVec2) -> DVec3 {
    spot(at, sim.land.terrain.height_at(at.x, at.y))
}

/// Carries out what was asked: changes of selection here, everything else by asking the
/// simulation, whose answer is shown along the bottom of the screen.
fn act(
    time: Res<Time>,
    mut acts: MessageReader<Act>,
    mut selection: ResMut<Selection>,
    mut form: ResMut<OrderForm>,
    mut times: ResMut<timetable::Form>,
    mut desk: ResMut<projects::Desk>,
    mut sim: ResMut<Sim>,
    mut tool: ResMut<Tool>,
    mut rig: ResMut<Rig>,
) {
    let now = time.elapsed_secs();
    for act in acts.read() {
        // Whatever it was, the panel should look again.
        selection.set_changed();
        let said: Option<String> = match *act {
            Act::Select(pick) => {
                if selection.pick != Some(pick) {
                    *selection = Selection { pick: Some(pick), ..default() };
                }
                None
            }
            Act::Deselect => {
                *selection = Selection::default();
                None
            }
            Act::GoTo(pick) => {
                if selection.pick != Some(pick) {
                    *selection = Selection { pick: Some(pick), ..default() };
                }
                if let Some(at) = projects::place(&sim, &selection, &tool).or_else(|| place_of(&sim, selection.pick)) {
                    rig.focus = at;
                }
                None
            }
            Act::Look(east, south) => {
                selection.follow = false;
                rig.focus = ground(&sim, DVec2::new(f64::from(east), f64::from(south)));
                None
            }
            Act::Speed(speed) => {
                sim.run_at(speed);
                None
            }
            Act::Follow(on) => {
                selection.follow = on && selection.pick.is_some();
                None
            }
            Act::Visit => {
                if let Some(at) = projects::place(&sim, &selection, &tool).or_else(|| place_of(&sim, selection.pick)) {
                    rig.focus = at;
                }
                None
            }
            Act::Take(mode) => {
                tool.take(mode);
                None
            }
            Act::OfferRate { site, need, raise } => {
                let offered = sim.site_view(site).and_then(|s| s.needs.get(need).and_then(|n| n.offer));
                Some(match offered {
                    None => "It is not offering a rate for that just now.".into(),
                    Some(rate) => {
                        let ask = rate.scaled(1.0 + f64::from(raise) / 100.0);
                        let per = sim.site_view(site).and_then(|s| s.needs.get(need).map(|n| n.per)).unwrap_or(" a unit");
                        answer(
                            sim.offer_rate(site, need, ask, RATE_MONTHS),
                            &format!("Agreed at {}{per} for {RATE_MONTHS} months.", rate_of(ask)),
                        )
                    }
                })
            }
            Act::Accept(proposal) => Some(match sim.accept(proposal) {
                Ok(_) => "Signed.".into(),
                Err(why) => why.0,
            }),
            Act::Ask(deed) => {
                selection.asking = Some(deed);
                None
            }
            Act::Unask => {
                selection.asking = None;
                None
            }
            Act::Do(deed) => {
                selection.asking = None;
                Some(match deed {
                    Deed::BuyBusiness(site) => match sim.buy_business(site) {
                        Ok(price) => format!("Bought for {price}. It is the company's now."),
                        Err(why) => why.0,
                    },
                    Deed::CompanyTown(site, houses) => match sim.build_company_town(site, houses) {
                        Ok(_) => format!("{houses} company houses are going up beside the works."),
                        Err(why) => why.0,
                    },
                    Deed::DiscardProject(_) | Deed::DisbandGang(_) | Deed::BuyOutfit(..) => {
                        projects::carry_out(deed, &mut desk, &mut sim)
                    }
                })
            }
            Act::Want(kind) => {
                form.0.push(kind);
                None
            }
            Act::ClearOrder => {
                form.0.clear();
                None
            }
            Act::PlaceOrder => {
                // Head first: locomotives, then what has no hold (a tender), then wagons.
                let mut wanted: Vec<&logistically_sim::rules::StockKind> =
                    form.0.iter().filter_map(|i| sim.rules.stock.get(*i)).collect();
                wanted.sort_by_key(|kind| match (kind.is_locomotive(), kind.accepts.is_empty()) {
                    (true, _) => 0,
                    (false, true) => 1,
                    (false, false) => 2,
                });
                let keys: Vec<String> = wanted.iter().map(|kind| kind.key.clone()).collect();
                let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
                Some(match sim.buy_vehicles(&keys) {
                    Ok(Bought::Train(train)) => {
                        form.0.clear();
                        *selection = Selection { pick: Some(Pick::Train(train)), ..default() };
                        format!("Train {} stands at the exchange siding.", train.0 + 1)
                    }
                    Ok(Bought::Wagons(_)) => {
                        form.0.clear();
                        "The wagons stand at the exchange siding. Pick a train and send it to collect them.".into()
                    }
                    Err(why) => why.0,
                })
            }
            Act::Collect(train, wagons) => Some(match sim.collect_wagons(train, wagons) {
                Ok(()) => format!("Train {} will couple up to them.", train.0 + 1),
                Err(why) => why.0,
            }),
            Act::Route(train) => {
                tool.take(Mode::Look);
                tool.mode = Mode::Route;
                tool.route = Some(Route { train, calls: Vec::new() });
                None
            }
            Act::RouteUndo => {
                if let Some(route) = tool.route.as_mut() {
                    route.calls.pop();
                }
                None
            }
            Act::RouteDone => tool.route.clone().map(|route| {
                let planned = sim.plan_service(&route.calls);
                match planned.and_then(|stops| sim.set_service(route.train, stops)) {
                    Ok(()) => {
                        tool.take(Mode::Look);
                        let stops = sim.train_view(route.train).map(|t| t.stops).unwrap_or_default();
                        let loads: Vec<String> = stops
                            .iter()
                            .filter(|stop| !stop.load.is_empty())
                            .map(|stop| format!("{} at {}", list_words(&stop.load).to_lowercase(), stop.name))
                            .collect();
                        if loads.is_empty() {
                            "The route is set. Nothing along it has anything to send yet.".to_string()
                        } else {
                            format!("The route is set. It will load {}.", loads.join("; "))
                        }
                    }
                    Err(why) => why.0,
                }
            }),
            Act::EndService(train) => Some(match sim.end_service(train) {
                Ok(()) => "It will stand where it next stops.".into(),
                Err(why) => why.0,
            }),
            Act::MailContract => Some(answer(sim.offer_mail_contract(), "The Post Office has signed.")),
            Act::Page(page) => {
                selection.page = page;
                None
            }
            Act::Borrow(dollars) => {
                let amount = dollars.map_or_else(|| sim.can_borrow(), |d| Money::dollars(f64::from(d)));
                Some(match sim.borrow(amount) {
                    Ok(_) => format!("The bank has lent {amount}."),
                    Err(why) => why.0,
                })
            }
            Act::Repay(loan) => Some(match sim.repay_loan(loan) {
                Ok(paid) => format!("Paid off: {paid}."),
                Err(why) => why.0,
            }),
            Act::AcceptAid(town) => Some(match sim.accept_aid(town) {
                Ok(_) => "Accepted. It is paid when a terminal there opens in time.".into(),
                Err(why) => why.0,
            }),
            Act::ListLots(town) => Some(match sim.list_town_lots(town) {
                Ok(0) => "Every vacant lot the company holds there is already on sale.".into(),
                Ok(n) => format!("{n} lot{} put on sale. Settlers buy them as the town grows.", if n == 1 { "" } else { "s" }),
                Err(why) => why.0,
            }),
            Act::Timetable(ask) => timetable::act(ask, &mut times, &mut sim),
            Act::Project(ask) => {
                let said = projects::act(ask, &mut desk, &mut selection, &mut tool, &mut sim);
                if let Some(at) = desk.take_look() {
                    rig.focus = ground(&sim, at);
                }
                said
            }
            // How a report is set out is its own affair; the rest are orders.
            Act::Report(ask) => {
                if let Some(at) = reports::place_of(ask) {
                    selection.follow = false;
                    rig.focus = ground(&sim, at);
                }
                reports::order(ask, &mut sim)
            }
            // The diagram reads these for itself.
            Act::Diagram(_) => None,
            // The launcher, the frame, the reports, the map and the plots carry these out.
            Act::Launcher(_) | Act::Open(_) | Act::Map(_) | Act::Plots | Act::Resize(_) => None,
        };
        if let Some(said) = said {
            tool.say(said, now);
        }
    }
}

/// What to tell the player of an answer to terms put to someone.
fn answer(answer: Result<Answer, logistically_sim::Refusal>, agreed: &str) -> String {
    match answer {
        Ok(Answer::Accepted(_)) => agreed.into(),
        Ok(Answer::Countered { reasons, .. }) => {
            format!("They answer with terms of their own ({}). See the panel.", reasons.join("; "))
        }
        Ok(Answer::Rejected { reasons }) => format!("Refused: {}.", reasons.join("; ")),
        Err(why) => why.0,
    }
}

/// A rate, to the cent: whole dollars are too coarse for what a unit of freight pays.
fn rate_of(rate: Money) -> String {
    format!("${:.2}", rate.as_dollars())
}

/// "logs", "logs and mail", "logs, passengers and mail".
fn list_words(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// Where the head of a train is.
fn head_of(sim: &Sim, train: TrainId) -> Option<DVec3> {
    let first = *sim.line.railway.train_vehicles(train)?.first()?;
    sim.line.vehicles(&sim.land).into_iter().find(|(vehicle, ..)| *vehicle == first).map(|(_, at, _)| at)
}

fn place_of(sim: &Sim, pick: Option<Pick>) -> Option<DVec3> {
    match pick? {
        Pick::Train(train) => head_of(sim, train),
        Pick::Site(site) => sim.site_view(site).map(|s| ground(sim, s.at)),
        Pick::Project(_) => None,
    }
}

fn follow(selection: Res<Selection>, sim: Res<Sim>, mut rig: ResMut<Rig>) {
    if !selection.follow {
        return;
    }
    if let Some(Pick::Train(train)) = selection.pick
        && let Some(at) = head_of(&sim, train)
    {
        rig.focus = at;
    }
}

fn describe(
    mut commands: Commands,
    time: Res<Time>,
    selection: Res<Selection>,
    form: Res<OrderForm>,
    times: Res<timetable::Form>,
    sim: Res<Sim>,
    tool: Res<Tool>,
    served: Res<Served>,
    mut inspector: Single<&mut Node, With<Inspector>>,
    mut top: Single<(Entity, &mut Stack), (With<Top>, Without<Body>, Without<Foot>)>,
    mut body: Single<(Entity, &mut Stack, &ChildOf), (With<Body>, Without<Foot>)>,
    mut foot: Single<(Entity, &mut Stack, &mut Node), (With<Foot>, Without<Inspector>)>,
    mut scrolled: Query<&mut ScrollPosition>,
    mut next: Local<f32>,
    mut usual: Local<Option<(u32, SiteId, String)>>,
    mut last: Local<Option<(Option<Pick>, Page, bool)>>,
) {
    let now = time.elapsed_secs();
    if !(selection.is_changed() || form.is_changed() || now >= *next) {
        return;
    }
    *next = now + EVERY;
    let card = match selection.pick {
        // Projects have a panel of their own, in the same place.
        _ if projects::has_panel(&selection) => None,
        Some(Pick::Train(train)) => train_card(&sim, &served, &tool, &selection, &times, train),
        Some(Pick::Site(site)) => site_card(&sim, &served, &selection, &form, site),
        Some(Pick::Project(_)) | None => None,
    };
    let display = if card.is_some() { Display::Flex } else { Display::None };
    if inspector.display != display {
        inspector.display = display;
    }
    let Some(mut card) = card else {
        return;
    };
    // The company's own panel is about no place.
    if let Some(Pick::Site(id)) = selection.pick
        && let Some(site) = sim.site_view(id).filter(|site| site.role != SiteRole::Depot)
    {
        // What the years are usually like takes a while to work out, and does not change.
        if usual.as_ref().is_none_or(|(world, of, _)| (*world, *of) != (sim.generation(), id)) {
            *usual = Some((sim.generation(), id, sim.outlook_at(site.at).words));
        }
        let outlook = usual.as_ref().map_or("", |(.., words)| words.as_str());
        card.parts.extend([head("Weather"), said(sim.weather_at(site.at).words), aside(outlook)]);
    }
    // Another card, or another page of one, is read from its top.
    let (body, stack, inside) = &mut *body;
    let shown = Some((selection.pick, selection.page, times.is_open()));
    if *last != shown {
        *last = shown;
        if let Ok(mut scrolled) = scrolled.get_mut(inside.parent()) {
            scrolled.0 = Vec2::ZERO;
        }
    }
    let close = Button::new("Close", Act::Deselect);
    let about = Words::toned(card.about, Tone::Quiet);
    let (entity, held) = &mut *top;
    table::fill(&mut commands, *entity, held, vec![Part::Title(card.name, vec![close]), Part::Row(about, card.beside)]);
    table::fill(&mut commands, *body, stack, card.parts);
    let (entity, held, node) = &mut *foot;
    let display = if card.foot.is_empty() { Display::None } else { Display::Flex };
    if node.display != display {
        node.display = display;
    }
    table::fill(&mut commands, *entity, held, card.foot);
}

fn train_card(sim: &Sim, served: &Served, tool: &Tool, selection: &Selection, times: &timetable::Form, train: TrainId) -> Option<Card> {
    let railway = &sim.line.railway;
    let vehicles = railway.train_vehicles(train)?;
    let view = sim.train_view(train)?;
    let what = if Some(train) == sim.line.works_train { "The works train" } else { "A train of the company's" };
    if let Some(page) = timetable::page(sim, served, times, train) {
        return Some(Card {
            name: view.name.clone(),
            about: format!("{what}: its timetable"),
            beside: page.beside,
            parts: page.parts,
            foot: page.foot,
        });
    }
    let status = railway.train_status(train)?;
    let (state, tone) = match status {
        TrainStatus::Idle => ("Standing, with no orders", Tone::Plain),
        TrainStatus::Running => ("Running", Tone::Good),
        TrainStatus::Held => ("Held, waiting for track ahead", Tone::Warn),
        TrainStatus::Waiting => ("Standing, as ordered", Tone::Plain),
        TrainStatus::WaitingForRelease if view.working => ("Being loaded or unloaded", Tone::Good),
        TrainStatus::WaitingForRelease => ("Standing at a terminal", Tone::Plain),
        TrainStatus::Stalled => ("Stalled", Tone::Warn),
        TrainStatus::NoRoute => ("Stopped: no way through to where it was sent", Tone::Warn),
    };
    let speed = railway.train_speed(train).unwrap_or(0.0) * 3.6;
    let tonnes = railway.train_tonnes(train).unwrap_or(0.0);
    let length: f64 = vehicles
        .iter()
        .filter_map(|v| Some(railway.kind(railway.vehicle(*v)?.kind)?.length))
        .sum();
    let mut parts = Vec::new();
    if status == TrainStatus::Stalled
        && let Some(why) = why_stalled(sim, train)
    {
        parts.push(Part::Warning(why.into()));
    }
    parts.push(Part::Facts(vec![
        fact("Now", Words::toned(state, tone)),
        fact("Speed", format!("{speed:.0} km/h")),
        fact("Weight", format!("{tonnes:.0} t")),
        fact("Length", format!("{length:.0} m")),
    ]));
    if let Some(rating) = &view.rating {
        parts.push(said(&rating.words));
    }

    let choosing = tool.route.as_ref().filter(|route| tool.mode == Mode::Route && route.train == train);
    parts.push(head("Its route"));
    if view.stops.is_empty() {
        parts.push(said("No route. Set one to put it to work."));
    } else {
        // A train with a timetable goes by the clock, and waits for no load.
        let by_the_clock = sim.service_view(train).is_some_and(|service| service.timetable.is_some());
        let stops = view.stops.iter().enumerate().map(|(i, stop)| {
            let loads = if stop.load.is_empty() {
                "unloads".to_string()
            } else {
                format!("loads {}", stop.load.join(", ").to_lowercase())
            };
            let waits = match (stop.wait_for_full && !by_the_clock, stop.longest_wait_hours) {
                (false, _) => String::new(),
                (true, None) => ", waits for a full load".to_string(),
                (true, Some(hours)) => format!(", waits up to {hours:.0} h for a full load"),
            };
            // The one it is bound for is lit.
            Line::new(vec![cell(stop.name.clone()), cell(loads + &waits)]).picked(view.next_stop == Some(i))
        });
        parts.push(Part::Table {
            columns: vec![Column::words("", STOP_LETTERS), Column::rest("", STOP_LETTERS)],
            sorted: None,
            lines: stops.collect(),
        });
    }
    // While a route is being chosen the foot has the buttons for it.
    if choosing.is_none() {
        let mut buttons = vec![match view.stops.is_empty() {
            true => Button::new("Set route", Act::Route(train)).lead(),
            false => Button::new("Change route", Act::Route(train)),
        }];
        if !view.stops.is_empty() {
            buttons.push(Button::new("End service", Act::EndService(train)));
        }
        parts.push(Part::Buttons(buttons));
    }
    if !view.stops.is_empty() {
        parts.extend(timetable::summary(sim, train));
    }

    parts.push(head("Made up of"));
    // The same kind several times in a row, carrying the same, reads as one line.
    let mut lines: Vec<((String, String), usize)> = Vec::new();
    for vehicle in &view.vehicles {
        let told = vehicle.load.iter().filter(|a| crate::format::worth_telling(a.quantity, a.unit));
        let loads: Vec<String> = told.map(|a| crate::format::load(a.quantity, a.unit, &a.name)).collect();
        let line = (vehicle.name.clone(), loads.join(", "));
        match lines.last_mut() {
            Some((last, count)) if *last == line => *count += 1,
            _ => lines.push((line, 1)),
        }
    }
    let lines = lines.into_iter().map(|((name, load), count)| {
        let load = match (load.is_empty(), count) {
            (true, _) => String::new(),
            (false, 1) => format!("with {load}"),
            (false, _) => format!("each with {load}"),
        };
        Line::new(vec![cell(if count > 1 { format!("{count} × {name}") } else { name }), toned(load, Tone::Quiet)])
    });
    parts.push(Part::Table {
        columns: vec![Column::rest("", STOP_LETTERS), Column::rest("", STOP_LETTERS)],
        sorted: None,
        lines: lines.collect(),
    });
    if choosing.is_none() {
        for (id, cut) in railway.cuts() {
            let n = cut.vehicles.len();
            let (stand, wagons) = if n == 1 { ("stands", "wagon") } else { ("stand", "wagons") };
            parts.push(Part::Row(
                Words::toned(format!("{n} {wagons} {stand} uncoupled."), Tone::Quiet),
                vec![Button::new(format!("Collect {n} {wagons}"), Act::Collect(train, id))],
            ));
        }
    }
    if let Some(account) = sim.train_account(train) {
        let its = account_parts(&account);
        if let Some(run) = account.notes.first().filter(|_| !its.is_empty()) {
            parts.extend(its);
            parts.push(aside(run));
        } else {
            parts.extend(its);
        }
    }

    let foot = choosing.map(|route| {
        let names: Vec<String> = route.calls.iter().filter_map(|id| sim.terminal_view(*id)).map(|t| t.name).collect();
        vec![
            head("Choosing its route"),
            said(if names.is_empty() { "No stops yet".to_string() } else { names.join(" – ") }),
            aside("Click each terminal it should call at, in order."),
            Part::Buttons(vec![
                Button::new("Set this route", Act::RouteDone).lead(),
                Button::new("Take one back", Act::RouteUndo).only_if(!names.is_empty(), "There is no stop to take back yet."),
                Button::new("Cancel", Act::Take(Mode::Route)),
            ]),
        ]
    });
    let follow = if selection.follow { "Stop following" } else { "Follow" };
    Some(Card {
        name: view.name.clone(),
        about: what.into(),
        beside: vec![Button::new(follow, Act::Follow(!selection.follow)).chosen(selection.follow)],
        parts,
        foot: foot.unwrap_or_default(),
    })
}

/// Why a train last stalled, as the company's log has it.
fn why_stalled(sim: &Sim, train: TrainId) -> Option<String> {
    let begins = format!("Train {} has stalled", train.0 + 1);
    sim.log().iter().rev().find(|line| line.text.starts_with(&begins)).map(|line| line.text.clone())
}

fn site_card(sim: &Sim, served: &Served, selection: &Selection, form: &OrderForm, id: SiteId) -> Option<Card> {
    let site = sim.site_view(id)?;
    let mut card = match site.role {
        SiteRole::Works => works_card(sim, served, selection, &site),
        SiteRole::Market(town) => town_card(sim, served, &site, town)?,
        SiteRole::Terminal(terminal) => terminal_card(sim, terminal)?,
        SiteRole::Depot => company_card(sim, form, selection.page, &site),
    };
    card.beside.push(Button::new("Go there", Act::Visit));
    Some(card)
}

fn works_card(sim: &Sim, served: &Served, selection: &Selection, site: &SiteView) -> Card {
    let tone = match site.state.as_str() {
        "Working" => Tone::Good,
        "Idle" | "Struggling" | "Failed" => Tone::Warn,
        _ => Tone::Plain,
    };
    let mut facts = vec![fact("Now", Words::toned(site.state.clone(), tone))];
    let record = sim.works_record(site.id);
    // The last is the month now running, which says little until it is over.
    let whole = record.len().checked_sub(2).and_then(|i| record.get(i));
    let month = whole.or(record.last());
    if let Some(month) = month {
        let (what, tone) = held_by(month.limit);
        facts.push(fact("Held back by", Words::toned(what, tone)));
    }
    let terminal = site.served_by.and_then(|t| sim.terminal_view(t));
    if let Some(terminal) = &terminal {
        facts.push(fact("Its goods go through", format!("{} terminal", terminal.name)));
    }
    let mut parts = vec![Part::Facts(facts)];
    if !site.why.is_empty() {
        parts.push(said(lines(site.why.iter().map(|why| capital(why)))));
    }
    if let Some(month) = month {
        let so_far = if whole.is_some() { "" } else { " so far" };
        parts.push(aside(format!("{}{so_far}: {}", month.month, month.words)));
    }
    if terminal.is_none() {
        parts.push(aside(format!(
            "No terminal within {:.1} km: build one (B) on track near it.",
            sim.rules.serve_reach / 1000.0
        )));
    }

    let proposals: Vec<_> = sim.proposals().into_iter().filter(|p| p.business == Some(site.id)).collect();
    let several = proposals.len() > 1;
    for (n, proposal) in (1..).zip(&proposals) {
        // With several on offer, each is numbered so that its button can be told from the rest.
        let number = if several { format!(" ({n})") } else { String::new() };
        parts.push(head(format!("It proposes{number}")));
        parts.push(said(&proposal.terms));
        if !proposal.reasons.is_empty() {
            parts.push(aside(lines(proposal.reasons.iter().map(|reason| capital(reason)))));
        }
        let accept = Button::new(format!("Accept its terms{number}"), Act::Accept(proposal.id));
        // The newest is what the player has just asked for; a question in the foot goes before it.
        let leads = n == proposals.len() && selection.asking.is_none();
        parts.push(Part::Buttons(vec![if leads { accept.lead() } else { accept }]));
    }

    if !site.needs.is_empty() {
        parts.push(head("Wants moved, a month"));
    }
    for need in &site.needs {
        let way = if need.inbound { "in from" } else { "out to" };
        let what = Amount { commodity: need.commodity, name: need.name.clone(), unit: need.unit, quantity: need.per_month, capacity: None };
        let moved = Words::new(what.words()).then(format!(" {way} {}\n", need.other_end_name), Tone::Quiet);
        match (need.contract, need.offer) {
            (Some(rate), _) => {
                parts.push(Part::Small(moved.then(format!("Under contract at {}{}", rate_of(rate), need.per), Tone::Good)));
            }
            (None, Some(rate)) => {
                parts.push(Part::Small(moved.then(format!("Offers {}{}", rate_of(rate), need.per), Tone::Plain)));
                let what = need.name.to_lowercase();
                parts.push(Part::Buttons(vec![
                    Button::new(format!("Agree its rate for {what}"), Act::OfferRate { site: site.id, need: need.index, raise: 0 }),
                    Button::new(format!("Ask {ASK_MORE}% more for {what}"), Act::OfferRate { site: site.id, need: need.index, raise: ASK_MORE }),
                ]));
            }
            (None, None) => parts.push(Part::Small(moved.then("Offers nothing for it yet", Tone::Quiet))),
        }
    }
    if !site.holds.is_empty() {
        parts.push(head("In its own store"));
        parts.push(Part::Facts(site.holds.iter().map(held).collect()));
    }
    parts.extend(service_told(sim, served, site.id));
    parts.extend(account_of(sim, site.id));
    parts.extend(plans(sim, site.id));
    parts.extend(water_told(sim, WaterUser::Works(site.id)));

    parts.push(head("Buying and building"));
    let mut buttons = Vec::new();
    if !site.owned_by_player && site.state != "Failed" {
        buttons.push(Button::new("Buy the business", Act::Ask(Deed::BuyBusiness(site.id))));
    }
    let houses = match sim.houses_wanted(site.id) {
        0 => COMPANY_HOUSES,
        n => n,
    };
    buttons.push(Button::new("Build company housing", Act::Ask(Deed::CompanyTown(site.id, houses))));
    parts.push(Part::Buttons(buttons));

    let foot = match selection.asking {
        Some(deed @ Deed::BuyBusiness(asked)) if asked == site.id => vec![
            head("Buy the business"),
            said("Buy the whole business, at the price its owners name? The company then finds its wages and keeps what it earns."),
            Part::Buttons(vec![Button::new("Yes, buy it", Act::Do(deed)).lead(), Button::new("No", Act::Unask)]),
        ],
        Some(deed @ Deed::CompanyTown(asked, houses)) if asked == site.id => {
            let wanted = match sim.houses_wanted(asked) {
                0 => "There are houses for all its hands already.".to_string(),
                1 => "1 more would house all its hands.".to_string(),
                n => format!("{n} more would house all its hands."),
            };
            let other = |houses| Act::Ask(Deed::CompanyTown(asked, houses));
            let mut buttons = vec![
                Button::new("Yes, build them", Act::Do(deed)).lead(),
                Button::new(format!("{MORE_HOUSES} more"), other(houses + MORE_HOUSES)),
            ];
            if houses > MORE_HOUSES {
                buttons.push(Button::new(format!("{MORE_HOUSES} fewer"), other(houses - MORE_HOUSES)));
            }
            buttons.push(Button::new("No", Act::Unask));
            vec![
                head("Company housing"),
                said(format!(
                    "Build {houses} company houses and a store beside the works for {}, so that hands can live where the work is? {wanted}",
                    sim.company_town_cost(houses)
                )),
                Part::Buttons(buttons),
            ]
        }
        _ => Vec::new(),
    };
    let about = if site.owned_by_player { format!("{}, the company's own", site.what) } else { site.what.clone() };
    Card { name: site.name.clone(), about, beside: Vec::new(), parts, foot }
}

/// What a works' owners look for before they put in more plant; for a business not yet
/// built, what service they want to see first.
fn plans(sim: &Sim, site: SiteId) -> Vec<Part> {
    match sim.plant_view(site) {
        Some(plant) if plant.enlarging.is_none() && !plant.checks.is_empty() => {
            let mut checks = Words::default();
            for (i, check) in plant.checks.iter().enumerate() {
                let (tick, tone) = if check.met { ("✓", Tone::Good) } else { ("–", Tone::Quiet) };
                checks = checks
                    .then(format!("{}{tick}  ", if i == 0 { "" } else { "\n" }), tone)
                    .then(check.words.clone(), if check.met { Tone::Plain } else { Tone::Quiet });
            }
            vec![head("More plant"), said(format!("Before its owners put in more, for {}, they want:", plant.cost)), Part::Small(checks)]
        }
        Some(plant) => vec![head("More plant"), said(plant.words)],
        None => {
            let needs = sim.service_needs(site);
            if needs.is_empty() {
                return Vec::new();
            }
            let wanted = needs.iter().map(|need| said(format!("{}.", need.words.trim_end_matches('.'))));
            std::iter::once(head("What its owners want before they build")).chain(wanted).collect()
        }
    }
}

/// How often trains call for a place, and what they find room for.
fn service_told(sim: &Sim, served: &Served, site: SiteId) -> Vec<Part> {
    let Some(service) = served.place(sim, site) else {
        return Vec::new();
    };
    let mut parts = vec![head("Its trains"), said(service.words)];
    for goods in service.goods {
        parts.push(Part::Small(Words::new(format!("{}: ", goods.name)).then(goods.words, Tone::Quiet)));
    }
    parts
}

fn town_card(sim: &Sim, served: &Served, site: &SiteView, id: TownId) -> Option<Card> {
    let town = sim.towns().into_iter().find(|t| t.id == id)?;
    let station = town.station.and_then(|t| sim.terminal_view(t));
    let mut facts = vec![
        fact("People", format!("{} in {:.0} households", crate::format::count(town.population), town.households)),
        fact("Hands without work", format!("{:.0}%", town.unemployment * 100.0)),
    ];
    if town.wanted >= 1.0 {
        facts.push(fact("Would come, given room and work", format!("{:.0} people", town.wanted)));
    }
    facts.push(match &station {
        Some(terminal) => fact("On the line", Words::toned(format!("{} terminal", terminal.name), Tone::Good)),
        None => fact("On the line", "Not yet"),
    });
    let mut parts = vec![Part::Facts(facts)];
    if station.is_none() {
        parts.push(aside(format!(
            "A terminal (B) within {:.1} km of it would be its station.",
            sim.rules.serve_reach / 1000.0
        )));
    }
    if let Some(offer) = sim.aid_offers().into_iter().find(|offer| offer.town == id) {
        parts.push(head("Aid for the railway"));
        parts.push(said(aid_terms(&offer)));
        parts.push(Part::Small(aid_state(&offer)));
        parts.extend(aid_notes(&offer).map(aside));
        if offer.state == AidState::Open {
            parts.push(Part::Buttons(vec![Button::new("Accept its aid", Act::AcceptAid(id)).lead()]));
        }
    }

    let built = town.plots.iter().filter(|p| p.building.is_some()).count();
    let worth = town.plots.iter().fold(Money::ZERO, |sum, p| sum + p.value);
    let ours: Vec<_> = town.plots.iter().filter(|p| p.owned_by_player).collect();
    let mut land = vec![
        fact("Plots laid out", format!("{}, {built} built on", town.plots.len())),
        fact("Assessed in all at", worth.to_string()),
    ];
    if !ours.is_empty() {
        let value = ours.iter().fold(Money::ZERO, |sum, p| sum + p.value);
        land.push(fact("The company's own", format!("{}, assessed at {value}", ours.len())));
    }
    parts.extend([head("Land"), Part::Facts(land), aside("L shows the plots on the ground.")]);
    if ours.iter().any(|p| p.building.is_none()) && town.station.is_some() {
        parts.push(Part::Buttons(vec![Button::new("Put its lots on sale", Act::ListLots(id))]));
    }

    parts.extend(service_told(sim, served, site.id));
    let journeys: Vec<_> = served.pairs(sim).into_iter().filter(|p| p.from == id).collect();
    if !journeys.is_empty() {
        parts.push(head("Journeys from here"));
        parts.extend(journeys.into_iter().take(MOST_TOLD).map(|pair| said(pair.words)));
    }
    let market = sim.market_view(id);
    if !market.is_empty() {
        parts.push(head("Its dealers"));
        for goods in market {
            let short = goods.unsold >= 1.0 || goods.price < goods.full_price;
            parts.push(Part::Small(Words::toned(goods.words, if short { Tone::Warn } else { Tone::Plain })));
        }
    }
    if !site.holds.is_empty() {
        parts.push(head("At its market"));
        parts.push(Part::Facts(site.holds.iter().map(held).collect()));
    }
    parts.extend(account_of(sim, site.id));
    parts.extend(water_told(sim, WaterUser::Town(id)));
    Some(Card {
        about: town.kind,
        name: town.name,
        beside: Vec::new(),
        parts,
        foot: Vec::new(),
    })
}

fn terminal_card(sim: &Sim, id: logistically_sim::TerminalId) -> Option<Card> {
    let terminal = sim.terminal_view(id)?;
    let serves: Vec<String> = terminal.serves.iter().filter_map(|s| sim.site_view(*s)).map(|s| s.name).collect();
    let mut facts = vec![
        fact("Track", format!("{:.0} m", terminal.length)),
        match serves.is_empty() {
            true => fact("Serves", Words::toned("nothing within reach of it", Tone::Warn)),
            false => fact("Serves", serves.join(", ")),
        },
    ];
    if !terminal.equipment.is_empty() {
        facts.push(fact("Equipment", terminal.equipment.join(", ")));
    }
    if !terminal.trains_here.is_empty() {
        let names: Vec<String> = terminal.trains_here.iter().map(|t| format!("Train {}", t.0 + 1)).collect();
        facts.push(fact("Standing here", names.join(", ")));
    }
    let mut parts = vec![Part::Facts(facts), head("Its stores")];
    parts.push(if terminal.stores.is_empty() {
        aside("No stores yet: they are built for what the first train to call here handles.")
    } else {
        let stores = terminal.stores.iter().map(|store| {
            let (name, much) = held(&store.held);
            (format!("{}, {}", store.kind, name.to_lowercase()), much)
        });
        Part::Facts(stores.collect())
    });
    parts.extend(water_told(sim, WaterUser::Tank(id)));
    Some(Card { name: format!("{} terminal", terminal.name), about: "The company's own".into(), beside: Vec::new(), parts, foot: Vec::new() })
}

fn company_card(sim: &Sim, form: &OrderForm, page: Page, depot: &SiteView) -> Card {
    let mut card = match page {
        Page::Main | Page::Construction => return company_main(sim, form, depot),
        Page::Credit => credit_card(sim),
        Page::Aid => aid_card(sim),
        Page::Land => land_card(sim),
    };
    card.beside.push(Button::new("Back", Act::Page(Page::Main)).tip("To the company's own card"));
    card
}

/// "OVERDRAWN" and what follows from it, or nothing while the company pays its way.
pub fn standing_words(standing: &Standing) -> Option<String> {
    match standing {
        Standing::Sound => None,
        Standing::Overdrawn { months, limit } => Some(format!(
            "OVERDRAWN at {months} month end{} running: at {limit} its creditors take the line",
            if *months == 1 { "" } else { "s" }
        )),
        Standing::Receivership { since } => Some(format!("IN RECEIVERSHIP since {since}: the game is over")),
    }
}

/// How the company stands with its creditors, boxed, when it does not stand well.
fn standing_told(standing: &Standing) -> Option<Part> {
    standing_words(standing).map(|words| Part::Warning(format!("{words}.").into()))
}

fn company_main(sim: &Sim, form: &OrderForm, depot: &SiteView) -> Card {
    let ledger = sim.ledger();
    let credit = sim.credit();
    let mut parts: Vec<Part> = standing_told(&credit.standing).into_iter().collect();
    let mut facts = vec![fact("Cash", owed_or_held(ledger.cash))];
    if let Some(profit) = ledger.last_month_profit {
        facts.push(fact("Last month", if profit < Money::ZERO {
            Words::toned(format!("a loss of {}", Money::ZERO - profit), Tone::Warn)
        } else {
            Words::toned(format!("a profit of {profit}"), Tone::Good)
        }));
    }
    facts.push(fact("Owes", credit.debt.to_string()));
    facts.push(fact("The bank would lend", format!("{} more", credit.can_borrow)));
    let aid = sim.aid_offers();
    let open = aid.iter().filter(|offer| offer.state == AidState::Open).count();
    let promised = aid.iter().filter(|offer| offer.state == AidState::Promised).count();
    if open > 0 {
        facts.push(fact("Aid on offer", if open == 1 { "from 1 town".to_string() } else { format!("from {open} towns") }));
    }
    if promised > 0 {
        facts.push(fact("Aid accepted", format!("from {promised}, still to be earned")));
    }
    let signed = sim.deals().iter().filter(|deal| deal.active).count();
    if signed > 0 {
        facts.push(fact("Contracts in force", signed.to_string()));
    }
    parts.push(Part::Facts(facts));
    parts.push(head("Its affairs"));
    parts.push(Part::Buttons(vec![
        Button::new("Borrowing", Act::Page(Page::Credit)),
        Button::new("Aid on offer", Act::Page(Page::Aid)),
        Button::new("Land", Act::Page(Page::Land)),
        Button::new("Construction", Act::Page(Page::Construction)),
        Button::new("The books", Act::Open(Filling::Report(Report::Money))),
        Button::new("Its contracts", Act::Open(Filling::Report(Report::Contracts))),
    ]));

    // Offers of aid have a page of their own.
    let public = sim.proposals().into_iter().filter(|p| p.business.is_none());
    for (i, proposal) in public.filter(|p| !aid.iter().any(|offer| offer.proposal == p.id)).enumerate() {
        parts.push(head(format!("{} proposes", proposal.from)));
        parts.push(said(proposal.terms));
        let accept = Button::new(format!("Accept the {}'s terms", proposal.from), Act::Accept(proposal.id));
        parts.push(Part::Buttons(vec![if i == 0 && form.0.is_empty() { accept.lead() } else { accept }]));
    }

    parts.push(head("Rolling stock"));
    parts.push(aside("Delivered to the exchange siding."));
    let year = sim.calendar().date(sim.now()).year;
    for (i, kind) in sim.rules.stock.iter().enumerate().filter(|(_, kind)| kind.year <= year) {
        parts.push(Part::Row(
            Words::new(kind.name.clone()).then(format!("   {}", Money::dollars(kind.price)), Tone::Quiet),
            vec![Button::new(format!("+ {}", kind.name), Act::Want(i))],
        ));
    }
    parts.push(head("The mail"));
    parts.push(Part::Buttons(vec![Button::new("Offer to carry the mail", Act::MailContract)]));
    Card {
        name: "The company".into(),
        about: format!("Its offices: {}", depot.name),
        beside: Vec::new(),
        parts,
        foot: order_form(sim, form, ledger.cash),
    }
}

/// What the player has put on the order form, kind by kind, and what it comes to. It stays
/// in sight at the foot while more is added from the list.
fn order_form(sim: &Sim, form: &OrderForm, cash: Money) -> Vec<Part> {
    if form.0.is_empty() {
        return Vec::new();
    }
    let mut counts: Vec<(usize, usize)> = Vec::new();
    for &i in &form.0 {
        match counts.iter_mut().find(|(kind, _)| *kind == i) {
            Some((_, n)) => *n += 1,
            None => counts.push((i, 1)),
        }
    }
    let total: Money = Money::dollars(form.0.iter().filter_map(|i| sim.rules.stock.get(*i)).map(|kind| kind.price).sum());
    let mut lines: Vec<Line> = counts
        .iter()
        .filter_map(|&(i, n)| {
            let kind = sim.rules.stock.get(i)?;
            Some(Line::new(vec![cell(format!("{n} × {}", kind.name)), cell(Money::dollars(kind.price * n as f64).to_string())]))
        })
        .collect();
    lines.push(Line::new(vec![cell("In all"), toned(total.to_string(), if total > cash { Tone::Warn } else { Tone::Plain })]).look(Look::Total));
    vec![
        head("Order form"),
        Part::Table { columns: vec![Column::rest("", STOP_LETTERS), Column::figure("", SUM_LETTERS)], sorted: None, lines },
        Part::Buttons(vec![
            Button::new("Place the order", Act::PlaceOrder)
                .lead()
                .only_if(total <= cash, format!("That costs {total}; the company has {cash}.")),
            Button::new("Clear the form", Act::ClearOrder),
        ]),
    ]
}

/// Sums the borrowing page offers to borrow, in dollars.
const BORROW: [u32; 3] = [5_000, 25_000, 100_000];

fn credit_card(sim: &Sim) -> Card {
    let credit = sim.credit();
    let mut parts: Vec<Part> = standing_told(&credit.standing).into_iter().collect();
    parts.push(Part::Facts(vec![
        fact("Cash", owed_or_held(credit.cash)),
        fact("Owed in all", credit.debt.to_string()),
        fact("Due next month", credit.due_next_month.to_string()),
    ]));

    parts.push(head("From the bank"));
    let most = credit.can_borrow.as_dollars();
    parts.push(Part::Facts(vec![
        fact("It would lend", format!("{} more", credit.can_borrow)),
        fact("Interest", format!("{:.0}% a year", credit.loan_rate * 100.0)),
        fact("Repaid", format!("monthly over {} years", credit.loan_months / 12)),
    ]));
    let too_much = format!("The bank would lend {} more, and no loan under {}.", credit.can_borrow, Money::dollars(sim.rules.smallest_loan));
    let mut sums: Vec<Button> = BORROW
        .iter()
        .map(|&sum| {
            Button::new(format!("Borrow {}", Money::dollars(f64::from(sum))), Act::Borrow(Some(sum)))
                .only_if(f64::from(sum) <= most, too_much.clone())
        })
        .collect();
    sums.push(Button::new("Borrow all it will lend", Act::Borrow(None)).only_if(most >= sim.rules.smallest_loan, too_much));
    parts.push(Part::Buttons(sums));
    let earnings = match credit.earned_before_interest {
        Some(earned) => format!(
            ", and no more than {:.0} times what the line earned before interest in the last year ({earned}).",
            sim.rules.loan_earnings_multiple
        ),
        None => ". Once the line has had time to open it will look at what it earns as well.".to_string(),
    };
    parts.push(aside(format!(
        "The line and its equipment cost {}. The bank lends up to {:.0}% of that{earnings}",
        credit.property,
        sim.rules.loan_to_value * 100.0
    )));

    if !credit.loans.is_empty() {
        parts.push(head("Loans"));
    }
    for (i, loan) in credit.loans.iter().enumerate() {
        let terms = format!(
            "\n{:.0}%, {} a month, {} months to run",
            loan.annual_rate * 100.0,
            loan.instalment,
            loan.months_left
        );
        parts.push(Part::Row(
            Words::new(format!("{}. {}: {} owed", i + 1, loan.lender, loan.balance)).then(terms, Tone::Quiet),
            vec![Button::new(format!("Pay off loan {}", i + 1), Act::Repay(loan.id))
                .only_if(loan.balance <= credit.cash, format!("That takes {}; the company has {}.", loan.balance, credit.cash))],
        ));
    }
    if !credit.bonds.is_empty() {
        parts.push(head("Bonds"));
        parts.push(aside("Repaid in full at the end of their term."));
    }
    for bond in &credit.bonds {
        let terms = format!("\n{:.0}%, {} months to run", bond.annual_coupon * 100.0, bond.months_left);
        parts.push(Part::Small(Words::new(format!("{}: {}", bond.holder, bond.face)).then(terms, Tone::Quiet)));
    }
    Card { name: "Borrowing".into(), about: "The company's debts".into(), beside: Vec::new(), parts, foot: Vec::new() }
}

/// What a town offers, on one line: "$20,320 gift, $20,400 for bonds, 48 lots".
pub fn aid_terms(offer: &AidView) -> String {
    let mut parts = Vec::new();
    if offer.gift > Money::ZERO {
        parts.push(format!("{} gift", offer.gift));
    }
    if offer.bonds > Money::ZERO {
        parts.push(format!("{} for bonds", offer.bonds));
    }
    if offer.lots > 0 {
        parts.push(format!("{} lots", offer.lots));
    }
    parts.join(", ")
}

/// Where an offer stands.
fn aid_state(offer: &AidView) -> Words {
    match offer.state {
        AidState::Open => Words::toned(format!("On offer, if there before {}", offer.deadline), Tone::Quiet),
        AidState::Promised => Words::toned(format!("Accepted: due if there before {}", offer.deadline), Tone::Good),
        AidState::Kept => Words::toned("Paid: the line arrived in time", Tone::Good),
        AidState::Withheld => Words::toned("Lost: the line was late", Tone::Warn),
        AidState::Expired => Words::toned("Lapsed, never taken up", Tone::Quiet),
        AidState::Withdrawn => Words::toned("Withdrawn: the line arrived first", Tone::Quiet),
    }
}

/// What the bonds and the lots in a town's offer amount to, for the town's own card.
fn aid_notes(offer: &AidView) -> impl Iterator<Item = String> {
    let bonds = (offer.bonds > Money::ZERO).then(|| {
        format!("The bonds are money lent: {:.0}% a year, repaid after {} years.", offer.bond_coupon * 100.0, offer.bond_years)
    });
    let lots = (offer.lots > 0).then(|| format!("The lots are assessed at about {} today.", offer.lots_value));
    bonds.into_iter().chain(lots)
}

fn aid_card(sim: &Sim) -> Card {
    let mut offers = sim.aid_offers();
    offers.sort_by(|a, b| a.distance_km.total_cmp(&b.distance_km));
    let mut terms = format!(
        "Towns that want the railway will pay for it, when a terminal opens within {:.1} km of them before a date. A late line gets nothing, and a town reached before its offer is accepted keeps its money.",
        sim.rules.serve_reach / 1000.0
    );
    if let Some(offer) = offers.iter().find(|offer| offer.bonds > Money::ZERO) {
        terms += &format!(
            " Money for bonds is lent: {:.0}% a year, repaid after {} years.",
            offer.bond_coupon * 100.0,
            offer.bond_years
        );
    }
    let mut parts = vec![aside(terms)];
    for offer in &offers {
        parts.push(head(format!("{}, {:.0} km", offer.town_name, offer.distance_km)));
        let mut words = Words::new(aid_terms(offer)).then("\n", Tone::Plain);
        words.0.extend(aid_state(offer).0);
        let accept = (offer.state == AidState::Open)
            .then(|| Button::new(format!("Accept {}'s", offer.town_name), Act::AcceptAid(offer.town)));
        parts.push(Part::Row(words, accept.into_iter().collect()));
    }
    if offers.is_empty() {
        parts.push(said("No town has made an offer."));
    }
    Card { name: "Aid on offer".into(), about: "What towns would give for a railway".into(), beside: Vec::new(), parts, foot: Vec::new() }
}

fn land_card(sim: &Sim) -> Card {
    let land = sim.company_land();
    let towns = sim.towns();
    let served = |town: TownId| towns.iter().any(|t| t.id == town && t.station.is_some());
    let mut parts = vec![
        Part::Facts(vec![fact("Sold so far", land.sold.to_string()), fact("Bought so far", land.bought.to_string())]),
        aside("Lots sell only where the line has a terminal: put on sale, they are bought by settlers as the town grows. L shows them on the ground."),
    ];
    let (mut waiting, mut waiting_worth) = (0, Money::ZERO);
    for town in &land.towns {
        if !served(town.town) {
            waiting += town.plots.len();
            waiting_worth += town.value;
            continue;
        }
        let vacant = town.plots.iter().filter(|lot| lot.can_sell && lot.vacant).count();
        let listed = town.plots.iter().filter(|lot| lot.listed.is_some()).count();
        parts.push(head(&town.name));
        parts.push(Part::Facts(vec![
            fact("Lots held", format!("{}, assessed at {}", town.plots.len(), town.value)),
            fact("Vacant and saleable", vacant.to_string()),
            fact("On sale", listed.to_string()),
            fact("Sold so far", town.sold.to_string()),
        ]));
        if vacant > listed {
            parts.push(Part::Buttons(vec![Button::new(format!("Put {}'s lots on sale", town.name), Act::ListLots(town.town))]));
        }
    }
    if waiting > 0 {
        parts.push(head("Where the line has not reached"));
        parts.push(Part::Facts(vec![fact("Lots held", format!("{waiting}, assessed at {waiting_worth}"))]));
        parts.push(aside("Station ground and trackside, kept for the railway."));
    }
    Card { name: "The company's land".into(), about: "Town lots it holds".into(), beside: Vec::new(), parts, foot: Vec::new() }
}

/// What a place has earned the railway and cost it.
fn account_of(sim: &Sim, site: SiteId) -> Vec<Part> {
    sim.site_account(site).map_or_else(Vec::new, |account| account_parts(&account))
}

fn account_parts(account: &AccountView) -> Vec<Part> {
    if account.earns.is_empty() && account.costs.is_empty() && account.built_for == Money::ZERO {
        return Vec::new();
    }
    let line = |label: &str, year: Money, total: Money| {
        Line::new(vec![cell(label), cell(year.to_string()), cell(total.to_string())])
    };
    let news = |sum: Money| match sum.cmp(&Money::ZERO) {
        Ordering::Less => Tone::Warn,
        Ordering::Equal => Tone::Plain,
        Ordering::Greater => Tone::Good,
    };
    let mut lines: Vec<Line> = account.earns.iter().map(|l| line(&l.label, l.last_year, l.total)).collect();
    lines.extend(account.costs.iter().map(|l| line(&l.label, Money::ZERO - l.last_year, Money::ZERO - l.total)));
    lines.push(
        Line::new(vec![
            cell("Net"),
            toned(account.net_last_year.to_string(), news(account.net_last_year)),
            toned(account.net_total.to_string(), news(account.net_total)),
        ])
        .look(Look::Total),
    );
    if account.built_for > Money::ZERO {
        lines.push(Line::new(vec![
            toned("Cost to build or buy", Tone::Quiet),
            cell(""),
            toned(account.built_for.to_string(), Tone::Quiet),
        ]));
    }
    let columns = vec![Column::rest("", STOP_LETTERS), Column::figure("12 months", SUM_LETTERS), Column::figure("Since start", SUM_LETTERS)];
    vec![head("Its account"), Part::Table { columns, sorted: None, lines }]
}

/// Where a place's water comes from. Nothing on bare land.
fn water_told(sim: &Sim, user: WaterUser) -> Vec<Part> {
    // It comes with a heading of its own, for a run of words; here the caption is that.
    let mut words: Vec<(String, Tone)> = water::told(sim, user, Words::default()).0.into_iter().skip(1).collect();
    let Some((first, _)) = words.first_mut() else {
        return Vec::new();
    };
    *first = first.trim_start().to_string();
    vec![head("Water"), Part::Small(Words(words))]
}

fn head(name: impl Into<String>) -> Part {
    Part::Head(name.into())
}

/// Prose that has something to say, and prose that only explains.
fn said(words: impl Into<String>) -> Part {
    Part::Small(Words::new(words))
}

fn aside(words: impl Into<String>) -> Part {
    Part::Small(Words::toned(words, Tone::Quiet))
}

fn fact(name: &str, value: impl Into<Words>) -> (String, Words) {
    (name.to_string(), value.into())
}

/// "Logs" and "120 of 400 m³".
fn held(a: &Amount) -> (String, Words) {
    let much = match a.capacity {
        Some(most) => format!("{:.0} of {:.0}{}", a.quantity, most, a.unit),
        None => format!("{:.0}{}", a.quantity, a.unit),
    };
    (a.name.clone(), much.into())
}

/// The company's cash, in amber when it is less than nothing.
fn owed_or_held(cash: Money) -> Words {
    Words::toned(cash.to_string(), if cash < Money::ZERO { Tone::Warn } else { Tone::Plain })
}

fn lines(each: impl Iterator<Item = String>) -> String {
    each.collect::<Vec<_>>().join("\n")
}

/// The simulation gives its reasons as they stand in a sentence; here each has a line.
pub fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// Rings what is selected, so it can be found on the ground.
fn mark(mut pencil: Pencil, selection: Res<Selection>, sim: Res<Sim>) {
    match selection.pick {
        Some(Pick::Train(train)) => {
            let Some(vehicles) = sim.line.railway.train_vehicles(train) else {
                return;
            };
            for (vehicle, at, _) in sim.line.vehicles(&sim.land) {
                if vehicles.contains(&vehicle) {
                    pencil.ring(at - DVec3::Y * 0.5, 6.0, palette::SELECTED);
                }
            }
        }
        Some(Pick::Site(site)) => {
            if let Some(site) = sim.site_view(site) {
                let radius = site.half_size.max_element().max(SITE_RADIUS) as f32 * 1.2;
                pencil.ring(ground(&sim, site.at) + DVec3::Y, radius, palette::SELECTED);
            }
        }
        Some(Pick::Project(_)) | None => {}
    }
}
