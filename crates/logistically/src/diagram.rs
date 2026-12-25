//! The line diagram: the stations of a train's run down the side by their distance along
//! the track, the hours across, and every train on that run a sloping line. What ran is
//! solid, what is booked is dashed, and a turn that did not run is dashed in red with
//! crosses on it.
//!
//! The lines are painted into a picture the size of the plot, which is painted again only
//! when what it shows has changed, and looked at no more than once a second. The names,
//! the hours and the line for now are ordinary pieces of interface laid over it.
//!
//! Everything painted is placed by a time and a distance through [`Axes`]. Stretches of
//! line for a while are [`Block`]s, rectangles under the lines: the hours outside the
//! usual working day, the track booked for each train, and where two trains have booked
//! the same track at once, which is also told in words underneath.
use crate::{
    palette,
    shell::{Filling, Open, Shell},
    sim::Sim,
    ui::{Act, Buttons, Pick, offer, panel_node, plain},
};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use logistically_core::{Calendar, GameTime, Span, TrainId};
use logistically_sim::{PathKind, SectionKind, TrainGraphView};

// ---- Sizes, times and colours ----------------------------------------------------------

/// Real seconds between looks at the simulation while the diagram is open.
const EVERY: f32 = 1.0;
/// Days shown at once, by the day and by the week.
const DAY: i64 = 1;
const WEEK: i64 = 7;
/// Hours between the lines up the diagram, and between those with their hour written.
const DAY_LINES: i64 = 1;
const DAY_NAMED: i64 = 2;
const WEEK_LINES: i64 = 6;

/// Room round the plot for the stations' names, the hours and the word for now.
const NAMES: f32 = 150.0;
const HOURS: f32 = 22.0;
const ABOVE: f32 = 18.0;
/// Room inside the plot above the first station and below the last.
const INSET: f32 = 14.0;
/// The least distance between two stations' names, one above the other.
const NAME_GAP: f32 = 32.0;
const SMALL: f32 = 12.0;

/// Widths of the lines, and the lengths of a dash and the gap after it.
const RAN: f32 = 2.0;
const RAN_CHOSEN: f32 = 3.0;
const BOOKED: f32 = 1.6;
const DASH: (f32, f32) = (7.0, 5.0);
/// Half the width of a cross on a turn that did not run.
const CROSS: f32 = 5.0;

const GROUND: [f32; 3] = [0.098, 0.098, 0.098];
const NIGHT: [f32; 3] = [0.065, 0.068, 0.085];
const GRID: [f32; 3] = [0.17, 0.17, 0.17];
const MIDNIGHT: [f32; 3] = [0.34, 0.34, 0.34];
const STATION: [f32; 3] = [0.44, 0.43, 0.41];
/// The train the diagram was opened for, and the others on its run in order of number;
/// any past those share the last colour. Checked to be told apart by the colour-blind.
const CHOSEN: [f32; 3] = [0.200, 0.549, 0.929];
const OTHERS: [[f32; 3]; 3] = [[0.906, 0.400, 0.141], [0.0, 0.659, 0.533], [0.61, 0.61, 0.61]];
const MISSED: [f32; 3] = [0.863, 0.235, 0.239];
/// How much of a train's colour is left in the lines it is only booked to follow.
const BOOKED_SHARE: f32 = 0.8;
/// Track two trains have booked at once. No train is this colour.
/// Track shut, and track that trains are held to a walk over.
const SHUT: [f32; 3] = [0.78, 0.16, 0.20];
const SLOWED: [f32; 3] = [0.80, 0.50, 0.12];
const SHUT_SHADE: f32 = 0.62;
const SHUT_LEAST: Vec2 = Vec2::new(4.0, 8.0);
const CONFLICT: [f32; 3] = [0.98, 0.83, 0.18];
/// How strongly booked track is shaded in its train's colour: single track; a road of a
/// loop, fainter as the other roads lie on the same place in the picture; and a platform,
/// a thin band along the station's line.
const LINE_SHADE: f32 = 0.24;
const ROAD_SHADE: f32 = 0.11;
const PLATFORM_SHADE: f32 = 0.5;
const CONFLICT_SHADE: f32 = 0.85;
/// Points a platform's band is high, and the least a conflict is wide and high: most
/// last a few minutes, which would be too thin to see.
const PLATFORM_BAND: f32 = 5.0;
const CONFLICT_LEAST: Vec2 = Vec2::new(4.0, 9.0);
/// Conflicts told of in words under the diagram, before the rest are only counted.
const CONFLICTS_TOLD: usize = 2;
/// The panel behind it: solid, so that names out in the world do not show through.
const BACK: Color = Color::srgb(0.07, 0.08, 0.09);
const NOW: Color = palette::PAPER;
const FAINT: Color = Color::srgb(0.70, 0.69, 0.66);

// ---- What is shown ---------------------------------------------------------------------

/// Something asked of the diagram.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    /// Show the run of this train.
    Open(TrainId),
    Hide,
    /// Show a week at once, or a day.
    Week(bool),
    /// Move this many days on, or back.
    Step(i64),
    /// Go back to showing the present, and move on with it.
    Present,
}

#[derive(Resource, Default)]
struct Shown {
    /// The train whose run is shown, while the diagram is open.
    train: Option<TrainId>,
    week: bool,
    /// Midnight at the start of what is shown, once the player has stepped away from
    /// the present. Otherwise it moves on with the clock.
    from: Option<GameTime>,
}

impl Shown {
    fn days(&self) -> i64 {
        if self.week { WEEK } else { DAY }
    }

