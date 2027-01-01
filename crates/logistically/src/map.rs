//! The map: the whole country or any part of it, with the line, its trains and the places
//! it serves. It opens on the company's own corner; the wheel or the buttons bring it
//! nearer and farther, dragging moves it, and a click takes the camera there. A small one
//! stays in the corner of the screen while nothing else is over it.
//!
//! A map is painted in layers, one over another ([`LAYERS`]), each a function of what
//! there is ([`Scene`]) to paint on a picture. Those that show the country at large are in
//! `map/country.rs`. To add one give [`Layer`] another name and put its function in the list: the button that shows and
//! hides it comes with it. The land itself takes longest to work out and never changes, so
//! it is worked out on threads of its own ([`Ground`]) and painted from what is ready.
use crate::{
    camera::Rig,
    founding::Founding,
    ground::{SnowAfar, SnowLine},
    country as country_picture, palette,
    diagram::Canvas,
    shell::{self, Filling, Open, Shell},
    sim::Sim,
    table::{self, Button, Part, Stack},
    ui::{Act, Pick, panel_node, plain},
};
use bevy::{
    asset::RenderAssetUsages,
    input::mouse::{AccumulatedMouseScroll, MouseScrollUnit},
    math::DVec2,
    picking::{
        PickingSystems,
        events::{PointerClick, PointerDrag, PointerDragStart},
        hover::HoverMap,
        pointer::PointerButton,
    },
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    ui::RelativeCursorPosition,
};
use logistically_land::{CELL, EdgeState, Terrain, WORLD_HALF, Woodland};
use country::Label;
use logistically_sim::{ClosureView, SiteRole, SiteView, TownView};
use std::sync::{Arc, Mutex, mpsc};

mod country;
mod forest;
pub mod portrait;
pub mod surveying;

// ---- Sizes and colours -----------------------------------------------------------------

/// The small map, in points, and the least country it takes in, in metres. Past that it
/// takes in so many times the camera's distance.
const SMALL: Vec2 = Vec2::new(236.0, 168.0);
const SMALL_LEAST: f64 = 24_000.0;
const SMALL_SHARE: f64 = 7.0;
/// The nearest the map comes, in metres across it.
const NEAREST: f64 = 3_000.0;
/// The least the map opens on, and the room it leaves round the line.
const OPENS_ON: f64 = 40_000.0;
const ROOM: f64 = 1.5;
/// How much nearer one press of a button or notch of the wheel brings it.
const STEP: f64 = 1.5;
const NOTCH: f64 = 1.18;
/// Seconds between looks at the simulation, for the large map and the small.
const EVERY: f32 = 0.5;
/// Seconds between paintings of the small map while the camera moves under it.
const FOLLOW_EVERY: f32 = 0.2;
/// Points between two heights looked at: roughly at first, and then finely.
const ROUGH: f32 = 8.0;
const FINE: f32 = 1.5;
/// How much more land is worked out than is shown, each side, as a share of it, so that
/// there is some ready when the map is moved.
const SPARE: f64 = 0.25;
/// How far relief is stood up: more over a wide map, where slopes would not show.
const STOOD_UP: f32 = 2.5;
const LAND_LIT: f32 = 0.85;
/// Seconds at least between two workings out of the same part of the country because its
/// forest has changed.
const WOODS_EVERY: f32 = 3.0;

/// Points from the map's corner to its scale bar.
const SCALE_IN: f32 = 10.0;

const UNKNOWN: [f32; 3] = palette::CHART;
const TRACK: [f32; 3] = [0.10, 0.08, 0.08];
const TRACK_EDGE: [f32; 3] = [0.98, 0.95, 0.88];
const BUILDING: [f32; 3] = [1.0, 0.42, 0.05];
const SHUT: [f32; 3] = [0.88, 0.10, 0.12];
const SLOWED: [f32; 3] = [1.0, 0.62, 0.10];
const PLANNED: [f32; 3] = [0.15, 0.35, 0.85];
const TOWN: [f32; 3] = [0.80, 0.12, 0.10];
const WORKS: [f32; 3] = [0.32, 0.14, 0.45];
const STATION: [f32; 3] = [0.98, 0.95, 0.88];
const TRAIN: [f32; 3] = [1.0, 0.85, 0.10];
const EYE: [f32; 3] = [1.0, 1.0, 1.0];
const INK: [f32; 3] = [0.08, 0.07, 0.06];

// ---- What is shown ---------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Relief,
    /// What grows on it, and what has been cleared and cut.
    Forest,
    /// How far the land is taken up, and near to, the lots and who has them.
    Settled,
    Snow,
    Water,
    Provinces,
    Roads,
    Settlements,
    Line,
    Building,
    Places,
    Names,
}

/// Something asked of the map.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    /// Show a layer, or leave it out.
    Toggle(Layer),
    /// Nearer or farther.
    Nearer(bool),
    /// Show the company's line, the camera's place, or the whole country.
    Company,
    Here,
    Whole,
}

type Painter = fn(&Scene, &mut Canvas);

/// Every layer from the lowest up, with the word on its button.
const LAYERS: [(Layer, &str, Painter); 12] = [
    (Layer::Relief, "Relief", paint_relief),
    (Layer::Forest, "Forest", forest::paint),
    (Layer::Settled, "Land and lots", |scene, canvas| {
        country::paint_settled(scene, canvas);
        country::paint_lots(scene, canvas);
    }),
    (Layer::Snow, "Snow", paint_snow),
    (Layer::Water, "Water", |scene, canvas| {
        country::paint_water(scene, canvas);
        country::paint_drawn(scene, canvas);
    }),
    (Layer::Provinces, "Provinces", country::paint_borders),
    (Layer::Roads, "Roads", country::paint_roads),
    (Layer::Settlements, "Country towns", country::paint_settlements),
    (Layer::Building, "Under construction", paint_building),
    (Layer::Line, "Track and trains", paint_line),
    (Layer::Places, "Towns and works", paint_places),
    // Written over the picture by `name_places`, not painted.
    (Layer::Names, "Names", |_, _| {}),
];

