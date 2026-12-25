"""Low-poly sculpting for scenery: meshes built from many small faceted solids, painted a
face at a time. Used by `logistically_flora.py` and `logistically_rocks.py`.

A `Sculpt` is a list of solids (vertices, faces, a material name for each face). Solids
can be moved and bent as a whole, faces buried inside a neighbour or in the ground are
thrown away to save triangles, and `finish` makes one object of what is left.
Coordinates follow README.md: metres, +Y is the front, +Z is up, ground at z = 0.
"""

import math

import bpy
from mathutils import Matrix, Vector

from logistically_blender import link

_PHI = (1 + 5 ** 0.5) / 2
_ICO = [Vector(v).normalized() for v in (
    (-1, _PHI, 0), (1, _PHI, 0), (-1, -_PHI, 0), (1, -_PHI, 0), (0, -1, _PHI), (0, 1, _PHI),
    (0, -1, -_PHI), (0, 1, -_PHI), (_PHI, 0, -1), (_PHI, 0, 1), (-_PHI, 0, -1), (-_PHI, 0, 1))]
_ICO_FACES = [
    (0, 11, 5), (0, 5, 1), (0, 1, 7), (0, 7, 10), (0, 10, 11), (1, 5, 9), (5, 11, 4), (11, 10, 2),
    (10, 7, 6), (7, 1, 8), (3, 9, 4), (3, 4, 2), (3, 2, 6), (3, 6, 8), (3, 8, 9), (4, 9, 5),
    (2, 4, 11), (6, 2, 10), (8, 6, 7), (9, 8, 1)]


class Solid:
    """Vertices, faces (tuples of indices) and each face's material name. `tag` says what
    it is part of; `hides` is true for closed, nearly convex solids that can bury others."""

    def __init__(self, verts, faces, mats, tag="", hides=False):
        self.verts = [Vector(v) for v in verts]
        self.faces = list(faces)
        self.mats = [mats] * len(self.faces) if isinstance(mats, str) else list(mats)
        self.tag = tag
        self.hides = hides

    def normal(self, face):
        """Newell's normal, unit length (zero for a face with no area)."""
        n = Vector((0, 0, 0))
        pts = [self.verts[i] for i in face]
        for a, b in zip(pts, pts[1:] + pts[:1]):
            n += a.cross(b)
        return n.normalized() if n.length > 1e-12 else n

    def middle(self, face):
        return sum((self.verts[i] for i in face), Vector((0, 0, 0))) / len(face)

    def orient(self, centre=None):
        """Turn every face outwards from a centre (for solids that bulge around it)."""
        c = centre if centre is not None else sum(self.verts, Vector((0, 0, 0))) / len(self.verts)
        self.faces = [f if self.normal(f).dot(self.middle(f) - c) >= 0 else tuple(reversed(f)) for f in self.faces]
        return self

    def planes(self):
        return [(n, n.dot(self.verts[f[0]])) for f in self.faces if (n := self.normal(f)).length > 0.5]

    def keep(self, test):
        """Keep only the faces for which test(face) holds."""
        kept = [(f, m) for f, m in zip(self.faces, self.mats) if test(f)]
        self.faces = [f for f, _ in kept]
        self.mats = [m for _, m in kept]


