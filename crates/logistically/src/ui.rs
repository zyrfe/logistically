//! The pieces every panel is made of: panels, buttons that say what they do, labels
//! pinned to places in the world, and a flag for when the pointer is over any of them.
//!
//! A button does nothing itself. It carries an [`Act`], and pressing it sends that as a
//! message; whichever part of the game owns the thing acted on reads it. The command
//! line can send the same messages (`--do`), so a panel can be driven with no mouse.
use crate::{camera::MainCamera, palette, tool::Mode};
use bevy::{
    picking::{
        events::PointerClick,
        hover::{HoverMap, Hovered},
        pointer::PointerButton,
    },
    prelude::*,
};
use logistically_core::{SiteId, TownId, TrainId};
use logistically_land::{GangId, OutfitId, ProjectId};
use logistically_sim::{CutId, LoanId, ProposalId};

/// Something the player can point at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    Train(TrainId),
    /// A works, a town's market, a terminal or the depot.
    Site(SiteId),
    /// A construction project.
    Project(ProjectId),
}

/// The company's panel has more to say than fits at once: these are its pages.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Main,
    /// Money in and out, month by month and year by year.
    Books,
    /// What it owes and what the bank would lend.
    Credit,
    /// What towns offer for the line to reach them.
    Aid,
    /// Town lots it holds.
    Land,
    /// Its construction projects and gangs.
    Construction,
}

/// Something dear enough that the player is asked whether they mean it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Deed {
    BuyBusiness(SiteId),
    CompanyTown(SiteId),
    DiscardProject(ProjectId),
    DisbandGang(GangId),
    BuyOutfit(GangId, OutfitId),
}

/// Something the player asked for, by a button, a click on the world or the command
/// line.
#[derive(Message, Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Select(Pick),
    Deselect,
    /// Keep the camera on what is selected, or stop.
    Follow(bool),
    /// Move the camera to what is selected.
    Visit,
    /// Take up a tool, or put it down if it is the one in hand.
    Take(Mode),
    /// Offer a business its own rate for one of its needs, raised by this many per cent.
    OfferRate { site: SiteId, need: usize, raise: u8 },
    /// Take terms a business has put to the company.
    Accept(ProposalId),
    Ask(Deed),
    Do(Deed),
    Unask,
    /// Add a vehicle to the order form, by its place in the rules' list of stock.
    Want(usize),
    ClearOrder,
    PlaceOrder,
    /// Send a train to couple up wagons standing on their own.
    Collect(TrainId, CutId),
    /// Begin choosing the terminals a train calls at.
    Route(TrainId),
    RouteUndo,
    RouteDone,
    EndService(TrainId),
    MailContract,
    /// Turn the company's panel to a page.
    Page(Page),
    /// Borrow this many dollars from the bank; nothing means all it will lend.
    Borrow(Option<u32>),
    Repay(LoanId),
    /// Take up a town's offer of aid.
    AcceptAid(TownId),
    /// Put the company's vacant lots in a town on sale.
    ListLots(TownId),
    /// Something on a train's timetable page.
    Timetable(crate::timetable::Ask),
    /// Open, close or move the line diagram.
    Diagram(crate::diagram::Ask),
    /// Something about a construction project or a gang.
    Project(crate::projects::Ask),
}

/// A row of buttons that changes with what it is for. Put it on a `Node` and give it
/// what it should offer with [`offer`].
#[derive(Component, Default)]
pub struct Buttons(Vec<(String, Act)>);

/// Makes a row offer exactly these buttons, leaving it alone if it already does.
pub fn offer(commands: &mut Commands, row: Entity, buttons: &mut Buttons, wanted: Vec<(String, Act)>) {
    if buttons.0 == wanted {
        return;
    }
    commands.entity(row).despawn_children();
    for (label, act) in &wanted {
        commands.spawn((button(label, *act), ChildOf(row)));
    }
    buttons.0 = wanted;
}

/// Marks a caption pinned to the world, which is tinted apart from panel buttons.
#[derive(Component)]
pub struct Caption;

/// Pressing the entity that has this sends its act.
#[derive(Component, Clone, Copy)]
pub struct Press(pub Act);

/// True while the pointer is over a panel or a button, so that a click there is not
/// also taken as a click on the ground behind it.
#[derive(Resource, Default)]
pub struct PointerOnUi(pub bool);