/// Left out until they are asked for: the forest is painted over all of the plain map.
const HIDDEN: [Layer; 1] = [Layer::Forest];

/// The part of the country a map shows.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Frame {
    middle: DVec2,
    /// Metres from its left side to its right.
    across: f64,
}

impl Frame {
    /// Metres to a pixel of a picture this wide.
    fn grain(&self, size: Vec2) -> f64 {
        self.across / f64::from(size.x.max(1.0))
    }

    fn to_picture(self, at: DVec2, size: Vec2) -> Vec2 {
        ((at - self.middle) / self.grain(size)).as_vec2() + size / 2.0
    }

    fn to_ground(self, at: Vec2, size: Vec2) -> DVec2 {
        self.middle + (at - size / 2.0).as_dvec2() * self.grain(size)
    }

    /// Kept within the country, and no nearer than there is anything to see.
    fn fitted(self) -> Frame {
        let across = self.across.clamp(NEAREST, 2.2 * WORLD_HALF);
        let most = (WORLD_HALF - across / 2.0).max(0.0);
        Frame { middle: self.middle.clamp(DVec2::splat(-most), DVec2::splat(most)), across }
    }
}

/// The large map's state.
#[derive(Resource)]
struct Atlas {
    /// The country made ready for painting, and the lots round where the map is.
    chart: Option<country::Chart>,
    lots: Option<country::Lots>,
    /// The rivers round there with every bend they have.
    rivers: Option<country::Rivers>,
    /// None until it is first opened.
    frame: Option<Frame>,
    hidden: Vec<Layer>,
    /// The middle when the map was taken hold of.
    held: Option<DVec2>,
    /// It has been dragged since the button went down, so letting go is no click.
    dragged: bool,
}

impl Default for Atlas {
    fn default() -> Atlas {
        Atlas { chart: None, lots: None, rivers: None, frame: None, hidden: HIDDEN.to_vec(), held: None, dragged: false }
    }
}

// ---- The land --------------------------------------------------------------------------

/// Heights over part of the country, and the colours they are painted with.
struct Ground {
    /// The north-west corner, and metres from one height to the next.
    corner: DVec2,
    step: f64,
    wide: usize,
    high: usize,
    heights: Vec<f32>,
    colours: Vec<[f32; 3]>,
    growth: forest::Growth,
}

/// How many threads work out the land.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).div_ceil(2)
}

impl Ground {
    /// From the land as it was before anybody dug, and the forest as it is now.
    fn work_out(land: &Terrain, woods: &Woodland, corner: DVec2, step: f64, wide: usize, high: usize) -> Ground {
        let mut heights = vec![0.0; wide * high];
        let threads = threads();
        std::thread::scope(|scope| {
            for (part, band) in heights.chunks_mut(high.div_ceil(threads) * wide).enumerate() {
                let first = part * high.div_ceil(threads);
                scope.spawn(move || {
                    for (i, height) in band.iter_mut().enumerate() {
                        let at = corner + DVec2::new((i % wide) as f64, (first + i / wide) as f64) * step;
                        let sample = (at / f64::from(CELL)).round().as_ivec2();
                        *height = land.untouched_sample(sample.x, sample.y);
                    }
                });
            }
        });
        let stood = STOOD_UP * (step as f32 / 20.0).max(1.0).powf(0.45);
        let (mut colours, light): (Vec<[f32; 3]>, Vec<f32>) = (0..wide * high)
            .map(|i| {
                let (col, row) = (i % wide, i / wide);
                let height = heights[i];
                if height <= 0.0 {
                    return (shown(country_picture::tint(height, &country_picture::SEA)), LAND_LIT);
                }
                // Lit from the north-west.
                let west = heights[i - usize::from(col > 0)];
                let north = heights[i - if row > 0 { wide } else { 0 }];
                let slope = (2.0 * height - west - north) / step as f32 * stood;
                let light = (LAND_LIT + slope * 0.9).clamp(0.45, 1.25);
                (shown(country_picture::tint(height, &country_picture::LAND) * light), light)
            })
            .unzip();
        let growth = forest::Growth::work_out(woods, corner, step, wide, &heights, &light, &mut colours);
        Ground { corner, step, wide, high, heights, colours, growth }
    }

    fn at(&self, at: DVec2) -> Option<usize> {
        let cell = (at - self.corner) / self.step;
        let (col, row) = (cell.x.round(), cell.y.round());
        (col >= 0.0 && row >= 0.0 && col < self.wide as f64 && row < self.high as f64)
            .then(|| row as usize * self.wide + col as usize)
    }

    fn covers(&self, frame: Frame, size: Vec2) -> bool {
        [Vec2::ZERO, size].into_iter().all(|corner| self.at(frame.to_ground(corner, size)).is_some())
    }
}

/// A linear colour as sRGB.
fn shown(linear: Vec3) -> [f32; 3] {
    linear.to_array().map(|v| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    })
}

/// One map on the screen: its picture, and what it was painted from.
#[derive(Component)]
struct Pane {
    small: bool,
    ground: Option<Arc<Ground>>,
    /// The land being worked out, and what it was asked for.
    coming: Option<(Frame, Mutex<mpsc::Receiver<Ground>>)>,
    /// What the ground there is was asked for, once it is as fine as it gets.
    settled: Option<Frame>,
    /// The forest's own count of its changes when the land was last asked for, and when that
    /// was.
    woods: (u64, f32),
    painted: Option<(Frame, Vec2)>,
    /// Whether it has a picture of its own yet, and not the engine's blank one.
    begun: bool,
    next: f32,
    /// When it may next be painted for having moved.
    follows: f32,
}

impl Pane {
    fn new(small: bool) -> Pane {
        Pane { small, ground: None, coming: None, settled: None, woods: (0, 0.0), painted: None, begun: false, next: 0.0, follows: 0.0 }
    }