    /// The day now, or the week from Monday now is in.
    fn present(&self, calendar: &Calendar, now: GameTime) -> GameTime {
        let today = calendar.midnight(now);
        let since_monday = (calendar.weekday(today).index() as i64 + 6) % 7;
        if self.week { today + Span::days(-since_monday) } else { today }
    }

    fn window(&self, calendar: &Calendar, now: GameTime) -> (GameTime, GameTime) {
        let from = self.from.unwrap_or_else(|| self.present(calendar, now));
        (from, from + Span::days(self.days()))
    }
}

#[derive(Component)]
struct Panel;

#[derive(Component)]
struct Title;

#[derive(Component)]
struct Controls;

/// The picture the lines are painted into.
#[derive(Component)]
struct Picture;

/// Holds the names, the hours and the key, which are made afresh with each picture.
#[derive(Component)]
struct Labels;

#[derive(Component)]
struct Key;

/// Says who is in conflict with whom, where and when.
#[derive(Component)]
struct Conflicts;

#[derive(Component)]
struct NowLine;

#[derive(Component)]
struct NowWords;

/// Said in place of the plot when there is none to show.
#[derive(Component)]
struct Excuse;

pub struct DiagramPlugin;

impl Plugin for DiagramPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shown>()
            .add_systems(Startup, spawn)
            .add_systems(crate::sim::Replaced, |mut shown: ResMut<Shown>| *shown = Shown::default())
            .add_systems(Update, (asked, draw, now_line).chain().after(crate::sim::tick));
    }
}

fn small(text: String, colour: Color) -> impl Bundle {
    (Text::new(text), TextFont::from_font_size(SMALL), TextColor(colour), TextLayout::no_wrap())
}

fn spawn(mut commands: Commands, shell: Res<Shell>) {
    let whole = || Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    commands.spawn((
        Name::new("Line diagram"),
        Panel,
        ChildOf(shell.left),
        panel_node(Node {
            width: percent(100),
            flex_grow: 1.0,
            flex_basis: px(0),
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            display: Display::None,
            ..default()
        }),
        BackgroundColor(BACK),
        children![
            (
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: px(12),
                    ..default()
                },
                children![
                    (Title, Text::new(""), TextFont::from_font_size(16.0), TextColor(palette::PAPER)),
                    (Controls, Buttons::default(), Node { column_gap: px(8), flex_shrink: 0.0, ..default() }),
                ],
            ),
            (
                Node { flex_grow: 1.0, ..default() },
                children![(
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(NAMES),
                        right: px(24),
                        top: px(ABOVE),
                        bottom: px(HOURS),
                        ..default()
                    },
                    children![
                        (Picture, ImageNode::default(), whole()),
                        (Labels, whole()),
                        (
                            NowLine,
                            Node { position_type: PositionType::Absolute, width: px(1), height: percent(100), ..default() },
                            BackgroundColor(NOW),
                            children![(
                                Node {
                                    position_type: PositionType::Absolute,
                                    top: px(-ABOVE),
                                    width: px(0),
                                    left: px(0),
                                    justify_content: JustifyContent::Center,
                                    ..default()
                                },
                                children![(NowWords, small(String::new(), NOW))],
                            )],
                        ),
                        (Excuse, Text::new(""), TextFont::from_font_size(14.0), TextColor(palette::PAPER)),
                    ],
                )],
            ),
            (
                Key,
                Node {
                    column_gap: px(18),
                    row_gap: px(2),
                    flex_wrap: FlexWrap::Wrap,
                    align_items: AlignItems::Center,
                    margin: UiRect::left(px(NAMES)),
                    ..default()
                },
            ),
            (Conflicts, Node { flex_direction: FlexDirection::Column, margin: UiRect::left(px(NAMES)), ..default() }),
        ],
    ));
}

/// Opens, closes and moves the diagram. V opens it for the train selected, or for the
/// first with a route.
fn asked(
    keys: Res<ButtonInput<KeyCode>>,
    mut acts: MessageReader<Act>,
    sim: Res<Sim>,
    selection: Res<crate::inspect::Selection>,
    time: Res<Time>,
    mut tool: ResMut<crate::tool::Tool>,
    mut shown: ResMut<Shown>,
    mut open: ResMut<Open>,
) {
    let (mut asks, mut toggled) = (Vec::new(), keys.just_pressed(KeyCode::KeyV));
    for act in acts.read() {
        match act {
            Act::Diagram(ask) => asks.push(*ask),
            Act::Open(Filling::Diagram) => toggled = true,
            _ => {}
        }
    }
    if toggled {
        let selected = match selection.pick {
            Some(Pick::Train(train)) => sim.service_view(train).map(|_| train),
            _ => None,
        };
        let any = || sim.services().first().map(|service| service.train);
        match (open.0, selected.or_else(any)) {
            (Some(Filling::Diagram), _) => asks.push(Ask::Hide),
            (_, Some(train)) => asks.push(Ask::Open(train)),
            (_, None) => {
                tool.say("No train has a route yet, so there is no line diagram to show.", time.elapsed_secs());
            }
        }
    }
    let (calendar, now) = (sim.calendar(), sim.now());
    for ask in asks {
        match ask {
            Ask::Open(train) => {
                *shown = Shown { train: Some(train), week: shown.week, from: None };
                open.0 = Some(Filling::Diagram);
            }
            Ask::Hide => open.0 = open.0.filter(|filling| *filling != Filling::Diagram),
            Ask::Week(week) => *shown = Shown { train: shown.train, week, from: None },
            Ask::Step(days) => {
                let to = shown.window(&calendar, now).0 + Span::days(days);
                shown.from = (to != shown.present(&calendar, now)).then_some(to);
            }
            Ask::Present => shown.from = None,
        }
    }
}

