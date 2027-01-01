//! Where on the map the drawn world is measured from.
//!
//! The map is a thousand kilometres across and the graphics card counts in `f32`, which
//! at five hundred kilometres is no finer than three centimetres: enough to make a train
//! seen close by shake. So nothing is drawn at its place on the map. Everything is drawn
//! relative to one [`Origin`], kept near where the camera looks, and all of it is moved
//! together when the camera has gone far enough that the origin must follow.
//!
//! - A place on the map is a [`DVec3`] (or a [`DVec2`] seen from above): metres east, up
//!   and south of the middle. [`spot`] makes one from a plan point and a height.
//! - Whatever stands in the world is spawned with a [`Pose`] and no `Transform` of its
//!   own. The `Transform` is worked out from it here, once a frame, just before the
//!   engine uses it.
//! - Lines drawn afresh each frame are drawn with a [`Pencil`], which takes places.
//! - Only [`Origin::shown`] and [`Origin::place`] cross from one kind of position to the
//!   other: for the pointer, the captions and nothing else.
//!
//! A `Vec3` in the game is therefore never a place on the map: it is a direction, a size,
//! or a position within a model or a mesh. Anything drawn without a `Pose` is complained
//! of in the log.
use crate::camera::{MainCamera, Rig};
use bevy::{
    ecs::system::SystemParam,
    math::{DVec2, DVec3},
    prelude::*,
};
use logistically_assets::Model;

mod tuning {
    /// The origin follows once what the camera looks at is this far from it, in metres,
    /// and as much again as the camera is off: nothing shakes in a view from high up.
    pub const FOLLOW_AFTER: f64 = 4_096.0;
    /// The origin is always at a whole number of these from the middle of the map, so that
    /// near the middle it does not move at all. Half of it, both ways, must be well within
    /// `FOLLOW_AFTER`.
    pub const STEP: f64 = 2_048.0;
}
use tuning::*;

/// The place on the map that is drawn at nought. Its height is always sea level.
#[derive(Resource, Clone, Copy, PartialEq, Debug, Default)]
pub struct Origin(DVec2);

impl Origin {
    /// Where a place on the map is drawn.
    pub fn shown(self, place: DVec3) -> Vec3 {
        (place - self.lifted()).as_vec3()
    }

    /// The place on the map of something drawn.
    pub fn place(self, shown: Vec3) -> DVec3 {
        shown.as_dvec3() + self.lifted()
    }

    #[cfg(test)]
    pub fn at(plan: DVec2) -> Origin {
        Origin(plan)
    }

    /// Seen from above.
    pub fn plan(self) -> DVec2 {
        self.0
    }

    fn lifted(self) -> DVec3 {
        spot(self.0, 0.0)
    }

    /// Where it should be for a camera that looks at `focus` from `distance` metres off,
    /// if it should move.
    fn wanted(self, focus: DVec2, distance: f64) -> Option<Origin> {
        (self.0.distance(focus) > FOLLOW_AFTER + distance)
            .then(|| Origin((focus / STEP).round() * STEP))
            .filter(|new| *new != self)
    }
}

/// The place on the map at a height over a point seen from above.
pub fn spot(plan: DVec2, height: f32) -> DVec3 {
    DVec3::new(plan.x, f64::from(height), plan.y)
}

/// A direction in plan as one in space.
pub fn flat(way: DVec2) -> Vec3 {
    Vec3::new(way.x as f32, 0.0, way.y as f32)
}

/// Where something stands on the map, which way it is turned and how large it is made.
/// Models face -Z before turning.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
#[require(Transform)]
pub struct Pose {
    pub at: DVec3,
    pub turn: Quat,
    pub scale: Vec3,
}

impl Pose {
    pub fn at(at: DVec3) -> Pose {
        Pose { at, turn: Quat::IDENTITY, scale: Vec3::ONE }
    }

    /// Turned so that its front points along `way` and its top as near up as it can.
    pub fn facing(self, way: Vec3) -> Pose {
        Pose { turn: Transform::default().looking_to(way, Vec3::Y).rotation, ..self }
    }

    pub fn turned(self, turn: Quat) -> Pose {
        Pose { turn, ..self }
    }

    pub fn scaled(self, scale: Vec3) -> Pose {
        Pose { scale, ..self }
    }

    /// Something that sits at `offset` within this.
    pub fn part(self, offset: Transform) -> Pose {
        Pose {
            at: self.point(offset.translation),
            turn: self.turn * offset.rotation,
            scale: self.scale * offset.scale,
        }
    }

    /// The place on the map of a point within this.
    pub fn point(self, within: Vec3) -> DVec3 {
        self.at + (self.turn * (self.scale * within)).as_dvec3()
    }

    fn shown_from(self, origin: Origin) -> Transform {
        Transform { translation: origin.shown(self.at), rotation: self.turn, scale: self.scale }
    }
}

/// Draws lines in the world, for one frame, between places on the map.
#[derive(SystemParam)]
pub struct Pencil<'w, 's> {
    gizmos: Gizmos<'w, 's>,
    origin: Res<'w, Origin>,
}

impl Pencil<'_, '_> {
    pub fn line(&mut self, from: DVec3, to: DVec3, colour: Color) {
        self.gizmos.line(self.origin.shown(from), self.origin.shown(to), colour);
    }