    /// Has the land for a frame worked out, unless what there is will do. Says whether
    /// there is more of it than there was.
    fn survey(&mut self, sim: &Sim, frame: Frame, size: Vec2, scale: f32, now: f32) -> bool {
        let mut more = false;
        let mut done = false;
        if let Some((asked, coming)) = &self.coming {
            let coming = coming.lock().unwrap_or_else(|broken| broken.into_inner());
            loop {
                match coming.try_recv() {
                    Ok(ground) => {
                        self.ground = Some(Arc::new(ground));
                        more = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.settled = Some(*asked);
                        done = true;
                        break;
                    }
                }
            }
        }
        if done {
            self.coming = None;
        }
        let will_do = |asked: Frame, ground: &Ground| {
            ground.covers(frame, size) && (0.7..1.4).contains(&(asked.across / frame.across))
        };
        let settled = match (&self.settled, &self.ground) {
            (Some(asked), Some(ground)) => will_do(*asked, ground),
            _ => false,
        };
        let revision = sim.land.cover.revision();
        let grown = revision != self.woods.0 && now - self.woods.1 >= WOODS_EVERY;
        // One at a time: what is asked for next begins when this is done.
        if self.coming.is_some() || (settled && !grown) {
            return more;
        }
        self.woods = (revision, now);
        let (send, coming) = mpsc::channel();
        let grain = frame.grain(size) * f64::from(scale);
        let whole = size.as_dvec2() / f64::from(scale) * (1.0 + 2.0 * SPARE);
        let (land, woods) = (sim.land.terrain.untouched(), sim.land.cover.woodland().clone());
        // What is there already, and only its forest is out of date, stays until the fine one.
        let passes: &[f32] = if settled { &[FINE] } else { &[ROUGH, FINE] };
        std::thread::spawn(move || {
            for &fineness in passes {
                let step = grain * f64::from(fineness);
                let cells = (whole / f64::from(fineness)).ceil() + 1.0;
                let corner = frame.middle - cells * step / 2.0;
                let ground = Ground::work_out(&land, &woods, corner, step, cells.x as usize, cells.y as usize);
                if send.send(ground).is_err() {
                    return;
                }
            }
        });
        self.coming = Some((frame, Mutex::new(coming)));
        more
    }
}

// ---- Painting --------------------------------------------------------------------------

struct Scene<'a> {
    /// None for a country nobody has begun to play.
    sim: Option<&'a Sim>,
    ground: Option<&'a Ground>,
    sites: &'a [SiteView],
    towns: &'a [TownView],
    chart: Option<&'a country::Chart>,
    lots: &'a [logistically_sim::LotLandView],
    /// The rivers from near by, in place of the chart's.
    rivers: Option<&'a country::Rivers>,
    /// Where snow lies, as the ground is drawn with it: the country's lines, the camera's
    /// own, and where the camera looks.
    snow: Option<(&'a SnowAfar, SnowLine, DVec2)>,
    frame: Frame,
    size: Vec2,
    /// Pixels to a point.
    scale: f32,
    small: bool,
    /// Whether the forest is shown, and with it what has been cleared for farms.
    forest: bool,
}

impl Scene<'_> {
    fn place(&self, at: DVec2) -> Vec2 {
        self.frame.to_picture(at, self.size)
    }

    fn in_sight(&self, at: Vec2) -> bool {
        at.cmpge(Vec2::splat(-20.0)).all() && at.cmple(self.size + 20.0).all()
    }

    fn dot(&self, canvas: &mut Canvas, at: Vec2, points: f32, colour: [f32; 3]) {
        if self.in_sight(at) {
            canvas.path(&[at - Vec2::X * 0.01, at + Vec2::X * 0.01], points * self.scale, colour, None);
        }
    }

    fn square(&self, canvas: &mut Canvas, at: Vec2, points: f32, colour: [f32; 3]) {
        if self.in_sight(at) {
            let half = Vec2::splat(points * self.scale / 2.0);
            canvas.block(at - half, at + half, colour, 1.0);
        }
    }
}

fn paint_relief(scene: &Scene, canvas: &mut Canvas) {
    let Some(ground) = scene.ground else { return };
    each_pixel(scene, canvas, ground, |canvas, x, y, cell| canvas.blend(x, y, ground.colours[cell].map(|c| c * 255.0), 1.0));
}

fn each_pixel(scene: &Scene, canvas: &mut Canvas, ground: &Ground, mut paint: impl FnMut(&mut Canvas, usize, usize, usize)) {
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let at = scene.frame.to_ground(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), scene.size);
            if at.abs().max_element() <= WORLD_HALF
                && let Some(cell) = ground.at(at)
            {
                paint(canvas, x, y, cell);
            }
        }
    }
}

/// Snow lies above a height that changes slowly across the country: it is taken at a few
/// points and drawn between them. The heights are those the ground itself is drawn with,
/// which are worked out elsewhere and as time allows: asking the climate here, each time
/// the map moves, held the whole game up while it reckoned a winter for new country.
fn paint_snow(scene: &Scene, canvas: &mut Canvas) {
    const POINTS: usize = 6;
    let (Some(ground), Some((afar, near, eye))) = (scene.ground, scene.snow) else { return };
    let lines: Vec<f32> = (0..(POINTS + 1) * (POINTS + 1))
        .map(|i| {
            let share = Vec2::new((i % (POINTS + 1)) as f32, (i / (POINTS + 1)) as f32) / POINTS as f32;
            afar.line_at(scene.frame.to_ground(share * scene.size, scene.size), eye, near)
        })
        .collect();
    let white = palette::SNOW.map(|c| c * 255.0);
    each_pixel(scene, canvas, ground, |canvas, x, y, cell| {
        let at = Vec2::new(x as f32, y as f32) / scene.size * POINTS as f32;
        let (col, row) = ((at.x as usize).min(POINTS - 1), (at.y as usize).min(POINTS - 1));
        let corner = |dx: usize, dy: usize| lines[(row + dy) * (POINTS + 1) + col + dx];
        let share = at - Vec2::new(col as f32, row as f32);
        let line = corner(0, 0).lerp(corner(1, 0), share.x).lerp(corner(0, 1).lerp(corner(1, 1), share.x), share.y);
        let height = ground.heights[cell];
        if height > 0.0 && height > line {
            canvas.blend(x, y, white, 0.72);
        }
    });
}

