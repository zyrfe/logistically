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
    table::{self, Part, Stack},
    timetable,
    tool::{Mode, Route, Tool},
    ui::{Act, Buttons, Deed, Page, Pick, PointerOnUi, offer, panel, panel_node, plain},
};
use bevy::{
    math::{DVec2, DVec3},
    prelude::*,
    window::PrimaryWindow,
};
use logistically_core::{Money, SiteId, TrainId};
use logistically_rail::{TrainStatus, Whereabouts};
use logistically_sim::{AccountView, AidState, AidView, Amount, Answer, Bought, SiteRole, SiteView, Standing, TownId, WaterUser};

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

#[derive(Component)]
struct Title;

#[derive(Component)]
struct Body;

/// The panel's own row of buttons: other panels have rows too.
#[derive(Component)]
struct Row;

/// What the panel shows for one thing.
struct Card {
    title: String,
    body: Words,
    actions: Vec<(String, Act)>,
}

impl From<String> for Words {
    fn from(text: String) -> Words {
        Words::new(text)
    }
}

impl std::ops::AddAssign<&str> for Words {
    /// Goes on in the plain colour.
    fn add_assign(&mut self, more: &str) {
        match self.0.last_mut() {
            Some((text, Tone::Plain)) => *text += &plain(more),
            _ => self.0.push((plain(more), Tone::Plain)),
        }
    }
}

/// How wide the panel is.
const WIDTH: f32 = 400.0;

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
        children![(
            Title,
            Text::new(""),
            Node { flex_shrink: 0.0, ..default() },
            TextFont::from_font_size(palette::TITLE),
            TextColor(palette::PAPER),
        )],
    ))
    .id();
    // The words move under the name of the thing; what can be done with it stays in reach.
    let inside = scrolling(&mut commands, panel);
    commands.spawn((Body, Stack::default(), table::column(), ChildOf(inside)));
    commands.spawn((
        Row,
        Buttons::default(),
        Node { column_gap: px(6), row_gap: px(6), flex_wrap: FlexWrap::Wrap, flex_shrink: 0.0, ..default() },
        ChildOf(panel),
    ));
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

