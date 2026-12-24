"""Render quick preview images of models straight from their .blend sources.

    blender -b -P tools/blender/preview.py -- [--out DIR] [--size WxH] [--yaw DEG] [key ...]

With no keys, renders every .blend in assets/blender/. For each model it writes
`<key>_front.png` (three-quarter view from the front, +Y) and `<key>_rear.png` (from the
rear quarter) into DIR (default `target/previews` under the project root, which is not
checked in). `--yaw` adds `<key>_yawDEG.png` seen from that bearing (0 is straight
in front, 90 from the right-hand side, +X). The Reference collection (track, 1.75 m person) is shown for scale.

Workbench with back-face culling on: a face whose normal points inwards disappears,
so inside-out geometry shows as a hole. Use the game-side viewer
(`cargo run -p logistically_assets --example viewer`) to see the exported .glb as the game does.
"""

import glob
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import bpy  # noqa: E402
from mathutils import Vector  # noqa: E402

import logistically_blender as tb  # noqa: E402


def parse():
    args = tb.script_args()
    out = os.path.join(tb.PROJECT_ROOT, "target", "previews")
    size = (900, 700)
    yaws = []
    keys = []
    it = iter(args)
    for a in it:
        if a == "--out":
            out = next(it)
        elif a == "--size":
            w, h = next(it).lower().split("x")
            size = (int(w), int(h))
        elif a == "--yaw":
            yaws.append(float(next(it)))
        else:
            keys.append(a)
    return out, size, yaws, keys


def bounds():
    lo = Vector((math.inf,) * 3)
    hi = Vector((-math.inf,) * 3)
    for obj in bpy.context.scene.objects:
        if obj.type != "MESH" or obj.name.startswith("REF_"):
            continue
        for c in obj.bound_box:
            w = obj.matrix_world @ Vector(c)
            lo = Vector(map(min, lo, w))
            hi = Vector(map(max, hi, w))
    return lo, hi


def render(key, out, size, yaws):
    scene = bpy.context.scene
    for coll in bpy.data.collections:
        if coll.name == tb.REFERENCE_COLLECTION:
            coll.hide_render = False
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.render.resolution_x, scene.render.resolution_y = size
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = False
    sh = scene.display.shading
    sh.light = "STUDIO"
    sh.color_type = "MATERIAL"
    sh.show_shadows = True
    sh.show_cavity = True
    sh.cavity_type = "WORLD"
    sh.show_backface_culling = True
    sh.background_type = "VIEWPORT"
    sh.background_color = (0.62, 0.72, 0.82)
    scene.display.shadow_focus = 0.2
    scene.view_settings.view_transform = "Standard"

    lo, hi = bounds()
    centre = (lo + hi) / 2
    radius = max((hi - lo).length / 2, 1.0)
    cam_data = bpy.data.cameras.new("preview_cam")
    cam_data.lens = 50
    cam = bpy.data.objects.new("preview_cam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam
    dist = radius * 3.1
    views = [("front", 35.0), ("rear", 215.0)] + [(f"yaw{y:g}", y) for y in yaws]
    for name, yaw in views:
        a = math.radians(yaw)
        # yaw 0 looks from straight in front (+Y) towards -Y.
        d = Vector((math.sin(a), math.cos(a), 0.55)).normalized()
        cam.location = centre + d * dist
        cam.rotation_euler = (centre - cam.location).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = os.path.join(out, f"{key}_{name}.png")
        bpy.ops.render.render(write_still=True)


def main():
    out, size, yaws, keys = parse()
    os.makedirs(out, exist_ok=True)
    blends = sorted(glob.glob(os.path.join(tb.BLEND_DIR, "*.blend")))
    if keys:
        by_key = {os.path.splitext(os.path.basename(b))[0]: b for b in blends}
        missing = [k for k in keys if k not in by_key]
        if missing:
            print(f"preview: no .blend for {', '.join(missing)}")
            sys.exit(2)
        blends = [by_key[k] for k in keys]
    for blend in blends:
        key = os.path.splitext(os.path.basename(blend))[0]
        bpy.ops.wm.open_mainfile(filepath=blend)
        render(key, out, size, yaws)
        print(f"preview: {key}")
    print(f"preview: {len(blends)} models rendered into {out}")


main()