/// Every piece of track in a state, as points on the picture.
fn pieces(scene: &Scene, wanted: impl Fn(&EdgeState) -> bool) -> Vec<Vec<Vec2>> {
    let grain = scene.frame.grain(scene.size);
    scene
        .sim
        .into_iter()
        .flat_map(|sim| sim.land.track.edges())
        .filter(|(_, edge)| wanted(&edge.state))
        .filter_map(|(_, edge)| {
            let length = edge.segment.length;
            // A point every few pixels is as round as a curve looks.
            let parts = (length / (grain * 6.0)).ceil().clamp(1.0, 40.0) as usize;
            let points: Vec<Vec2> =
                (0..=parts).map(|i| scene.place(edge.segment.point(length * i as f64 / parts as f64))).collect();
            points.iter().any(|at| scene.in_sight(*at)).then_some(points)
        })
        .collect()
}

fn paint_building(scene: &Scene, canvas: &mut Canvas) {
    let wide = if scene.small { 2.0 } else { 3.0 } * scene.scale;
    for points in pieces(scene, |state| *state == EdgeState::Planned) {
        canvas.path(&points, wide, PLANNED, Some((6.0, 4.0)));
    }
    for points in pieces(scene, |state| matches!(state, EdgeState::Building { .. })) {
        canvas.path(&points, wide, BUILDING, None);
    }
}

fn paint_line(scene: &Scene, canvas: &mut Canvas) {
    let wide = if scene.small { 1.6 } else { 2.4 } * scene.scale;
    let open = pieces(scene, |state| *state == EdgeState::Open);
    for points in &open {
        canvas.path(points, wide + 2.4 * scene.scale, TRACK_EDGE, None);
    }
    for points in &open {
        canvas.path(points, wide, TRACK, None);
    }
    paint_closures(scene, canvas, wide);
    if scene.small {
        return;
    }
    let Some(sim) = scene.sim else { return };
    let railway = &sim.line.railway;
    let heads: Vec<_> =
        sim.trains().iter().filter_map(|train| railway.train_vehicles(train.id)?.first().copied()).collect();
    for (vehicle, at, _) in sim.line.vehicles(&sim.land) {
        if heads.contains(&vehicle) {
            let at = scene.place(at.xz());
            scene.dot(canvas, at, 11.0, INK);
            scene.dot(canvas, at, 8.0, TRAIN);
        }
    }
}

/// Track that is shut in red, and track that is only slowed in amber.
fn paint_closures(scene: &Scene, canvas: &mut Canvas, wide: f32) {
    let Some(sim) = scene.sim else { return };
    for closure in sim.closures() {
        let colour = if closure.limit.is_some() { SLOWED } else { SHUT };
        for (edge, from, to) in &closure.reaches {
            let Some(edge) = sim.land.track.edge(*edge) else { continue };
            let points: Vec<Vec2> =
                (0..=12).map(|i| scene.place(edge.segment.point(from + (to - from) * f64::from(i) / 12.0))).collect();
            canvas.path(&points, wide + 2.0 * scene.scale, colour, None);
        }
        // From far off the stretch itself is too short to see.
        // A cross, since the towns are red dots.
        let at = scene.place(closure.at);
        if scene.in_sight(at) {
            let arm = if scene.small { 4.0 } else { 7.0 } * scene.scale;
            for (wide, colour) in [(6.0, INK), (3.0, colour)] {
                for way in [Vec2::ONE, Vec2::new(1.0, -1.0)] {
                    canvas.path(&[at - way * arm, at + way * arm], wide * scene.scale, colour, None);
                }
            }
        }
    }
}

fn paint_places(scene: &Scene, canvas: &mut Canvas) {
    let share = if scene.small { 0.6 } else { 1.0 };
    for site in scene.sites {
        let at = scene.place(site.at);
        match site.role {
            SiteRole::Market(town) => {
                let people = scene.towns.iter().find(|t| t.id == town).map_or(0.0, |t| t.population);
                let points = town_size(people) * share;
                scene.dot(canvas, at, points + 3.0, INK);
                scene.dot(canvas, at, points, TOWN);
            }
            SiteRole::Works => {
                scene.square(canvas, at, 9.0 * share, INK);
                scene.square(canvas, at, 6.5 * share, WORKS);
            }
            SiteRole::Terminal(_) if !scene.small => {
                scene.dot(canvas, at, 9.0, INK);
                scene.dot(canvas, at, 6.0, STATION);
            }
            SiteRole::Terminal(_) | SiteRole::Depot => {}
        }
    }
}

/// Points across a town's dot, by its people.
fn town_size(people: f64) -> f32 {
    (5.0 + (people / 60.0).sqrt() as f32).min(16.0)
}

/// Where the camera is, over everything.
fn paint_eye(scene: &Scene, canvas: &mut Canvas, at: DVec2) {
    let at = scene.place(at);
    let (near, far) = (5.0 * scene.scale, 11.0 * scene.scale);
    for way in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
        if scene.in_sight(at) {
            canvas.path(&[at + way * near, at + way * far], 4.0 * scene.scale, INK, None);
            canvas.path(&[at + way * near, at + way * far], 2.0 * scene.scale, EYE, None);
        }
    }
}

// ---- The panels ------------------------------------------------------------------------

#[derive(Component)]
struct Panel;

#[derive(Component)]
struct Corner;

#[derive(Component)]
struct Controls;

/// What is under the pointer, or what the colours mean.
#[derive(Component)]
struct Told;

const LEGEND: &str = "Click to go there, drag to move, wheel to come nearer. Track is black where it is open, red or amber at a cross where it is shut or slowed, orange being built, blue planned. Red dots are towns within the company's reach, purple squares works, white dots stations, yellow trains.";