/// "120 of 400 m³ of logs".
fn amount(a: &Amount) -> String {
    match a.capacity {
        Some(most) => format!("{}: {:.0} of {:.0}{}", a.name, a.quantity, most, a.unit),
        None => format!("{}: {:.0}{}", a.name, a.quantity, a.unit),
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
    mut inspector: Single<&mut Node, With<Inspector>>,
    served: Res<Served>,
    mut title: Single<&mut Text, With<Title>>,
    mut body: Single<(Entity, &mut Stack), With<Body>>,
    mut row: Single<(Entity, &mut Buttons), With<Row>>,
    mut next: Local<f32>,
    mut usual: Local<Option<(u32, SiteId, String)>>,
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
    // The company's own panel is about no place, and a question should be the last word.
    if let Some(Pick::Site(id)) = selection.pick
        && selection.asking.is_none()
        && let Some(site) = sim.site_view(id).filter(|site| site.role != SiteRole::Depot)
    {
        // What the years are usually like takes a while to work out, and does not change.
        if usual.as_ref().is_none_or(|(world, of, _)| (*world, *of) != (sim.generation(), id)) {
            *usual = Some((sim.generation(), id, sim.outlook_at(site.at).words));
        }
        let outlook = usual.as_ref().map_or("", |(.., words)| words.as_str());
        // The panels' typeface has no degree sign.
        let now = sim.weather_at(site.at).words.replace(" \u{b0}C", " C");
        card.body += &format!("\n\nWeather: {now}\n{outlook}");
    }
    card.actions.push(("Close".into(), Act::Deselect));
    let heading = plain(&card.title);
    if ***title != heading {
        ***title = heading;
    }
    let (entity, stack) = &mut *body;
    table::fill(&mut commands, *entity, stack, vec![Part::Small(card.body)]);
    let (entity, buttons) = &mut *row;
    offer(&mut commands, *entity, buttons, card.actions);
}

fn train_card(sim: &Sim, served: &Served, tool: &Tool, selection: &Selection, times: &timetable::Form, train: TrainId) -> Option<Card> {
    let railway = &sim.line.railway;
    let vehicles = railway.train_vehicles(train)?;
    let view = sim.train_view(train)?;
    let state = match railway.train_status(train)? {
        TrainStatus::Idle => "Standing, with no orders",
        TrainStatus::Running => "Running",
        TrainStatus::Held => "Held, waiting for track ahead",
        TrainStatus::Waiting => "Standing, as ordered",
        TrainStatus::WaitingForRelease if view.working => "Being loaded or unloaded",
        TrainStatus::WaitingForRelease => "Standing at a terminal",
        TrainStatus::Stalled => "STALLED",
        TrainStatus::NoRoute => "Stopped: no way through to where it was sent",
    };
    let speed = railway.train_speed(train).unwrap_or(0.0) * 3.6;
    let tonnes = railway.train_tonnes(train).unwrap_or(0.0);
    let length: f64 = vehicles
        .iter()
        .filter_map(|v| Some(railway.kind(railway.vehicle(*v)?.kind)?.length))
        .sum();
    let mut body = format!("{state}\n{speed:.0} km/h   {tonnes:.0} t   {length:.0} m\n");
    if railway.train_status(train) == Some(TrainStatus::Stalled)
        && let Some(why) = why_stalled(sim, train)
    {
        body += &format!("{why}\n");
    }
    if let Some(rating) = &view.rating {
        body += &format!("{}\n", rating.words);
    }
    if view.stops.is_empty() {
        body += "\nNo route. Set one to put it to work.";
    } else {
        body += "\nRoute:";
        // A train with a timetable goes by the clock, and waits for no load.
        let by_the_clock = sim.service_view(train).is_some_and(|service| service.timetable.is_some());
        for (i, stop) in view.stops.iter().enumerate() {
            let mark = if view.next_stop == Some(i) { ">" } else { " " };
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
            body += &format!("\n {mark} {}: {loads}{waits}", stop.name);
        }
        body += &timetable::summary(sim, train);
    }
    body += "\n";
    // The same kind several times in a row, carrying nothing, reads as one line.
    let mut lines: Vec<(String, usize)> = Vec::new();
    for vehicle in &view.vehicles {
        let told = vehicle.load.iter().filter(|a| crate::format::worth_telling(a.quantity, a.unit));
        let loads: Vec<String> = told.map(|a| crate::format::load(a.quantity, a.unit, &a.name)).collect();
        let line = if loads.is_empty() { vehicle.name.clone() } else { format!("{} with {}", vehicle.name, loads.join(", ")) };
        match lines.last_mut() {
            Some((last, count)) if *last == line => *count += 1,
            _ => lines.push((line, 1)),
        }
    }
    for (line, count) in lines {
        body += &if count > 1 { format!("\n{count} x {line}") } else { format!("\n{line}") };
    }
    if let Some(account) = sim.train_account(train) {
        body += &account_words(&account);
        if let Some(run) = account.notes.first() {
            body += &format!("\n  {run}");
        }
    }
    let title = if Some(train) == sim.line.works_train { format!("{} (works train)", view.name) } else { view.name.clone() };

    let mut actions = Vec::new();
    if tool.mode == Mode::Route && tool.route.as_ref().is_some_and(|route| route.train == train) {
        let calls = tool.route.as_ref().map(|route| route.calls.clone()).unwrap_or_default();
        let names: Vec<String> = calls.iter().filter_map(|id| sim.terminal_view(*id)).map(|t| t.name).collect();
        body += &format!(
            "\n\nCHOOSING ITS ROUTE: {}\nClick each terminal it should call at, in order.",
            if names.is_empty() { "no stops yet".to_string() } else { names.join(" - ") }
        );
        actions.push(("Set this route".into(), Act::RouteDone));
        actions.push(("Take one back".into(), Act::RouteUndo));
        actions.push(("Cancel".into(), Act::Take(Mode::Route)));
        return Some(Card { title, body: body.into(), actions });
    }
    if let Some((body, actions)) = timetable::page(sim, served, times, train) {
        return Some(Card { title: format!("{title}: timetable"), body: body.into(), actions });
    }
    actions.push(if selection.follow {
        ("Stop following".into(), Act::Follow(false))
    } else {
        ("Follow".into(), Act::Follow(true))
    });
    actions.push((if view.stops.is_empty() { "Set route" } else { "Change route" }.into(), Act::Route(train)));
    if !view.stops.is_empty() {
        actions.push(("End service".into(), Act::EndService(train)));
        actions.extend(timetable::buttons(train));
    }
    for (id, cut) in railway.cuts() {
        let n = cut.vehicles.len();
        actions.push((format!("Collect {n} wagon{}", if n == 1 { "" } else { "s" }), Act::Collect(train, id)));
    }
    Some(Card { title, body: body.into(), actions })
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
        SiteRole::Depot => company_card(sim, form, selection.page),
    };
    card.actions.push(("Go there".into(), Act::Visit));
    Some(card)
}

