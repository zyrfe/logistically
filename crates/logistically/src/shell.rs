//! The frame every panel sits in. From the top: a bar of what must always be seen, a row
//! of buttons for every tool and report, then the world with room on the left for a report
//! and on the right for the card of whatever is selected, and at the foot what the tool in
//! hand is doing. The parts are laid out beside one another and never over one another, so
//! no panel can cover the bars or run off the window whatever its size.
//!
//! A part that may be longer than the room there is for it goes in a [`scrolling`] box: the
//! wheel moves it, and so does its bar. Words said by a [`Tip`] appear while the pointer
//! rests on what carries it. Everything is drawn larger or smaller with the window, and by
//! the player's own choice ([`Act::Resize`]).
use crate::{
    camera::MainCamera,
    palette,
    reports::Report,
    tool::{Mode, Tool},
    ui::{Act, Tip},
};
use bevy::{
    input::mouse::{AccumulatedMouseScroll, MouseScrollUnit},
    picking::{
        events::{PointerDrag, PointerDragStart},
        hover::{HoverMap, Hovered},
    },
    prelude::*,
    ui::UiGlobalTransform,
};

/// The window the sizes of things are chosen for. In a larger or smaller one everything
/// is drawn larger or smaller, between these limits.
const MADE_FOR: Vec2 = Vec2::new(1600.0, 900.0);
const SCALES: (f32, f32) = (0.85, 2.5);
/// How much larger or smaller than that the player can have it.
const CHOICES: [f32; 7] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.4, 1.6];
const USUAL: usize = 2;

/// Room between the panels and the edges of the window.
pub const GAP: f32 = 10.0;
/// How wide a scroll bar is, and the shortest its thumb gets.
const BAR: f32 = 8.0;
const LEAST_THUMB: f32 = 24.0;
/// Points one notch of the wheel moves.
const NOTCH: f32 = 60.0;
/// Seconds the pointer rests on a thing before its words appear, and how wide they run.
const TIP_AFTER: f32 = 0.35;
const TIP_WIDTH: f32 = 340.0;

/// The parts of the frame, for panels to be hung from.
#[derive(Resource, Clone, Copy)]
pub struct Shell {
    /// Along the top: the bar, and the row of buttons under it.
    pub bar: Entity,
    pub tools: Entity,
    /// The room on the left, which a report fills.
    pub left: Entity,
    /// The room on the right, as wide as the card in it.
    pub right: Entity,
    pub foot: Entity,
}

/// What can fill the room on the left. One thing does at a time, so none covers another.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filling {
    Report(Report),
    Diagram,
    Map,
}

/// What fills the room on the left now, if anything.
#[derive(Resource, Default)]
pub struct Open(pub Option<Filling>);

/// The size the player has chosen, as a place in [`CHOICES`].
#[derive(Resource)]
pub struct Size(usize);

/// How many points wide and high the window is at the scale in use.
#[derive(Resource, Default, Clone, Copy)]
pub struct Room(pub Vec2);

/// A box whose contents can be moved up and down.
#[derive(Component)]
pub struct Scrolls {
    track: Entity,
    thumb: Entity,
}

#[derive(Component)]
struct Thumb {
    of: Entity,
    /// Where the contents were when it was taken hold of.
    held: f32,
}

#[derive(Component)]
struct TipBox;

/// A thing a script holds the pointer on, to see its tip.
#[derive(Resource, Default)]
pub struct ScriptedHover(pub Option<Entity>);

/// Told to scroll by a script, in points.
#[derive(Message)]
pub struct Wheel(pub f32);

pub struct ShellPlugin;

impl Plugin for ShellPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Size(USUAL))
            .init_resource::<Room>()
            .init_resource::<Open>()
            .add_systems(crate::sim::Replaced, |mut open: ResMut<Open>| open.0 = None)
            .init_resource::<ScriptedHover>()
            .add_message::<Wheel>()
            .add_systems(PreStartup, spawn)
            .add_observer(take_hold)
            .add_observer(pull)
            // After the pointer is known to be over a panel, and before the camera zooms.
            .add_systems(PreUpdate, wheel.after(bevy::picking::PickingSystems::Hover))
            // Before the tool: Escape closes a report first, and is then used up.
            .add_systems(Update, open_and_close.before(crate::sim::tick))
            .add_systems(Update, (resize, wheel_by_script, tips))
            .add_systems(PostUpdate, fit_bars.after(bevy::ui::UiSystems::Layout));
    }
}

