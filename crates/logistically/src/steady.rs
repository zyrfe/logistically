//! How still the picture is: the script's step `jitter:N` moves the camera by a hair's
//! breadth a frame for N frames and logs how far a fixed point on the ground strays, on
//! the screen, from where exact arithmetic would put it.
use crate::{
    camera::{MainCamera, Rig},
    sim::Sim,
};
use bevy::{
    math::{DMat4, DQuat, DVec2, DVec3},
    prelude::*,
};

/// How far the camera moves in a frame, in metres, east and south: slower than any player
/// could, so that every pixel of movement seen is a fault.
const CREEP: DVec2 = DVec2::new(0.0021, 0.0013);
/// Where the point watched lies from where the camera looks, in metres.
const BESIDE: DVec2 = DVec2::new(1.5, -1.0);
/// Frames for the view to settle before anything is measured.
const SETTLE: u32 = 30;

/// A watch being kept on a point.
#[derive(Resource, Default)]
pub struct Watch {
    /// Frames left to run, the settling included.
    left: u32,
    frames: u32,
    focus: DVec2,
    point: DVec3,
    last: Option<(Vec2, DVec2)>,
    jump: f64,
    astray: f64,
}

impl Watch {
    pub fn begin(&mut self, frames: u32, focus: DVec2, sim: &Sim) {
        let at = focus + BESIDE;
        let point = DVec3::new(at.x, f64::from(sim.land.terrain.height_at(at.x, at.y)), at.y);
        *self = Watch { left: frames + SETTLE, frames, focus, point, ..default() };
    }
}

pub struct SteadyPlugin;

impl Plugin for SteadyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Watch>()
            .add_systems(PreUpdate, creep.after(crate::script::Played).before(crate::origin::Followed))
            .add_systems(PostUpdate, measure.after(TransformSystems::Propagate));
    }
}

fn creep(mut watch: ResMut<Watch>, mut rig: ResMut<Rig>) {
    if watch.left == 0 {
        return;
    }
    if watch.left <= watch.frames {
        watch.focus += CREEP;
    }
    rig.focus.x = watch.focus.x;
    rig.focus.z = watch.focus.y;
}

fn measure(
    mut watch: ResMut<Watch>,
    rig: Res<Rig>,
    origin: Res<crate::origin::Origin>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
) {
    if watch.left == 0 {
        return;
    }
    watch.left -= 1;
    if watch.left >= watch.frames {
        return;
    }
    let (camera, eye) = *camera;
    let Some(size) = camera.logical_viewport_size() else { return };
    // Where it is drawn, by the arithmetic it is drawn with.
    let Ok(drawn) = camera.world_to_viewport(eye, origin.shown(watch.point)) else { return };
    // Where it belongs.
    let turn = eye.rotation().as_dquat();
    let focus = DVec3::new(watch.focus.x, rig.focus.y, watch.focus.y);
    let place = focus + turn * DVec3::Z * f64::from(rig.distance);
    let seen = DQuat::inverse(turn) * (watch.point - place);
    let clip: DMat4 = camera.clip_from_view().as_dmat4();
    let ndc = clip.project_point3(seen);
    let exact = DVec2::new((ndc.x + 1.0) / 2.0 * f64::from(size.x), (1.0 - ndc.y) / 2.0 * f64::from(size.y));
    if let Some((was, belonged)) = watch.last {
        let jump = ((drawn - was).as_dvec2() - (exact - belonged)).length();
        watch.jump = watch.jump.max(jump);
    }
    watch.astray = watch.astray.max(drawn.as_dvec2().distance(exact));
    watch.last = Some((drawn, exact));
    if watch.left == 0 {
        info!(
            "Jitter {:.0} km from the middle of the map, {:.0} m off: a fixed point jumps {:.3} px from one frame to the next at worst, and is {:.3} px astray at worst, over {} frames",
            watch.focus.length() / 1000.0,
            rig.distance,
            watch.jump,
            watch.astray,
            watch.frames
        );
    }
}
