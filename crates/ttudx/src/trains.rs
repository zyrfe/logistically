//! Trains in the game: open track mirrored into the rail simulation, the train the
//! company starts with, and a model for every vehicle where the simulation says it is.
//!
//! The land crate knows where track lies; the rail crate knows what runs on it. Neither
//! knows the other, so this is where a finished piece of track becomes somewhere a train
//! can go.
use crate::{Launch, LookAt, camera::Rig, sim::Sim, track_view::RAIL_TOP};
use bevy::{platform::collections::HashMap, prelude::*};
use ttudx_assets::ModelLibrary;
use ttudx_core::{Catalog, Handling, HandlingSet, Span, TrainId, VehicleId};
use ttudx_land::{self as land, World, alignment::direction};
use ttudx_rail::{
    self as rail, Destination, Dir, EdgeSpec, HoldSpec, KindId, Location, LocationId, Order,
    Railway, Traction, TrackPos, TrainStatus, VehicleKind, VehiclePlace,
};

/// The works train stops this far short of the end of the rails, in metres.
const BUFFER: f64 = 8.0;
/// Half the length of the stretch of the starting track that counts as home.
const HOME_HALF: f64 = 30.0;
/// How long the works train stands at each end of its run.
const TURNAROUND: Span = Span::minutes(20);
/// The radius given to the rail simulation for straight track, in metres.
const STRAIGHT: f64 = 1.0e6;
/// The train the company starts with, head first. Keys are vehicle kinds below.
const FIRST_TRAIN: [&str; 5] = ["loco_4_4_0", "tender_4_4_0", "flatcar", "flatcar", "boxcar"];

/// The kinds of vehicle that exist at the start. Each key is also the name of the model
/// that draws it, and each length is that model's. First guesses for about 1870.
fn first_kinds() -> Vec<VehicleKind> {
    let wagon = |key: &str, name: &str, length, tare, accepts: &[Handling], tonnes, volume| VehicleKind {
        key: key.into(),
        name: name.into(),
        length,
        tare_tonnes: tare,
        max_speed: 20.0,
        traction: None,
        hold: Some(HoldSpec {
            accepts: HandlingSet::of(accepts),
            max_tonnes: tonnes,
            max_cubic_metres: volume,
        }),
    };
    vec![
        VehicleKind {
            key: "loco_4_4_0".into(),
            name: "4-4-0 locomotive".into(),
            length: 10.2,
            tare_tonnes: 30.0,
            max_speed: 25.0,
            traction: Some(Traction { power_kw: 300.0, max_tractive_effort_kn: 36.0 }),
            hold: None,
        },
        VehicleKind {
            key: "tender_4_4_0".into(),
            name: "Tender".into(),
            length: 7.0,
            tare_tonnes: 20.0,
            max_speed: 25.0,
            traction: None,
            hold: None,
        },
        wagon("flatcar", "Flatcar", 10.0, 7.5, &[Handling::BreakBulk, Handling::HeavyLong], 18.0, 40.0),
        wagon("boxcar", "Boxcar", 9.6, 9.0, &[Handling::BreakBulk, Handling::Perishable], 15.0, 45.0),
        wagon("gondola", "Gondola", 9.6, 8.0, &[Handling::DryBulk, Handling::HeavyLong], 18.0, 22.0),
        VehicleKind {
            key: "coach".into(),
            name: "Coach".into(),
            length: 18.0,
            tare_tonnes: 22.0,
            max_speed: 25.0,
            traction: None,
            hold: Some(HoldSpec {
                accepts: HandlingSet::of(&[Handling::Passenger]),
                max_tonnes: 5.0,
                max_cubic_metres: 90.0,
            }),
        },
    ]
}

/// Which way a vehicle's front points, given by a neighbour, since vehicles do not turn
/// round when their train reverses.
#[derive(Clone, Copy, Debug)]
enum Faces {
    Towards(VehicleId),
    AwayFrom(VehicleId),
}

/// The railway, and how its track corresponds to the land's.
#[derive(Resource)]
pub struct Line {
    pub railway: Railway,
    nodes: HashMap<land::NodeId, rail::NodeId>,
    edges: HashMap<land::EdgeId, rail::EdgeId>,
    land_edges: HashMap<rail::EdgeId, land::EdgeId>,
    home: Option<LocationId>,
    pub works_train: Option<TrainId>,
    faces: HashMap<VehicleId, Faces>,
}