fn works_card(sim: &Sim, served: &Served, selection: &Selection, site: &SiteView) -> Card {
    let mut body = Words::new(format!("{}: {}", site.what, site.state.to_lowercase()));
    if site.owned_by_player {
        body += "   (the company's own)";
    }
    for why in &site.why {
        body += &format!("\n  {why}");
    }
    body += &match site.served_by.and_then(|t| sim.terminal_view(t)) {
        Some(terminal) => format!("\nIts goods go through {} terminal.", terminal.name),
        None => format!(
            "\nNo terminal within {:.1} km: build one (B) on track near it.",
            sim.rules.serve_reach / 1000.0
        ),
    };
    body = how_it_runs(sim, served, site, body);
    body = water::told(sim, WaterUser::Works(site.id), body);
    if !site.holds.is_empty() {
        body += "\n\nIn its own store:";
        for held in &site.holds {
            body += &format!("\n  {}", amount(held));
        }
    }
    let mut actions = Vec::new();
    if !site.needs.is_empty() {
        body += "\n\nWants moved, a month:";
    }
    for need in &site.needs {
        let way = if need.inbound { "in from" } else { "out to" };
        let what = Amount { commodity: need.commodity, name: need.name.clone(), unit: need.unit, quantity: need.per_month, capacity: None };
        body += &format!("\n  {} {way} {}", what.words(), need.other_end_name);
        match (need.contract, need.offer) {
            (Some(rate), _) => body += &format!("\n    under contract at {}{}", rate_of(rate), need.per),
            (None, Some(rate)) => {
                body += &format!("\n    offers {}{}", rate_of(rate), need.per);
                let what = need.name.to_lowercase();
                actions.push((
                    format!("Agree its rate for {what}"),
                    Act::OfferRate { site: site.id, need: need.index, raise: 0 },
                ));
                actions.push((
                    format!("Ask {ASK_MORE}% more for {what}"),
                    Act::OfferRate { site: site.id, need: need.index, raise: ASK_MORE },
                ));
            }
            (None, None) => body += "\n    offers nothing for it yet",
        }
    }
    let proposals: Vec<_> = sim.proposals().into_iter().filter(|p| p.business == Some(site.id)).collect();
    let several = proposals.len() > 1;
    for (n, proposal) in (1..).zip(&proposals) {
        // With several on offer, each is numbered so that its button can be told from the rest.
        let number = if several { format!(" ({n})") } else { String::new() };
        body += &format!("\n\nIT PROPOSES{number}: {}", proposal.terms);
        for reason in &proposal.reasons {
            body += &format!("\n  ({reason})");
        }
        actions.push((format!("Accept its terms{number}"), Act::Accept(proposal.id)));
    }
    if let Some(account) = sim.site_account(site.id) {
        body += &account_words(&account);
    }
    match selection.asking {
        Some(deed @ Deed::BuyBusiness(asked)) if asked == site.id => {
            body += "\n\nBuy the whole business, at the price its owners name? The company then finds its wages and keeps what it earns.";
            return Card {
                title: site.name.clone(),
                body,
                actions: vec![("Yes, buy it".into(), Act::Do(deed)), ("No".into(), Act::Unask)],
            };
        }
        Some(deed @ Deed::CompanyTown(asked, houses)) if asked == site.id => {
            let wanted = sim.houses_wanted(asked);
            body += &format!(
                "\n\nBuild {houses} company houses and a store beside the works for {}, so that hands can live where the work is? {}",
                sim.company_town_cost(houses),
                match wanted {
                    0 => "There are houses for all its hands already.".to_string(),
                    1 => "1 more would house all its hands.".to_string(),
                    n => format!("{n} more would house all its hands."),
                }
            );
            let other = |houses| Act::Ask(Deed::CompanyTown(asked, houses));
            let mut actions = vec![
                ("Yes, build them".into(), Act::Do(deed)),
                (format!("{MORE_HOUSES} more"), other(houses + MORE_HOUSES)),
            ];
            if houses > MORE_HOUSES {
                actions.push((format!("{MORE_HOUSES} fewer"), other(houses - MORE_HOUSES)));
            }
            actions.push(("No".into(), Act::Unask));
            return Card { title: site.name.clone(), body, actions };
        }
        _ => {}
    }
    if !site.owned_by_player && site.state != "Failed" {
        actions.push(("Buy the business".into(), Act::Ask(Deed::BuyBusiness(site.id))));
    }
    let houses = match sim.houses_wanted(site.id) {
        0 => COMPANY_HOUSES,
        n => n,
    };
    actions.push(("Build company housing".into(), Act::Ask(Deed::CompanyTown(site.id, houses))));
    Card { title: site.name.clone(), body, actions }
}