/// Holds the names written over the large map.
#[derive(Component)]
struct Names;

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Atlas>()
            .add_systems(Startup, spawn)
            // The small map is the last thing in the corner.
            .add_systems(PostStartup, spawn_small.after(crate::notices::Hung))
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(PreUpdate, by_wheel.after(PickingSystems::Hover).before(shell::wheel))
            .add_systems(Update, (asked, show, read_out).chain().after(crate::sim::tick))
            .add_observer(click)
            .add_observer(take_hold)
            .add_observer(drag);
    }
}

fn forget(mut atlas: ResMut<Atlas>, mut panes: Query<&mut Pane>) {
    *atlas = Atlas::default();
    for mut pane in &mut panes {
        *pane = Pane::new(pane.small);
    }
}

fn whole() -> Node {
    Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() }
}

fn spawn(mut commands: Commands, shell: Res<Shell>) {
    commands.spawn((
        Name::new("Map"),
        Panel,
        ChildOf(shell.left),
        panel_node(Node {
            width: percent(100),
            flex_grow: 1.0,
            flex_basis: px(0),
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            display: Display::None,
            ..default()
        }),
        crate::ui::panel(),
        children![
            (
                Controls,
                Stack::default(),
                table::column(),
            ),
            (
                Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), overflow: Overflow::clip(), ..default() },
                children![
                    (Pane::new(false), ImageNode::default(), RelativeCursorPosition::default(), whole()),
                    (Names, whole(), Pickable::IGNORE),
                ],
            ),
            (
                Told,
                Text::new(""),
                TextFont::from_font_size(palette::TINY),
                TextColor(palette::QUIET),
                Node { flex_shrink: 0.0, ..default() },
            ),
        ],
    ));
}

fn spawn_small(mut commands: Commands, shell: Res<Shell>) {
    commands.spawn((
        Name::new("Small map"),
        Corner,
        ChildOf(shell.left),
        Node {
            width: px(SMALL.x),
            height: px(SMALL.y),
            flex_shrink: 0.0,
            border: UiRect::all(px(2)),
            ..default()
        },
        BorderColor::all(palette::EDGE),
        children![(Pane::new(true), ImageNode::default(), RelativeCursorPosition::default(), whole())],
    ));
}

/// Takes in the whole of the company's line and where it began, with room round it.
fn company_frame(sim: &Sim, size: Vec2) -> Frame {
    let mut least = sim.land.home;
    let mut most = sim.land.home;
    for (_, edge) in sim.land.track.edges() {
        for at in [edge.segment.point(0.0), edge.segment.end()] {
            least = least.min(at);
            most = most.max(at);
        }
    }
    let span = most - least;
    let shape = f64::from(size.x.max(1.0) / size.y.max(1.0));
    Frame { middle: (least + most) / 2.0, across: (span.x.max(span.y * shape) * ROOM).max(OPENS_ON) }.fitted()
}

fn asked(
    mut acts: MessageReader<Act>,
    sim: Res<Sim>,
    rig: Res<Rig>,
    mut atlas: ResMut<Atlas>,
    panes: Query<(&Pane, &ComputedNode)>,
) {
    let size = panes.iter().find(|(pane, _)| !pane.small).map_or(Vec2::ONE, |(_, node)| node.size);
    for act in acts.read() {
        let Act::Map(ask) = act else { continue };
        let frame = atlas.frame.unwrap_or_else(|| company_frame(&sim, size));
        atlas.frame = Some(match ask {
            Ask::Toggle(layer) => {
                if atlas.hidden.contains(layer) {
                    atlas.hidden.retain(|hidden| hidden != layer);
                } else {
                    atlas.hidden.push(*layer);
                }
                frame
            }
            Ask::Nearer(nearer) => {
                Frame { across: if *nearer { frame.across / STEP } else { frame.across * STEP }, ..frame }.fitted()
            }
            Ask::Company => company_frame(&sim, size),
            Ask::Here => Frame { middle: rig.plan(), ..frame }.fitted(),
            Ask::Whole => {
                let shape = f64::from((size.x / size.y.max(1.0)).max(1.0));
                Frame { middle: DVec2::ZERO, across: 2.0 * WORLD_HALF * shape }
            }
        });
    }
}

/// The wheel over the large map brings the place under the pointer nearer.
fn by_wheel(
    turned: Res<AccumulatedMouseScroll>,
    hover: Res<HoverMap>,
    panes: Query<(&Pane, &ComputedNode, &RelativeCursorPosition)>,
    mut atlas: ResMut<Atlas>,
) {
    if turned.delta.y == 0.0 {
        return;
    }
    let notches = match turned.unit {
        MouseScrollUnit::Line => turned.delta.y,
        MouseScrollUnit::Pixel => turned.delta.y / 40.0,
    };
    for entity in hover.values().flat_map(|hits| hits.keys()) {
        if let Ok((pane, node, cursor)) = panes.get(*entity)
            && !pane.small
            && let (Some(frame), Some(at)) = (atlas.frame, cursor.normalized)
        {
            let at = (at + 0.5) * node.size;
            let under = frame.to_ground(at, node.size);
            let nearer = Frame { across: frame.across * NOTCH.powf(-f64::from(notches)), ..frame }.fitted();
            let slid = under - nearer.to_ground(at, node.size);
            atlas.frame = Some(Frame { middle: nearer.middle + slid, ..nearer }.fitted());
            return;
        }
    }
}

fn take_hold(start: On<PointerDragStart>, panes: Query<&Pane>, mut atlas: ResMut<Atlas>) {
    if panes.get(start.entity).is_ok_and(|pane| !pane.small) {
        atlas.held = atlas.frame.map(|frame| frame.middle);
    }
}

fn drag(drag: On<PointerDrag>, panes: Query<(&Pane, &ComputedNode)>, mut atlas: ResMut<Atlas>) {
    // The pointer's own shaking is no drag.
    const LEAST: f32 = 4.0;
    if let Ok((pane, node)) = panes.get(drag.entity)
        && !pane.small
        && let (Some(held), Some(frame)) = (atlas.held, atlas.frame)
        && (atlas.dragged || drag.distance.length() > LEAST)
    {
        let moved = drag.distance.as_dvec2() * frame.grain(node.size);
        atlas.frame = Some(Frame { middle: held - moved, ..frame }.fitted());
        atlas.dragged = true;
    }
}

