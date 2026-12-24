//! Shows every model in the manifest on a ground plane, vehicles on track, each with its
//! key and a yellow arrow pointing the way Bevy calls forward (-Z). The model's front
//! should face the arrow's head.
//!
//! ```text
//! cargo run -p logistically_assets --example viewer [--features hot_reload] -- [options]
//!   --model <key>     show only this model (an unknown key shows the unknown stand-in)
//!   --models <a,b,c>  show only these models, in this order (for contact sheets)
//!   --per-row <n>     models per row (default 6)
//!   --shot <file.png> wait for the models to load, save a screenshot and exit
//!   --yaw <degrees>   camera bearing (0 looks from behind the models, 180 from the front)
//!   --pitch <degrees> camera elevation
//!   --distance <m>    camera distance
//!   --wait <seconds>  with --shot, wait at least this long before taking it
//! ```
//!
//! Mouse: drag to orbit, wheel to zoom. Space pauses the slow orbit.

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
    window::WindowResolution,
};
use std::path::PathBuf;
use logistically_assets::{ModelLibrary, ModelStatus, ModelsPlugin, Size, asset_plugin};

/// Top of rail above the viewer's ground: ballast, ties, rail.
const TOP_OF_RAIL: f32 = 0.42;
const GAUGE: f32 = 1.435;
const PER_ROW: usize = 6;

#[derive(Resource, Clone, Default)]
struct Args {
    model: Option<String>,
    models: Vec<String>,
    per_row: Option<usize>,
    shot: Option<PathBuf>,
    yaw: Option<f32>,
    pitch: Option<f32>,
    distance: Option<f32>,
    wait: f32,
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut num = |name: &str| -> Option<f32> {
            let v = it.next().and_then(|v| v.parse().ok());
            if v.is_none() {
                eprintln!("viewer: {name} needs a number");
            }
            v
        };
        match a.as_str() {
            "--model" => args.model = it.next(),
            "--models" => {
                args.models = it
                    .next()
                    .unwrap_or_default()
                    .split(',')
                    .map(str::trim)
                    .filter(|k| !k.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
            "--per-row" => args.per_row = num("--per-row").map(|n| n.max(1.0) as usize),
            "--shot" => args.shot = it.next().map(PathBuf::from),
            "--yaw" => args.yaw = num("--yaw"),
            "--pitch" => args.pitch = num("--pitch"),
            "--distance" => args.distance = num("--distance"),
            "--wait" => args.wait = num("--wait").unwrap_or(0.0),
            other => eprintln!("viewer: ignoring unknown argument {other}"),
        }
    }
    args
}

fn main() {
    let args = parse_args();
    let window = Window {
        title: "Logistically model viewer".into(),
        resolution: WindowResolution::new(1600, 1000).with_scale_factor_override(1.0),
        ..default()
    };
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(asset_plugin())
                .set(WindowPlugin {
                    primary_window: Some(window),
                    ..default()
                }),
        )
        .add_plugins(ModelsPlugin::default())
        .insert_resource(args)
        .insert_resource(ClearColor(Color::srgb(0.62, 0.72, 0.82)))
        .insert_resource(GlobalAmbientLight {
            color: Color::WHITE,
            brightness: 900.0,
            ..default()
        })
        .add_systems(Startup, setup)
        .add_systems(Update, (orbit, place_labels, draw_forward_arrows, take_shot))
        .run();
}

#[derive(Component)]
struct Label3d {
    anchor: Vec3,
}

#[derive(Component)]
struct Shown {
    size: Size,
}

#[derive(Resource)]
struct Orbit {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
    spinning: bool,
}

