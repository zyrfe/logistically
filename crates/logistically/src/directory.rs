//! A list of every town and business on the map, for finding them on land this wide.
//! P shows and hides it; pressing a line picks the place, and its panel can take the
//! camera there.
use crate::{
    palette,
    sim::Sim,
    ui::{Act, Buttons, Pick, offer, panel, panel_node},
};
use bevy::prelude::*;
use logistically_sim::SiteRole;

/// Seconds between looks at the simulation.
const EVERY: f32 = 1.0;

#[derive(Component)]
struct Directory;

#[derive(Resource, Default)]
struct Shown {
    open: bool,
    next: f32,
}

pub struct DirectoryPlugin;

impl Plugin for DirectoryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shown>()
            .add_systems(Startup, spawn)
            .add_systems(crate::sim::Replaced, |mut shown: ResMut<Shown>| *shown = Shown::default())
            .add_systems(Update, list.after(crate::sim::tick));
    }
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Name::new("Directory"),
        Directory,
        GlobalZIndex(10),
        panel_node(Node {
            position_type: PositionType::Absolute,
            left: px(16),
            top: px(250),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            display: Display::None,
            ..default()
        }),
        panel(),
        children![
            (
                Text::new("Towns and businesses"),
                TextFont::from_font_size(16.0),
                TextColor(palette::PAPER),
            ),
            (
                Buttons::default(),
                Node { flex_direction: FlexDirection::Column, row_gap: px(4), align_items: AlignItems::FlexStart, ..default() },
            ),
        ],
    ));
}

fn list(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    sim: Res<Sim>,
    mut shown: ResMut<Shown>,
    mut panel: Single<&mut Node, With<Directory>>,
    children: Query<&Children, With<Directory>>,
    mut rows: Query<(Entity, &mut Buttons)>,
) {
    let now = time.elapsed_secs();
    let toggled = keys.just_pressed(KeyCode::KeyP);
    if toggled {
        shown.open = !shown.open;
    }
    let display = if shown.open { Display::Flex } else { Display::None };
    if panel.display != display {
        panel.display = display;
    }
    if !shown.open || !(toggled || now >= shown.next) {
        return;
    }
    shown.next = now + EVERY;
    let towns = sim.towns();
    let home = sim.land.home;
    let mut lines: Vec<(f64, String, Act)> = Vec::new();
    for site in sim.sites() {
        let away = site.at.distance(home) / 1000.0;
        let text = match site.role {
            SiteRole::Market(id) => {
                let Some(town) = towns.iter().find(|t| t.id == id) else {
                    continue;
                };
                let line = if town.station.is_some() { "on the line" } else { "off the line" };
                format!("{}: {:.0} people, {line}, {away:.0} km", town.name, town.population)
            }
            SiteRole::Works => format!("{}: {}, {}, {away:.0} km", site.name, site.what.to_lowercase(), site.state.to_lowercase()),
            SiteRole::Terminal(_) | SiteRole::Depot => continue,
        };
        lines.push((away, text, Act::Select(Pick::Site(site.id))));
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let wanted = lines.into_iter().map(|(_, text, act)| (text, act)).collect();
    let Some(row) = children.iter().flat_map(|c| c.iter()).find(|child| rows.contains(*child)) else {
        return;
    };
    if let Ok((entity, mut buttons)) = rows.get_mut(row) {
        offer(&mut commands, entity, &mut buttons, wanted);
    }
}
