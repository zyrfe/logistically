# TTUDX models: the Blender pipeline

Every model in the game starts as a Blender file. The `.blend` is the source of truth;
the `.glb` the game loads is a build product, checked in so the game runs without
Blender installed.

```
assets/blender/<key>.blend      source, edit this
assets/models/<key>.glb         exported, do not edit
assets/models/manifest.ron      key -> file, measured size, author, licence; generated
tools/blender/                  the scripts below
```

The model's **key** (the name the game asks for) is its `.blend` file name.

## Commands

All scripts run inside Blender, headless. The launchers find Blender through the
`BLENDER` environment variable first, then the usual install locations
(`/Applications/Blender.app` on macOS, `C:\Program Files\Blender Foundation\Blender *`
on Windows), then `PATH`. Use `run.sh` on macOS and Linux, `run.cmd` on Windows; the
arguments are the same.

| Command | Does |
|---|---|
| `tools/blender/run.sh export_all` | Re-exports every `.blend` newer than its `.glb`, updates the manifest |
| `tools/blender/run.sh export_all --force` | Re-exports everything |
| `tools/blender/run.sh export_all --check` | Exports nothing; fails if any `.glb` is stale or the manifest disagrees with the `.blend` files |
| `tools/blender/run.sh export assets/blender/boxcar.blend` | Exports one file |
| `tools/blender/run.sh generate [key ...]` | Builds first-pass models procedurally into `assets/blender/`; skips files that already exist |
| `tools/blender/run.sh generate --force boxcar` | Rebuilds one from its generator, **throwing away hand edits** |
| `cargo run -p ttudx_assets --example viewer` | Shows every model; add `-- --model boxcar` for one |
| `cargo run -p ttudx_assets --example viewer --features hot_reload` | Same, reloading `.glb` files as they are re-exported |

Without the launchers: `blender -b --factory-startup --python-exit-code 1 -P tools/blender/export_all.py -- --force`.

## Changing a model

1. Open `assets/blender/<key>.blend` in Blender and edit it.
2. Save, then run `tools/blender/run.sh export_all`. It prints the measured size,
   triangle count and any convention it thinks you broke.
3. Look at it: `cargo run -p ttudx_assets --example viewer -- --model <key>`. If the
   viewer (or the game) runs with the `hot_reload` feature, step 2 alone updates it
   on screen.

## Adding a model

1. Either copy a similar `.blend` in `assets/blender/` to `<new_key>.blend`, or start
   from Blender's empty scene. Key names are `lower_snake_case`.
2. Set the scene's custom properties (Properties editor > Scene > Custom Properties):
   - `ttudx_class`: one of `Locomotive`, `Tender`, `FreightCar`, `PassengerCar`,
     `Building`, `Structure`, `Prop` (required);
   - `ttudx_author` and `ttudx_licence` (optional; they go into the manifest).
3. Model it following the conventions below, save, `run.sh export_all`.
4. The game can now spawn it by key. Until the `.glb` exists the game shows a magenta
   box of the model's size (or orange 2 m box for a key it has never heard of).

For a whole family of models, a generator in `tools/blender/generators/` is often
quicker: a Python file with `KEY`, `CLASS` and `build(collection, materials)`, using
the helpers in `ttudx_blender.py` and `ttudx_kit.py`. Generators only make first passes;
once the `.blend` exists, it is the source and the generator will not overwrite it
without `--force`.

## Conventions

### Units and scale

Real-world metres, Blender's default unit scale 1.0. Standard gauge is 1.435 m between
the inner faces of the rails; wheel back-to-back is 1.36 m. Coupler centres are
0.876 m above top of rail. Model the period at its real size: a 4-4-0 is about 10 m
over couplers, a freight car 9.5 to 10 m, a coach about 18 m.

### Which way is the front: **+Y in Blender, -Z in Bevy**

The front of every model faces **Blender +Y**. The glTF exporter turns Blender's
Z-up into glTF's Y-up, which makes Blender +Y become **-Z in Bevy, Bevy's forward**.
So in the game `Transform::looking_to(direction, Vec3::Y)` points a model's front along
`direction`, with no extra rotation. +X is the model's right as seen from behind it,
+Z (Blender) is up.

In Blender's own views, the front is what you see from **Back view (Ctrl+Numpad 1)**;
Front view (Numpad 1) shows the rear. That is the price of matching Bevy.

What "front" means:
- locomotives: the smokebox end; tenders: the end that couples to the engine;
- cars: the A end (the end without the hand brake);
- buildings and structures: the side that faces the track (depot platform, water
  tower spout);
- signals: the face the approaching driver sees; turn the signal to look at the
  trains it governs. Arms extend to the driver's right (Blender -X);
- tents: the door.

