//! The view: a camera that orbits a point on the ground.
//!
//! WASD or the arrow keys move the point, Q and E turn about it, the wheel zooms, and
//! dragging with the middle button turns and tilts.
use crate::{
    Launch, LookAt,
    origin::{Pose, spot},
    palette,
    sim::Sim,
};
use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    light::{CascadeShadowConfig, CascadeShadowConfigBuilder},
    prelude::*,
};
use bevy::math::{DVec2, DVec3};
use logistically_land::{EdgeState, End, WORLD_HALF};

const NEAREST: f32 = 12.0;
/// Far enough to have the whole map in view.
const FARTHEST: f32 = 1_600_000.0;
/// Shadows are not drawn farther from the camera than this, in metres.
const SHADOWS_TO: f32 = 5_000.0;

#[derive(Component)]
pub struct MainCamera;

/// Where the camera looks and from where.
#[derive(Resource)]
pub struct Rig {
    /// A place on the map.
    pub focus: DVec3,
    /// Radians about the vertical.
    pub yaw: f32,
    /// Radians above the horizon.
    pub pitch: f32,
    pub distance: f32,
}

impl Rig {
    /// Where it looks, seen from above.
    pub fn plan(&self) -> DVec2 {
        self.focus.xz()
    }

    /// Where the camera itself is, and how it is turned.
    pub fn pose(&self) -> Pose {
        let turn = Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0);
        Pose::at(self.focus + (turn * Vec3::Z * self.distance).as_dvec3()).turned(turn)
    }
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(palette::SKY))
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.88, 0.93, 1.0),
                // Enough that a slope turned from the sun is shaded, not black.
                brightness: 750.0,
                ..default()
            })
            .add_systems(Startup, spawn)
            .add_systems(Update, (steer, fit_shadows).chain());
    }
}

/// The picture the game is drawn to when its window is kept hidden.
#[derive(Resource)]
pub struct Offscreen(pub Handle<Image>);

/// The camera at the start of a game, if none is asked for: distance, yaw and pitch.
const OPENING_VIEW: (f32, f32, f32) = (1400.0, 35.0, 32.0);

/// Where a game is first seen from: the company's yard, or wherever the command line asks.
pub fn opening(sim: &Sim, launch: &Launch) -> Rig {
    let mut home = sim.land.home;
    match launch.at {
        Some(LookAt::Offset(x, z)) => home += DVec2::new(f64::from(x), f64::from(z)),
        Some(LookAt::Railhead) => {
            let face = sim.land.track.edges().find_map(|(_, edge)| match edge.state {
                EdgeState::Building { from: End::A, progress } => Some(edge.segment.point(progress)),
                EdgeState::Building { from: End::B, progress } => {
                    Some(edge.segment.point(edge.segment.length - progress))
                }
                _ => None,
            });
            home = face.unwrap_or(home);
        }
        Some(LookAt::End) => {
            home = sim.land.anchors().last().map_or(home, |a| a.position);
        }
        Some(LookAt::Line(ahead, aside)) => {
            if let Some((_, edge)) = sim.land.track.edges().next() {
                let forward = DVec2::new(edge.segment.heading.cos(), edge.segment.heading.sin());
                let left = DVec2::new(-forward.y, forward.x);
                home += forward * f64::from(ahead) + left * f64::from(aside);
            }
        }
        // The inspector moves the camera once there is a train to follow.
        Some(LookAt::Train) | None => {}
    }
    let ground = sim.land.terrain.height_at(home.x, home.y);
    let (distance, yaw, pitch) = launch.view.unwrap_or(OPENING_VIEW);
    Rig {
        focus: spot(home, ground),
        yaw: yaw.to_radians(),
        pitch: pitch.to_radians(),
        distance,
    }
}

fn spawn(mut commands: Commands, sim: Res<Sim>, launch: Res<Launch>, mut images: ResMut<Assets<Image>>) {
    let rig = opening(&sim, &launch);
    let distance = rig.distance;
    let camera = commands
        .spawn((
            Name::new("Camera"),
            MainCamera,
            Camera3d::default(),
            rig.pose(),
            DistanceFog {
                color: palette::HAZE,
                falloff: FogFalloff::Linear {
                    start: 6_000.0,
                    end: 70_000.0,
                },
                ..default()
            },
        ))
        .id();
    if launch.hidden() {
        // Nothing is drawn to a window that is not shown, so the game is drawn to a
        // picture of the window's size instead, and the screenshot is taken of that.
        let (width, height) = launch.size;
        let picture = images.add(Image::new_target_texture(
            width,
            height,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        ));
        commands.entity(camera).insert((
            bevy::camera::RenderTarget::Image(picture.clone().into()),
            bevy::ui::IsDefaultUiCamera,
        ));
        commands.insert_resource(Offscreen(picture));
    }
    commands.insert_resource(rig);
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            // A little warm against the cool of the shade.
            color: Color::srgb(1.0, 0.96, 0.88),
            illuminance: 10_500.0,
            shadow_maps_enabled: launch.has("shadows"),
            ..default()
        },
        shadow_reach(distance),
        Transform::from_xyz(0.6, 0.55, 0.4).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Shadows are drawn out to a few times the camera's distance from what it looks at:
/// crisp under a train seen close, and not wasted on a view of the whole country.
fn shadow_reach(distance: f32) -> CascadeShadowConfig {
    let far = (distance * 5.0).clamp(250.0, SHADOWS_TO);
    CascadeShadowConfigBuilder {
        num_cascades: 4,
        minimum_distance: 1.0,
        first_cascade_far_bound: (far * 0.08).max(30.0),
        maximum_distance: far,
        overlap_proportion: 0.15,
    }
    .build()
}

/// Keeps the reach of the shadows in step with the zoom.
fn fit_shadows(rig: Res<Rig>, mut sun: Single<&mut CascadeShadowConfig, With<DirectionalLight>>, mut last: Local<f32>) {
    if (rig.distance - *last).abs() > *last * 0.1 {
        *last = rig.distance;
        **sun = shadow_reach(rig.distance);
    }
}

fn steer(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    sim: Res<Sim>,
    mut rig: ResMut<Rig>,
    camera: Single<(&mut Pose, &mut DistanceFog), With<MainCamera>>,
) {
    let _timed = crate::pace::Timed::new("camera");
    let (mut camera, mut fog) = camera.into_inner();
    let dt = time.delta_secs();
    let held = |codes: &[KeyCode]| codes.iter().any(|c| keys.pressed(*c));
    let mut push = Vec2::ZERO;
    if held(&[KeyCode::KeyW, KeyCode::ArrowUp]) {
        push.y += 1.0;
    }
    if held(&[KeyCode::KeyS, KeyCode::ArrowDown]) {
        push.y -= 1.0;
    }
    if held(&[KeyCode::KeyD, KeyCode::ArrowRight]) {
        push.x += 1.0;
    }
    if held(&[KeyCode::KeyA, KeyCode::ArrowLeft]) {
        push.x -= 1.0;
    }
    let fast = if held(&[KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        3.0
    } else {
        1.0
    };
    let turn = Quat::from_rotation_y(rig.yaw);
    let pace = rig.distance * 0.9 * fast * dt;
    let step = turn * Vec3::new(push.x, 0.0, -push.y) * pace;
    rig.focus += step.as_dvec3();

    if keys.pressed(KeyCode::KeyQ) {
        rig.yaw += 1.2 * dt;
    }
    if keys.pressed(KeyCode::KeyE) {
        rig.yaw -= 1.2 * dt;
    }
    if buttons.pressed(MouseButton::Middle) {
        rig.yaw -= motion.delta.x * 0.005;
        rig.pitch += motion.delta.y * 0.005;
    }
    if scroll.delta.y != 0.0 {
        let notches = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        rig.distance *= (-notches * 0.12).exp();
    }
    rig.pitch = rig.pitch.clamp(0.12, 1.5);
    rig.distance = rig.distance.clamp(NEAREST, FARTHEST);
    let edge = WORLD_HALF - 200.0;
    rig.focus.x = rig.focus.x.clamp(-edge, edge);
    rig.focus.z = rig.focus.z.clamp(-edge, edge);

    let terrain = &sim.land.terrain;
    let ground = f64::from(terrain.height_at(rig.focus.x, rig.focus.z).max(0.0));
    let rise = (ground - rig.focus.y) * f64::from((dt * 8.0).min(1.0));
    rig.focus.y += rise;

    let mut pose = rig.pose();
    // Never let the eye sink into a hillside behind the point being looked at.
    let floor = f64::from(terrain.height_at(pose.at.x, pose.at.z).max(0.0)) + 3.0;
    if pose.at.y < floor {
        pose.at.y = floor;
        pose = pose.facing((rig.focus - pose.at).as_vec3());
    }
    *camera = pose;
    // Haze thickens with distance from the eye, but looking down from a great height
    // should still show the land, so it recedes as the camera climbs.
    fog.falloff = FogFalloff::Linear {
        start: 5_000.0 + rig.distance * 2.0,
        end: 60_000.0 + rig.distance * 8.0,
    };
}
