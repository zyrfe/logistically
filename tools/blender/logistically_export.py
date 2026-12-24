"""Export one .blend to .glb under the Logistically conventions, measuring it for the manifest.

Used by export.py (one file) and export_all.py (every stale file, or --check).
"""

import os
import re

import bpy
from mathutils import Vector

import logistically_blender as tb
import logistically_manifest as mf

EXPORTABLE_TYPES = {"MESH", "EMPTY", "CURVE", "SURFACE", "FONT", "META"}
LOD_SUFFIX = re.compile(r"_LOD([1-9])$")
VEHICLE_EMPTIES = ("coupler_front", "coupler_rear", "pivot_front", "pivot_rear")
TOLERANCE = 0.001  # metres; the manifest keeps millimetres


class ExportError(Exception):
    pass


def key_for(blend_path):
    """The model key is the .blend file's name without its extension."""
    return os.path.splitext(os.path.basename(blend_path))[0]


def glb_path_for(key):
    return os.path.join(tb.MODELS_DIR, f"{key}.glb")


def _in_reference(obj):
    def under_ref(coll):
        if coll.name == tb.REFERENCE_COLLECTION:
            return True
        return any(under_ref(parent) for parent in _parents_of(coll))

    return any(under_ref(c) for c in obj.users_collection)


def _parents_of(coll):
    return [c for c in bpy.data.collections if coll.name in c.children]


def exportable_objects(scene):
    out = []
    for obj in scene.objects:
        if obj.type not in EXPORTABLE_TYPES:
            continue
        if obj.hide_render or _in_reference(obj) or LOD_SUFFIX.search(obj.name):
            continue
        out.append(obj)
    return out


def measure(objects):
    """World-space bounds and triangle count of the evaluated (modifier-applied) meshes."""
    depsgraph = bpy.context.evaluated_depsgraph_get()
    lo = Vector((float("inf"),) * 3)
    hi = Vector((float("-inf"),) * 3)
    triangles = 0
    for obj in objects:
        if obj.type == "EMPTY":
            continue
        ev = obj.evaluated_get(depsgraph)
        mesh = ev.to_mesh()
        if mesh is None:
            continue
        mesh.calc_loop_triangles()
        triangles += len(mesh.loop_triangles)
        mw = ev.matrix_world
        for v in mesh.vertices:
            w = mw @ v.co
            lo = Vector(map(min, lo, w))
            hi = Vector(map(max, hi, w))
        ev.to_mesh_clear()
    if triangles == 0:
        raise ExportError("no exportable mesh in the file")
    return lo, hi, triangles


def _check_materials(objects, warnings):
    for obj in objects:
        for slot in getattr(obj, "material_slots", []):
            mat = slot.material
            if mat is None or not mat.use_nodes:
                continue
            for node in mat.node_tree.nodes:
                if node.type == "TEX_IMAGE":
                    warnings.append(
                        f"material {mat.name!r} uses an image texture; the conventions ask for "
                        "flat base colour and roughness only"
                    )
                    break