/// What the picture on the screen was painted from.
#[derive(Default)]
struct Painted {
    size: Vec2,
    view: Option<TrainGraphView>,
    train: Option<TrainId>,
    next: f32,
}

fn draw(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    shown: Res<Shown>,
    open: Res<Open>,
    mut images: ResMut<Assets<Image>>,
    mut panel: Single<&mut Node, With<Panel>>,
    mut title: Single<&mut Text, (With<Title>, Without<Excuse>)>,
    mut excuse: Single<&mut Text, (With<Excuse>, Without<Title>)>,
    mut controls: Single<(Entity, &mut Buttons), With<Controls>>,
    mut picture: Single<(&mut ImageNode, &ComputedNode), With<Picture>>,
    labels: Single<Entity, With<Labels>>,
    key: Single<Entity, With<Key>>,
    conflicts: Single<Entity, With<Conflicts>>,
    mut painted: Local<Painted>,
) {
    let train = shown.train.filter(|_| open.0 == Some(Filling::Diagram));
    let display = if train.is_some() { Display::Flex } else { Display::None };
    if panel.display != display {
        panel.display = display;
    }
    let Some(train) = train else {
        return;
    };
    let (image, node) = &mut *picture;
    let (calendar, now) = (sim.calendar(), sim.now());
    let real = time.elapsed_secs();
    // The panel has no size until it has been laid out once.
    if node.size.x < 2.0 || node.size.y < 2.0 {
        return;
    }
    if !(shown.is_changed() || node.size != painted.size || real >= painted.next) {
        return;
    }
    painted.next = real + EVERY;

    let (row, buttons) = &mut *controls;
    let ask = |label: &str, ask: Ask| (label.to_string(), Act::Diagram(ask));
    let mut wanted = vec![ask("A day back", Ask::Step(-1)), ask("A day on", Ask::Step(1))];
    if shown.from.is_some() {
        wanted.push(ask("Now", Ask::Present));
    }
    wanted.push(if shown.week { ask("Show a day", Ask::Week(false)) } else { ask("Show a week", Ask::Week(true)) });
    wanted.push(ask("Hide diagram", Ask::Hide));
    offer(&mut commands, *row, buttons, wanted);

    let (from, to) = shown.window(&calendar, now);
    let date = |time| {
        let date = calendar.date(time);
        format!("{} {date}", date.weekday.name())
    };
    let days = if shown.week { format!("{} to {}", date(from), date(to + Span::seconds(-1))) } else { date(from) };
    let view = sim
        .graph_run(train)
        .ok_or_else(|| "That train has no route now, so it has no line to show.".to_string())
        .and_then(|run| sim.train_graph(&run, from, to).map_err(|why| why.0));
    let (heading, sorry) = match &view {
        Ok(view) => {
            let ends = [view.stations.first(), view.stations.last()].map(|s| s.map_or("", |s| s.name.as_str()));
            (format!("{} to {}: {days}", ends[0], ends[1]), String::new())
        }
        Err(why) => (format!("Line diagram: {days}"), plain(why)),
    };
    let heading = plain(&heading);
    if ***title != heading {
        ***title = heading;
    }
    if ***excuse != sorry {
        ***excuse = sorry;
    }
    let view = view.ok();
    if painted.view == view && painted.size == node.size && painted.train == Some(train) {
        return;
    }

    let scale = 1.0 / node.inverse_scale_factor.max(0.01);
    let mut canvas = Canvas::new(node.size.x.round() as usize, node.size.y.round() as usize, GROUND);
    canvas.scale = scale;
    commands.entity(*labels).despawn_children();
    commands.entity(*key).despawn_children();
    commands.entity(*conflicts).despawn_children();
    if let Some(view) = &view {
        let axes = Axes::of(view, node.size, scale);
        let blocks = [nights(&sim, from, to), held(view, train)].concat();
        paint(&mut canvas, &axes, view, &blocks, train);
        name_axes(&mut commands, *labels, &axes, view, &calendar);
        key_to(&mut commands, *key, view, train);
        let shut = view.closures.iter().take(CONFLICTS_TOLD).map(|c| (if c.slowed { SLOWED } else { SHUT }, format!("{}.", c.words)));
        // A shade that is right for a block is too dark for words.
        let shut = shut.map(|(colour, words)| (colour.map(|c| c + (1.0 - c) * 0.35), words));
        for ([r, g, b], words) in shut.chain(conflict_words(view).into_iter().map(|words| (CONFLICT, words))) {
            commands.spawn((
                ChildOf(*conflicts),
                Text::new(plain(&words)),
                TextFont::from_font_size(SMALL),
                TextColor(Color::srgb(r, g, b)),
            ));
        }
    }
    let size = Extent3d { width: canvas.width as u32, height: canvas.height as u32, depth_or_array_layers: 1 };
    let fresh = Image::new(
        size,
        TextureDimension::D2,
        canvas.pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    // The same handle is kept, so the last picture stays up until this one is ready.
    if painted.size == Vec2::ZERO {
        image.image = images.add(fresh);
    } else if let Some(mut old) = images.get_mut(&image.image) {
        *old = fresh;
    }
    painted.size = node.size;
    painted.view = view;
    painted.train = Some(train);
}

/// Moves the line for now along with the clock, which costs nothing worth saving.
fn now_line(
    sim: Res<Sim>,
    shown: Res<Shown>,
    mut line: Single<(&mut Node, &mut Visibility), With<NowLine>>,
    mut words: Single<&mut Text, With<NowWords>>,
) {
    if shown.train.is_none() {
        return;
    }
    let (calendar, now) = (sim.calendar(), sim.now());
    let (from, to) = shown.window(&calendar, now);
    let (node, visibility) = &mut *line;
    let within = from <= now && now < to;
    let show = if within { Visibility::Inherited } else { Visibility::Hidden };
    if **visibility != show {
        **visibility = show;
    }
    let left = percent(100.0 * share(from, to, now));
    if within && node.left != left {
        node.left = left;
        let said = format!("now {}", calendar.time_of_day(now));
        if ***words != said {
            ***words = said;
        }
    }
}

/// How far a time is from one to another, from 0 to 1.
fn share(from: GameTime, to: GameTime, time: GameTime) -> f32 {
    ((time - from).0 as f64 / (to - from).0 as f64) as f32
}

// ---- The words round it ----------------------------------------------------------------

/// Names each station beside its line, and the hours or the days below.
fn name_axes(commands: &mut Commands, labels: Entity, axes: &Axes, view: &TrainGraphView, calendar: &Calendar) {
    let height = axes.size.y / axes.scale;
    let wanted: Vec<f32> = view.stations.iter().map(|s| axes.y(s.distance) / axes.scale).collect();
    for (station, y) in view.stations.iter().zip(apart(&wanted, NAME_GAP, height)) {
        commands.spawn((
            ChildOf(labels),
            Node {
                position_type: PositionType::Absolute,
                right: percent(100),
                top: px(y),
                width: px(NAMES),
                height: px(0),
                padding: UiRect::right(px(10)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::FlexEnd,
                ..default()
            },
            children![(
                Text::new(plain(&format!("{}\n{:.1} km", station.name, station.distance / 1000.0))),
                TextFont::from_font_size(SMALL),
                TextColor(palette::PAPER),
                TextLayout::justify(Justify::Right).with_no_wrap(),
            )],
        ));
    }
    let week = view.to - view.from > Span::DAY;
    let mut time = view.from;
    while time <= view.to {
        // A day is named under its middle, an hour under its line.
        let (at, words) = if week {
            let date = calendar.date(time);
            (time + Span::hours(12), format!("{} {} {}", date.weekday.name(), date.day, date.month_name()))
        } else {
            let hour = (time - view.from).0 / Span::HOUR.0;
            (time, format!("{hour:02}:00"))
        };
        if at <= view.to {
            commands.spawn((
                ChildOf(labels),
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(100.0 * share(view.from, view.to, at)),
                    top: percent(100),
                    width: px(0),
                    padding: UiRect::top(px(4)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                children![small(words, FAINT)],
            ));
        }
        time += if week { Span::DAY } else { Span::hours(DAY_NAMED) };
    }
}

/// Moves places down, and then up from the end, until none is nearer the next than `gap`.
fn apart(wanted: &[f32], gap: f32, most: f32) -> Vec<f32> {
    let mut placed = wanted.to_vec();
    for i in 1..placed.len() {
        placed[i] = placed[i].max(placed[i - 1] + gap);
    }
    let mut limit = most;
    for place in placed.iter_mut().rev() {
        *place = place.min(limit);
        limit = *place - gap;
    }
    placed
}

/// What the key shows a sample of.
#[derive(Clone, Copy)]
enum Mark {
    Line,
    Dashes,
    Shade,
}

/// The conflicts in the simulation's words, each told once however many days it is on.
fn conflict_words(view: &TrainGraphView) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for conflict in &view.conflicts {
        if !words.contains(&conflict.words) {
            words.push(conflict.words.clone());
        }
    }
    let more = words.len().saturating_sub(CONFLICTS_TOLD);
    words.truncate(CONFLICTS_TOLD);
    if more > 0 {
        words.push(format!("And {more} more: see each train's timetable."));
    }
    words
}

/// Which line is which train, and what the kinds of line mean.
fn key_to(commands: &mut Commands, key: Entity, view: &TrainGraphView, chosen: TrainId) {
    // A sample of the line or the shading, and what it means.
    let mut entry = |colour: [f32; 3], mark: Mark, words: String| {
        let (dashes, width, height) = match mark {
            Mark::Line => (1, 24.0, 3.0),
            Mark::Dashes => (3, 6.0, 3.0),
            Mark::Shade => (1, 24.0, 11.0),
        };
        let [r, g, b] = colour;
        let row = commands.spawn((ChildOf(key), Node { column_gap: px(7), align_items: AlignItems::Center, ..default() })).id();
        let sample = commands.spawn((ChildOf(row), Node { column_gap: px(3), ..default() })).id();
        for _ in 0..dashes {
            commands.spawn((
                ChildOf(sample),
                Node { width: px(width), height: px(height), ..default() },
                BackgroundColor(Color::srgb(r, g, b)),
            ));
        }
        commands.spawn((ChildOf(row), small(words, palette::PAPER)));
    };
    let mut trains: Vec<(TrainId, &str)> = view.paths.iter().map(|p| (p.train, p.name.as_str())).collect();
    trains.sort_by_key(|(train, _)| (*train != chosen, train.0));
    trains.dedup_by_key(|(train, _)| *train);
    for (train, name) in &trains {
        let colour = colour_of(*train, chosen, view);
        let has = |kind| view.paths.iter().any(|p| p.train == *train && p.kind == kind);
        if has(PathKind::Ran) {
            entry(colour, Mark::Line, format!("{name}, as it ran"));
        }
        if has(PathKind::Booked) {
            entry(faded(colour), Mark::Dashes, format!("{name}, booked"));
        }
    }
    if view.paths.iter().any(|p| p.kind == PathKind::Dropped) {
        entry(MISSED, Mark::Dashes, "booked, did not run".into());
    }
    if let Some(first) = view.bookings.iter().map(|b| b.train).min_by_key(|train| (*train != chosen, train.0)) {
        entry(shaded(colour_of(first, chosen, view), PLATFORM_SHADE), Mark::Shade, "track booked".into());
    }
    if !view.conflicts.is_empty() {
        entry(shaded(CONFLICT, CONFLICT_SHADE), Mark::Shade, "booked by two at once".into());
    }
    for (slowed, words) in [(false, "line shut"), (true, "line slowed")] {
        if view.closures.iter().any(|c| c.slowed == slowed) {
            entry(shaded(if slowed { SLOWED } else { SHUT }, SHUT_SHADE), Mark::Shade, words.into());
        }
    }
    if trains.is_empty() {
        commands.spawn((ChildOf(key), small("No train ran or is booked in this time.".into(), palette::PAPER)));
    }
}

fn colour_of(train: TrainId, chosen: TrainId, view: &TrainGraphView) -> [f32; 3] {
    if train == chosen {
        return CHOSEN;
    }
    let booked = view.bookings.iter().map(|b| b.train.0);
    let mut others: Vec<u32> = view.paths.iter().map(|p| p.train.0).chain(booked).filter(|t| *t != chosen.0).collect();
    others.sort_unstable();
    others.dedup();
    let place = others.iter().position(|t| *t == train.0).unwrap_or(0);
    OTHERS[place.min(OTHERS.len() - 1)]
}

fn faded(colour: [f32; 3]) -> [f32; 3] {
    shaded(colour, BOOKED_SHARE)
}

/// A colour laid on the picture's ground at some strength.
fn shaded(colour: [f32; 3], strength: f32) -> [f32; 3] {
    std::array::from_fn(|i| GROUND[i] + (colour[i] - GROUND[i]) * strength)
}

// ---- Painting --------------------------------------------------------------------------

/// Where times and distances fall on the picture, in its own pixels.
struct Axes {
    from: GameTime,
    to: GameTime,
    /// Metres from the first station to the last.
    length: f64,
    size: Vec2,
    /// Pixels to a point of the interface: 2 on a fine screen.
    scale: f32,
}

impl Axes {
    fn of(view: &TrainGraphView, size: Vec2, scale: f32) -> Axes {
        Axes { from: view.from, to: view.to, length: view.length.max(1.0), size, scale }
    }

    fn x(&self, time: GameTime) -> f32 {
        share(self.from, self.to, time) * self.size.x
    }

    fn y(&self, distance: f64) -> f32 {
        let inset = INSET * self.scale;
        inset + (distance / self.length) as f32 * (self.size.y - 2.0 * inset)
    }

    fn at(&self, time: GameTime, distance: f64) -> Vec2 {
        Vec2::new(self.x(time), self.y(distance))
    }
}

/// A stretch of line for a stretch of time: a rectangle painted under the trains.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Block {
    from: GameTime,
    to: GameTime,
    /// Metres along the run it begins and ends at; `None` for the whole height.
    along: Option<(f64, f64)>,
    colour: [f32; 3],
    /// How much of what is under it it hides, from 0 to 1.
    strength: f32,
    /// Points it is at least wide and high, growing about its middle if it must.
    least: Vec2,
}

/// The track booked for every train, and over it what two have booked at once.
fn held(view: &TrainGraphView, chosen: TrainId) -> Vec<Block> {
    let bookings = view.bookings.iter().map(|b| {
        let (strength, along, least) = match b.kind {
            SectionKind::Line => (LINE_SHADE, (b.near, b.far), Vec2::ZERO),
            SectionKind::Road => (ROAD_SHADE, (b.near, b.far), Vec2::ZERO),
            SectionKind::Platform => {
                // Along the station's own line, however long the platform is.
                let middle = (b.near + b.far) / 2.0;
                let station = view
                    .stations
                    .iter()
                    .map(|s| s.distance)
                    .min_by(|x, y| (x - middle).abs().total_cmp(&(y - middle).abs()))
                    .unwrap_or(middle);
                (PLATFORM_SHADE, (station, station), Vec2::new(0.0, PLATFORM_BAND))
            }
        };
        let colour = colour_of(b.train, chosen, view);
        Block { from: b.from, to: b.to, along: Some(along), colour, strength, least }
    });
    let conflicts = view.conflicts.iter().map(|c| Block {
        from: c.from,
        to: c.to,
        along: Some((c.near, c.far)),
        colour: CONFLICT,
        strength: CONFLICT_SHADE,
        least: CONFLICT_LEAST,
    });
    let closures = view.closures.iter().map(|c| Block {
        from: c.from,
        to: c.to,
        along: Some((c.near, c.far)),
        colour: if c.slowed { SLOWED } else { SHUT },
        strength: SHUT_SHADE,
        least: SHUT_LEAST,
    });
    closures.chain(bookings).chain(conflicts).collect()
}

/// The hours outside those trains usually run.
fn nights(sim: &Sim, from: GameTime, to: GameTime) -> Vec<Block> {
    let hours = sim.rules.running_hours();
    let night = Span(Span::DAY.0 - hours.length.0);
    let mut blocks = Vec::new();
    let mut begins = from + Span(i64::from(hours.from.0) + hours.length.0 - Span::DAY.0);
    while begins < to && night.0 > 0 {
        blocks.push(Block { from: begins, to: begins + night, along: None, colour: NIGHT, strength: 1.0, least: Vec2::ZERO });
        begins += Span::DAY;
    }
    blocks
}

fn paint(canvas: &mut Canvas, axes: &Axes, view: &TrainGraphView, blocks: &[Block], chosen: TrainId) {
    let scale = axes.scale;
    let hair = scale.max(1.0);
    for block in blocks {
        let (top, bottom) = match block.along {
            Some((a, b)) => (axes.y(a.min(b)), axes.y(a.max(b))),
            None => (0.0, axes.size.y),
        };
        let (a, b) = (Vec2::new(axes.x(block.from), top), Vec2::new(axes.x(block.to), bottom));
        let short = ((block.least * scale - (b - a)) / 2.0).max(Vec2::ZERO);
        let (a, b) = (a - short, b + short);
        canvas.block(a, b, block.colour, block.strength);
    }
    let week = view.to - view.from > Span::DAY;
    let step = Span::hours(if week { WEEK_LINES } else { DAY_LINES });
    let mut time = view.from;
    while time <= view.to {
        let x = axes.x(time).min(axes.size.x - hair).round();
        let colour = if (time - view.from).0 % Span::DAY.0 == 0 { MIDNIGHT } else { GRID };
        canvas.block(Vec2::new(x, 0.0), Vec2::new(x + hair, axes.size.y), colour, 1.0);
        time += step;
    }
    for station in &view.stations {
        let y = axes.y(station.distance).round();
        canvas.block(Vec2::new(0.0, y), Vec2::new(axes.size.x, y + hair), STATION, 1.0);
    }
    // What ran lies over what was booked, and the train asked about over the others.
    let mut paths: Vec<_> = view.paths.iter().collect();
    paths.sort_by_key(|p| (p.kind == PathKind::Ran, p.train == chosen));
    for path in paths {
        let colour = colour_of(path.train, chosen, view);
        let points: Vec<Vec2> = path.points.iter().map(|p| axes.at(p.time, p.distance)).collect();
        match path.kind {
            PathKind::Ran => {
                let width = if path.train == chosen { RAN_CHOSEN } else { RAN };
                canvas.path(&points, width * scale, colour, None);
            }
            PathKind::Booked => canvas.path(&points, BOOKED * scale, faded(colour), Some(DASH)),
            PathKind::Dropped => {
                canvas.path(&points, BOOKED * scale, MISSED, Some(DASH));
                let arm = CROSS * scale;
                for pair in points.windows(2).filter(|p| (p[1].y - p[0].y).abs() > 2.0 * arm) {
                    let middle = pair[0].midpoint(pair[1]);
                    for way in [Vec2::new(arm, arm), Vec2::new(arm, -arm)] {
                        canvas.path(&[middle - way, middle + way], RAN * scale, MISSED, None);
                    }
                }
            }
        }
    }
}

/// A picture in memory, painted a line at a time.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    /// Four bytes a pixel, in sRGB.
    pub pixels: Vec<u8>,
    /// Pixels to a point, for the lengths of dashes.
    pub scale: f32,
}