/// How near a place a click has to be to mean it, in points.
const REACH: f32 = 11.0;

fn click(
    click: On<PointerClick>,
    panes: Query<(&Pane, &ComputedNode, &RelativeCursorPosition)>,
    sim: Res<Sim>,
    rig: Res<Rig>,
    mut atlas: ResMut<Atlas>,
    mut open: ResMut<Open>,
    mut acts: MessageWriter<Act>,
) {
    let Ok((pane, node, cursor)) = panes.get(click.entity) else { return };
    let dragged = std::mem::take(&mut atlas.dragged);
    let frame = if pane.small { Some(small_frame(&rig)) } else { atlas.frame };
    let (Some(frame), Some(at)) = (frame, cursor.normalized) else { return };
    if click.button != PointerButton::Primary || dragged {
        return;
    }
    let at = (at + 0.5) * node.size;
    let reach = REACH / node.inverse_scale_factor.max(0.01);
    let nearest = sim
        .sites()
        .into_iter()
        .filter(|site| site.role != SiteRole::Depot && !pane.small)
        .map(|site| (frame.to_picture(site.at, node.size).distance(at), site.id))
        .filter(|(away, _)| *away < reach)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    acts.write(match nearest {
        Some((_, site)) => Act::GoTo(Pick::Site(site)),
        None => {
            let ground = frame.to_ground(at, node.size);
            Act::Look(ground.x as f32, ground.y as f32)
        }
    });
    if !pane.small {
        open.0 = None;
    }
}

fn small_frame(rig: &Rig) -> Frame {
    Frame {
        middle: rig.plan(),
        across: (f64::from(rig.distance) * SMALL_SHARE).max(SMALL_LEAST),
    }
    .fitted()
}

fn show(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<Sim>,
    rig: Res<Rig>,
    open: Res<Open>,
    founding: Res<Founding>,
    (snow_afar, snow_line): (Res<SnowAfar>, Res<SnowLine>),
    mut atlas: ResMut<Atlas>,
    mut images: ResMut<Assets<Image>>,
    mut panel: Single<&mut Node, (With<Panel>, Without<Corner>)>,
    mut corner: Single<&mut Node, (With<Corner>, Without<Panel>)>,
    mut panes: Query<(&mut Pane, &mut ImageNode, &ComputedNode)>,
    mut controls: Single<(Entity, &mut Stack), With<Controls>>,
    names: Single<Entity, With<Names>>,
) {
    let large = open.0 == Some(Filling::Map);
    let when = |there: bool| if there { Display::Flex } else { Display::None };
    if panel.display != when(large) {
        panel.display = when(large);
    }
    if corner.display != when(open.0.is_none()) {
        corner.display = when(open.0.is_none());
    }
    let now = time.elapsed_secs();
    match founding.drawn() {
        None if atlas.chart.is_some() => atlas.chart = None,
        Some(drawn) if !atlas.chart.as_ref().is_some_and(|chart| chart.is_of(drawn)) => {
            atlas.chart = Some(country::Chart::of(drawn));
        }
        _ => {}
    }
    for (mut pane, mut picture, node) in &mut panes {
        let shown = if pane.small { open.0.is_none() } else { large };
        // A map has no size until it has been laid out once.
        if !shown || node.size.min_element() < 4.0 {
            continue;
        }
        let size = node.size.round();
        let scale = 1.0 / node.inverse_scale_factor.max(0.01);
        let frame = if pane.small {
            small_frame(&rig)
        } else {
            *atlas.frame.get_or_insert_with(|| company_frame(&sim, size))
        };
        let more = pane.survey(&sim, frame, size, scale, now);
        // Painting takes some milliseconds, and the small map moves with every frame the
        // camera does: it follows a few times a second, and the large one as it is dragged.
        let moved = pane.painted != Some((frame, size)) && now >= pane.follows;
        if !(more || moved || now >= pane.next || (!pane.small && atlas.is_changed())) {
            continue;
        }
        let _timed = crate::pace::Timed::new("map");
        pane.next = now + EVERY;
        pane.follows = now + if pane.small { FOLLOW_EVERY } else { 0.0 };
        pane.painted = Some((frame, size));
        let (sites, towns) = (sim.sites(), sim.towns());
        let began = std::time::Instant::now();
        // What is made ready here is not a change to the map that would have it painted again.
        let atlas = atlas.bypass_change_detection();
        if !pane.small {
            country::keep_lots(&mut atlas.lots, &sim, sim.generation(), frame, size);
            country::keep_rivers(&mut atlas.rivers, &sim, sim.generation(), frame, size);
        }
        let scene = Scene {
            sim: Some(&sim),
            ground: pane.ground.as_deref(),
            sites: &sites,
            towns: &towns,
            chart: atlas.chart.as_ref(),
            lots: if pane.small { &[] } else { atlas.lots.as_ref().map_or(&[], |l| &l.lots) },
            rivers: atlas.rivers.as_ref().filter(|_| !pane.small),
            snow: Some((&snow_afar, *snow_line, rig.plan())),
            frame,
            size,
            scale,
            small: pane.small,
            forest: !pane.small && !atlas.hidden.contains(&Layer::Forest),
        };
        let mut canvas = Canvas::new(size.x as usize, size.y as usize, UNKNOWN);
        canvas.scale = scale;
        for (_, _, paint) in LAYERS.iter().filter(|(layer, ..)| pane.small || !atlas.hidden.contains(layer)) {
            paint(&scene, &mut canvas);
        }
        paint_eye(&scene, &mut canvas, rig.plan());
        if !pane.small {
            commands.entity(*names).despawn_children();
            if !atlas.hidden.contains(&Layer::Names) {
                name_places(&mut commands, *names, &scene, &atlas.hidden);
            }
            scale_bar(&mut commands, *names, &scene);
            if scene.forest {
                forest::write_key(&mut commands, *names, &scene);
            }
            let (row, held) = &mut *controls;
            table::fill(&mut commands, *row, held, controls_for(atlas));
        }
        debug!("a map {:.0} km across painted in {:.1} ms", frame.across / 1000.0, began.elapsed().as_secs_f32() * 1000.0);
        let extent = Extent3d { width: canvas.width as u32, height: canvas.height as u32, depth_or_array_layers: 1 };
        let fresh = Image::new(
            extent,
            TextureDimension::D2,
            canvas.pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
        );
        if !std::mem::replace(&mut pane.begun, true) {
            picture.image = images.add(fresh);
        } else if let Some(mut old) = images.get_mut(&picture.image) {
            *old = fresh;
        }
    }
}