/// How a works ran and what held it back, what its owners look for before they put in more
/// plant, and how the railway serves it; for a business not yet built, what service its
/// owners want to see first.
fn how_it_runs(sim: &Sim, served: &Served, site: &SiteView, mut body: Words) -> Words {
    let record = sim.works_record(site.id);
    // The last is the month now running, which says little until it is over.
    let whole = record.len().checked_sub(2).and_then(|i| record.get(i));
    if let Some(month) = whole.or(record.last()) {
        let (what, tone) = held_by(month.limit);
        let so_far = if whole.is_some() { "" } else { " so far" };
        body = body
            .then("\n\nHeld back by: ", Tone::Heading)
            .then(what, tone)
            .then(format!("\n{}{so_far}: {}", month.month, month.words), Tone::Plain);
    }
    match sim.plant_view(site.id) {
        Some(plant) if plant.enlarging.is_none() && !plant.checks.is_empty() => {
            body = body.then(format!("\n\nBefore it puts in more plant, for {}:", plant.cost), Tone::Heading);
            for check in &plant.checks {
                let (tick, tone) = if check.met { ("[x]", Tone::Good) } else { ("[ ]", Tone::Quiet) };
                body = body.then(format!("\n{tick} "), tone).then(check.words.clone(), Tone::Plain);
            }
        }
        Some(plant) => body += &format!("\n\n{}", plant.words),
        None => {
            let needs = sim.service_needs(site.id);
            if !needs.is_empty() {
                body = body.then("\n\nWhat its owners want before they build:", Tone::Heading);
                for need in &needs {
                    body += &format!("\n  {}.", need.words.trim_end_matches('.'));
                }
            }
        }
    }
    service_told(sim, served, site.id, body)
}

/// How often trains call for a place, and what they find room for.
fn service_told(sim: &Sim, served: &Served, site: SiteId, mut body: Words) -> Words {
    if let Some(service) = served.place(sim, site) {
        body = body.then("\n\nIts trains", Tone::Heading);
        body += &format!("\n{}", service.words);
        for goods in &service.goods {
            body += &format!("\n  {}: {}", goods.name, goods.words);
        }
    }
    body
}

