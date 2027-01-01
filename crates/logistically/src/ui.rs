//! The pieces every panel is made of: panels, buttons that say what they do, labels
//! pinned to places in the world, and a flag for when the pointer is over any of them.
//!
//! A button does nothing itself. It carries an [`Act`], and pressing it sends that as a
//! message; whichever part of the game owns the thing acted on reads it. The command
//! line can send the same messages (`--do`), so a panel can be driven with no mouse.
use crate::{camera::MainCamera, palette, theme, tool::Mode};
use bevy::{
    math::DVec3,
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
    /// So many company houses beside a works.
    CompanyTown(SiteId, u32),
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
    /// Run the clock at a speed; asking to pause a paused clock sets it going again.
    Speed(crate::sim::Speed),
    /// Open a report, the map or the line diagram, or close it if it is the one open.
    Open(crate::shell::Filling),
    /// Something on the report that is open.
    Report(crate::reports::Ask),
    /// Something on the map.
    Map(crate::map::Ask),
    /// Select something and take the camera to it.
    GoTo(Pick),
    /// Take the camera to a point, in metres east and south.
    Look(f32, f32),
    /// Show the town lots on the ground, or stop.
    Plots,
    /// Make everything on the screen larger or smaller by a step; 0 for the usual size.
    Resize(i8),
    /// Something on the title screen or the game's own menu.
    Launcher(crate::launcher::Ask),
}

/// Said beside a button or a figure while the pointer rests on it.
#[derive(Component, Clone, PartialEq, Debug)]
pub struct Tip(pub String);

/// A button that can do nothing just now, and why. It is drawn grey, and pressing it
/// says why.
#[derive(Component, Clone, PartialEq, Debug)]
pub struct Off(pub String);

/// The colour a pressable thing goes back to when the pointer leaves it, if not a
/// button's own.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct Rest(pub Color);

/// Marks a button proper, with an edge of its own, and says how it stands: whether what
/// it is for is the thing in use now, and whether it is the one a panel leads with.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Knob {
    pub chosen: bool,
    pub lead: bool,
}

impl Knob {
    /// The colour of the words on it.
    pub fn ink(self, off: bool) -> Color {
        match (off, self.lead) {
            (true, _) => palette::FAINT,
            (false, true) => palette::ON_BRASS,
            (false, false) => palette::PAPER,
        }
    }

    /// What is behind its words, and its edge.
    fn colours(self, off: bool, hovered: bool) -> (Color, Color) {
        match (off, self.lead, self.chosen, hovered) {
            (true, ..) => (palette::BUTTON_OFF, palette::RULE),
            (_, true, _, true) => (palette::BRASS_LIT, palette::BRASS_LIT),
            (_, true, _, false) => (palette::BRASS, palette::BRASS),
            (_, _, true, true) => (palette::CHOSEN_LIT, palette::BRASS_LIT),
            (_, _, true, false) => (palette::CHOSEN, palette::BRASS),
            (_, _, false, true) => (palette::BUTTON_LIT, palette::EDGE),
            (_, _, false, false) => (palette::BUTTON, palette::BUTTON_EDGE),
        }
    }

    /// How it looks before the pointer has been near it.
    pub fn dress(self, off: bool) -> impl Bundle {
        let (ground, edge) = self.colours(off, false);
        (self, BackgroundColor(ground), BorderColor::all(edge), Hovered::default())
    }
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
    pub at: DVec3,
    pub far: f32,
}

/// True while the world is only a backdrop to the title screen: no caption is shown.
#[derive(Resource, Default)]
pub struct Veiled(pub bool);

/// Text on its way to a panel. The game's typefaces have the raised figures, long dashes
/// and degree sign that the simulation's own words use, so they pass as they are; this
/// is the one place to mend them if a face is ever chosen that has not.
pub fn plain(text: &str) -> String {
    text.to_string()
}

pub use crate::theme::{panel, panel_node};

/// A small caption that stays above a place in the world. Pressing it sends `act`.
pub fn pinned(text: &str, at: DVec3, far: f32, act: Act) -> impl Bundle {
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
                padding: UiRect::axes(px(8), px(1)),
                border_radius: BorderRadius::all(px(theme::CORNER)),
                ..default()
            },
            BackgroundColor(palette::LABEL),
            Hovered::default(),
            Caption,
            Press(act),
            children![(
                Text::new(text),
                theme::strong(palette::SMALL),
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
        theme::plugin(app);
        app.add_message::<Act>()
            .init_resource::<PointerOnUi>()
            .init_resource::<Veiled>()
            .add_observer(press)
            .add_systems(PreUpdate, pointer_on_ui.after(bevy::picking::PickingSystems::Hover))
            .add_systems(Update, tint)
            .add_systems(PostUpdate, place_pins.after(TransformSystems::Propagate));
    }
}