impl Line {
    pub fn new(world: &World) -> Self {
        let mut railway = Railway::new(rail::Rules::default(), Catalog::default(), first_kinds())
            .expect("the first vehicle kinds are valid");
        railway.set_start(world.now);
        let mut line = Line {
            railway,
            nodes: HashMap::default(),
            edges: HashMap::default(),
            land_edges: HashMap::default(),
            home: None,
            works_train: None,
            faces: HashMap::default(),
        };
        line.sync(world);
        line
    }

    /// Takes up any track that has opened since the last call, and sends the works
    /// train to the new end of the rails.
    pub fn sync(&mut self, world: &World) {
        let mut grew = false;
        for (id, edge) in world.track.edges() {
            if !edge.is_open() || self.edges.contains_key(&id) {
                continue;
            }
            let (Some(from), Some(to)) = (self.end(world, edge.a, id), self.end(world, edge.b, id)) else {
                continue;
            };
            let radius = edge.segment.radius();
            let spec = EdgeSpec {
                from,
                to,
                length: edge.segment.length,
                height_from: f64::from(edge.segment.h0),
                height_to: f64::from(edge.segment.h1),
                min_radius: radius.unwrap_or(STRAIGHT),
                speed_limit: world.rules.speed_limit(radius),
                // Every line so far ends in a stub, so trains must be able to turn back.
                reversible: true,
            };
            match self.railway.add_edge(spec) {
                Ok(rail_id) => {
                    self.edges.insert(id, rail_id);
                    self.land_edges.insert(rail_id, id);
                    grew = true;
                }
                Err(error) => warn!("Track {id:?} could not be opened to trains: {error}"),
            }
        }
        if self.home.is_none() {
            self.found(world);
        }
        if grew {
            self.send_works_train(world);
        }
    }

    /// The rail node for a land node, and the side of it an edge joins.
    fn end(
        &mut self,
        world: &World,
        node: land::NodeId,
        edge: land::EdgeId,
    ) -> Option<(rail::NodeId, rail::Side)> {
        let side = if world.track.node(node)?.forward.contains(&edge) {
            rail::Side::A
        } else {
            rail::Side::B
        };
        let railway = &mut self.railway;
        let id = *self.nodes.entry(node).or_insert_with(|| railway.add_node());
        Some((id, side))
    }

    /// Names the middle of the starting track as home and stands the first train there.
    fn found(&mut self, world: &World) {
        let Some((first, edge)) = world.track.edges().next() else {
            return;
        };
        let Some(&rail_edge) = self.edges.get(&first) else {
            return;
        };
        let length = edge.segment.length;
        let (from, to) = ((length / 2.0 - HOME_HALF).max(0.0), (length / 2.0 + HOME_HALF).min(length));
        self.home = self
            .railway
            .add_location(Location { name: "Home".into(), stretches: vec![(rail_edge, from, to)] })
            .ok();

        let kinds: Vec<KindId> = FIRST_TRAIN
            .iter()
            .filter_map(|key| {
                (0u32..).map(KindId).map_while(|id| Some((id, self.railway.kind(id)?))).find(|(_, k)| k.key == *key)
            })
            .map(|(id, _)| id)
            .collect();
        let head = TrackPos { edge: rail_edge, offset: to };
        let cut = match self.railway.deliver(&kinds, head, Dir::Forward) {
            Ok(cut) => cut,
            Err(error) => {
                warn!("The first train could not be placed: {error}");
                return;
            }
        };
        let vehicles = self.railway.cut(cut).map(|c| c.vehicles.clone()).unwrap_or_default();
        for (i, vehicle) in vehicles.iter().enumerate() {
            if i > 0 {
                self.faces.insert(*vehicle, Faces::Towards(vehicles[i - 1]));
            } else if let Some(behind) = vehicles.get(1) {
                self.faces.insert(*vehicle, Faces::AwayFrom(*behind));
            }
        }
        match self.railway.form_train(cut) {
            Ok(train) => self.works_train = Some(train),
            Err(error) => warn!("The first train could not be made up: {error}"),
        }
    }

    /// Has the works train shuttle between home and the end of the rails farthest from
    /// it.
    fn send_works_train(&mut self, world: &World) {
        let (Some(train), Some(home)) = (self.works_train, self.home) else {
            return;
        };
        let far = self
            .edges
            .iter()
            .filter_map(|(land_id, rail_id)| Some((world.track.edge(*land_id)?, *rail_id)))
            .flat_map(|(edge, rail_id)| {
                let length = edge.segment.length;
                let inset = BUFFER.min(length / 2.0);
                [inset, length - inset].map(|offset| {
                    let away = edge.segment.point(offset).distance(world.home);
                    (away, TrackPos { edge: rail_id, offset })
                })
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, far)) = far else {
            return;
        };
        let orders = vec![
            Order::GoTo(Destination::Track(far)),
            Order::Wait(TURNAROUND),
            Order::GoTo(Destination::Location(home)),
            Order::Wait(TURNAROUND),
        ];
        if let Err(error) = self.railway.set_orders(train, orders, true) {
            warn!("The works train could not be given orders: {error}");
        }
    }