fn town_card(sim: &Sim, served: &Served, site: &SiteView, id: TownId) -> Option<Card> {
    let town = sim.towns().into_iter().find(|t| t.id == id)?;
    let mut body: Words = format!(
        "{}: {} people in {:.0} households\n{:.0}% of its hands are without work",
        town.kind,
        crate::format::count(town.population),
        town.households,
        town.unemployment * 100.0
    )
    .into();
    if town.wanted >= 1.0 {
        body += &format!("\n{:.0} people would come if there were room and work", town.wanted);
    }
    body += &match town.station.and_then(|t| sim.terminal_view(t)) {
        Some(terminal) => format!("\nOn the line: {} terminal.", terminal.name),
        None => format!(
            "\nNot on the line. A terminal (B) within {:.1} km of it would be its station.",
            sim.rules.serve_reach / 1000.0
        ),
    };
    body = water::told(sim, WaterUser::Town(id), body);
    let built = town.plots.iter().filter(|p| p.building.is_some()).count();
    let worth = town.plots.iter().fold(Money::ZERO, |sum, p| sum + p.value);
    body += &format!("\n\nLand: {} plots laid out, {built} built on, assessed at {worth} in all.", town.plots.len());
    let ours: Vec<_> = town.plots.iter().filter(|p| p.owned_by_player).collect();
    if !ours.is_empty() {
        let value = ours.iter().fold(Money::ZERO, |sum, p| sum + p.value);
        body += &format!("\nThe company owns {} of them, assessed at {value}.", ours.len());
    }
    body += "\nL shows the plots on the ground.";
    let mut actions = Vec::new();
    if ours.iter().any(|p| p.building.is_none()) && town.station.is_some() {
        actions.push(("Put its lots on sale".into(), Act::ListLots(id)));
    }
    if let Some(offer) = sim.aid_offers().into_iter().find(|offer| offer.town == id) {
        body += &format!("\n\nAID: {}", aid_words(&offer));
        if offer.state == AidState::Open {
            actions.push(("Accept its aid".into(), Act::AcceptAid(id)));
        }
    }
    body = service_told(sim, served, site.id, body);
    let journeys: Vec<_> = served.pairs(sim).into_iter().filter(|p| p.from == id).collect();
    if !journeys.is_empty() {
        body = body.then("\n\nJourneys from here", Tone::Heading);
        for pair in journeys.iter().take(MOST_TOLD) {
            body += &format!("\n  {}", pair.words);
        }
    }
    let market = sim.market_view(id);
    if !market.is_empty() {
        body = body.then("\n\nIts dealers", Tone::Heading);
        for goods in &market {
            let short = goods.unsold >= 1.0 || goods.price < goods.full_price;
            body = body.then(format!("\n  {}", goods.words), if short { Tone::Warn } else { Tone::Plain });
        }
    }
    if !site.holds.is_empty() {
        body += "\n\nAt its market:";
        for held in &site.holds {
            body += &format!("\n  {}", amount(held));
        }
    }
    if let Some(account) = sim.site_account(site.id) {
        body += &account_words(&account);
    }
    Some(Card { title: town.name, body, actions })
}