def build_entry(blend_path):
    """Measure the open file and return (manifest entry, warnings). Raises ExportError."""
    scene = bpy.context.scene
    key = key_for(blend_path)
    model_class = scene.get(tb.PROP_CLASS)
    if model_class not in tb.ALL_CLASSES:
        raise ExportError(
            f"scene property {tb.PROP_CLASS!r} is {model_class!r}; set it to one of "
            f"{', '.join(tb.ALL_CLASSES)} (Scene properties > Custom Properties)"
        )
    objects = exportable_objects(scene)
    lo, hi, triangles = measure(objects)
    warnings = []
    named = {o.name: o for o in objects}

    vehicle = None
    if model_class in tb.VEHICLE_CLASSES:
        missing = [n for n in VEHICLE_EMPTIES if n not in named]
        if missing:
            raise ExportError(f"a {model_class} needs empties named {', '.join(missing)}")
        pos = {n: named[n].matrix_world.translation for n in VEHICLE_EMPTIES}
        if pos["coupler_front"].y <= pos["coupler_rear"].y:
            raise ExportError("coupler_front is not ahead of coupler_rear: the front must face +Y")
        if pos["pivot_front"].y <= pos["pivot_rear"].y:
            raise ExportError("pivot_front is not ahead of pivot_rear: the front must face +Y")
        mid = (pos["coupler_front"].y + pos["coupler_rear"].y) / 2
        if abs(mid) > 0.01:
            warnings.append(f"origin is {mid:+.3f} m from the midpoint between the couplers")
        for n in VEHICLE_EMPTIES:
            if abs(pos[n].x) > 0.01:
                warnings.append(f"{n} is {pos[n].x:+.3f} m off the centreline")
        vehicle = {
            "pivot_spacing": pos["pivot_front"].y - pos["pivot_rear"].y,
            "coupler_length": pos["coupler_front"].y - pos["coupler_rear"].y,
        }
        if abs(lo.x + hi.x) / 2 > 0.05:
            warnings.append(f"vehicle is off the centreline by {(lo.x + hi.x) / 2:+.3f} m")
        if lo.z < -0.05:
            warnings.append(f"geometry reaches {lo.z:.3f} m below top of rail")
        if lo.z > 0.01:
            warnings.append(f"lowest point is {lo.z:.3f} m above top of rail: wheels should touch z = 0")
    else:
        if lo.z > 0.05:
            warnings.append(f"lowest point is {lo.z:.3f} m above the ground: origin should be at ground level")

    budget = tb.TRIANGLE_BUDGET[model_class]
    if triangles > budget:
        warnings.append(f"{triangles} triangles is over the {model_class} budget of {budget}")
    _check_materials(objects, warnings)

    entry = {
        "file": f"models/{key}.glb",
        "source": tb.rel_to_assets(blend_path),
        "class": mf.Ident(model_class),
        "size": {"length": hi.y - lo.y, "width": hi.x - lo.x, "height": hi.z},
        "vehicle": vehicle,
        "triangles": triangles,
        "author": str(scene.get(tb.PROP_AUTHOR, tb.DEFAULT_AUTHOR)),
        "licence": str(scene.get(tb.PROP_LICENCE, tb.DEFAULT_LICENCE)),
    }
    return entry, warnings, objects


def write_glb(objects, path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    for obj in bpy.context.view_layer.objects:
        obj.select_set(False)
    for obj in objects:
        obj.hide_set(False)
        obj.select_set(True)
    tmp = path + ".tmp.glb"
    bpy.ops.export_scene.gltf(
        filepath=tmp,
        export_format="GLB",
        use_selection=True,
        export_apply=True,
        export_yup=True,
        export_cameras=False,
        export_lights=False,
        export_animations=False,
        export_skins=False,
        export_morph=False,
        export_materials="EXPORT",
        export_normals=True,
        export_texcoords=False,
        export_tangents=False,
        export_extras=False,
    )
    os.replace(tmp, path)


def entries_differ(a, b):
    """Describe how two manifest entries differ beyond rounding, or return None."""
    if a is None:
        return "not in the manifest"
    diffs = []
    for field in ("file", "source", "class", "triangles", "author", "licence"):
        if str(a.get(field)) != str(b.get(field)):
            diffs.append(f"{field} {a.get(field)!r} -> {b.get(field)!r}")
    for k in ("length", "width", "height"):
        if abs(float(a["size"][k]) - float(b["size"][k])) > TOLERANCE:
            diffs.append(f"{k} {float(a['size'][k]):.3f} -> {float(b['size'][k]):.3f}")
    va, vb = a.get("vehicle"), b.get("vehicle")
    if (va is None) != (vb is None):
        diffs.append("vehicle spec added or removed")
    elif va:
        for k in ("pivot_spacing", "coupler_length"):
            if abs(float(va[k]) - float(vb[k])) > TOLERANCE:
                diffs.append(f"{k} {float(va[k]):.3f} -> {float(vb[k]):.3f}")
    return "; ".join(diffs) or None


def export_file(blend_path, models, write=True):
    """Open a .blend, export it and update `models` in place. Returns warnings.

    With write=False, only measures and compares; returns (warnings, drift or None).
    """
    bpy.ops.wm.open_mainfile(filepath=os.path.abspath(blend_path))
    key = key_for(blend_path)
    entry, warnings, objects = build_entry(blend_path)
    if not write:
        return warnings, entries_differ(models.get(key), entry)
    write_glb(objects, glb_path_for(key))
    models[key] = entry
    return warnings, None


def summary(key, entry):
    s = entry["size"]
    line = (f"{key}: {s['length']:.2f} x {s['width']:.2f} x {s['height']:.2f} m, "
            f"{entry['triangles']} triangles")
    if entry.get("vehicle"):
        v = entry["vehicle"]
        line += f", pivots {v['pivot_spacing']:.2f} m, over couplers {v['coupler_length']:.2f} m"
    return line