fn controls_for(atlas: &Atlas) -> Vec<Part> {
    let ask = |label: &str, ask: Ask| Button::new(label, Act::Map(ask));
    let buttons = vec![
        ask("Nearer", Ask::Nearer(true)),
        ask("Farther", Ask::Nearer(false)),
        ask("Our line", Ask::Company).tip("Take in the whole of the company's line"),
        ask("Where I am", Ask::Here).tip("Go to where the camera is, marked with a cross"),
        ask("Whole country", Ask::Whole),
        Button::new("Close", Act::Open(Filling::Map)).tip("M or Esc"),
    ];
    let layers = LAYERS
        .iter()
        .map(|(layer, name, _)| ask(name, Ask::Toggle(*layer)).chosen(!atlas.hidden.contains(layer)).tip("Show it, or leave it out"))
        .collect();
    vec![Part::Title("Map".into(), buttons), Part::Head("Layers".into()), Part::Choices(layers)]
}

/// Writes the names there is room for: provinces, the company's own towns and the largest
/// of the country's, then works and stations once the map is near enough for them to matter.
fn name_places(commands: &mut Commands, names: Entity, scene: &Scene, hidden: &[Layer]) {
    /// Metres across past which only towns are named.
    const TOWNS_ONLY: f64 = 90_000.0;
    /// The company's own towns come before the country's, and first the one it began at.
    const OURS: f64 = 1e9;
    const HOME: f64 = 1e10;
    /// Trouble on the line comes before any town.
    const SLOW: f64 = 1e12;
    const STOPPED: f64 = 1e13;
    let mut wanted = country::labels(scene, hidden);
    if !hidden.contains(&Layer::Places) {
        wanted.extend(scene.sites.iter().filter_map(|site| {
            let is_home = |town| scene.sim.is_some_and(|sim| sim.home_town() == town);
            let mut ours = OURS;
            let people = match site.role {
                SiteRole::Market(town) if is_home(town) => {
                    ours = HOME;
                    scene.towns.iter().find(|t| t.id == town).map(|t| t.population)?
                }
                SiteRole::Market(town) => scene.towns.iter().find(|t| t.id == town).map(|t| t.population)?,
                SiteRole::Works if scene.frame.across < TOWNS_ONLY => 0.0,
                _ => return None,
            };
            let weight = if people > 0.0 { ours + people } else { 0.0 };
            Some(Label { weight, at: site.at, beside: Some(town_size(people) / 2.0 + 4.0), words: site.name.clone() })
        }));
    }
    if let Some(sim) = scene.sim.filter(|_| !hidden.contains(&Layer::Line)) {
        wanted.extend(sim.closures().iter().map(|closure| Label {
            weight: if closure.limit.is_some() { SLOW } else { STOPPED },
            at: closure.at,
            beside: Some(11.0),
            words: if closure.limit.is_some() { "Line slowed" } else { "Line shut" }.into(),
        }));
    }
    for (spot, label) in placed(scene, wanted) {
        let colour = match label.beside {
            Some(_) if label.weight >= SLOW => palette::WARN,
            None => palette::DRAFT,
            Some(_) if label.weight > 0.0 => palette::PAPER,
            Some(_) => palette::QUIET,
        };
        write_name(commands, names, spot, label.words, colour);
    }
}

/// The names there is room for, the weightiest first, and where each goes in points.
fn placed(scene: &Scene, mut wanted: Vec<Label>) -> Vec<(Rect, Label)> {
    const HIGH: f32 = 15.0;
    wanted.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    let room = scene.size / scene.scale;
    let scale = scale_of(scene).2;
    let mut out: Vec<(Rect, Label)> = Vec::new();
    for label in wanted {
        let at = scene.place(label.at) / scene.scale;
        // Most of the country is off a map that is near.
        if at.cmplt(Vec2::splat(-50.0)).any() || at.cmpgt(room + 50.0).any() {
            continue;
        }
        let name = plain(&label.words);
        let wide = name.chars().count() as f32 * palette::TINY * palette::LETTER + 6.0;
        let left = label.beside.map_or(at.x - wide / 2.0, |beside| at.x + beside);
        let mut spot = Rect::new(left, at.y - HIGH / 2.0, left + wide, at.y + HIGH / 2.0);
        if spot.max.x > room.x {
            let moved = at.x - label.beside.unwrap_or_default() - wide;
            spot = Rect::new(moved, spot.min.y, moved + wide, spot.max.y);
        }
        let inside = spot.min.cmpge(Vec2::ZERO).all() && spot.max.cmple(room).all() && scale.intersect(spot).is_empty();
        if inside && out.iter().all(|(other, _)| other.intersect(spot).is_empty()) {
            out.push((spot, Label { words: name, ..label }));
        }
    }
    out
}

/// Writes a name over a map. The launcher does so too.
pub fn write_name(commands: &mut Commands, names: Entity, spot: Rect, name: String, colour: Color) {
    commands.spawn((
        Node { position_type: PositionType::Absolute, left: px(spot.min.x), top: px(spot.min.y), padding: UiRect::horizontal(px(3)), ..default() },
        BackgroundColor(palette::SHADE),
        Pickable::IGNORE,
        ChildOf(names),
        children![(
            Text::new(name),
            TextFont::from_font_size(palette::TINY),
            TextColor(colour),
            TextLayout::no_wrap(),
            Pickable::IGNORE,
        )],
    ));
}

