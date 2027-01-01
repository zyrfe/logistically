//! The places on the map: towns and their buildings, works and prospects, terminals and
//! the depot, each with a caption that can be pressed to pick it.
//!
//! What stands where is read from the simulation a few times a second and the scene is
//! brought into line with it. L shows how each town's land is laid out in plots: whose
//! they are, what they are zoned for and which are built on; the plot under the pointer
//! is described along the bottom of the screen.
use crate::{
    camera::Rig,
    origin::{Pencil, Pose, flat, spot},
    palette,
    sim::Sim,
    tool::Cursor,
    ui::{Act, Pick, pinned},
};
use bevy::{
    math::{DVec2, DVec3},
    platform::collections::HashMap,
    prelude::*,
};
use logistically_assets::ModelLibrary;
use logistically_core::SiteId;
use logistically_land::World;
use logistically_sim::{SiteRole, SiteView, TownView, views::PlotView};

/// Seconds between looks at the simulation.
const EVERY: f32 = 0.4;
/// Captions are hidden farther from the camera than this, in metres, by what they name.
const TOWN_FAR: f32 = 70_000.0;
const WORKS_FAR: f32 = 30_000.0;
const TERMINAL_FAR: f32 = 12_000.0;
const DEPOT_FAR: f32 = 2_500.0;
/// Plots are outlined within this distance of where the camera looks, in metres.
const PLOTS_WITHIN: f64 = 5_000.0;
/// Metres from the centreline to the near edge of a platform or dock, and from there on
/// to the middle of the shed behind it.
const PLATFORM_OFFSET: f64 = 3.7;
const SHED_BEHIND: f64 = 14.0;
/// Metres between the middles of platform tiles, which is their length.
const TILE: f64 = 20.0;

/// A plot as the overlay draws it: its corners on the ground, and what to say of it.
pub struct Outline {
    corners: [DVec3; 4],
    centre: DVec2,
    half: DVec2,
    facing: DVec2,
    colour: Color,
    pub says: String,
}

impl Outline {
    fn holds(&self, point: DVec2) -> bool {
        let away = point - self.centre;
        let across = DVec2::new(-self.facing.y, self.facing.x);
        away.dot(self.facing).abs() <= self.half.y && away.dot(across).abs() <= self.half.x
    }
}

struct Standing {
    /// What is drawn there and the state it was drawn for.
    drawn: Vec<Entity>,
    caption: Entity,
    shows: (String, Option<&'static str>),
    /// For a terminal, whether its platform is on the far side from where it would
    /// first have been put.
    far_side: bool,
}

#[derive(Resource, Default)]
pub struct Places {
    sites: HashMap<SiteId, Standing>,
    /// Buildings on town plots, by plot, with what each is.
    buildings: HashMap<u32, (Entity, String)>,
    /// The footprints of prospects, to be outlined on the ground.
    prospects: Vec<[DVec3; 4]>,
    plots: Vec<Outline>,
    /// Whether the plots of towns are outlined.
    pub show_plots: bool,
    /// The plot under the pointer, as an index into the outlines.
    pub over_plot: Option<usize>,
    next: f32,
}

impl Places {
    /// What to say of the plot under the pointer, while plots are shown.
    pub fn plot_note(&self) -> Option<&str> {
        self.over_plot.and_then(|i| self.plots.get(i)).map(|plot| plot.says.as_str())
    }
}

pub struct PlacesPlugin;

impl Plugin for PlacesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Places>()
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, (keys, sync, point, outline).chain().after(crate::sim::tick));
    }
}

/// The world has been replaced: its towns, works and captions go.
fn forget(mut commands: Commands, mut places: ResMut<Places>) {
    let old = std::mem::take(&mut *places);
    let sites = old.sites.into_values().flat_map(|standing| {
        let caption = standing.caption;
        standing.drawn.into_iter().chain([caption])
    });
    for entity in sites.chain(old.buildings.into_values().map(|(entity, _)| entity)) {
        commands.entity(entity).despawn();
    }
}

fn keys(keys: Res<ButtonInput<KeyCode>>, mut acts: MessageReader<crate::ui::Act>, mut places: ResMut<Places>) {
    let asked = acts.read().filter(|act| **act == crate::ui::Act::Plots).count() % 2 == 1;
    if keys.just_pressed(KeyCode::KeyL) || asked {
        places.show_plots = !places.show_plots;
        places.next = 0.0;
    }
}

/// A point on the ground.
fn on_ground(world: &World, at: DVec2, lift: f32) -> DVec3 {
    spot(at, world.terrain.height_at(at.x, at.y) + lift)
}

/// Where a model stands on the ground with its front toward `facing`.
fn standing(world: &World, at: DVec2, facing: DVec2) -> Pose {
    Pose::at(on_ground(world, at, 0.0)).facing(flat(facing))
}

/// The corners of a rectangle on the ground, a little above it.
fn corners(world: &World, centre: DVec2, along: DVec2, half_along: f64, half_across: f64) -> [DVec3; 4] {
    let across = DVec2::new(-along.y, along.x);
    [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)]
        .map(|(a, b)| on_ground(world, centre + along * half_along * a + across * half_across * b, 0.6))
}

