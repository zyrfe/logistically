# Logistically models: the Blender pipeline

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
| `tools/blender/run.sh preview [--yaw DEG] [key ...]` | Renders quick Workbench images of the `.blend` sources (front and rear quarter, back faces culled) into `target/previews/` |
| `cargo run -p logistically_assets --example viewer` | Shows every model; add `-- --model boxcar` for one, or `-- --models boxcar,depot,hotel --per-row 4` for a chosen set |
| `cargo run -p logistically_assets --example viewer --features hot_reload` | Same, reloading `.glb` files as they are re-exported |

Without the launchers: `blender -b --factory-startup --python-exit-code 1 -P tools/blender/export_all.py -- --force`.

## Changing a model

1. Open `assets/blender/<key>.blend` in Blender and edit it.
2. Save, then run `tools/blender/run.sh export_all`. It prints the measured size,
   triangle count and any convention it thinks you broke.
3. Look at it: `cargo run -p logistically_assets --example viewer -- --model <key>`. If the
   viewer (or the game) runs with the `hot_reload` feature, step 2 alone updates it
   on screen.

## Adding a model

1. Either copy a similar `.blend` in `assets/blender/` to `<new_key>.blend`, or start
   from Blender's empty scene. Key names are `lower_snake_case`.
2. Set the scene's custom properties (Properties editor > Scene > Custom Properties):
   - `logistically_class`: one of `Locomotive`, `Tender`, `FreightCar`, `PassengerCar`,
     `Building`, `Structure`, `Prop` (required);
   - `logistically_author` and `logistically_licence` (optional; they go into the manifest).
3. Model it following the conventions below, save, `run.sh export_all`.
4. The game can now spawn it by key. Until the `.glb` exists the game shows a magenta
   box of the model's size (or orange 2 m box for a key it has never heard of).

For a whole family of models, a generator in `tools/blender/generators/` is often
quicker: a Python file with `KEY`, `CLASS` and `build(collection, materials)`, using
the helpers in `logistically_blender.py`, `logistically_kit.py` (rolling stock) and `logistically_build.py`
(walls, roofs, windows, doors, porches, fences, trestle bents). Generators are loaded
from their files under private module names, so a key may share a name with a Python
standard module (`platform`). Generators only make first passes;
once the `.blend` exists, it is the source and the generator will not overwrite it
without `--force`.

Scenery comes in states that must match (a tree standing and felled, a rock whole, drilled
and blasted), so those generators are a line each and the shapes are described once, in
`logistically_flora.py` (`SPECIES`) and `logistically_rocks.py` (`ROCKS`, `WORK`). After changing one,
regenerate all its states. A tree also has a far model, `<tree>_far`: the same height, spread,
foot and colours in 12 to 30 triangles, for merging into whole forests seen from 500 m and
beyond. It is measured from the full tree, so regenerate it too; a new species needs a line in
`FAR` as well as in `SPECIES`, and a generator for each of the three. Hand edits to one state do not carry over to the others.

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
  tower spout), or for town buildings the street (the front door);
- tileable pieces (platforms, docks, conveyors): along their length, with the track
  on their +X side (see Tileable pieces); buffer stops: towards the approaching train;
- cabooses: the end without the stove and marker lamps; road wagons, ropeway buckets:
  the way they travel;
- signals: the face the approaching driver sees; turn the signal to look at the
  trains it governs. Arms extend to the driver's right (Blender -X);
- tents: the door;
- tunnel portals and culverts: out of the hill or embankment (the bore runs back
  along -Y); level crossings and trestles: along the track, either way.

The exporter refuses a vehicle whose `coupler_front` is not ahead of `coupler_rear`.
The viewer draws a yellow arrow beside each model pointing at Bevy's forward; the
model's front should be at the arrow's head.

### Origin

- **Vehicles:** on the track centreline, at **top of rail** (z = 0), midway between the
  coupler faces. Wheels touch z = 0 (flanges dip a few centimetres below).
- **Everything else:** at **ground level** (z = 0), in the middle of the footprint, or
  at a meaningful point named in the generator (a signal's mast foot, a yard crane's
  slewing axis, the bottom of a ropeway bucket).
- **Track furniture that sits on the rails** (`buffer_stop`): like a vehicle, on the
  centreline at top of rail, under the face that trains stop against.
- **Pieces the track runs on or through** (`trestle_deck`, `tunnel_portal`,
  `level_crossing`): on the track centreline at **top of rail**, with the track along Y.
  Top of rail is 0.42 m above the formation. `trestle_deck` is mid-length,
  `tunnel_portal` is in the plane of the portal's face with +Y out of the hill.
- **Vegetation and rocks:** on the ground at the trunk (or the middle). They have no
  front; turn copies at random. Rocks and bushes are sunk a little into the ground.
  `rock_outcrop` and `scree` do have a front: +Y points downhill.