    /// Runs the trains up to a time in game seconds.
    pub fn advance(&mut self, seconds: f64) {
        self.railway.advance_to(seconds);
    }

    /// Where a vehicle's middle is and the way the track runs under it, in the
    /// direction its train faces. Heights are top of rail.
    fn pose(&self, world: &World, place: &VehiclePlace) -> Option<(Vec3, Vec3)> {
        let segment = &world.track.edge(*self.land_edges.get(&place.edge)?)?.segment;
        let at = segment.point(place.offset);
        let along = direction(segment.heading_at(place.offset));
        let sign = match place.dir {
            Dir::Forward => 1.0,
            Dir::Backward => -1.0,
        };
        let position = Vec3::new(at.x as f32, segment.height_at(place.offset) + RAIL_TOP, at.y as f32);
        let tangent = Vec3::new(along.x as f32, segment.grade() as f32, along.y as f32).normalize() * sign;
        Some((position, tangent))
    }

    /// Every vehicle on the line: which it is, where, and the way its front points.
    pub fn vehicles(&self, world: &World) -> Vec<(VehicleId, Vec3, Vec3)> {
        let trains: Vec<TrainId> = self.railway.trains().collect();
        let cuts: Vec<rail::CutId> = self.railway.cuts().map(|(id, _)| id).collect();
        let mut places = Vec::new();
        self.railway.train_vehicle_places(&trains, &mut places);
        self.railway.cut_vehicle_places(&cuts, &mut places);
        let poses: HashMap<VehicleId, (Vec3, Vec3)> = places
            .iter()
            .filter_map(|place| Some((place.vehicle, self.pose(world, place)?)))
            .collect();
        poses
            .iter()
            .map(|(vehicle, (position, tangent))| {
                let toward = match self.faces.get(vehicle) {
                    Some(Faces::Towards(other)) => poses.get(other).map(|(p, _)| *p - *position),
                    Some(Faces::AwayFrom(other)) => poses.get(other).map(|(p, _)| *position - *p),
                    None => None,
                };
                let front = match toward {
                    Some(toward) if toward.dot(*tangent) < 0.0 => -*tangent,
                    _ => *tangent,
                };
                (*vehicle, *position, front)
            })
            .collect()
    }

    /// One line for the status panel.
    pub fn summary(&self) -> Option<String> {
        let train = self.works_train?;
        let status = match self.railway.train_status(train)? {
            TrainStatus::Idle => "standing, no orders",
            TrainStatus::Running => "running",
            TrainStatus::Held => "held for track ahead",
            TrainStatus::Waiting | TrainStatus::WaitingForRelease => "standing",
            TrainStatus::Stalled => "STALLED: too heavy for the grade",
            TrainStatus::NoRoute => "no way through",
        };
        let speed = self.railway.train_speed(train).unwrap_or(0.0) * 3.6;
        let cars = self.railway.train_vehicles(train).map_or(0, <[VehicleId]>::len);
        Some(format!("Works train: {status}, {speed:.0} km/h, {cars} vehicles"))
    }

    /// Where the head of the works train is, in plan.
    pub fn works_train_at(&self, world: &World) -> Option<Vec3> {
        let first = *self.railway.train_vehicles(self.works_train?)?.first()?;
        let mut places = Vec::new();
        self.railway.train_vehicle_places(&[self.works_train?], &mut places);
        let place = places.iter().find(|p| p.vehicle == first)?;
        Some(self.pose(world, place)?.0)
    }
}

/// The model standing in for each vehicle.
#[derive(Resource, Default)]
struct Drawn {
    models: HashMap<VehicleId, Entity>,
}

pub struct TrainsPlugin;

impl Plugin for TrainsPlugin {
    fn build(&self, app: &mut App) {
        let line = Line::new(&app.world().resource::<Sim>().world);
        app.insert_resource(line)
            .init_resource::<Drawn>()
            .add_systems(Update, (run, draw, follow).chain().after(crate::sim::tick));
    }
}

fn run(sim: Res<Sim>, mut line: ResMut<Line>) {
    line.sync(&sim.world);
    line.advance(sim.seconds());
}