fn terminal_card(sim: &Sim, id: logistically_sim::TerminalId) -> Option<Card> {
    let terminal = sim.terminal_view(id)?;
    let mut body = Words::new(format!("Terminal: {:.0} m of track", terminal.length));
    if terminal.stores.is_empty() {
        body += "\nNo stores yet: they are built for what the first train to call here handles.";
    } else {
        body += "\n\nStores:";
        for store in &terminal.stores {
            body += &format!("\n  {}, {}", store.kind, amount(&store.held));
        }
    }
    if !terminal.equipment.is_empty() {
        body += &format!("\n\nEquipment: {}", terminal.equipment.join(", "));
    }
    body = water::told(sim, WaterUser::Tank(id), body);
    let serves: Vec<String> = terminal.serves.iter().filter_map(|s| sim.site_view(*s)).map(|s| s.name).collect();
    body += &if serves.is_empty() {
        "\n\nNothing within reach of it.".to_string()
    } else {
        format!("\n\nServes: {}", serves.join(", "))
    };
    if !terminal.trains_here.is_empty() {
        let names: Vec<String> = terminal.trains_here.iter().map(|t| format!("Train {}", t.0 + 1)).collect();
        body += &format!("\nStanding here: {}", names.join(", "));
    }
    Some(Card { title: format!("{} terminal", terminal.name), body, actions: Vec::new() })
}