/// The model a town building is drawn with. Houses and shops come in two sizes, chosen
/// by plot so that a street is not all one house.
fn building_model(kind: &str, plot: u32) -> Option<&'static str> {
    let odd = plot.wrapping_mul(2_654_435_761) >> 28;
    Some(match kind {
        "House" if odd < 4 => "house_large",
        "House" => "house_small",
        "Shop" if odd < 5 => "hotel",
        "Shop" | "CompanyStore" => "store",
        "Church" => "church",
        "School" | "Hall" => "house_large",
        "Works" => "works_shed",
        "Bunkhouse" => "bunkhouse",
        "CompanyHouse" => "workers_cottage",
        // The depot is drawn where the company's track starts.
        _ => return None,
    })
}

/// Whether a terminal's platform and shed could stand on one side of its track: no
/// other track lies between the terminal's own and the back of the shed.
fn side_is_clear(world: &World, at: DVec2, side: DVec2) -> bool {
    // Looking from points further and further out, the nearest track should still be
    // the terminal's own, that far away.
    [6.0, 12.0, 18.0, PLATFORM_OFFSET + SHED_BEHIND + 6.0]
        .into_iter()
        .all(|out: f64| world.track_near(at + side * out, out).is_none_or(|near| near.distance > out - 2.5))
}

/// What a site's caption says, and the model that stands for it.
fn showing(site: &SiteView, town: Option<&TownView>) -> (String, Option<&'static str>) {
    match site.role {
        SiteRole::Market(_) => {
            let people = town.map_or(0.0, |t| t.population);
            (format!("{}  {}", site.name.trim_end_matches(" market"), crate::format::count(people)), None)
        }
        SiteRole::Depot => ("Company offices".into(), None),
        SiteRole::Terminal(_) => (format!("{} terminal", site.name.trim_end_matches(" terminal")), Some("freight_shed")),
        SiteRole::Works => match site.state.as_str() {
            "Prospect" => (format!("{} (prospect)", site.name), None),
            "Failed" => (format!("{} (failed)", site.name), None),
            "Building" => (format!("{} (building)", site.name), Some("crew_tent")),
            _ => (site.name.clone(), Some(site.model.unwrap_or("works_shed"))),
        },
    }
}

fn sync(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    models: Res<ModelLibrary>,
    rig: Res<Rig>,
    mut places: ResMut<Places>,
) {
    let _timed = crate::pace::Timed::new("places");
    let now = time.elapsed_secs();
    if now < places.next {
        return;
    }
    places.next = now + EVERY;
    let began = std::time::Instant::now();
    let world = &sim.land;
    let sites = sim.sites();
    let towns = sim.towns();

    places.prospects.clear();
    for site in &sites {
        let town = match site.role {
            SiteRole::Market(id) => towns.iter().find(|t| t.id == id),
            _ => None,
        };
        let shows = showing(site, town);
        let along = DVec2::from_angle(site.heading);
        if site.role == SiteRole::Works && shows.1.is_none() {
            places.prospects.push(corners(world, site.at, along, site.half_size.x, site.half_size.y));
        }
        // A terminal's platform and shed go on the side its town or works lies on, unless
        // other track has since been laid there (a loop round the station) and the far
        // side is clear.
        let across = DVec2::new(-along.y, along.x);
        let side = match site.role {
            SiteRole::Terminal(_) => {
                let toward = sites
                    .iter()
                    .filter(|s| s.id != site.id && s.served_by.is_some() && s.role != SiteRole::Depot)
                    .map(|s| s.at - site.at)
                    .min_by(|a, b| a.length().total_cmp(&b.length()));
                let wanted = if toward.is_some_and(|t| t.dot(across) < 0.0) { -across } else { across };
                if !side_is_clear(world, site.at, wanted) && side_is_clear(world, site.at, -wanted) { -wanted } else { wanted }
            }
            _ => across,
        };
        let far_side = side.dot(across) < 0.0;
        if places.sites.get(&site.id).is_some_and(|standing| standing.shows == shows && standing.far_side == far_side) {
            continue;
        }
        if let Some(old) = places.sites.remove(&site.id) {
            for entity in old.drawn {
                commands.entity(entity).despawn();
            }
            commands.entity(old.caption).despawn();
        }
        let mut drawn = Vec::new();
        let (height, far) = match site.role {
            SiteRole::Market(_) => (40.0, TOWN_FAR),
            SiteRole::Works => (24.0, WORKS_FAR),
            SiteRole::Terminal(_) => (14.0, TERMINAL_FAR),
            SiteRole::Depot => (12.0, DEPOT_FAR),
        };
        let mut caption_at = on_ground(world, site.at, height);
        match (site.role, shows.1) {
            (SiteRole::Terminal(_), Some(shed)) => {
                // The platform is on the chosen side, with the shed behind it.
                let in_town = match site.role {
                    SiteRole::Terminal(id) => sim.terminal_view(id).is_some_and(|t| t.town.is_some()),
                    _ => false,
                };
                let tile = if in_town { "platform" } else { "loading_dock" };
                for step in [-1.0, 0.0, 1.0] {
                    // Follow the track where it curves.
                    let guess = site.at + along * TILE * step;
                    let (centre, heading, level) = world.track_near(guess, 30.0).map_or(
                        (guess, site.heading, world.terrain.height_at(guess.x, guess.y)),
                        |p| (p.position, p.heading, p.height),
                    );
                    let forward = DVec2::from_angle(heading);
                    let out = if side.dot(DVec2::new(-forward.y, forward.x)) >= 0.0 {
                        DVec2::new(-forward.y, forward.x)
                    } else {
                        DVec2::new(forward.y, -forward.x)
                    };
                    // A tile's own track runs along its right, so it faces down the line
                    // with the track on that hand.
                    let facing = DVec2::new(-out.y, out.x);
                    let mut pose = standing(world, centre + out * PLATFORM_OFFSET, facing);
                    pose.at.y = f64::from(level);
                    drawn.push(models.spawn(&mut commands, tile, pose));
                }
                let shed_at = site.at + side * (PLATFORM_OFFSET + SHED_BEHIND);
                drawn.push(models.spawn(&mut commands, shed, standing(world, shed_at, -side)));
                caption_at = on_ground(world, shed_at, height);
            }
            (_, Some(model)) => {
                drawn.push(models.spawn(&mut commands, model, standing(world, site.at, across)));
            }
            (_, None) => {}
        }
        let caption = commands.spawn(pinned(&shows.0, caption_at, far, Act::Select(Pick::Site(site.id)))).id();
        places.sites.insert(site.id, Standing { drawn, caption, shows, far_side });
    }

    // Town buildings, and the plots they stand on.
    places.plots.clear();
    let mut seen: Vec<u32> = Vec::new();
    for town in &towns {
        for plot in &town.plots {
            // A country's towns have thousands between them.
            if places.show_plots && plot.centre.distance(rig.plan()) < PLOTS_WITHIN {
                places.plots.push(outline_of(world, town, plot));
            }
            let Some(kind) = &plot.building else {
                continue;
            };
            seen.push(plot.id.0);
            if places.buildings.get(&plot.id.0).is_some_and(|(_, was)| was == kind) {
                continue;
            }
            if let Some((old, _)) = places.buildings.remove(&plot.id.0) {
                commands.entity(old).despawn();
            }
            if let Some(model) = building_model(kind, plot.id.0) {
                let entity = models.spawn(&mut commands, model, standing(world, plot.centre, plot.facing));
                places.buildings.insert(plot.id.0, (entity, kind.clone()));
            }
        }
    }
    places.buildings.retain(|plot, (entity, _)| {
        let keep = seen.contains(plot);
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });
    trace!("the places looked over in {:.1} ms", began.elapsed().as_secs_f32() * 1000.0);
}