fn draw(
    mut commands: Commands,
    mut drawn: ResMut<Drawn>,
    sim: Res<Sim>,
    line: Res<Line>,
    models: Res<ModelLibrary>,
    mut transforms: Query<&mut Transform>,
) {
    let vehicles = line.vehicles(&sim.world);
    let present: HashMap<VehicleId, ()> = vehicles.iter().map(|(v, ..)| (*v, ())).collect();
    drawn.models.retain(|vehicle, model| {
        let keep = present.contains_key(vehicle);
        if !keep {
            commands.entity(*model).despawn();
        }
        keep
    });
    for (vehicle, position, front) in vehicles {
        let pose = Transform::from_translation(position).looking_to(front, Vec3::Y);
        match drawn.models.get(&vehicle) {
            Some(model) => {
                if let Ok(mut transform) = transforms.get_mut(*model) {
                    *transform = pose;
                }
            }
            None => {
                let Some(kind) = line.railway.vehicle(vehicle).and_then(|v| line.railway.kind(v.kind)) else {
                    continue;
                };
                let model = models.spawn(&mut commands, &kind.key, pose);
                drawn.models.insert(vehicle, model);
            }
        }
    }
}

/// Keeps the camera on the works train when the command line asked for that.
fn follow(launch: Res<Launch>, sim: Res<Sim>, line: Res<Line>, mut rig: ResMut<Rig>) {
    if launch.at != Some(LookAt::Train) {
        return;
    }
    if let Some(at) = line.works_train_at(&sim.world) {
        rig.focus = at;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::DVec2;
    use ttudx_core::GameTime;
    use ttudx_land::EdgeState;

    /// A world with a kilometre ordered off one end of the starting track.
    fn world_with_an_order() -> World {
        let mut world = World::new(1870, 1870);
        let start = world.anchors()[0];
        let target = start.position + direction(start.heading) * 1000.0;
        let proposal = world.propose(start.anchor, target, 0.0).expect("a straight kilometre can be surveyed");
        world.commit(start.anchor, &proposal).expect("and ordered");
        world
    }

    fn far_from_home(line: &Line, world: &World) -> f64 {
        line.works_train_at(world).map_or(0.0, |at| {
            DVec2::new(f64::from(at.x), f64::from(at.z)).distance(world.home)
        })
    }

    #[test]
    fn the_first_train_stands_at_home_on_the_starting_track() {
        let world = World::new(1870, 1870);
        let line = Line::new(&world);
        assert!(line.works_train.is_some());
        assert_eq!(line.vehicles(&world).len(), FIRST_TRAIN.len());
        assert!(far_from_home(&line, &world) <= HOME_HALF + 1.0);
    }

    #[test]
    fn the_works_train_runs_to_new_track_only_once_it_is_open() {
        let mut world = world_with_an_order();
        let mut line = Line::new(&world);
        let reach = world.rules.starting_track / 2.0;

        // While the new track is being built the train stays on the starting track.
        let mut farthest: f64 = 0.0;
        let mut hour = 0;
        while world.track.edges().any(|(_, e)| e.state != EdgeState::Open) {
            hour += 1;
            assert!(hour < 24 * 400, "the kilometre was never finished");
            world.advance(GameTime(hour * 3600));
            if world.track.edges().all(|(_, e)| e.state == EdgeState::Open) {
                break;
            }
            line.sync(&world);
            line.advance(world.now.0 as f64);
            farthest = farthest.max(far_from_home(&line, &world));
        }
        assert!(farthest <= reach + 1.0, "the train left the open track: {farthest}");

        // Once it opens, the train goes out along it.
        let opened = world.now.0;
        for minute in 1..=180 {
            line.sync(&world);
            line.advance((opened + minute * 60) as f64);
            farthest = farthest.max(far_from_home(&line, &world));
        }
        assert!(farthest > reach + 900.0, "the train never reached the new end: {farthest}");
    }

    #[test]
    fn vehicles_keep_facing_the_same_way_when_the_train_turns_back() {
        let world = World::new(1870, 1870);
        let mut line = Line::new(&world);
        let engine = line.railway.train_vehicles(line.works_train.unwrap()).unwrap()[0];
        let facing = |line: &Line| {
            line.vehicles(&world).into_iter().find(|(v, ..)| *v == engine).map(|(_, _, front)| front).unwrap()
        };
        let before = facing(&line);
        // Out to the end of the starting track, a wait, and well into the run back.
        let mut turned = false;
        for minute in 1..=120 {
            line.advance(f64::from(minute) * 60.0);
            assert!(facing(&line).dot(before) > 0.9, "the engine turned round at minute {minute}");
            let train = line.works_train.unwrap();
            turned |= line.railway.train_vehicles(train).unwrap()[0] != engine
                || line.railway.train_status(train) == Some(TrainStatus::Waiting);
        }
        assert!(turned, "the train never got to the end of its run");
    }
}