fn setup(
    mut commands: Commands,
    args: Res<Args>,
    library: Res<ModelLibrary>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let keys: Vec<String> = match &args.model {
        Some(k) => vec![k.clone()],
        None if !args.models.is_empty() => args.models.clone(),
        None => {
            let mut keys: Vec<String> = library.keys().map(str::to_owned).collect();
            // Vehicles first, in manifest order, then everything else.
            keys.sort_by_key(|k| !library.entry(k).is_some_and(|e| e.class.is_vehicle()));
            keys
        }
    };
    let is_vehicle = |k: &str| library.entry(k).is_some_and(|e| e.class.is_vehicle());

    // Rows of up to PER_ROW models; vehicles and the rest never share a row.
    let per_row = args.per_row.unwrap_or(PER_ROW);
    let mut rows: Vec<Vec<String>> = Vec::new();
    for key in &keys {
        match rows.last_mut() {
            Some(row) if row.len() < per_row && is_vehicle(&row[0]) == is_vehicle(key) => {
                row.push(key.clone())
            }
            _ => rows.push(vec![key.clone()]),
        }
    }

    let mut placements: Vec<(String, Vec3)> = Vec::new();
    let mut z = 0.0;
    let mut extent = Vec2::ZERO;
    for row in &rows {
        let sizes: Vec<Size> = row.iter().map(|k| library.size(k)).collect();
        let depth = sizes.iter().map(|s| s.length).fold(0.0, f32::max);
        let gap = 5.0;
        let total: f32 = sizes.iter().map(|s| s.width + gap).sum::<f32>() - gap;
        let mut x = -total / 2.0;
        z += depth / 2.0;
        for (key, size) in row.iter().zip(&sizes) {
            placements.push((key.clone(), Vec3::new(x + size.width / 2.0, 0.0, z)));
            x += size.width + gap;
        }
        extent.x = extent.x.max(total);
        z += depth / 2.0 + 8.0;
    }
    let centre_z = (z - 8.0) / 2.0;
    extent.y = z - 8.0;

    let ground = materials.add(StandardMaterial {
        base_color: Color::srgb(0.45, 0.52, 0.32),
        perceptual_roughness: 1.0,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(400.0, 400.0))),
        MeshMaterial3d(ground),
        Transform::from_xyz(0.0, -0.001, 0.0),
    ));

    let ballast = materials.add(Color::srgb(0.48, 0.45, 0.42));
    let tie = materials.add(Color::srgb(0.33, 0.24, 0.17));
    let rail = materials.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.55, 0.58),
        perceptual_roughness: 0.4,
        ..default()
    });

    for (key, mut pos) in placements {
        pos.z -= centre_z;
        let size = library.size(&key);
        if is_vehicle(&key) {
            spawn_track(
                &mut commands,
                &mut meshes,
                [&ballast, &tie, &rail],
                pos,
                size.length + 4.0,
            );
            pos.y = TOP_OF_RAIL;
        }
        // Models face -Z, Bevy's forward, as exported.
        let entity = library.spawn(&mut commands, &key, Transform::from_translation(pos));
        commands.entity(entity).insert(Shown { size });
        commands.spawn((
            Label3d {
                anchor: pos + Vec3::Y * (size.height + 1.0),
            },
            Node {
                position_type: PositionType::Absolute,
                width: px(220),
                ..default()
            },
            Text::new(key.clone()),
            TextFont::from_font_size(16.0),
            TextColor(Color::srgb(0.05, 0.05, 0.08)),
            TextLayout::justify(Justify::Center),
        ));
    }

    commands.spawn((
        DirectionalLight {
            illuminance: 9_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::default().looking_to(Vec3::new(-0.4, -0.8, -0.45), Vec3::Y),
    ));

    let span = extent.x.max(extent.y).max(8.0);
    commands.insert_resource(Orbit {
        target: Vec3::new(0.0, 2.0, 0.0),
        yaw: args.yaw.unwrap_or(150.0).to_radians(),
        pitch: args.pitch.unwrap_or(28.0).to_radians(),
        distance: args.distance.unwrap_or(span * 1.05 + 6.0),
        spinning: args.shot.is_none(),
    });
    commands.spawn((Camera3d::default(), Transform::default()));
}