fn outline_of(world: &World, town: &TownView, plot: &PlotView) -> Outline {
    let colour = if plot.owned_by_player {
        palette::OURS
    } else if plot.building.is_some() {
        palette::BUILT_ON
    } else {
        match plot.zone.as_str() {
            "Residential" => palette::HOMES,
            "Commercial" => palette::TRADE,
            "Industrial" => palette::INDUSTRY,
            "Railway" => palette::FREE_END,
            _ => palette::CIVIC,
        }
    };
    let across = DVec2::new(-plot.facing.y, plot.facing.x);
    let what = match &plot.building {
        Some(kind) => format!("built on ({})", spaced(kind)),
        None => "vacant".into(),
    };
    let whose = if plot.owned_by_player { "   the company's" } else { "" };
    Outline {
        corners: corners(world, plot.centre, across, plot.frontage / 2.0, plot.depth / 2.0),
        centre: plot.centre,
        half: DVec2::new(plot.frontage / 2.0, plot.depth / 2.0),
        facing: plot.facing,
        colour,
        says: format!(
            "PLOT in {}: {} land, {:.0} x {:.0} m, {what}, assessed at {}{whose}",
            town.name,
            plot.zone.to_lowercase(),
            plot.frontage,
            plot.depth,
            plot.value
        ),
    }
}

/// "CompanyHouse" as "company house".
fn spaced(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// Finds the plot under the pointer, while plots are shown.
fn point(cursor: Res<Cursor>, mut places: ResMut<Places>) {
    let over = match (places.show_plots, cursor.ground) {
        (true, Some(ground)) => {
            places.plots.iter().position(|plot| plot.holds(ground.xz()))
        }
        _ => None,
    };
    if places.over_plot != over {
        places.over_plot = over;
    }
}

fn outline(mut pencil: Pencil, places: Res<Places>) {
    let square = |pencil: &mut Pencil, c: &[DVec3; 4], colour: Color| {
        pencil.strip([c[0], c[1], c[2], c[3], c[0]], colour);
    };
    for prospect in &places.prospects {
        square(&mut pencil, prospect, palette::PROSPECT);
    }
    if !places.show_plots {
        return;
    }
    for (i, plot) in places.plots.iter().enumerate() {
        let colour = if places.over_plot == Some(i) { palette::SELECTED } else { plot.colour };
        square(&mut pencil, &plot.corners, colour);
    }
}