fn press(
    mut click: On<PointerClick>,
    time: Res<Time>,
    buttons: Query<(&Press, Option<&Off>)>,
    mut tool: ResMut<crate::tool::Tool>,
    mut acts: MessageWriter<Act>,
) {
    if click.button != PointerButton::Primary {
        return;
    }
    if let Ok((Press(act), off)) = buttons.get(click.entity) {
        click.propagate(false);
        match off {
            Some(Off(why)) => tool.say(why.clone(), time.elapsed_secs()),
            None => {
                acts.write(*act);
            }
        }
    }
}

fn pointer_on_ui(hover: Res<HoverMap>, nodes: Query<(), With<Node>>, mut on_ui: ResMut<PointerOnUi>) {
    let over = hover.values().any(|hits| hits.keys().any(|entity| nodes.contains(*entity)));
    if on_ui.0 != over {
        on_ui.0 = over;
    }
}

fn tint(
    mut buttons: Query<
        (&Hovered, &mut BackgroundColor, Option<&mut BorderColor>, Has<Caption>, Option<&Rest>, Has<Off>, Option<&Knob>),
        (With<Press>, Or<(Changed<Hovered>, Changed<Rest>, Changed<Knob>)>),
    >,
) {
    for (hovered, mut colour, edge, caption, rest, off, knob) in &mut buttons {
        if let Some(knob) = knob {
            let (ground, rim) = knob.colours(off, hovered.get());
            colour.0 = ground;
            if let Some(mut edge) = edge {
                *edge = BorderColor::all(rim);
            }
            continue;
        }
        colour.0 = match (hovered.get() && !off, caption, rest) {
            (true, true, _) => palette::CHOSEN_LIT,
            (true, ..) => palette::BUTTON_LIT,
            (false, _, Some(Rest(colour))) => *colour,
            (false, true, None) => palette::LABEL,
            (false, false, None) => palette::BUTTON,
        };
    }
}

/// Where a caption that stands on a point goes: above those already there that it would
/// cover, though never higher than a few of them.
fn clear_of(taken: &[Rect], foot: Vec2, size: Vec2) -> Rect {
    const PILE: usize = 3;
    let at = |up: f32| Rect::new(foot.x - size.x / 2.0, up - size.y, foot.x + size.x / 2.0, up);
    let mut spot = at(foot.y);
    for _ in 0..PILE {
        let Some(under) = taken.iter().find(|other| !other.intersect(spot).is_empty()) else { break };
        spot = at((under.min.y - 1.0).round());
    }
    spot
}

fn place_pins(
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    origin: Res<crate::origin::Origin>,
    veiled: Res<Veiled>,
    scale: Res<UiScale>,
    mut pins: Query<(Entity, &Pin, &mut Node, &mut Visibility, &Children)>,
    captions: Query<&ComputedNode, With<Caption>>,
    mut taken: Local<Vec<Rect>>,
) {
    let (camera, eye) = *camera;
    taken.clear();
    // Always in the same order, so that a caption does not change places with another.
    for (_, pin, mut node, mut visibility, children) in pins.iter_mut().sort_unstable::<Entity>() {
        let at = origin.shown(pin.at);
        let near = !veiled.0 && eye.translation().distance(at) <= pin.far;
        let place = camera.world_to_viewport(eye, at).ok().filter(|_| near);
        let show = if place.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        if *visibility != show {
            *visibility = show;
        }
        if let Some(place) = place {
            // Lengths of the interface are multiplied by its scale; places on the screen are not.
            let place = (place / scale.0).round();
            let size = children.iter().find_map(|c| captions.get(c).ok()).map_or(Vec2::ZERO, |c| c.size() * c.inverse_scale_factor());
            let spot = clear_of(&taken, place, size);
            taken.push(spot);
            let (left, top) = (px(place.x), px(spot.max.y));
            if node.left != left || node.top != top {
                node.left = left;
                node.top = top;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caption_goes_above_one_it_would_cover() {
        let size = Vec2::new(100.0, 20.0);
        let first = clear_of(&[], Vec2::new(200.0, 100.0), size);
        assert_eq!(first, Rect::new(150.0, 80.0, 250.0, 100.0));
        let second = clear_of(&[first], Vec2::new(230.0, 95.0), size);
        assert_eq!((second.min.x, second.max.y), (180.0, 79.0));
        let apart = clear_of(&[first, second], Vec2::new(400.0, 100.0), size);
        assert_eq!(apart.max.y, 100.0, "one that is clear stays where it belongs");
    }
}
