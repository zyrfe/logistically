//! Bridges and tunnels: timber trestles under the track where it runs high above the
//! ground or over water, and a portal at each mouth of a tunnel.
//!
//! The land says where each trestle and tunnel is; this stands a bent on the ground at
//! each place the land gives, lays deck between them, and puts a portal where a tunnel
//! meets its cutting. A trestle appears as the railhead crosses it.
use crate::sim::Sim;
use bevy::{math::DVec2, platform::collections::HashMap, prelude::*};
use logistically_assets::ModelLibrary;
use logistically_land::{EdgeId, EdgeState, End, StructureKind};

/// Seconds between looks at the track.
const EVERY: f32 = 0.5;
/// Top of rail above the formation, and the underside of the deck's stringers below top
/// of rail, in metres: a bent's cap goes there.
const RAIL_TOP: f32 = 0.42;
const STRINGERS: f32 = 0.85;
/// The height of the bent model as made, and the length of a deck tile, in metres.
const BENT_HEIGHT: f32 = 6.0;
const DECK_TILE: f64 = 10.0;

#[derive(Resource, Default)]
struct Built {
    /// What stands on each edge, and what it was built for: how far the railhead had
    /// got, in deck tiles, and how long the edge was.
    edges: HashMap<EdgeId, ((i64, u64), Vec<Entity>)>,
    next: f32,
}

pub struct StructuresPlugin;

impl Plugin for StructuresPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Built>()
            .add_systems(crate::sim::Replaced, forget)
            .add_systems(Update, raise.after(crate::sim::tick));
    }
}

/// The world has been replaced: its bridges and tunnels go.
fn forget(mut commands: Commands, mut built: ResMut<Built>) {
    for (_, (_, entities)) in std::mem::take(&mut *built).edges {
        for entity in entities {
            commands.entity(entity).despawn();
        }
    }
}

fn raise(mut commands: Commands, time: Res<Time>, sim: Res<Sim>, models: Res<ModelLibrary>, mut built: ResMut<Built>) {
    let now = time.elapsed_secs();
    if now < built.next {
        return;
    }
    built.next = now + EVERY;
    let world = &sim.land;
    // Edges that have gone, or been split into others, take their structures with them.
    built.edges.retain(|id, (_, entities)| {
        let keep = world.track.edge(*id).is_some_and(|edge| !edge.structures.is_empty());
        if !keep {
            for entity in entities.drain(..) {
                commands.entity(entity).despawn();
            }
        }
        keep
    });
    for (id, edge) in world.track.edges() {
        if edge.structures.is_empty() {
            continue;
        }
        let segment = &edge.segment;
        // The stretch the railhead has passed, in metres from the A end.
        let laid = match edge.state {
            EdgeState::Planned => None,
            EdgeState::Building { from: End::A, progress } => Some((0.0, progress)),
            EdgeState::Building { from: End::B, progress } => Some((segment.length - progress, segment.length)),
            EdgeState::Open => Some((0.0, segment.length)),
        };
        let reached = laid.map_or(-1, |(from, to)| ((to - from) / DECK_TILE) as i64);
        let stamp = (reached, segment.length.to_bits());
        if built.edges.get(&id).is_some_and(|(was, _)| *was == stamp) {
            continue;
        }
        if let Some((_, old)) = built.edges.remove(&id) {
            for entity in old {
                commands.entity(entity).despawn();
            }
        }
        let mut entities = Vec::new();
        let Some((from, to)) = laid else {
            built.edges.insert(id, (stamp, entities));
            continue;
        };
        let within = |s: f64| s >= from - 0.01 && s <= to + 0.01;
        let along = |heading: f64| {
            let d = DVec2::from_angle(heading);
            Vec3::new(d.x as f32, 0.0, d.y as f32)
        };
        for bent in world.bents(id).into_iter().filter(|bent| within(bent.at)) {
            let tall = bent.deck + RAIL_TOP - STRINGERS - bent.ground;
            if tall < 0.5 {
                continue;
            }
            let pose = Transform::from_xyz(bent.position.x as f32, bent.ground, bent.position.y as f32)
                .looking_to(along(bent.heading), Vec3::Y)
                .with_scale(Vec3::new(1.0, tall / BENT_HEIGHT, 1.0));
            entities.push(models.spawn(&mut commands, "trestle_bent", pose));
        }
        for structure in &edge.structures {
            match structure.kind {
                StructureKind::Trestle => {
                    let tiles = (structure.length() / DECK_TILE).round().max(1.0);
                    let tile = structure.length() / tiles;
                    for i in 0..tiles as usize {
                        let (start, end) = (structure.from + tile * i as f64, structure.from + tile * (i + 1) as f64);
                        if !within((start + end) / 2.0) {
                            continue;
                        }
                        let place = |s: f64| {
                            let p = segment.point(s);
                            Vec3::new(p.x as f32, segment.height_at(s) + RAIL_TOP, p.y as f32)
                        };
                        let (a, b) = (place(start), place(end));
                        let pose = Transform::from_translation((a + b) / 2.0)
                            .looking_to(b - a, Vec3::Y)
                            .with_scale(Vec3::new(1.0, 1.0, (tile / DECK_TILE) as f32));
                        entities.push(models.spawn(&mut commands, "trestle_deck", pose));
                    }
                }
                StructureKind::Tunnel => {}
            }
        }
        // A portal stands as soon as work on the edge has begun: the bore is part of
        // the grading, which runs ahead of the rails.
        for portal in world.portals(id) {
            let pose = Transform::from_xyz(portal.position.x as f32, portal.height + RAIL_TOP, portal.position.y as f32)
                .looking_to(along(portal.facing), Vec3::Y);
            entities.push(models.spawn(&mut commands, "tunnel_portal", pose));
        }
        built.edges.insert(id, (stamp, entities));
    }
}