fn spawn_track(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    [ballast, tie, rail]: [&Handle<StandardMaterial>; 3],
    at: Vec3,
    length: f32,
) {
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(3.2, 0.12, length + 1.0))),
        MeshMaterial3d(ballast.clone()),
        Transform::from_translation(at + Vec3::Y * 0.06),
    ));
    let tie_mesh = meshes.add(Cuboid::new(2.6, 0.18, 0.2));
    let n = (length / 0.6) as i32;
    for i in 0..n {
        let z = -length / 2.0 + 0.3 + i as f32 * 0.6;
        commands.spawn((
            Mesh3d(tie_mesh.clone()),
            MeshMaterial3d(tie.clone()),
            Transform::from_translation(at + Vec3::new(0.0, 0.21, z)),
        ));
    }
    let rail_mesh = meshes.add(Cuboid::new(0.072, 0.12, length));
    for side in [-1.0, 1.0] {
        commands.spawn((
            Mesh3d(rail_mesh.clone()),
            MeshMaterial3d(rail.clone()),
            Transform::from_translation(at + Vec3::new(side * (GAUGE / 2.0 + 0.036), 0.36, 0.0)),
        ));
    }
}

fn orbit(
    mut orbit: ResMut<Orbit>,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut camera: Query<&mut Transform, With<Camera3d>>,
) {
    if keys.just_pressed(KeyCode::Space) {
        orbit.spinning = !orbit.spinning;
    }
    if orbit.spinning {
        orbit.yaw += 0.08 * time.delta_secs();
    }
    if buttons.pressed(MouseButton::Left) {
        orbit.yaw -= motion.delta.x * 0.005;
        orbit.pitch = (orbit.pitch + motion.delta.y * 0.005).clamp(0.02, 1.5);
    }
    if scroll.delta.y != 0.0 {
        orbit.distance = (orbit.distance * (1.0 - scroll.delta.y * 0.05)).clamp(3.0, 400.0);
    }
    let dir = Vec3::new(
        orbit.yaw.sin() * orbit.pitch.cos(),
        orbit.pitch.sin(),
        orbit.yaw.cos() * orbit.pitch.cos(),
    );
    for mut t in &mut camera {
        *t = Transform::from_translation(orbit.target + dir * orbit.distance)
            .looking_at(orbit.target, Vec3::Y);
    }
}

fn place_labels(
    camera: Query<(&Camera, &GlobalTransform)>,
    mut labels: Query<(&Label3d, &mut Node, &mut Visibility)>,
) {
    let Ok((camera, cam_t)) = camera.single() else {
        return;
    };
    for (label, mut node, mut vis) in &mut labels {
        match camera.world_to_viewport(cam_t, label.anchor) {
            Ok(p) => {
                node.left = px(p.x - 110.0);
                node.top = px(p.y - 10.0);
                *vis = Visibility::Inherited;
            }
            Err(_) => *vis = Visibility::Hidden,
        }
    }
}

/// A yellow arrow beside each model, pointing along Bevy's forward (-Z).
fn draw_forward_arrows(mut gizmos: Gizmos, shown: Query<(&GlobalTransform, &Shown)>) {
    for (t, shown) in &shown {
        let p = t.translation();
        let base = Vec3::new(p.x + shown.size.width / 2.0 + 0.8, 0.05, p.z);
        let half = Vec3::Z * shown.size.length / 2.0;
        gizmos.arrow(base + half, base - half, Color::srgb(1.0, 0.85, 0.0));
    }
}

/// With `--shot`, once every model has loaded or stood in, let rendering settle, save a
/// screenshot and quit.
fn take_shot(
    mut commands: Commands,
    args: Res<Args>,
    time: Res<Time>,
    models: Query<Option<&ModelStatus>, With<Shown>>,
    mut settled_frames: Local<u32>,
    mut taken: Local<bool>,
) {
    let Some(path) = args.shot.clone() else {
        return;
    };
    if *taken {
        return;
    }
    let all_settled = models.iter().all(|s| s.is_some_and(|s| s.is_settled()));
    if all_settled {
        *settled_frames += 1;
    }
    let timed_out = time.elapsed_secs() > 60.0 + args.wait;
    if (*settled_frames < 90 || time.elapsed_secs() < args.wait) && !timed_out {
        return;
    }
    if timed_out {
        warn!("Not every model settled within 60 s; taking the screenshot anyway");
    }
    *taken = true;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    info!("Saving screenshot to {}", path.display());
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path))
        .observe(|_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
            exit.write(AppExit::Success);
        });
}