/// A place in the world that a piece of interface stays above. Put it on a node made
/// with [`pinned`]; the node is hidden when the place is off screen or farther from
/// the camera than `far` metres.
#[derive(Component, Clone, Copy)]
pub struct Pin {
    pub at: Vec3,
    pub far: f32,
}

/// Text as the game's typeface can show it: it has no raised figures or long dashes,
/// which the simulation's own words use freely.
pub fn plain(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{b2}' => '2',
            '\u{b3}' => '3',
            '\u{2013}' | '\u{2014}' => '-',
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201c}' | '\u{201d}' => '"',
            other => other,
        })
        .collect()
}

/// The look of a panel: put it on a `Node`.
pub fn panel() -> impl Bundle {
    BackgroundColor(palette::SHADE)
}

/// The padding and corners panels share.
pub fn panel_node(extra: Node) -> Node {
    Node {
        padding: UiRect::axes(px(14), px(10)),
        border_radius: BorderRadius::all(px(6)),
        ..extra
    }
}

/// A button with a word or two on it.
pub fn button(label: &str, act: Act) -> impl Bundle {
    (
        Node {
            padding: UiRect::axes(px(12), px(6)),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BackgroundColor(palette::BUTTON),
        Hovered::default(),
        Press(act),
        children![(
            Text::new(label),
            TextFont::from_font_size(14.0),
            TextColor(palette::PAPER),
            Pickable::IGNORE,
        )],
    )
}

/// A small caption that stays above a place in the world. Pressing it sends `act`.
pub fn pinned(text: &str, at: Vec3, far: f32, act: Act) -> impl Bundle {
    (
        Pin { at, far },
        // A point with no size: the caption inside centres itself on it and sits above.
        Node {
            position_type: PositionType::Absolute,
            width: px(0),
            height: px(0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::FlexEnd,
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
        children![(
            Node {
                padding: UiRect::axes(px(7), px(2)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            BackgroundColor(palette::LABEL),
            Hovered::default(),
            Caption,
            Press(act),
            children![(
                Text::new(text),
                TextFont::from_font_size(13.0),
                TextColor(palette::PAPER),
                TextLayout::no_wrap(),
                Pickable::IGNORE,
            )],
        )],
    )
}

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Act>()
            .init_resource::<PointerOnUi>()
            .add_observer(press)
            .add_systems(PreUpdate, pointer_on_ui.after(bevy::picking::PickingSystems::Hover))
            .add_systems(Update, tint)
            .add_systems(PostUpdate, place_pins.after(TransformSystems::Propagate));
    }
}

fn press(mut click: On<PointerClick>, buttons: Query<&Press>, mut acts: MessageWriter<Act>) {
    if click.button != PointerButton::Primary {
        return;
    }
    if let Ok(Press(act)) = buttons.get(click.entity) {
        click.propagate(false);
        acts.write(*act);
    }
}

fn pointer_on_ui(hover: Res<HoverMap>, nodes: Query<(), With<Node>>, mut on_ui: ResMut<PointerOnUi>) {
    let over = hover.values().any(|hits| hits.keys().any(|entity| nodes.contains(*entity)));
    if on_ui.0 != over {
        on_ui.0 = over;
    }
}

fn tint(mut buttons: Query<(&Hovered, &mut BackgroundColor, Has<Caption>), (With<Press>, Changed<Hovered>)>) {
    for (hovered, mut colour, caption) in &mut buttons {
        colour.0 = match (hovered.get(), caption) {
            (true, _) => palette::BUTTON_LIT,
            (false, true) => palette::LABEL,
            (false, false) => palette::BUTTON,
        };
    }
}

fn place_pins(
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut pins: Query<(&Pin, &mut Node, &mut Visibility)>,
) {
    let (camera, eye) = *camera;
    for (pin, mut node, mut visibility) in &mut pins {
        let near = eye.translation().distance(pin.at) <= pin.far;
        let place = camera.world_to_viewport(eye, pin.at).ok().filter(|_| near);
        let show = if place.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        if *visibility != show {
            *visibility = show;
        }
        if let Some(place) = place {
            let (left, top) = (px(place.x.round()), px(place.y.round()));
            if node.left != left || node.top != top {
                node.left = left;
                node.top = top;
            }
        }
    }
}