fn company_card(sim: &Sim, form: &OrderForm, page: Page) -> Card {
    let mut card = match page {
        Page::Main | Page::Construction => return company_main(sim, form),
        Page::Credit => credit_card(sim),
        Page::Aid => aid_card(sim),
        Page::Land => land_card(sim),
    };
    card.actions.push(("Back".into(), Act::Page(Page::Main)));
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

fn company_main(sim: &Sim, form: &OrderForm) -> Card {
    let ledger = sim.ledger();
    let credit = sim.credit();
    let mut body = format!("Cash {}", ledger.cash);
    if let Some(words) = standing_words(&credit.standing) {
        body += &format!("\n{words}.");
    }
    if let Some(profit) = ledger.last_month_profit {
        body += &if profit < Money::ZERO {
            format!("\nLast month: a loss of {}", Money::ZERO - profit)
        } else {
            format!("\nLast month: a profit of {profit}")
        };
    }
    body += &format!("\nOwes {}. The bank would lend {} more.", credit.debt, credit.can_borrow);
    let aid = sim.aid_offers();
    let open = aid.iter().filter(|offer| offer.state == AidState::Open).count();
    let promised = aid.iter().filter(|offer| offer.state == AidState::Promised).count();
    if open + promised > 0 {
        body += &format!("\nAid from towns: {open} on offer, {promised} accepted and still to be earned.");
    }
    let signed = sim.deals().iter().filter(|deal| deal.active).count();
    if signed > 0 {
        body += &format!("\nContracts in force: {signed}.");
    }
    let mut actions = vec![
        ("The books".into(), Act::Open(Filling::Report(Report::Money))),
        ("Its contracts".into(), Act::Open(Filling::Report(Report::Contracts))),
        ("Borrowing".into(), Act::Page(Page::Credit)),
        ("Aid on offer".into(), Act::Page(Page::Aid)),
        ("Land".into(), Act::Page(Page::Land)),
        ("Construction".into(), Act::Page(Page::Construction)),
    ];
    // Offers of aid have a page of their own.
    let public = sim.proposals().into_iter().filter(|p| p.business.is_none());
    for proposal in public.filter(|p| !aid.iter().any(|offer| offer.proposal == p.id)) {
        body += &format!("\n\n{} PROPOSES: {}", proposal.from.to_uppercase(), proposal.terms);
        actions.push((format!("Accept the {}'s terms", proposal.from), Act::Accept(proposal.id)));
    }
    let year = sim.calendar().date(sim.now()).year;
    body += "\n\nRolling stock, delivered to the exchange siding:";
    for (i, kind) in sim.rules.stock.iter().enumerate().filter(|(_, kind)| kind.year <= year) {
        body += &format!("\n  {}  {}", kind.name, Money::dollars(kind.price));
        actions.push((format!("+ {}", kind.name), Act::Want(i)));
    }
    if !form.0.is_empty() {
        let mut counts: Vec<(usize, usize)> = Vec::new();
        for &i in &form.0 {
            match counts.iter_mut().find(|(kind, _)| *kind == i) {
                Some((_, n)) => *n += 1,
                None => counts.push((i, 1)),
            }
        }
        let wanted: Vec<String> = counts
            .iter()
            .filter_map(|(i, n)| Some(format!("{n} x {}", sim.rules.stock.get(*i)?.name)))
            .collect();
        let total: f64 = form.0.iter().filter_map(|i| sim.rules.stock.get(*i)).map(|kind| kind.price).sum();
        body += &format!("\n\nORDER FORM: {}   {}", wanted.join(", "), Money::dollars(total));
        actions.push(("Place the order".into(), Act::PlaceOrder));
        actions.push(("Clear the form".into(), Act::ClearOrder));
    }
    actions.push(("Offer to carry the mail".into(), Act::MailContract));
    Card { title: "The company".into(), body: body.into(), actions }
}

/// Sums the borrowing page offers to borrow, in dollars.
const BORROW: [u32; 3] = [5_000, 25_000, 100_000];

fn credit_card(sim: &Sim) -> Card {
    let credit = sim.credit();
    let mut body = format!("Cash {}", credit.cash);
    if let Some(words) = standing_words(&credit.standing) {
        body += &format!("\n{words}.");
    }
    body += &format!(
        "\n\nThe line and its equipment cost {}. The bank lends up to {:.0}% of that",
        credit.property,
        sim.rules.loan_to_value * 100.0
    );
    body += &match credit.earned_before_interest {
        Some(earned) => format!(
            ", and no more than {:.0} times what the line earned before interest in the last year ({earned}).",
            sim.rules.loan_earnings_multiple
        ),
        None => ". Once the line has had time to open it will look at what it earns as well.".to_string(),
    };
    body += &format!(
        "\nIt would lend {} more, at {:.0}% a year, repaid monthly over {} years.",
        credit.can_borrow,
        credit.loan_rate * 100.0,
        credit.loan_months / 12
    );
    body += &format!("\n\nOwed in all: {}\nDue next month: {}", credit.debt, credit.due_next_month);
    let mut actions = Vec::new();
    if !credit.loans.is_empty() {
        body += "\n\nLoans:";
    }
    for (i, loan) in credit.loans.iter().enumerate() {
        body += &format!(
            "\n  {}. {}: {} owed at {:.0}%, {} a month, {} months to run",
            i + 1,
            loan.lender,
            loan.balance,
            loan.annual_rate * 100.0,
            loan.instalment,
            loan.months_left
        );
        actions.push((format!("Pay off loan {}", i + 1), Act::Repay(loan.id)));
    }
    if !credit.bonds.is_empty() {
        body += "\n\nBonds, repaid in full at the end of their term:";
    }
    for bond in &credit.bonds {
        body += &format!(
            "\n  {}: {} at {:.0}%, {} months to run",
            bond.holder,
            bond.face,
            bond.annual_coupon * 100.0,
            bond.months_left
        );
    }
    let most = credit.can_borrow.as_dollars();
    let mut borrow: Vec<(String, Act)> = BORROW
        .iter()
        .filter(|sum| f64::from(**sum) <= most)
        .map(|sum| (format!("Borrow {}", Money::dollars(f64::from(*sum))), Act::Borrow(Some(*sum))))
        .collect();
    if most >= sim.rules.smallest_loan {
        borrow.push(("Borrow all it will lend".into(), Act::Borrow(None)));
    }
    borrow.append(&mut actions);
    Card { title: "Borrowing".into(), body: body.into(), actions: borrow }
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
fn aid_state(offer: &AidView) -> String {
    match offer.state {
        AidState::Open => format!("on offer, if there before {}", offer.deadline),
        AidState::Promised => format!("ACCEPTED, due if there before {}", offer.deadline),
        AidState::Kept => "paid: the line arrived in time".to_string(),
        AidState::Withheld => "lost: the line was late".to_string(),
        AidState::Expired => "lapsed, never taken up".to_string(),
        AidState::Withdrawn => "withdrawn: the line arrived first".to_string(),
    }
}

/// A town's offer of aid in full, for the town's own panel.
fn aid_words(offer: &AidView) -> String {
    let mut out = format!("{}; {}.", aid_terms(offer), aid_state(offer));
    if offer.bonds > Money::ZERO {
        out += &format!(
            "\n  The bonds are money lent: {:.0}% a year, repaid after {} years.",
            offer.bond_coupon * 100.0,
            offer.bond_years
        );
    }
    if offer.lots > 0 {
        out += &format!("\n  The lots are assessed at about {} today.", offer.lots_value);
    }
    out
}

fn aid_card(sim: &Sim) -> Card {
    let mut offers = sim.aid_offers();
    offers.sort_by(|a, b| a.distance_km.total_cmp(&b.distance_km));
    let mut body = format!(
        "Towns that want the railway will pay for it, when a terminal opens within {:.1} km of them before a date. A late line gets nothing, and a town reached before its offer is accepted keeps its money.",
        sim.rules.serve_reach / 1000.0
    );
    if let Some(offer) = offers.iter().find(|offer| offer.bonds > Money::ZERO) {
        body += &format!(
            " Money for bonds is lent: {:.0}% a year, repaid after {} years.",
            offer.bond_coupon * 100.0,
            offer.bond_years
        );
    }
    let mut actions = Vec::new();
    for offer in &offers {
        body += &format!(
            "\n\n{}, {:.0} km: {}\n  {}",
            offer.town_name.to_uppercase(),
            offer.distance_km,
            aid_terms(offer),
            aid_state(offer)
        );
        if offer.state == AidState::Open {
            actions.push((format!("Accept {}'s", offer.town_name), Act::AcceptAid(offer.town)));
        }
    }
    if offers.is_empty() {
        body += "\n\nNo town has made an offer.";
    }
    Card { title: "Aid on offer".into(), body: body.into(), actions }
}

fn land_card(sim: &Sim) -> Card {
    let land = sim.company_land();
    let towns = sim.towns();
    let served = |town: TownId| towns.iter().any(|t| t.id == town && t.station.is_some());
    let mut body = format!(
        "The company has sold {} of land and bought {}. Lots sell only where the line has a terminal: put on sale, they are bought by settlers as the town grows. L shows them on the ground.",
        land.sold, land.bought
    );
    let mut actions = Vec::new();
    let (mut waiting, mut waiting_worth) = (0, Money::ZERO);
    for town in &land.towns {
        if !served(town.town) {
            waiting += town.plots.len();
            waiting_worth += town.value;
            continue;
        }
        let vacant = town.plots.iter().filter(|lot| lot.can_sell && lot.vacant).count();
        let listed = town.plots.iter().filter(|lot| lot.listed.is_some()).count();
        body += &format!(
            "\n\n{}: {} lots, assessed at {}\n  {vacant} vacant and saleable, {listed} on sale, {} sold so far",
            town.name.to_uppercase(),
            town.plots.len(),
            town.value,
            town.sold
        );
        if vacant > listed {
            actions.push((format!("Put {}'s lots on sale", town.name), Act::ListLots(town.town)));
        }
    }
    if waiting > 0 {
        body += &format!(
            "\n\nIn towns the line has not reached, {waiting} lots of station ground and trackside are kept for the railway, assessed at {waiting_worth}."
        );
    }
    Card { title: "The company's land".into(), body: body.into(), actions }
}

/// What something has earned the railway and cost it, in a few lines.
fn account_words(account: &AccountView) -> String {
    if account.earns.is_empty() && account.costs.is_empty() && account.built_for == Money::ZERO {
        return String::new();
    }
    let mut out = "\n\nIts account, the last twelve months (and since the start):".to_string();
    for line in &account.earns {
        out += &format!("\n  {}: {} ({})", line.label, line.last_year, line.total);
    }
    for line in &account.costs {
        out += &format!("\n  {}: -{} (-{})", line.label, line.last_year, line.total);
    }
    out += &format!("\n  Net: {} ({})", account.net_last_year, account.net_total);
    if account.built_for > Money::ZERO {
        out += &format!("\n  Cost to build or buy: {}", account.built_for);
    }
    out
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