fn spawn(mut commands: Commands) {
    let root = commands
        .spawn((
            Name::new("Shell"),
            // Above the captions pinned to the world.
            GlobalZIndex(10),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let strip = |top: f32, bottom: f32, colour: Color| {
        (
            Node {
                padding: UiRect::new(px(GAP), px(GAP), px(top), px(bottom)),
                column_gap: px(6),
                row_gap: px(4),
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(colour),
            ChildOf(root),
        )
    };
    let bar = commands.spawn((Name::new("Bar"), strip(5.0, 5.0, palette::BAR))).id();
    let tools = commands.spawn((Name::new("Tools"), strip(4.0, 5.0, palette::SOLID))).id();
    let middle = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_height: px(0),
                column_gap: px(GAP),
                padding: UiRect::all(px(GAP)),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    let side = |grow: f32| {
        (
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexStart,
                row_gap: px(GAP),
                flex_grow: grow,
                flex_shrink: grow,
                flex_basis: if grow > 0.0 { px(0) } else { auto() },
                min_width: px(0),
                height: percent(100),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(middle),
        )
    };
    let left = commands.spawn((Name::new("Left"), side(1.0))).id();
    let right = commands.spawn((Name::new("Right"), side(0.0))).id();
    let foot = commands
        .spawn((
            Name::new("Foot"),
            Node {
                padding: UiRect::new(px(GAP), px(GAP), px(0), px(GAP)),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    commands.insert_resource(Shell { bar, tools, left, right, foot });
    commands.spawn((
        Name::new("Tip"),
        TipBox,
        GlobalZIndex(90),
        Node {
            position_type: PositionType::Absolute,
            max_width: px(TIP_WIDTH),
            padding: UiRect::axes(px(10), px(6)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BackgroundColor(palette::SOLID),
        BorderColor::all(palette::RULE),
        Visibility::Hidden,
        Pickable::IGNORE,
        children![(Text::new(""), TextFont::from_font_size(palette::SMALL), TextColor(palette::PAPER), Pickable::IGNORE)],
    ));
}

/// Fills the room on the left with what was asked for, by a button or by its key, or
/// empties it if that is there already. Escape empties it when no tool is in hand.
fn open_and_close(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut acts: MessageReader<Act>,
    tool: Res<Tool>,
    mut open: ResMut<Open>,
    mut held: Local<Mode>,
) {
    // A report over the ground would hide what a tool just taken up is for.
    if *held != tool.mode {
        *held = tool.mode;
        if tool.mode != Mode::Look && matches!(open.0, Some(Filling::Report(_) | Filling::Map)) {
            open.0 = None;
        }
    }
    let pressed = Report::ALL.into_iter().map(|r| (r.key().0, Filling::Report(r))).chain([(KeyCode::KeyM, Filling::Map)]);
    let mut asked: Vec<Filling> = pressed.filter(|(key, _)| keys.just_pressed(*key)).map(|(_, filling)| filling).collect();
    // The line diagram opens for some train, which it finds for itself (`diagram.rs`).
    asked.extend(acts.read().filter_map(|act| match act {
        Act::Open(filling) if *filling != Filling::Diagram => Some(*filling),
        _ => None,
    }));
    for filling in asked {
        open.0 = (open.0 != Some(filling)).then_some(filling);
    }
    let idle = tool.mode == Mode::Look && tool.joint.is_none();
    if open.0.is_some() && idle && keys.just_pressed(KeyCode::Escape) {
        open.0 = None;
        keys.clear_just_pressed(KeyCode::Escape);
    }
}

/// Makes a box that scrolls, in a column that has a height of its own or a most it may be:
/// what is to scroll goes in the entity returned, which is a column.
pub fn scrolling(commands: &mut Commands, parent: Entity) -> Entity {
    let frame = commands
        .spawn((
            Node { min_height: px(0), flex_shrink: 1.0, flex_grow: 1.0, width: percent(100), ..default() },
            ChildOf(parent),
        ))
        .id();
    let inside = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                min_height: px(0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ChildOf(frame),
        ))
        .id();
    let track = commands
        .spawn((
            Node { width: px(BAR), margin: UiRect::left(px(6)), flex_shrink: 0.0, display: Display::None, ..default() },
            BackgroundColor(palette::STRIPE),
            ChildOf(frame),
        ))
        .id();
    let thumb = commands
        .spawn((
            Thumb { of: inside, held: 0.0 },
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                border_radius: BorderRadius::all(px(BAR / 2.0)),
                ..default()
            },
            BackgroundColor(palette::BUTTON_LIT),
            Hovered::default(),
            ChildOf(track),
        ))
        .id();
    commands.entity(inside).insert(Scrolls { track, thumb });
    inside
}

/// How many points of the contents are out of sight.
fn beyond(node: &ComputedNode) -> f32 {
    ((node.content_size.y - node.size.y) * node.inverse_scale_factor).max(0.0)
}

pub fn wheel(
    mut turned: ResMut<AccumulatedMouseScroll>,
    hover: Res<HoverMap>,
    parents: Query<&ChildOf>,
    mut boxes: Query<(&mut ScrollPosition, &ComputedNode), With<Scrolls>>,
    panels: Query<(), With<Node>>,
    pins: Query<(), With<crate::ui::Pin>>,
) {
    if turned.delta.y == 0.0 {
        return;
    }
    let over: Vec<Entity> = hover.values().flat_map(|hits| hits.keys().copied()).filter(|e| panels.contains(*e)).collect();
    let by = match turned.unit {
        MouseScrollUnit::Line => turned.delta.y * NOTCH,
        MouseScrollUnit::Pixel => turned.delta.y,
    };
    for entity in over {
        let mut above = std::iter::once(entity).chain(parents.iter_ancestors(entity));
        // A caption out in the world is no panel: the camera may have the wheel.
        if parents.iter_ancestors(entity).any(|e| pins.contains(e)) {
            continue;
        }
        if let Some(found) = above.find(|e| boxes.contains(*e))
            && let Ok((mut at, node)) = boxes.get_mut(found)
        {
            at.y = (at.y - by).clamp(0.0, beyond(node));
        }
        // Whether or not it scrolls, the world behind a panel does not move. The map
        // reads the wheel for itself before this is cleared (see `map.rs`).
        turned.delta = Vec2::ZERO;
        return;
    }
}

/// Moves every box that has anything out of sight, for a script with no pointer.
fn wheel_by_script(mut asked: MessageReader<Wheel>, mut boxes: Query<(&mut ScrollPosition, &ComputedNode), With<Scrolls>>) {
    for Wheel(by) in asked.read() {
        for (mut at, node) in &mut boxes {
            at.y = (at.y + by).clamp(0.0, beyond(node));
        }
    }
}

fn take_hold(start: On<PointerDragStart>, mut thumbs: Query<&mut Thumb>, boxes: Query<&ScrollPosition>) {
    if let Ok(mut thumb) = thumbs.get_mut(start.entity)
        && let Ok(at) = boxes.get(thumb.of)
    {
        thumb.held = at.y;
    }
}

fn pull(
    drag: On<PointerDrag>,
    thumbs: Query<&Thumb>,
    scale: Res<UiScale>,
    mut boxes: Query<(&mut ScrollPosition, &ComputedNode), With<Scrolls>>,
) {
    if let Ok(thumb) = thumbs.get(drag.entity)
        && let Ok((mut at, node)) = boxes.get_mut(thumb.of)
    {
        let shown = node.size.y * node.inverse_scale_factor;
        let ratio = node.content_size.y / node.size.y.max(1.0);
        if shown > 0.0 {
            at.y = (thumb.held + drag.distance.y / scale.0 * ratio).clamp(0.0, beyond(node));
        }
    }
}

/// Puts each scroll bar where its box is, and away when everything can be seen.
fn fit_bars(mut boxes: Query<(&Scrolls, &ComputedNode, &mut ScrollPosition)>, mut nodes: Query<&mut Node>) {
    for (bar, node, mut at) in &mut boxes {
        let hidden = beyond(node);
        if at.y > hidden && node.size.y > 0.0 {
            at.y = hidden;
        }
        let display = if hidden > 1.0 { Display::Flex } else { Display::None };
        if let Ok(mut track) = nodes.get_mut(bar.track)
            && track.display != display
        {
            track.display = display;
        }
        if hidden <= 1.0 {
            continue;
        }
        let shown = node.size.y * node.inverse_scale_factor;
        let high = (shown * shown / (shown + hidden)).max(LEAST_THUMB).round();
        let top = ((shown - high) * at.y / hidden).round();
        if let Ok(mut thumb) = nodes.get_mut(bar.thumb)
            && (thumb.height, thumb.top) != (px(high), px(top))
        {
            thumb.height = px(high);
            thumb.top = px(top);
        }
    }
}

/// Everything grows and shrinks with the window, and by the player's choice.
fn resize(
    mut acts: MessageReader<Act>,
    camera: Single<&Camera, With<MainCamera>>,
    mut size: ResMut<Size>,
    mut scale: ResMut<UiScale>,
    mut room: ResMut<Room>,
) {
    for act in acts.read() {
        if let Act::Resize(by) = act {
            size.0 = if *by == 0 { USUAL } else { size.0.saturating_add_signed(isize::from(*by)).min(CHOICES.len() - 1) };
        }
    }
    let Some(window) = camera.logical_viewport_size().filter(|size| size.min_element() > 1.0) else {
        return;
    };
    let wanted = scale_for(window) * CHOICES[size.0];
    if (scale.0 - wanted).abs() > 1e-3 {
        scale.0 = wanted;
    }
    let points = window / wanted;
    if room.0 != points {
        room.0 = points;
    }
}

fn scale_for(window: Vec2) -> f32 {
    (window / MADE_FOR).min_element().clamp(SCALES.0, SCALES.1)
}

/// Shows the words of whatever the pointer has rested on.
fn tips(
    time: Res<Time>,
    scripted: Res<ScriptedHover>,
    room: Res<Room>,
    things: Query<(Entity, &Tip, &Hovered, &ComputedNode, &UiGlobalTransform)>,
    tip: Single<(&mut Node, &ComputedNode, &mut Visibility, &Children), With<TipBox>>,
    mut texts: Query<&mut Text>,
    mut over: Local<Option<(Entity, f32)>>,
) {
    let (mut node, own, mut visibility, children) = tip.into_inner();
    let now = time.elapsed_secs();
    let found = things
        .iter()
        .find(|(entity, _, hovered, ..)| hovered.get() || scripted.0 == Some(*entity));
    let Some((entity, words, _, thing, place)) = found else {
        *over = None;
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    let since = match *over {
        Some((same, since)) if same == entity => since,
        _ => {
            *over = Some((entity, now));
            now
        }
    };
    if now - since < TIP_AFTER && scripted.0.is_none() {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    }
    if let Some(mut text) = children.first().and_then(|child| texts.get_mut(*child).ok())
        && text.0 != words.0
    {
        text.0 = words.0.clone();
        // Its size is known once it has been laid out.
        visibility.set_if_neq(Visibility::Hidden);
        return;
    }
    let small = thing.inverse_scale_factor;
    let (middle, half) = (place.translation * small, thing.size * small / 2.0);
    let size = own.size * own.inverse_scale_factor;
    // Under it, or over it where there is no room under.
    let under = middle.y + half.y + 6.0;
    let top = if under + size.y > room.0.y { (middle.y - half.y - 6.0 - size.y).max(0.0) } else { under };
    let left = (middle.x - half.x).min(room.0.x - size.x - 4.0).max(4.0);
    if (node.left, node.top) != (px(left), px(top)) {
        node.left = px(left);
        node.top = px(top);
    }
    visibility.set_if_neq(Visibility::Inherited);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_grow_with_the_window_and_never_shrink_past_reading() {
        assert_eq!(scale_for(Vec2::new(1600.0, 900.0)), 1.0);
        assert_eq!(scale_for(Vec2::new(1280.0, 720.0)), SCALES.0);
        assert_eq!(scale_for(Vec2::new(3200.0, 1800.0)), 2.0);
        assert_eq!(scale_for(Vec2::new(3440.0, 900.0)), 1.0, "a wide window has more room, not larger words");
    }
}