- **What clearing leaves:** `<tree>_felled` has its stump at the origin and the trunk lying
  along +Y; `<rock>_drilled` and `<rock>_blasted` have the same origin and heading as the
  rock. Each can take the place of the whole one without moving.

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
| `buffer_face` | face of the buffer beam at coupler height | buffer stops |
| `chute_mouth` | where a chute or spout lets the load go (child of the moving `spout`) | chutes, elevators, headframes |
| `outlet`, `inlet` | where dry bulk leaves and enters a bin | bins |
| `ramp_top`, `gate`, `team_door`, `barn_door` | loading ramp top at car-floor height, gateways, other doors | pens, sheds, farms |
| `hook` | crane hook | cranes |
| `rope_left`, `rope_right`; `rope` | rope centre in each tower saddle; rope centre under a bucket's wheels | aerial ropeways |
| `belt_front`, `belt_rear` | top of the belt on the centreline at each end | conveyors |
| `load`, `wagon_front`, `wagon_rear` | bed floor centre and axle centres on the ground | road wagons |
| `shaft`, `stack`, `charging`, `casting`, `log_deck`, `lumber`, `larry_track` | working points named in each generator's docstring | industry |
| `lamp_rear_left` | the second rear marker lamp (`lamp_rear` is the right-hand one) | cabooses |
| `top` | top of the cap (`trestle_bent`, 6.0 m up: the underside of the deck's stringers, 0.85 m below top of rail); top of the coping (`culvert`) | civil works |
| `wire_1` ... `wire_4` | top of each insulator, from -X to +X, where a wire rests | telegraph poles |
| `road_left`, `road_right` | the road's centreline where a crossing's approaches meet the ground | level crossings |
| `bucket` | bottom of the hanging bucket | wells |

Moving parts are separate objects with their origin on the axis they turn about:

- `bogie_front`, `bogie_rear`: truck frames, children of the matching `pivot_*` empty,
  turning about the vertical axis to follow curves.
- `wheelset_1` ... `wheelset_N`: one per axle, numbered from the front, children of
  their bogie (or of the body for rigid axles). Origin on the axle centre; they spin
  about local X. The origin's height above rail is the wheel radius, so the game can
  spin them at `speed / height`.
- `arm` (signal): turns about its local Y (Bevy -Z) at its origin; `spout` (water
  tower, coal chute, grain elevator): turns about its local X at its hinge, positive
  raising it; `target` (switch stand) and `jib` (yard crane): turn about local Z at
  their origin; `sheave` (headframe): spins about local X at its axle.

Everything else on a vehicle can be one `body` mesh. Fewer objects is better for the
game: each object becomes an entity, each material on it a draw.

### Tileable pieces

Platforms, docks, conveyors, trestle decks, retaining walls and fences are laid end to
end. They run along Blender Y, their
ends are flat, and their cross-section is constant (posts and idlers repeat at a pitch
that divides the length, inset half a pitch from each end), so copies placed every
manifest `length` butt together with no gap or overlap. A tileable piece beside a
track has the track along its +X side; turn it 180 degrees for the other side. A `trestle_deck` carries the track on itself
instead, centred on it; it wants a `trestle_bent` under every tile joint and every
tile's middle (every 5 m), each standing on the ground with its `top` at the
stringers' underside: scale the bent along Z only by (height wanted / 6.0), or stack
bents for very tall bridges. A `retaining_wall` faces +X, towards the track, and can
also be scaled along Z. The `logistically_assets` tests check that every tileable model is
exactly one tile long.

### Not exported

- Anything in a collection named `Reference` (the generators put a length of track
  and a 1.75 m person there for scale), anything with *Disable in Renders* set, and
  cameras and lights.
- Objects whose names end in `_LOD1`, `_LOD2`, ...: see below.

### Levels of detail

The full-detail model has plain names. A lower level of detail of an object repeats its
name with `_LOD1`, `_LOD2` and so on (`body_LOD1`, `bogie_front_LOD1`), with the same
origin and parent. They are kept out of the main `.glb`. *Not yet done:* exporting them
to `<key>_lod1.glb` and the game switching to them; no model has LODs of this kind yet. Trees
have far models under keys of their own instead (`<tree>_far`, see Adding a model).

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
| `export.py`, `export_all.py` | exporters (logic in `logistically_export.py`) |
| `generate.py`, `generators/*.py` | first-pass model generators |
| `preview.py` | quick Workbench renders of the `.blend` sources, for checking by eye |
| `logistically_blender.py` | shared constants (gauge, budgets, classes), materials, mesh builder |
| `logistically_kit.py` | the shared palette, railway parts: wheelsets, trucks, couplers, underframes, reference track |
| `logistically_build.py` | building parts: walls and gables, roofs, windows, doors, porches, steps, fences, trestle bents, `recentre` |
| `logistically_sculpt.py` | faceted lumps, tubes and blades of grass for scenery, painted a face at a time; drops buried faces |
| `logistically_flora.py` | trees standing, felled and from far off, bushes, grass, flowers |
| `logistically_rocks.py` | rocks whole, drilled and blasted; flags, kegs, sledges |
| `logistically_site.py` | labourers, hand tools, cart wheels, a horse |
| `logistically_manifest.py` | reads and writes `manifest.ron` |