    /// A line through several places.
    pub fn strip(&mut self, places: impl IntoIterator<Item = DVec3>, colour: Color) {
        let origin = *self.origin;
        self.gizmos.linestrip(places.into_iter().map(|at| origin.shown(at)), colour);
    }

    /// A line through several places that changes colour on the way.
    pub fn shaded(&mut self, places: impl IntoIterator<Item = (DVec3, Color)>) {
        let origin = *self.origin;
        self.gizmos.linestrip_gradient(places.into_iter().map(|(at, colour)| (origin.shown(at), colour)));
    }

    /// A level ring.
    pub fn ring(&mut self, centre: DVec3, radius: f32, colour: Color) {
        let centre = self.origin.shown(centre);
        let points = (0..=24).map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / 24.0;
            centre + Vec3::new(angle.cos() * radius, 0.0, angle.sin() * radius)
        });
        self.gizmos.linestrip(points, colour);
    }
}

/// The moving of the origin, before anything in the frame asks where it is.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Followed;

pub struct OriginPlugin;

impl Plugin for OriginPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Origin>()
            .add_systems(PreUpdate, follow.in_set(Followed).after(crate::script::Played))
            .add_systems(PostUpdate, (stand.before(TransformSystems::Propagate), complain));
    }
}

/// Brings the origin after the camera. The camera's own place in the drawn world goes with
/// it at once, since the pointer is looked up with it before it is next worked out.
fn follow(mut origin: ResMut<Origin>, rig: Res<Rig>, mut camera: Single<&mut GlobalTransform, With<MainCamera>>) {
    let _timed = crate::pace::Timed::new("origin");
    let Some(new) = origin.wanted(rig.plan(), f64::from(rig.distance)) else {
        return;
    };
    let mut eye = camera.compute_transform();
    eye.translation = new.shown(origin.place(eye.translation));
    **camera = eye.into();
    debug!("The camera looks at {:.0}: the drawn world is measured from {:.0}", rig.plan(), new.0);
    *origin = new;
}

/// Works out where each thing is drawn: those that have moved, or all when the origin has.
fn stand(origin: Res<Origin>, mut things: Query<(Ref<Pose>, &mut Transform)>) {
    let _timed = crate::pace::Timed::new("origin");
    let all = origin.is_changed();
    things.par_iter_mut().for_each(|(pose, mut transform)| {
        if all || pose.is_changed() {
            *transform = pose.shown_from(*origin);
        }
    });
}

/// A model kept hidden, only for its parts or its measurements to be read off it.
#[derive(Component)]
pub struct Pattern;

/// Complains of anything put in the world without a place on the map, which would be left
/// behind when the origin moves.
fn complain(
    lost: Query<
        (Entity, Option<&Name>),
        (Or<(Added<Mesh3d>, Added<Model>)>, Without<ChildOf>, Without<Pose>, Without<Pattern>),
    >,
) {
    for (entity, name) in &lost {
        // The models library keeps patterns of its own.
        let name = name.map_or("something with no name", |name| name.as_str());
        if !name.starts_with("parts of ") {
            warn!("{name} ({entity}) is drawn without a place on the map: spawn it with a `Pose`");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_origin_keeps_within_reach_and_stays_put_near_the_middle() {
        let mut origin = Origin::default();
        assert_eq!(origin.wanted(DVec2::new(4_000.0, 0.0), 12.0), None);
        for east in 0..400 {
            let focus = DVec2::new(f64::from(east) * 1_300.0, -f64::from(east) * 400.0);
            origin = origin.wanted(focus, 12.0).unwrap_or(origin);
            assert!(origin.plan().distance(focus) <= FOLLOW_AFTER + 12.0);
            assert_eq!(origin.plan() % STEP, DVec2::ZERO);
            assert_eq!(origin.wanted(focus, 12.0), None);
        }
        // From high up it need not follow; coming down, it does.
        let high = Origin::default();
        assert_eq!(high.wanted(DVec2::new(300_000.0, 0.0), 500_000.0), None);
        assert!(high.wanted(DVec2::new(300_000.0, 0.0), 2_000.0).is_some());
    }

    #[test]
    fn a_place_far_out_is_drawn_to_the_millimetre_and_found_again() {
        let focus = DVec2::new(510_000.0, -430_000.0);
        let origin = Origin::default().wanted(focus, 12.0).unwrap();
        let place = spot(focus, 312.5) + DVec3::new(0.123, 0.0, -7.456);
        let shown = origin.shown(place);
        assert!(origin.place(shown).distance(place) < 0.001);
        // Which it would not be from the middle of the map.
        assert!(place.as_vec3().as_dvec3().distance(place) > 0.002);
    }

    #[test]
    fn a_part_sits_within_its_whole_as_a_transform_would_put_it() {
        let whole = Pose::at(DVec3::new(100.0, 20.0, -40.0)).facing(Vec3::new(1.0, 0.2, 0.4)).scaled(Vec3::splat(1.5));
        let offset = Transform::from_xyz(1.0, 2.0, 3.0).with_rotation(Quat::from_rotation_x(0.4));
        let part = whole.part(offset).shown_from(Origin::default());
        let same = whole.shown_from(Origin::default()).mul_transform(offset);
        assert!(part.translation.distance(same.translation) < 1e-4);
        assert!(part.rotation.angle_between(same.rotation) < 1e-3 && part.scale == same.scale);
    }
}
