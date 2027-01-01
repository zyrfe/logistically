//! Notices: news that matters appears at the foot of the room on the left, stays a while
//! and fades. Pressing one goes to what it is about. The rest of the news waits, unsaid,
//! in the report of it (N).
use crate::{
    palette,
    reports::{Report, go_to, tone},
    shell::{Filling, Shell},
    sim::Sim,
    theme,
    ui::{Act, Press, Rest, plain},
};
use bevy::{
    picking::{events::PointerClick, hover::Hovered},
    prelude::*,
};
use logistically_sim::{NewsView, Weight};

/// Notices up at once; the oldest goes when another comes.
const MOST: usize = 4;
/// Real seconds a notice stays, by how much it matters, and how long it takes to fade.
const STAYS: f32 = 10.0;
const TROUBLE_STAYS: f32 = 25.0;
const FADES: f32 = 1.2;
const WIDTH: f32 = 520.0;
/// The band down the side of a notice, and the room its day takes, so that the words of one
/// under another line up.
const BAND: f32 = 3.0;
const DAY: f32 = 40.0;

#[derive(Component)]
struct Board;

#[derive(Component)]
struct Notice {
    text: String,
    until: f32,
    /// The colour of the band down its side: brass, or the colour of trouble.
    band: Color,
    /// How much of it is there to see, from all of it at 1 to none at 0.
    shown: f32,
}

impl Notice {
    fn edge(&self) -> BorderColor {
        BorderColor { left: self.band.with_alpha(self.shown), ..BorderColor::all(palette::EDGE.with_alpha(self.shown)) }
    }
}

/// Lines of the log already looked at, of which world.
#[derive(Resource, Default)]
struct Seen(Option<usize>);

/// The hanging of the notices, which the small map comes after.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Hung;

pub struct NoticesPlugin;

impl Plugin for NoticesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Seen>()
            // Under whatever else hangs on the left.
            .add_systems(PostStartup, spawn.in_set(Hung))
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, (put_up, take_down).chain().after(crate::sim::tick))
            .add_observer(pressed);
    }
}

fn spawn(mut commands: Commands, shell: Res<Shell>) {
    commands.spawn((
        Name::new("Notices"),
        Board,
        ChildOf(shell.left),
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            // Down at the foot, whatever is above.
            margin: UiRect::top(auto()),
            max_width: px(WIDTH),
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    ));
}

fn forget(mut commands: Commands, mut seen: ResMut<Seen>, notices: Query<Entity, With<Notice>>) {
    seen.0 = None;
    for notice in &notices {
        commands.entity(notice).despawn();
    }
}

fn put_up(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    board: Single<Entity, With<Board>>,
    mut notices: Query<(Entity, &mut Notice)>,
    mut seen: ResMut<Seen>,
) {
    let all = sim.log().len();
    // What had happened before the game was taken up is no news.
    let from = seen.0.unwrap_or(all).min(all);
    if seen.0 == Some(all) {
        return;
    }
    seen.0 = Some(all);
    let mut fresh: Vec<NewsView> = sim.news_since(from).into_iter().filter(|news| news.weight != Weight::Quiet).collect();
    // The same thing said again only keeps the notice there is.
    fresh.dedup_by(|a, b| a.text == b.text);
    fresh.drain(..fresh.len().saturating_sub(MOST));
    let now = time.elapsed_secs();
    let stays = |weight| if weight == Weight::Trouble { TROUBLE_STAYS } else { STAYS };
    let mut added = 0;
    for news in fresh {
        let text = plain(&news.text);
        if let Some((_, mut same)) = notices.iter_mut().find(|(_, notice)| notice.text == text) {
            same.until = now + stays(news.weight);
            continue;
        }
        added += 1;
        let ink = tone(news.weight).colour();
        let band = if news.weight == Weight::Trouble { ink } else { palette::BRASS };
        let act = go_to(news.about).unwrap_or(Act::Open(Filling::Report(Report::News)));
        let date = sim.calendar().date(news.time);
        let notice = Notice { text: text.clone(), until: now + stays(news.weight), band, shown: 1.0 };
        let edge = notice.edge();
        commands.spawn((
            notice,
            Press(act),
            Hovered::default(),
            Rest(palette::SOLID),
            theme::panel(),
            Node {
                column_gap: px(8),
                padding: UiRect::axes(px(10), px(6)),
                border: UiRect::all(px(theme::EDGE)).with_left(px(BAND)),
                ..theme::panel_node(Node::default())
            },
            ChildOf(*board),
            children![
                (
                    Text::new(format!("{} {}", date.day, date.month_name())),
                    theme::words(palette::SMALL),
                    TextColor(palette::QUIET),
                    TextLayout::no_wrap(),
                    Node { width: px(DAY), flex_shrink: 0.0, ..default() },
                    Pickable::IGNORE,
                ),
                (Text::new(text), theme::words(palette::SMALL), TextColor(ink), Pickable::IGNORE),
            ],
        ))
        .insert(edge);
    }
    let mut there: Vec<(f32, Entity)> = notices.iter().map(|(entity, notice)| (notice.until, entity)).collect();
    there.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, entity) in there.iter().take((there.len() + added).saturating_sub(MOST)) {
        commands.entity(*entity).despawn();
    }
}

fn take_down(
    mut commands: Commands,
    time: Res<Time>,
    mut notices: Query<(Entity, &mut Notice, &Hovered, &mut BackgroundColor, &mut BorderColor, &mut BoxShadow, &Children)>,
    mut inks: Query<&mut TextColor>,
) {
    let now = time.elapsed_secs();
    for (entity, mut notice, hovered, mut back, mut edge, mut shadow, children) in &mut notices {
        // One being read stays.
        if hovered.get() {
            notice.until = notice.until.max(now + FADES * 2.0);
        }
        let left = ((notice.until - now) / FADES).clamp(0.0, 1.0);
        if left <= 0.0 {
            commands.entity(entity).despawn();
        } else if left != notice.shown {
            for cast in &mut shadow.0 {
                let alpha = cast.color.alpha() * left / notice.shown;
                cast.color.set_alpha(alpha);
            }
            notice.shown = left;
            *edge = notice.edge();
            // Under the pointer it has the colour of a button that can be pressed.
            if !hovered.get() {
                back.0 = palette::SOLID.with_alpha(left);
            }
            for child in children {
                if let Ok(mut ink) = inks.get_mut(*child) {
                    ink.0.set_alpha(left);
                }
            }
        }
    }
}

/// A notice that has been pressed has been read.
fn pressed(click: On<PointerClick>, mut notices: Query<&mut Notice>) {
    if let Ok(mut notice) = notices.get_mut(click.entity) {
        notice.until = 0.0;
    }
}