class Sculpt:
    def __init__(self):
        self.solids = []

    def add(self, solid):
        self.solids.append(solid)
        return solid

    def tagged(self, *tags):
        return [s for s in self.solids if s.tag in tags]

    # -- shapes ------------------------------------------------------------------------

    def lump(self, mat, centre, size, rng, jitter=0.16, tag="crown"):
        """A 20-triangle irregular lump: one tuft of foliage, a clod."""
        c, s = Vector(centre), Vector(size)
        turn = Matrix.Rotation(rng.uniform(0, 6.28), 3, "Z") @ Matrix.Rotation(rng.uniform(0, 6.28), 3, "X")
        verts = []
        for v in _ICO:
            d = (turn @ v) * (1 + rng.uniform(-jitter, jitter))
            verts.append(c + Vector((d.x * s.x, d.y * s.y, d.z * s.z)))
        return self.add(Solid(verts, _ICO_FACES, mat, tag, True).orient(c))

    def gem(self, mat, centre, size, rng, sides=5, jitter=0.2, tag="crown"):
        """A lump of only 2 x `sides` triangles, for the smallest tufts."""
        c, s = Vector(centre), Vector(size)
        phase = rng.uniform(0, 6.28)
        verts = [c + Vector((0, 0, s.z)), c - Vector((0, 0, s.z))]
        for k in range(sides):
            a = phase + 2 * math.pi * k / sides
            j = 1 + rng.uniform(-jitter, jitter)
            verts.append(c + Vector((s.x * j * math.cos(a), s.y * j * math.sin(a), s.z * rng.uniform(-0.35, 0.35))))
        faces = []
        for k in range(sides):
            a, b = 2 + k, 2 + (k + 1) % sides
            faces += [(0, a, b), (1, b, a)]
        return self.add(Solid(verts, faces, mat, tag, True).orient(c))

    def dome(self, mat, centre, size, rng, sides=6, jitter=0.15, shoulder=0.6, tag="crown", peak=None):
        """A mound open underneath, 3 x `sides` triangles: `centre` is on the ground."""
        c, s = Vector(centre), Vector(size)
        phase = rng.uniform(0, 6.28)
        px, py = peak or (rng.uniform(-0.2, 0.2), rng.uniform(-0.2, 0.2))
        verts = [c + Vector((px * s.x, py * s.y, s.z))]
        for ring, (r, z) in enumerate(((0.72, shoulder), (1.0, 0.0))):
            for k in range(sides):
                a = phase + 2 * math.pi * (k + 0.5 * ring) / sides
                j = r * (1 + rng.uniform(-jitter, jitter))
                h = z * s.z * (1 + rng.uniform(-jitter, jitter)) if ring == 0 else 0.0
                verts.append(c + Vector((s.x * j * math.cos(a), s.y * j * math.sin(a), h)))
        faces = []
        for k in range(sides):
            n = (k + 1) % sides
            a, b, o, q = 1 + k, 1 + n, 1 + sides + k, 1 + sides + n
            faces += [(0, a, b), (a, o, b), (b, o, q)]
        return self.add(Solid(verts, faces, mat, tag).orient(c - Vector((0, 0, s.z))))

    def tube(self, mat, points, radii, sides=5, start=None, end=None, tag="limb", ragged=0.0, rng=None, phase=0.0):
        """A round bar through `points`. `start` and `end` name the materials of its flat
        ends (None leaves that end open); a radius of 0 brings it to a point there."""
        pts = [Vector(p) for p in points]
        verts, faces, mats, rings = [], [], [], []
        side = None
        for i, (p, r) in enumerate(zip(pts, radii)):
            d = (pts[min(i + 1, len(pts) - 1)] - pts[max(i - 1, 0)]).normalized()
            if side is None:
                side = d.cross(Vector((0, 0, 1)) if abs(d.z) < 0.9 else Vector((1, 0, 0))).normalized()
            side = (side - d * side.dot(d)).normalized()
            up = d.cross(side)
            if r <= 0:
                rings.append([len(verts)] * sides)
                verts.append(p)
                continue
            rings.append(list(range(len(verts), len(verts) + sides)))
            for k in range(sides):
                a = phase + 2 * math.pi * k / sides
                v = p + side * (r * math.cos(a)) + up * (r * math.sin(a))
                if ragged and i == len(pts) - 1:
                    v += d * rng.uniform(-ragged, ragged)
                verts.append(v)
        for a, b in zip(rings, rings[1:]):
            for k in range(sides):
                n = (k + 1) % sides
                f = []
                for v in (a[k], a[n], b[n], b[k]):
                    if v not in f:
                        f.append(v)
                faces.append(tuple(f))
                mats.append(mat)
        if start:
            faces.append(tuple(reversed(rings[0])))
            mats.append(start)
        if end:
            faces.append(tuple(rings[-1]))
            mats.append(end)
        return self.add(Solid(verts, faces, mats, tag))

    def box(self, mat, centre, size, xf=None, tag="box", taper=1.0):
        """A box, its top scaled by `taper`. `xf` (a matrix) is applied last."""
        c, (hx, hy, hz) = Vector(centre), (v / 2 for v in size)
        verts = [c + Vector((x * hx * k, y * hy * k, z * hz)) for z, k in ((-1, 1.0), (1, taper))
                 for x, y in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
        if xf is not None:
            verts = [xf @ v for v in verts]
        faces = [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]
        return self.add(Solid(verts, faces, mat, tag, True).orient())

    def sheet(self, mat, points, tag="sheet"):
        """A flat face with nothing behind it (cloth, a shovel's blade); seen from both sides."""
        return self.add(Solid(points, [tuple(range(len(points)))], mat, tag))

    def blade(self, mat, foot, tip, width, bend=0.0, tag="blade"):
        """A leaf of grass: one triangle, or three when it bends over."""
        a, b = Vector(foot), Vector(tip)
        out = Vector((b.x - a.x, b.y - a.y, 0))
        out = out.normalized() if out.length > 1e-6 else Vector((1, 0, 0))
        w = Vector((-out.y, out.x, 0)) * (width / 2)
        if not bend:
            return self.add(Solid([a - w, a + w, b], [(0, 1, 2)], mat, tag))
        m = (a + b) / 2 + Vector((0, 0, bend))
        return self.add(Solid([a - w * 0.7, a + w * 0.7, m + w, m - w, b], [(0, 1, 2, 3), (3, 2, 4)], mat, tag))

    # -- whole sculpt ------------------------------------------------------------------

    def move(self, fn, *tags):
        for s in self.solids:
            if not tags or s.tag in tags:
                s.verts = [Vector(fn(v)) for v in s.verts]

    def cull_buried(self, margin=0.0):
        """Drop faces wholly inside another closed solid: nobody can see them."""
        hulls = [(s, s.planes()) for s in self.solids if s.hides]
        gone = []
        for s in self.solids:
            for i, f in enumerate(s.faces):
                pts = [s.verts[k] for k in f]
                if any(h is not s and all(n.dot(p) <= d - margin for n, d in planes for p in pts)
                       for h, planes in hulls):
                    gone.append((s, i))
        for s in self.solids:
            drop = {i for t, i in gone if t is s}
            if drop:
                s.mats = [m for i, m in enumerate(s.mats) if i not in drop]
                s.faces = [f for i, f in enumerate(s.faces) if i not in drop]

    def cull_below(self, z, down_only=False):
        """Drop faces wholly at or below a height (in the ground)."""
        for s in self.solids:
            s.keep(lambda f: not (all(s.verts[i].z <= z for i in f) and (not down_only or s.normal(f).z < 0.1)))

    def paint(self, rng, light, dark, tags=("crown",), threshold=0.25, noise=0.45):
        """Two tones: faces that look up to the sky go light, those beneath dark, with some
        chance either way so that the edge between them is ragged."""
        for s in self.solids:
            if s.tag in tags:
                s.mats = [light if s.normal(f).z + rng.uniform(-noise, noise) > threshold else dark for f in s.faces]

    def top(self, x, y, default=0.0):
        """Height of the highest surface over a point on the ground."""
        best = default
        for s in self.solids:
            for f in s.faces:
                p0 = s.verts[f[0]]
                for i in range(1, len(f) - 1):
                    a, b, c = p0, s.verts[f[i]], s.verts[f[i + 1]]
                    det = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y)
                    if abs(det) < 1e-9:
                        continue
                    u = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / det
                    v = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / det
                    if u >= -1e-6 and v >= -1e-6 and u + v <= 1 + 1e-6:
                        best = max(best, u * a.z + v * b.z + (1 - u - v) * c.z)
        return best

    def finish(self, name, collection, M, sharp_angle=25.0):
        """One mesh object holding everything, faceted where faces meet above an angle."""
        verts, faces, mats, names = [], [], [], []
        for s in self.solids:
            used = sorted({i for f in s.faces for i in f})
            at = {i: len(verts) + n for n, i in enumerate(used)}
            verts += [s.verts[i] for i in used]
            for f, m in zip(s.faces, s.mats):
                faces.append([at[i] for i in f])
                if m not in names:
                    names.append(m)
                mats.append(names.index(m))
        me = bpy.data.meshes.new(name)
        me.from_pydata(verts, [], faces)
        for n in names:
            me.materials.append(M[n])
        me.polygons.foreach_set("material_index", mats)
        me.update()
        me.shade_smooth()
        me.set_sharp_from_angle(angle=math.radians(sharp_angle))
        return link(bpy.data.objects.new(name, me), collection)


def polar(r, degrees, z=0.0):
    a = math.radians(degrees)
    return Vector((r * math.cos(a), r * math.sin(a), z))