The exporter refuses a vehicle whose `coupler_front` is not ahead of `coupler_rear`.
The viewer draws a yellow arrow beside each model pointing at Bevy's forward; the
model's front should be at the arrow's head.

### Origin

- **Vehicles:** on the track centreline, at **top of rail** (z = 0), midway between the
  coupler faces. Wheels touch z = 0 (flanges dip a few centimetres below).
- **Everything else:** at **ground level** (z = 0), in the middle of the footprint, or
  at a meaningful point named in the generator (a signal's mast foot).

Leave object transforms unrotated and unscaled where you can; the exporter measures in
world space, so it is not fatal, but the game will animate bogies and wheels about
their local axes.

### Object names and attachment points

The `.glb` keeps object names, and Bevy gives each node a `Name`, so the game finds
parts by these names. Empties mark points:

| Name | Where | Required for |
|---|---|---|
| `coupler_front`, `coupler_rear` | coupler face, on the centreline at coupler height | every vehicle |
| `pivot_front`, `pivot_rear` | truck centre on the centreline at top of rail; for rigid wheelbases (a 4-4-0's drivers) a virtual pivot mid-wheelbase | every vehicle |
| `stack` | top of the smoke stack, for smoke | steam locomotives |
| `lamp_front`, `lamp_rear`, `lamp` | lens centre, facing out | when there is a lamp |
| `track_centre` | where the nearest track's centreline should run | buildings and structures beside track |
| `door` | doorway at floor level | buildings, tents |

Moving parts are separate objects with their origin on the axis they turn about:

- `bogie_front`, `bogie_rear`: truck frames, children of the matching `pivot_*` empty,
  turning about the vertical axis to follow curves.
- `wheelset_1` ... `wheelset_N`: one per axle, numbered from the front, children of
  their bogie (or of the body for rigid axles). Origin on the axle centre; they spin
  about local X. The origin's height above rail is the wheel radius, so the game can
  spin them at `speed / height`.
- `arm` (signal): turns about its local Y (Bevy -Z) at its origin; `spout` (water
  tower): turns about its local X at its hinge.

Everything else on a vehicle can be one `body` mesh. Fewer objects is better for the
game: each object becomes an entity, each material on it a draw.

### Not exported

- Anything in a collection named `Reference` (the generators put a length of track
  and a 1.75 m person there for scale), anything with *Disable in Renders* set, and
  cameras and lights.
- Objects whose names end in `_LOD1`, `_LOD2`, ...: see below.

### Levels of detail

The full-detail model has plain names. A lower level of detail of an object repeats its
name with `_LOD1`, `_LOD2` and so on (`body_LOD1`, `bogie_front_LOD1`), with the same
origin and parent. They are kept out of the main `.glb`. *Not yet done:* exporting them
to `<key>_lod1.glb` and the game switching to them; no model has LODs yet.

### Materials

Flat Principled BSDF materials: **Base Color and Roughness** (Metallic only sparingly,
as the game has no reflections to show it). No image textures, no node tricks: they do
not survive the trip to the game, and the exporter warns about image textures. Name
materials for what they are (`loco_red`, `iron`, `glass`) and reuse them across a
model. Shading is smooth with sharp edges by angle, which exports correctly.

### Triangle budgets (full detail)

| Class | Budget |
|---|---|
| Locomotive | 8000 |
| PassengerCar | 6000 |
| Tender, FreightCar | 4000 |
| Building, Structure | 3000 |
| Prop | 1500 |

The exporter counts triangles after modifiers and warns when a model is over. With
hundreds of trains and thousands of cars on screen, spend triangles on silhouette
(stacks, domes, roofs, wheels), not on things that vanish at a distance.

## What the exporter checks and writes

For each `.blend` it measures the exported objects (after modifiers) and writes into
the manifest:

- `size`: length (along the front axis, Blender Y), width (Blender X), height above the
  origin;
- for vehicles, `pivot_spacing` (between `pivot_front` and `pivot_rear`) and
  `coupler_length` (between the coupler faces);
- the triangle count, the class, author and licence.

So the manifest cannot drift from the models; `export_all --check` proves it. It refuses
to export a vehicle without its four empties or facing the wrong way, and warns when the
origin is off the coupler midpoint or the centreline, when the lowest point is not at
z = 0, when a model is over budget, or when a material uses an image.

## Files here

| File | Is |
|---|---|
| `run.sh`, `run.cmd` | launchers that find Blender |
| `export.py`, `export_all.py` | exporters (logic in `ttudx_export.py`) |
| `generate.py`, `generators/*.py` | first-pass model generators |
| `ttudx_blender.py` | shared constants (gauge, budgets, classes), materials, mesh builder |
| `ttudx_kit.py` | railway parts: wheelsets, trucks, couplers, underframes, reference track |
| `ttudx_manifest.py` | reads and writes `manifest.ron` |
