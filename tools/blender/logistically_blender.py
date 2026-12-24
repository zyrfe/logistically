"""Shared helpers for Logistically Blender scripts: paths, scene metadata, materials and a
small mesh builder for the procedural generators.

Runs inside Blender's own Python (bpy). Conventions are described in README.md next to
this file; the numbers that encode them live here so every script agrees.
"""

import math
import os
import sys

import bmesh
import bpy
from mathutils import Matrix, Vector

# ---------------------------------------------------------------------------------------
# Conventions (see README.md)
# ---------------------------------------------------------------------------------------

GAUGE = 1.435
"""Standard gauge, between the inner faces of the rail heads, in metres."""

COUPLER_HEIGHT = 0.876
"""Coupler centre above top of rail (34.5 in), in metres."""

REFERENCE_COLLECTION = "Reference"
"""Objects in a collection with this name are guides for the artist and never exported."""

VEHICLE_CLASSES = ("Locomotive", "Tender", "FreightCar", "PassengerCar")
ALL_CLASSES = VEHICLE_CLASSES + ("Building", "Structure", "Prop")

TRIANGLE_BUDGET = {
    "Locomotive": 8000,
    "Tender": 4000,
    "FreightCar": 4000,
    "PassengerCar": 6000,
    "Building": 3000,
    "Structure": 3000,
    "Prop": 1500,
}
"""Most triangles a model of each class may have at full detail (LOD0)."""

DEFAULT_AUTHOR = "Logistically project (procedural first pass)"
DEFAULT_LICENCE = "UNLICENSED: proprietary to the Logistically project, same terms as its code"

# Scene custom properties that carry a model's metadata inside its .blend. The model's
# key is not stored: it is always the .blend file's name.
PROP_CLASS = "logistically_class"
PROP_AUTHOR = "logistically_author"
PROP_LICENCE = "logistically_licence"

# ---------------------------------------------------------------------------------------
# Paths
# ---------------------------------------------------------------------------------------

TOOLS_DIR = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.normpath(os.path.join(TOOLS_DIR, "..", ".."))
ASSETS_DIR = os.path.join(PROJECT_ROOT, "assets")
BLEND_DIR = os.path.join(ASSETS_DIR, "blender")
MODELS_DIR = os.path.join(ASSETS_DIR, "models")
MANIFEST_PATH = os.path.join(MODELS_DIR, "manifest.ron")


def script_args():
    """Arguments after `--` on the Blender command line."""
    if "--" in sys.argv:
        return sys.argv[sys.argv.index("--") + 1:]
    return []


def rel_to_assets(path):
    """Path relative to the assets folder, with forward slashes (as Bevy wants)."""
    return os.path.relpath(os.path.abspath(path), ASSETS_DIR).replace(os.sep, "/")


# ---------------------------------------------------------------------------------------
# Scene
# ---------------------------------------------------------------------------------------


def new_scene(key, model_class, author=DEFAULT_AUTHOR, licence=DEFAULT_LICENCE):
    """Start from an empty file set up for a Logistically model, and return its main collection."""
    if model_class not in ALL_CLASSES:
        raise ValueError(f"unknown model class {model_class!r}; one of {ALL_CLASSES}")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.name = key
    scene.unit_settings.system = "METRIC"
    scene.unit_settings.scale_length = 1.0
    scene.unit_settings.length_unit = "METERS"
    scene[PROP_CLASS] = model_class
    scene[PROP_AUTHOR] = author
    scene[PROP_LICENCE] = licence
    _MATERIALS.clear()
    main = bpy.data.collections.new(key)
    scene.collection.children.link(main)
    return main


def save_blend(path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    # Hand edits live in the .blend; do not leave .blend1 backups next to it.
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=path, compress=True)


def reference_collection():
    coll = bpy.data.collections.get(REFERENCE_COLLECTION)
    if coll is None:
        coll = bpy.data.collections.new(REFERENCE_COLLECTION)
        bpy.context.scene.collection.children.link(coll)
        coll.hide_render = True
        coll.color_tag = "COLOR_05"
    return coll