fn bytes(colour: [f32; 3]) -> [f32; 3] {
    colour.map(|c| c * 255.0)
}

impl Canvas {
    pub fn new(width: usize, height: usize, ground: [f32; 3]) -> Canvas {
        let (width, height) = (width.max(1), height.max(1));
        let [r, g, b] = bytes(ground).map(|c| c as u8);
        Canvas { width, height, pixels: [r, g, b, 255].repeat(width * height), scale: 1.0 }
    }

    pub fn blend(&mut self, x: usize, y: usize, colour: [f32; 3], strength: f32) {
        let at = (y * self.width + x) * 4;
        for (pixel, new) in self.pixels[at..at + 3].iter_mut().zip(colour) {
            let old = f32::from(*pixel);
            *pixel = (old + (new - old) * strength).round() as u8;
        }
    }

    /// A rectangle with its sides along the picture's, cut off at the edges.
    pub fn block(&mut self, a: Vec2, b: Vec2, colour: [f32; 3], strength: f32) {
        let within = |v: f32, most: usize| (v.round().max(0.0) as usize).min(most);
        let colour = bytes(colour);
        for y in within(a.y, self.height)..within(b.y, self.height) {
            for x in within(a.x, self.width)..within(b.x, self.width) {
                self.blend(x, y, colour, strength);
            }
        }
    }

