"""Build first-pass models procedurally and save them as .blend sources.

    blender -b -P tools/blender/generate.py -- [--force] [key ...]

With no keys, runs every generator in tools/blender/generators/. An existing .blend is
never overwritten unless --force is given, because hand edits live there.
"""

import importlib
import importlib.util
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import logistically_blender as tb  # noqa: E402
import logistically_kit as kit  # noqa: E402

GENERATOR_DIR = os.path.join(tb.TOOLS_DIR, "generators")


def generator_modules():
    """Every generator, loaded from its file under a private module name, so a key that
    happens to match a standard module (`platform`) still finds its own generator."""
    names = sorted(
        f[:-3] for f in os.listdir(GENERATOR_DIR) if f.endswith(".py") and not f.startswith("_")
    )
    modules = {}
    for name in names:
        spec = importlib.util.spec_from_file_location(
            f"logistically_generator_{name}", os.path.join(GENERATOR_DIR, f"{name}.py")
        )
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        modules[name] = mod
    return modules


def main():
    args = tb.script_args()
    force = "--force" in args
    wanted = [a for a in args if not a.startswith("--")]
    modules = generator_modules()
    unknown = [w for w in wanted if w not in modules]
    if unknown:
        print(f"generate: no generator for {', '.join(unknown)}; have {', '.join(modules)}")
        sys.exit(2)

    made, skipped = [], []
    for name, mod in modules.items():
        if wanted and name not in wanted:
            continue
        path = os.path.join(tb.BLEND_DIR, f"{mod.KEY}.blend")
        if os.path.exists(path) and not force:
            skipped.append(mod.KEY)
            continue
        coll = tb.new_scene(mod.KEY, mod.CLASS)
        M = kit.palette()
        mod.build(coll, M)
        _add_reference(mod, M)
        tb.save_blend(path)
        made.append(mod.KEY)
        print(f"generate: wrote {tb.rel_to_assets(path)}")

    if skipped:
        print(
            "generate: kept existing (may hold hand edits; --force to overwrite): "
            + ", ".join(skipped)
        )
    print(f"generate: {len(made)} written, {len(skipped)} kept")


def _add_reference(mod, M):
    """Guides for the artist: track under vehicles, a person for scale. Not exported."""
    import bpy

    bpy.context.view_layer.update()
    xs, ys = [], []
    for obj in bpy.data.objects:
        if obj.type == "MESH":
            for corner in obj.bound_box:
                world = obj.matrix_world @ tb.Vector(corner)
                xs.append(world.x)
                ys.append(world.y)
    length = (max(ys) - min(ys)) if ys else 2.0
    if mod.CLASS in tb.VEHICLE_CLASSES:
        kit.reference_track(M, length)
    kit.reference_person(M, max(xs, default=1.0) + 1.0)


main()