def link(obj, collection):
    collection.objects.link(obj)
    return obj


def empty(name, location, collection, parent=None, size=0.25, display="PLAIN_AXES"):
    """A named empty, used for attachment points. `location` is in world space."""
    obj = bpy.data.objects.new(name, None)
    obj.empty_display_type = display
    obj.empty_display_size = size
    place(obj, location, parent)
    return link(obj, collection)


def place(obj, world_location, parent=None):
    """Set an object's world location, parenting it without rotation or scale."""
    if parent is not None:
        obj.parent = parent
        obj.matrix_parent_inverse = Matrix.Identity(4)
        obj.location = Vector(world_location) - world_position(parent)
    else:
        obj.location = Vector(world_location)


def world_position(obj):
    pos = Vector(obj.location)
    p = obj.parent
    while p is not None:
        pos += Vector(p.location)
        p = p.parent
    return pos


# ---------------------------------------------------------------------------------------
# Materials
# ---------------------------------------------------------------------------------------

_MATERIALS = {}


def srgb_to_linear(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def material(name, hex_colour, roughness=0.75, metallic=0.0):
    """A flat Principled material: base colour (sRGB hex) and roughness, nothing else.

    These survive glTF export unchanged and become Bevy `StandardMaterial`s.
    """
    if name in _MATERIALS:
        return _MATERIALS[name]
    h = hex_colour.lstrip("#")
    srgb = [int(h[i:i + 2], 16) / 255.0 for i in (0, 2, 4)]
    lin = [srgb_to_linear(c) for c in srgb] + [1.0]
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = lin
    bsdf.inputs["Roughness"].default_value = roughness
    bsdf.inputs["Metallic"].default_value = metallic
    mat.diffuse_color = lin
    mat.roughness = roughness
    _MATERIALS[name] = mat
    return mat


# ---------------------------------------------------------------------------------------
# Mesh building
# ---------------------------------------------------------------------------------------

_AXES = {
    # axis -> function(u, v, t) giving a point, where t runs along the axis and (u, v)
    # span the plane across it.
    "X": lambda u, v, t: (t, u, v),
    "Y": lambda u, v, t: (u, t, v),
    "Z": lambda u, v, t: (u, v, t),
}


class Part:
    """Accumulates closed solids into one mesh object.

    Coordinates are in the part's own space: the object's origin is (0, 0, 0) of the
    geometry given here, and `finish` places that origin in the world.
    """

    def __init__(self, name):
        self.name = name
        self.bm = bmesh.new()
        self.materials = []

    def _mat(self, mat):
        if mat not in self.materials:
            self.materials.append(mat)
        return self.materials.index(mat)

    # -- core --------------------------------------------------------------------------

    def loft(self, mat, rings, cap_start=True, cap_end=True, xf=None, wrap=False):
        """Skin a sequence of rings (lists of 3D points, all the same length).

        A ring whose points all coincide becomes a single pole vertex. With `wrap`, the
        last ring joins back to the first (a closed tube such as a tyre) and there are no
        caps.
        """
        if wrap:
            cap_start = cap_end = False
        bm = self.bm
        mi = self._mat(mat)
        vrings = []
        for ring in rings:
            pts = [Vector(p) for p in ring]
            if xf is not None:
                pts = [xf @ p for p in pts]
            if all((p - pts[0]).length < 1e-7 for p in pts):
                v = bm.verts.new(pts[0])
                vrings.append([v] * len(pts))
            else:
                vrings.append([bm.verts.new(p) for p in pts])
        if wrap:
            vrings.append(vrings[0])
        n = len(rings[0])
        new_faces = []

        def add_face(verts):
            unique = []
            for v in verts:
                if v not in unique:
                    unique.append(v)
            if len(unique) >= 3:
                f = bm.faces.new(unique)
                f.material_index = mi
                new_faces.append(f)

        for a, b in zip(vrings, vrings[1:]):
            for i in range(n):
                j = (i + 1) % n
                add_face((a[i], a[j], b[j], b[i]))
        if cap_start and len(set(vrings[0])) > 2:
            add_face(list(reversed(vrings[0])))
        if cap_end and len(set(vrings[-1])) > 2:
            add_face(vrings[-1])
        bmesh.ops.recalc_face_normals(bm, faces=new_faces)
        return self

    # -- shapes ------------------------------------------------------------------------

    def block(self, mat, x0, x1, y0, y1, z0, z1, xf=None):
        """An axis-aligned box given by its extents."""
        ring0 = [(x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0)]
        ring1 = [(x, y, z1) for (x, y, _) in ring0]
        return self.loft(mat, [ring0, ring1], xf=xf)

    def box(self, mat, center, size, xf=None):
        cx, cy, cz = center
        sx, sy, sz = (s / 2 for s in size)
        return self.block(mat, cx - sx, cx + sx, cy - sy, cy + sy, cz - sz, cz + sz, xf=xf)

    def prism(self, mat, axis, profile, t0, t1, xf=None):
        """Extrude a 2D profile along an axis from t0 to t1.

        The profile's (u, v) are (y, z) for axis X, (x, z) for axis Y, (x, y) for axis Z.
        """
        f = _AXES[axis]
        rings = [[f(u, v, t) for (u, v) in profile] for t in (t0, t1)]
        return self.loft(mat, rings, xf=xf)

    def lathe(self, mat, axis, center, profile, segments=16, xf=None, phase=0.0, wrap=False):
        """Revolve a profile of (radius, offset-along-axis) points about an axis.

        With `wrap` the profile is a closed loop (a ring or tyre).
        """
        f = _AXES[axis]
        c = Vector(center)
        rings = []
        for r, t in profile:
            ring = []
            for k in range(segments):
                a = phase + 2 * math.pi * k / segments
                ring.append(c + Vector(f(r * math.cos(a), r * math.sin(a), t)))
            rings.append(ring)
        return self.loft(mat, rings, xf=xf, wrap=wrap)

    def cylinder(self, mat, axis, center, radius, length, segments=12, xf=None):
        h = length / 2
        return self.lathe(mat, axis, center, [(radius, -h), (radius, h)], segments, xf=xf)

    def beam(self, mat, p0, p1, width, height=None, up=(0, 0, 1)):
        """A square-section bar from p0 to p1 (rods, braces, ropes, ladder rails)."""
        height = width if height is None else height
        p0, p1 = Vector(p0), Vector(p1)
        d = (p1 - p0).normalized()
        upv = Vector(up)
        if abs(d.dot(upv)) > 0.99:
            upv = Vector((1, 0, 0)) if abs(d.x) < 0.9 else Vector((0, 1, 0))
        side = d.cross(upv).normalized() * (width / 2)
        top = side.cross(d).normalized() * (height / 2)
        corners = [-side - top, side - top, side + top, -side + top]
        rings = [[p + c for c in corners] for p in (p0, p1)]
        return self.loft(mat, rings)

    # -- output ------------------------------------------------------------------------

    def finish(self, collection, location=(0, 0, 0), parent=None, sharp_angle=40.0):
        """Make the mesh object, smooth-shaded with sharp edges above `sharp_angle`."""
        me = bpy.data.meshes.new(self.name)
        self.bm.to_mesh(me)
        self.bm.free()
        for m in self.materials:
            me.materials.append(m)
        me.shade_smooth()
        me.set_sharp_from_angle(angle=math.radians(sharp_angle))
        obj = bpy.data.objects.new(self.name, me)
        place(obj, location, parent)
        return link(obj, collection)


def rot(axis, degrees, about=(0, 0, 0)):
    """A rotation matrix about a point, for the `xf` argument of Part shapes."""
    p = Vector(about)
    return Matrix.Translation(p) @ Matrix.Rotation(math.radians(degrees), 4, axis) @ Matrix.Translation(-p)


def arc(cx, cy, rx, ry, a0, a1, steps):
    """Points on an elliptical arc, angles in degrees, for building profiles."""
    pts = []
    for k in range(steps + 1):
        a = math.radians(a0 + (a1 - a0) * k / steps)
        pts.append((cx + rx * math.cos(a), cy + ry * math.sin(a)))
    return pts