/// Says along the foot of the map what is under the pointer, or what the colours mean.
fn read_out(
    open: Res<Open>,
    atlas: Res<Atlas>,
    founding: Res<Founding>,
    sim: Res<Sim>,
    panes: Query<(&Pane, &ComputedNode, &RelativeCursorPosition)>,
    mut told: Single<&mut Text, With<Told>>,
) {
    if open.0 != Some(Filling::Map) {
        return;
    }
    let mut words = None;
    if let (Some(chart), Some(frame)) = (&atlas.chart, atlas.frame)
        && let Some((_, node, cursor)) = panes.iter().find(|(pane, ..)| !pane.small)
        && let Some(at) = cursor.normalized.filter(|_| cursor.cursor_over())
    {
        let scale = 1.0 / node.inverse_scale_factor.max(0.01);
        let lots = atlas.lots.as_ref().map_or(&[][..], |l| &l.lots);
        words = country::under(chart, lots, frame, node.size, scale, (at + 0.5) * node.size);
    }
    if let Some(frame) = atlas.frame
        && let Some((_, node, cursor)) = panes.iter().find(|(pane, ..)| !pane.small)
        && let Some(at) = cursor.normalized.filter(|_| cursor.cursor_over())
    {
        let reach = REACH / node.inverse_scale_factor.max(0.01);
        let away = |closure: &ClosureView| frame.to_picture(closure.at, node.size).distance((at + 0.5) * node.size);
        let near = sim.closures().into_iter().filter(|c| away(c) < reach).min_by(|a, b| away(a).total_cmp(&away(b)));
        words = near.map(|c| format!("{}.", c.words)).or(words);
    }
    let words = words.unwrap_or_else(|| {
        let more = match (founding.words(), sim.country().is_some()) {
            (_, true) => country::key(atlas.frame.map_or(0.0, |frame| frame.across)).to_string(),
            (Some(stage), _) => format!("The country is still being surveyed. {stage}"),
            _ => "This game has no country beyond the company's own district.".to_string(),
        };
        let drawn = sim.is_in_country() && !atlas.hidden.contains(&Layer::Water) && atlas.frame.is_some_and(|frame| country::shows_drawn(frame.across));
        let drawn = if drawn { " Pale lines run from each who draws water to where it comes from, amber where it is short." } else { "" };
        format!("{LEGEND} {more}{drawn}")
    });
    let words = plain(&words);
    if ***told != words {
        ***told = words;
    }
}

/// A round length no longer than so many metres.
fn round_length(most: f64) -> f64 {
    let ten = 10f64.powf(most.log10().floor());
    [5.0, 2.0, 1.0].into_iter().map(|n| n * ten).find(|n| *n <= most).unwrap_or(ten)
}

/// The length the scale bar shows, in metres, how long it is in points, and where it lies.
fn scale_of(scene: &Scene) -> (f64, f32, Rect) {
    const HIGH: f32 = 22.0;
    let a_point = scene.frame.grain(scene.size) * f64::from(scene.scale);
    let length = round_length(a_point * 160.0);
    let wide = (length / a_point) as f32;
    let foot = scene.size / scene.scale - SCALE_IN;
    (length, wide, Rect::from_corners(foot, foot - Vec2::new(wide, HIGH)))
}

fn scale_bar(commands: &mut Commands, names: Entity, scene: &Scene) {
    let (length, wide, _) = scale_of(scene);
    let words = if length >= 1000.0 { format!("{} km", crate::format::count(length / 1000.0)) } else { format!("{length:.0} m") };
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            right: px(SCALE_IN),
            bottom: px(SCALE_IN),
            width: px(wide),
            justify_content: JustifyContent::Center,
            border: UiRect::bottom(px(3)),
            ..default()
        },
        BackgroundColor(palette::SHADE),
        BorderColor::all(palette::PAPER),
        Pickable::IGNORE,
        ChildOf(names),
        children![(Text::new(words), TextFont::from_font_size(palette::TINY), TextColor(palette::PAPER), TextLayout::no_wrap(), Pickable::IGNORE)],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_the_map_is_the_place_on_the_ground() {
        let frame = Frame { middle: DVec2::new(12_000.0, -30_000.0), across: 50_000.0 };
        let size = Vec2::new(800.0, 600.0);
        assert_eq!(frame.to_picture(frame.middle, size), size / 2.0);
        let at = DVec2::new(20_000.0, -35_000.0);
        assert!(frame.to_ground(frame.to_picture(at, size), size).distance(at) < 1.0);
        assert!(frame.to_picture(at, size).x > 400.0, "east is to the right");
        assert!(frame.to_picture(at, size).y < 300.0, "north is up");
    }

    #[test]
    fn the_map_stays_in_the_country() {
        let far = Frame { middle: DVec2::splat(1e7), across: 1e9 }.fitted();
        assert!(far.across <= 2.2 * WORLD_HALF && far.middle == DVec2::ZERO);
        let near = Frame { middle: DVec2::splat(1e7), across: 10.0 }.fitted();
        assert!(near.across == NEAREST && near.middle.x <= WORLD_HALF);
    }

    #[test]
    fn ground_is_worked_out_where_it_was_asked_for() {
        let land = Terrain::new(7);
        let woods = logistically_land::Cover::new(7).woodland().clone();
        let ground = Ground::work_out(&land, &woods, DVec2::new(-1000.0, -1000.0), 100.0, 21, 21);
        let middle = ground.at(DVec2::ZERO).unwrap();
        assert_eq!(ground.heights[middle], land.height_at(0.0, 0.0));
        assert!(ground.at(DVec2::new(5000.0, 0.0)).is_none());
        let frame = Frame { middle: DVec2::ZERO, across: 1500.0 };
        assert!(ground.covers(frame, Vec2::new(300.0, 200.0)));
        assert!(!ground.covers(Frame { across: 5000.0, ..frame }, Vec2::new(300.0, 200.0)));
    }

    #[test]
    fn a_scale_is_a_round_length() {
        assert_eq!((round_length(730.0), round_length(26_000.0), round_length(1_000.0)), (500.0, 20_000.0, 1_000.0));
    }
}