    /// A line through points, with soft edges; in dashes if given their length and the
    /// gap between them, in points of the interface.
    pub fn path(&mut self, points: &[Vec2], width: f32, colour: [f32; 3], dashes: Option<(f32, f32)>) {
        // Points closer together than this say nothing the eye can see.
        const LEAST: f32 = 0.75;
        let mut from = match points {
            [first, ..] => *first,
            [] => return,
        };
        let mut gone = 0.0;
        for (i, &to) in points.iter().enumerate().skip(1) {
            let length = from.distance(to);
            if length < LEAST && i + 1 < points.len() {
                continue;
            }
            match dashes {
                None => self.line(from, to, width, colour),
                Some((dash, gap)) => {
                    let (dash, round) = (dash * self.scale, (dash + gap) * self.scale);
                    // Each dash that touches this piece, cut to it.
                    let mut begins = (gone / round).floor() * round;
                    while begins < gone + length {
                        let (a, b) = ((begins - gone).max(0.0), (begins + dash - gone).min(length));
                        if b > a {
                            let along = (to - from) / length;
                            self.line(from + along * a, from + along * b, width, colour);
                        }
                        begins += round;
                    }
                }
            }
            gone += length;
            from = to;
        }
    }

    fn line(&mut self, a: Vec2, b: Vec2, width: f32, colour: [f32; 3]) {
        let colour = bytes(colour);
        let reach = width / 2.0 + 1.0;
        let along = b - a;
        let steep = along.y.abs() > along.x.abs();
        // Go along the way the line mostly runs, painting a short bar across it at each
        // step: far fewer pixels than the box round a long sloping line.
        let turn = |v: Vec2| if steep { Vec2::new(v.y, v.x) } else { v };
        let (p, q) = (turn(a), turn(b));
        let (p, q) = if p.x <= q.x { (p, q) } else { (q, p) };
        let (most_u, most_v) = if steep { (self.height, self.width) } else { (self.width, self.height) };
        let slope = if q.x - p.x > 1e-4 { (q.y - p.y) / (q.x - p.x) } else { 0.0 };
        let across = reach * (1.0 + slope * slope).sqrt() + slope.abs() * reach;
        let clamp = |v: f32, most: usize| v.clamp(0.0, most as f32) as usize;
        for u in clamp((p.x - reach).floor(), most_u)..clamp((q.x + reach).ceil(), most_u) {
            let middle = p.y + slope * (u as f32 + 0.5 - p.x).clamp(0.0, q.x - p.x);
            for v in clamp((middle - across).floor(), most_v)..clamp((middle + across).ceil(), most_v) {
                let here = Vec2::new(u as f32 + 0.5, v as f32 + 0.5);
                let on = if q == p { 0.0 } else { ((here - p).dot(q - p) / (q - p).length_squared()).clamp(0.0, 1.0) };
                let cover = (width / 2.0 + 0.5 - here.distance(p + (q - p) * on)).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let (x, y) = if steep { (v, u) } else { (u, v) };
                    self.blend(x, y, colour, cover);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

    fn lit(canvas: &Canvas, x: usize, y: usize) -> bool {
        canvas.pixels[(y * canvas.width + x) * 4] > 127
    }

    #[test]
    fn a_line_is_painted_from_end_to_end_and_nowhere_else() {
        for (a, b) in [((5.0, 5.0), (90.0, 30.0)), ((20.0, 45.0), (30.0, 2.0)), ((3.0, 20.5), (80.0, 20.5))] {
            let (a, b) = (Vec2::from(a), Vec2::from(b));
            let mut canvas = Canvas::new(100, 50, [0.0; 3]);
            canvas.path(&[a, b], 2.0, WHITE, None);
            for i in 0..=20 {
                let p = a.lerp(b, i as f32 / 20.0);
                assert!(lit(&canvas, p.x as usize, p.y as usize), "{p}");
            }
            for y in 0..50 {
                for x in 0..100 {
                    let here = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let on = ((here - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                    assert!(!lit(&canvas, x, y) || here.distance(a.lerp(b, on)) < 2.0);
                }
            }
        }
    }

    #[test]
    fn dashes_run_on_evenly_through_many_short_pieces() {
        let mut canvas = Canvas::new(100, 5, [0.0; 3]);
        let points: Vec<Vec2> = (0..=96).map(|x| Vec2::new(x as f32, 2.5)).collect();
        canvas.path(&points, 1.0, WHITE, Some((6.0, 6.0)));
        for x in 0..96 {
            // The ends of a dash are soft; its middle and the middle of a gap are not.
            match x % 12 {
                2 | 3 => assert!(lit(&canvas, x, 2), "{x}"),
                8 | 9 => assert!(!lit(&canvas, x, 2), "{x}"),
                _ => {}
            }
        }
    }

    #[test]
    fn a_block_covers_its_stretch_of_line_for_its_time() {
        let hour = |h| GameTime(0) + Span::hours(h);
        let axes = Axes { from: hour(0), to: hour(24), length: 1000.0, size: Vec2::new(240.0, 128.0), scale: 1.0 };
        let view = TrainGraphView {
            from: hour(0),
            to: hour(24),
            length: 1000.0,
            stations: Vec::new(),
            paths: Vec::new(),
            calls: Vec::new(),
            bookings: Vec::new(),
            conflicts: Vec::new(),
            closures: Vec::new(),
            margin: Span(120),
        };
        let block = Block { from: hour(6), to: hour(12), along: Some((250.0, 500.0)), colour: WHITE, strength: 1.0, least: Vec2::ZERO };
        let mut canvas = Canvas::new(240, 128, [0.0; 3]);
        paint(&mut canvas, &axes, &view, &[block], TrainId(0));
        // 14 pixels are kept clear above and below, which leaves a tenth of a pixel a metre.
        assert!(lit(&canvas, 95, 45) && lit(&canvas, 65, 60));
        assert!(!lit(&canvas, 55, 45) && !lit(&canvas, 125, 45));
        assert!(!lit(&canvas, 95, 30) && !lit(&canvas, 95, 70));
    }

    #[test]
    fn trains_and_turns_that_did_not_run_are_told_apart_by_colour() {
        let hour = |h| GameTime(0) + Span::hours(h);
        let path = |train, kind, h| logistically_sim::GraphPath {
            train: TrainId(train),
            name: String::new(),
            kind,
            booked: None,
            points: [(h, 0.0), (h + 3, 1000.0)]
                .map(|(h, distance)| logistically_sim::GraphPoint { time: hour(h), distance })
                .to_vec(),
        };
        let view = TrainGraphView {
            from: hour(0),
            to: hour(24),
            length: 1000.0,
            stations: Vec::new(),
            paths: vec![path(0, PathKind::Ran, 2), path(1, PathKind::Ran, 8), path(1, PathKind::Dropped, 14)],
            calls: Vec::new(),
            bookings: Vec::new(),
            conflicts: Vec::new(),
            closures: Vec::new(),
            margin: Span(120),
        };
        let axes = Axes::of(&view, Vec2::new(480.0, 200.0), 1.0);
        let mut canvas = Canvas::new(480, 200, GROUND);
        paint(&mut canvas, &axes, &view, &[], TrainId(1));
        let found = |from: usize, to: usize, colour: [f32; 3]| {
            let wanted = bytes(colour).map(|c| c.round() as i32);
            (0..200).flat_map(|y| (from..to).map(move |x| (y * 480 + x) * 4)).any(|at| {
                (0..3).all(|i| (i32::from(canvas.pixels[at + i]) - wanted[i]).abs() <= 2)
            })
        };
        assert!(found(40, 100, OTHERS[0]) && !found(40, 100, CHOSEN));
        assert!(found(160, 220, CHOSEN) && !found(160, 220, OTHERS[0]));
        assert!(found(280, 340, MISSED) && !found(280, 340, CHOSEN));
    }

    #[test]
    fn booked_track_is_shaded_by_kind_and_a_conflict_stands_out() {
        let hour = |h| GameTime(0) + Span::hours(h);
        let booking = |train, kind, near, far| logistically_sim::GraphBooking {
            train: TrainId(train),
            section: String::new(),
            kind,
            booked: hour(6),
            from: hour(6),
            to: hour(8),
            near,
            far,
        };
        let conflict = |day: i64| logistically_sim::GraphConflict {
            trains: [TrainId(0), TrainId(1)],
            section: String::new(),
            from: hour(day * 24 + 7),
            to: hour(day * 24 + 7) + Span::MINUTE,
            near: 200.0,
            far: 700.0,
            words: "Train 1 would meet Train 2.".into(),
        };
        let station = |distance| logistically_sim::GraphStation { terminal: logistically_sim::TerminalId(0), name: String::new(), distance };
        let view = TrainGraphView {
            closures: Vec::new(),
            from: hour(0),
            to: hour(48),
            length: 1000.0,
            stations: vec![station(0.0), station(1000.0)],
            paths: Vec::new(),
            calls: Vec::new(),
            bookings: vec![
                booking(0, SectionKind::Line, 200.0, 700.0),
                booking(1, SectionKind::Road, 700.0, 900.0),
                booking(1, SectionKind::Platform, 850.0, 980.0),
            ],
            conflicts: vec![conflict(0), conflict(1)],
            margin: Span(120),
        };
        let blocks = held(&view, TrainId(0));
        let [line, road, platform, clash, _] = &blocks[..] else { panic!("{blocks:?}") };
        assert_eq!((line.from, line.to, line.along), (hour(6), hour(8), Some((200.0, 700.0))));
        assert_eq!((line.colour, road.colour), (CHOSEN, OTHERS[0]));
        assert!(road.strength < line.strength && line.strength < clash.strength);
        assert_eq!(platform.along, Some((1000.0, 1000.0)), "along the station's line");
        assert_eq!((clash.along, clash.colour), (Some((200.0, 700.0)), CONFLICT));
        assert_eq!(conflict_words(&view), ["Train 1 would meet Train 2."], "told once for both days");

        // The conflict is a minute long and the platform has no height: both are still seen.
        let axes = Axes::of(&view, Vec2::new(480.0, 228.0), 1.0);
        let mut canvas = Canvas::new(480, 228, [0.0; 3]);
        paint(&mut canvas, &axes, &view, &[*platform, *clash], TrainId(0));
        assert!(lit(&canvas, 70, 100) && !lit(&canvas, 76, 100));
        let at = (212 * 480 + 65) * 4;
        assert!(canvas.pixels[at] > 60, "the band reaches to either side of the station's line");
    }

    #[test]
    fn names_too_close_together_are_moved_apart() {
        assert_eq!(apart(&[10.0, 100.0, 200.0], 32.0, 220.0), [10.0, 100.0, 200.0]);
        assert_eq!(apart(&[10.0, 20.0, 200.0], 32.0, 220.0), [10.0, 42.0, 200.0]);
        assert_eq!(apart(&[10.0, 190.0, 200.0], 32.0, 200.0), [10.0, 168.0, 200.0]);
    }

    #[test]
    fn the_present_is_the_day_or_the_week_from_monday() {
        let calendar = Calendar::new(1870);
        // 1 January 1870 was a Saturday, so this is Wednesday the 5th.
        let now = GameTime(0) + Span::days(4) + Span::hours(9);
        let mut shown = Shown::default();
        assert_eq!(shown.window(&calendar, now), (GameTime(0) + Span::days(4), GameTime(0) + Span::days(5)));
        shown.week = true;
        assert_eq!(shown.window(&calendar, now), (GameTime(0) + Span::days(2), GameTime(0) + Span::days(9)));
    }
}
