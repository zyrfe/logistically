"""Trees standing and felled, and ground cover, for the scenery generators.

Each species is one function that describes a standing tree (`Tree`): a trunk, limbs and
a crown of small lumps of foliage. `standing` and `felled` both start from it, so the two
always match in size and colour. All randomness is seeded by the species' name.

Foliage is painted in two tones, light where a face looks at the sky, and every lump is
faceted, which is what makes a crown read as clumps of leaves rather than a ball.
"""

import math
import random
import zlib

from mathutils import Vector

from logistically_sculpt import Sculpt, Solid, polar


def seeded(name):
    return random.Random(zlib.crc32(name.encode()))


class Tree:
    """A standing tree. `path` and `radii` are the trunk from the ground up; `cut` is the
    height it is sawn through at; `lift` is how high the trunk lies above the ground under
    the middle of the crown once it is down, `crown_at` how far up the tree that is."""

    def __init__(self, bark, light, dark, path, radii, sides=6, cut=0.5, lift=1.0, crown_at=6.0, broken=False):
        self.bark, self.light, self.dark = bark, light, dark
        self.path, self.radii, self.sides = [Vector(p) for p in path], list(radii), sides
        self.cut, self.lift, self.crown_at, self.broken = cut, lift, crown_at, broken
        self.rest = Sculpt()  # limbs and crown

    def at(self, z):
        """The trunk's centre and radius at a height."""
        for (a, ra), (b, rb) in zip(zip(self.path, self.radii), zip(self.path[1:], self.radii[1:])):
            if z <= b.z:
                t = (z - a.z) / (b.z - a.z)
                return a.lerp(b, t), ra + (rb - ra) * t
        return self.path[-1], self.radii[-1]

    def limb(self, z, tip, r=None, sides=3, mid=None, taper=0.35, bark=None):
        """A branch from the trunk at a height out to a point."""
        c, rt = self.at(z)
        r = r or rt * 0.6
        pts, radii = [c], [r]
        if mid:
            pts.append(Vector(mid))
            radii.append(r * 0.75)
        pts.append(Vector(tip))
        radii.append(r * taper)
        self.rest.tube(bark or self.bark, pts, radii, sides, tag="limb")

    def tuft(self, centre, size, rng, small=False, jitter=0.26):
        if not isinstance(size, (tuple, list)):
            size = (size, size, size * 0.8)
        # No two clumps the same shape: stretched one way, squeezed the other.
        k = rng.uniform(0.86, 1.16)
        size = (size[0] * k, size[1] / k, size[2] * rng.uniform(0.9, 1.1))
        if small:
            self.rest.gem(self.light, centre, size, rng, jitter=jitter)
        else:
            self.rest.lump(self.light, centre, size, rng, jitter)

    def tier(self, z, radius, height, rng, spikes=6, droop=0.3, valley=0.68, lean=0.12, under=True):
        """A ring of conifer boughs: a drooping, ragged star, light and dark by turns."""
        c, _ = self.at(z)
        phase = rng.uniform(0, 6.28)
        top = c + Vector((0, 0, height))
        verts = [top, c + Vector((0, 0, height * 0.18))]
        tilt, tilt_at = rng.uniform(0, lean), rng.uniform(0, 6.28)
        for k in range(2 * spikes):
            a = phase + math.pi * k / spikes + rng.uniform(-0.12, 0.12)
            out = k % 2 == 0
            r = radius * (rng.uniform(0.78, 1.15) if out else valley * rng.uniform(0.85, 1.15))
            dz = -droop * height * rng.uniform(0.6, 1.3) if out else height * 0.16
            verts.append(c + Vector((r * math.cos(a), r * math.sin(a), dz + r * tilt * math.cos(a - tilt_at))))
        faces = []
        n = 2 * spikes
        for k in range(n):
            a, b = 2 + k, 2 + (k + 1) % n
            faces.append((0, a, b))
            if under:
                faces.append((1, b, a))
        self.rest.add(Solid(verts, faces, self.light, "bough"))

    # -- the two states ----------------------------------------------------------------

    def _paint(self, s, rng):
        s.paint(rng, self.light, self.dark)
        # Boughs are steep all round, so chance does more of the work.
        s.paint(rng, self.light, self.dark, ("bough",), threshold=0.42, noise=0.5)

    def standing(self, name):
        rng = seeded(name + " paint")
        s = Sculpt()
        s.tube(self.bark, self.path, self.radii, self.sides, tag="trunk", end=self.bark if self.broken else None,
               ragged=0.45 if self.broken else 0.0, rng=rng)
        s.solids += self.rest.solids
        s.cull_buried()
        self._paint(s, rng)
        return s

    def felled(self, name):
        """The stump at the origin and the rest of the tree lying along +Y beyond it."""
        rng = seeded(name + " paint")
        c, r = self.at(self.cut)
        keep = [i for i, p in enumerate(self.path) if p.z > self.cut + 0.05]
        s = Sculpt()
        s.tube(self.bark, [c] + [self.path[i] for i in keep], [r] + [self.radii[i] for i in keep], self.sides,
               start="log_end", end=self.bark if self.broken else None, tag="trunk",
               ragged=0.45 if self.broken else 0.0, rng=rng)
        s.solids += self.rest.solids
        s.cull_buried()
        # Lay it down: up becomes along +Y, and the side that was -Y is now on top.
        gap = r * 1.6 + 0.15
        middle, tip = self.crown_at - self.cut, self.path[-1].z - self.cut

        def height(along):
            """How high the trunk lies: held up by the crown, its top drooping back down."""
            if along < middle:
                k = max(0.0, along / middle)
                return r + (self.lift - r) * k * k * (3 - 2 * k)
            k = min(1.0, (along - middle) / max(tip - middle, 0.1))
            return self.lift * (1 - 0.72 * k * k)

        def down(v):
            along = v.z - self.cut
            axis, _ = self.at(v.z)
            return Vector((v.x - c.x, along + gap, -(v.y - axis.y) + height(along)))

        def crush(v):
            soft = max(height(v.z - self.cut) * 0.95, 0.05)
            v = down(v)
            if v.z >= soft:
                return Vector((v.x, v.y, soft + (v.z - soft) * 0.86))
            z = soft * math.exp((v.z - soft) / soft)
            return Vector((v.x * (1 + 0.18 * (1 - z / soft)), v.y, z * 1.06 - 0.08))

        s.move(down, "trunk")
        s.move(crush, "limb", "crown", "bough")
        for t in s.tagged("trunk"):
            t.verts = [Vector((v.x, v.y, max(v.z, -0.05))) for v in t.verts]
        s.cull_below(0.05 + 0.03 * self.lift)
        self._paint(s, rng)
        # The stump, with the hinge of torn wood the tree broke away from on its far side.
        foot = [i for i, p in enumerate(self.path) if p.z < self.cut - 0.05]
        s.tube(self.bark, [self.path[i] for i in foot] + [c], [self.radii[i] for i in foot] + [r], self.sides,
               end="log_end", tag="stump")
        s.add(Solid([c + Vector((-r * 0.7, r * 0.35, -0.01)), c + Vector((r * 0.7, r * 0.35, -0.01)),
                     c + Vector((r * 0.15, r * 0.5, r * 0.55))], [(0, 1, 2)], "log_end", "stump"))
        return s


# ---------------------------------------------------------------------------------------
# Species
# ---------------------------------------------------------------------------------------


def _shell(rng, n, spread=0.25, low=-0.75):
    """`n` directions spread evenly but not regularly over a ball, none below `low`."""
    out = []
    for k in range(n):
        z = 1 - (k + 0.5) / n * (1 - low)
        a = k * 2.39996 + rng.uniform(-spread, spread)
        r = math.sqrt(max(0.0, 1 - z * z))
        out.append(Vector((r * math.cos(a), r * math.sin(a), z)))
    return out


def _crown(t, rng, centre, size, n, lump, core=True, low=-0.6, flat=0.8):
    """Clumps of foliage over an egg-shaped crown, some proud of it and some sunk in."""
    c, s = Vector(centre), Vector(size)
    if core:
        t.tuft(c, (s.x * 0.72, s.y * 0.72, s.z * 0.72), rng, jitter=0.14)
    for d in _shell(rng, n, low=low):
        k = rng.uniform(0.7, 0.92)
        r = lump * rng.uniform(0.75, 1.25)
        t.tuft(c + Vector((d.x * s.x * k, d.y * s.y * k, d.z * s.z * k)), (r, r, r * flat), rng, small=True)


def broadleaf():
    """Shade tree (cottonwood or elm), about 12 m: a forked trunk under a tall lumpy crown."""
    rng = seeded("tree_broadleaf")
    t = Tree("bark", "foliage", "foliage_conifer", [(0, 0, -0.1), (0.05, 0, 0.7), (0.25, 0.1, 3.4), (0.1, 0.0, 6.5)],
             [0.72, 0.42, 0.33, 0.2], cut=0.6, lift=1.5, crown_at=6.5)
    t.limb(2.9, (-2.2, 0.7, 6.0), 0.2)
    t.limb(3.3, (2.3, -0.6, 6.4), 0.2)
    _crown(t, rng, (-0.2, 0.2, 8.3), (3.6, 3.4, 3.3), 23, 1.45, low=-0.6)
    t.tuft((2.6, -0.8, 6.5), (1.6, 1.45, 1.1), rng, small=True)
    t.tuft((-2.5, 0.9, 6.1), (1.5, 1.4, 1.0), rng, small=True)
    return t


def broadleaf_small():
    """Young broadleaf (box elder or willow), about 6 m, leaning, light green."""
    rng = seeded("tree_broadleaf_small")
    t = Tree("bark", "foliage_spring", "foliage", [(0, 0, -0.1), (0.0, 0, 0.4), (0.2, 0.1, 2.0), (0.35, 0.1, 3.6)],
             [0.26, 0.17, 0.13, 0.08], sides=5, cut=0.4, lift=0.75, crown_at=3.4)
    t.limb(1.7, (-0.8, -0.3, 3.0), 0.08)
    _crown(t, rng, (0.25, 0.1, 4.3), (1.8, 1.65, 1.55), 14, 0.85, low=-0.55)
    t.tuft((-0.95, -0.4, 3.2), (0.8, 0.75, 0.6), rng, small=True)
    return t


def broadleaf_wide():
    """Spreading oak, about 12 m tall and 13 m across: a short stout trunk, heavy level
    limbs, and foliage in separate shelves with dark between them."""
    rng = seeded("tree_broadleaf_wide")
    t = Tree("bark", "foliage_oak", "foliage_oak_dark", [(0, 0, -0.1), (0, 0, 0.8), (-0.15, 0.1, 2.8), (0.1, 0, 6.5)],
             [1.0, 0.62, 0.5, 0.3], cut=0.7, lift=2.0, crown_at=5.0)
    for a, r, z in ((15, 4.4, 5.6), (105, 3.9, 6.0), (195, 4.6, 5.3), (285, 4.0, 5.8)):
        t.limb(2.5 + rng.uniform(0, 0.6), polar(r, a, z), 0.27, mid=polar(r * 0.5, a + 8, z * 0.78))
        # A shelf of small clumps round the end of each limb, on a big one that fills it.
        c = polar(r * 0.8, a, z + 0.9)
        t.tuft(c, (1.9, 1.9, 1.1), rng, jitter=0.14)
        for k in range(3):
            w = rng.uniform(1.35, 1.75)
            t.tuft(c + polar(1.7, a + 120 * k + rng.uniform(-25, 25), rng.uniform(-0.15, 0.6)), (w, w, w * 0.72), rng, small=True)
    t.tuft((0, 0, 8.2), (3.4, 3.4, 1.9), rng, jitter=0.12)
    for k in range(6):
        w = rng.uniform(1.6, 2.0)
        t.tuft(polar(2.75 if k > 1 else 0.9, 90 * k + 90 * (k == 1) + rng.uniform(-15, 15), rng.uniform(10.1, 10.6) if k < 2 else rng.uniform(8.4, 9.5)), (w, w, w * 0.75), rng, small=True)
    return t


def birch():
    """Birch, about 11 m: two pale stems from one root, thin airy foliage in small drooping
    clumps with sky showing between them."""
    rng = seeded("tree_birch")
    t = Tree("bark_birch", "foliage_birch", "foliage",
             [(0, 0, -0.1), (0.05, 0, 0.5), (0.35, 0.1, 4.0), (0.2, 0.15, 7.6), (0.45, 0.1, 10.0)],
             [0.3, 0.2, 0.15, 0.09, 0.03], sides=5, cut=0.45, lift=0.8, crown_at=5.5)
    t.limb(0.75, (-1.05, -0.35, 7.6), 0.14, 4, mid=(-0.75, -0.25, 3.6), taper=0.3)
    c = Vector((-0.15, 0.0, 7.0))
    for k, d in enumerate(_shell(rng, 17, low=-0.95)):
        wide = 1.0 if d.z < 0.3 else 0.85
        r = rng.uniform(0.7, 1.05)
        at = c + Vector((d.x * 1.75 * wide, d.y * 1.65 * wide, d.z * 3.5)) * rng.uniform(0.68, 1.0)
        t.tuft(at, (r * 1.1, r * 1.1, r * 0.85), rng, small=k % 3 == 2, jitter=0.3)
    for z, a in ((4.4, 20), (5.2, 200), (6.0, 110)):
        t.limb(z, polar(1.4, a, z + 0.8), 0.05)
    return t


def pine():
    """Pine, about 16 m: a bare, bent, reddish trunk and an open crown of flat pads of
    needles held out on crooked limbs."""
    rng = seeded("tree_pine")
    t = Tree("bark_pine", "foliage_pine_light", "foliage_pine",
             [(0, 0, -0.1), (0, 0, 0.7), (0.35, 0.1, 5.0), (0.15, 0.3, 9.5), (0.6, 0.1, 14.4)],
             [0.6, 0.38, 0.3, 0.23, 0.08], cut=0.6, lift=1.0, crown_at=9.5)
    for z, a, r, w in ((7.6, 200, 2.7, 1.35), (8.9, 40, 2.9, 1.6), (9.9, 290, 2.6, 1.6), (10.9, 150, 2.6, 1.65),
                       (12.0, 20, 2.1, 1.55), (12.8, 250, 1.8, 1.5)):
        c, _ = t.at(z)
        tip = c + polar(r, a, 0.75)
        t.limb(z, tip, 0.12, mid=c + polar(r * 0.55, a + 12, 0.15))
        t.tuft(tip + Vector((0, 0, 0.25)), (w * 1.15, w, 0.7), rng)
        t.tuft(tip + polar(w * 0.8, a + rng.uniform(60, 120), rng.uniform(0.3, 0.6)), (w * 0.7, w * 0.7, 0.5), rng, small=True)
    t.tuft((0.5, 0.2, 14.5), (1.9, 1.7, 0.95), rng)
    t.tuft((0.9, -0.3, 15.4), (1.15, 1.1, 0.65), rng)
    t.limb(5.2, (1.4, -0.4, 5.5), 0.06)
    t.limb(6.4, (-0.6, 1.3, 6.5), 0.06)
    return t


def conifer():
    """Spruce, about 13 m: ragged drooping boughs almost to the ground, uneven all round."""
    rng = seeded("tree_conifer")
    t = Tree("bark", "foliage_conifer_light", "foliage_conifer", [(0, 0, -0.1), (0, 0, 0.6), (0.2, 0.05, 7.0), (0.1, 0.1, 13.2)],
             [0.38, 0.26, 0.17, 0.0], sides=5, cut=0.45, lift=0.8, crown_at=2.5)
    z, tiers = 1.3, 9
    for k in range(tiers):
        f = k / (tiers - 1)
        t.tier(z, (2.95 - 2.35 * f ** 0.9) * rng.uniform(0.9, 1.1), 2.6 - 1.05 * f, rng, 7 if k < 4 else 6 if k < 7 else 4)
        z += 1.42 - 0.22 * f
    return t


def conifer_tall():
    """Old fir, about 21 m: a long trunk clear of boughs for the lower third but for dead
    stubs, then a narrow, broken crown with gaps in it."""
    rng = seeded("tree_conifer_tall")
    t = Tree("bark", "foliage_fir_light", "foliage_conifer", [(0, 0, -0.1), (0, 0, 0.8), (0.25, 0, 9.0), (0.0, 0.15, 21.0)],
             [0.7, 0.45, 0.33, 0.0], cut=0.65, lift=0.85, crown_at=9.0)
    for z, a in ((4.2, 30), (5.3, 200), (6.1, 300)):
        t.limb(z, t.at(z)[0] + polar(1.3, a, -0.15), 0.07)
    radii = (1.7, 2.5, 2.2, 2.65, 2.0, 2.1, 1.65, 1.5, 1.05, 0.7)
    z = 6.9
    for k, r in enumerate(radii):
        t.tier(z, r, 2.5 - 0.06 * k, rng, 7 if r > 2.1 else 6 if r > 1.2 else 4, droop=0.4, lean=0.22)
        z += 1.42 + rng.uniform(-0.18, 0.22)
    return t


def snag():
    """Dead tree, about 9 m: a leaning grey trunk snapped off short, with broken limbs."""
    t = Tree("weathered", "weathered", "weathered_dark", [(0, 0, -0.1), (0.05, 0, 0.6), (0.35, 0.1, 4.0), (0.25, 0.35, 6.6), (0.5, 0.3, 8.7)],
             [0.55, 0.36, 0.27, 0.2, 0.13], cut=0.5, lift=0.6, crown_at=4.5, broken=True)
    for z, a, r, dz, w in ((3.3, 210, 1.5, 0.7, 0.11), (4.4, 20, 2.3, 1.3, 0.13), (5.5, 140, 2.0, 1.2, 0.11),
                           (6.3, 280, 1.7, 0.9, 0.1), (7.3, 60, 1.2, 0.8, 0.08), (2.6, 80, 0.8, 0.2, 0.09)):
        c, _ = t.at(z)
        mid = c + polar(r * 0.55, a, dz * 0.25)
        tip = c + polar(r, a + 14, dz)
        t.limb(z, tip, w, 4, mid=mid, taper=0.3)
        if r > 1.6:
            t.rest.tube("weathered_dark", [mid, mid + polar(0.9, a - 50, 0.45)], [w * 0.55, 0.0], 3)
    return t


def sapling_conifer():
    rng = seeded("tree_sapling_conifer")
    t = Tree("bark", "foliage_conifer_light", "foliage_conifer", [(0, 0, -0.05), (0.05, 0, 3.05)], [0.07, 0.0], sides=3, cut=0.2,
             lift=0.3, crown_at=1.2)
    for z, r, h, n in ((0.3, 0.88, 1.0, 5), (0.95, 0.68, 0.95, 5), (1.6, 0.45, 0.85, 4), (2.15, 0.26, 0.8, 3)):
        t.tier(z, r, h, rng, n)
    return t


def sapling_broadleaf():
    rng = seeded("tree_sapling_broadleaf")
    t = Tree("bark", "foliage_spring", "foliage", [(0, 0, -0.05), (0.12, 0.04, 1.3), (0.05, 0, 2.3)],
             [0.06, 0.045, 0.02], sides=3, cut=0.2, lift=0.4, crown_at=1.9)
    t.tuft((0.05, 0, 2.35), (0.62, 0.55, 0.65), rng)
    t.tuft((0.5, 0.15, 1.75), (0.46, 0.42, 0.36), rng, small=True)
    t.tuft((-0.42, -0.2, 1.65), (0.48, 0.45, 0.38), rng, small=True)
    t.tuft((0.0, 0.42, 2.05), (0.4, 0.4, 0.36), rng, small=True)
    t.limb(0.9, (0.45, 0.15, 1.65), 0.025)
    return t


SPECIES = {
    "tree_broadleaf": broadleaf,
    "tree_broadleaf_small": broadleaf_small,
    "tree_broadleaf_wide": broadleaf_wide,
    "tree_birch": birch,
    "tree_pine": pine,
    "tree_conifer": conifer,
    "tree_conifer_tall": conifer_tall,
    "tree_snag": snag,
    "tree_sapling_conifer": sapling_conifer,
    "tree_sapling_broadleaf": sapling_broadleaf,
}


def standing(key, coll, M):
    return SPECIES[key]().standing(key).finish("tree", coll, M, sharp_angle=33.0)


def felled(key, coll, M):
    return SPECIES[key]().felled(key).finish("tree", coll, M, sharp_angle=33.0)


# ---------------------------------------------------------------------------------------
# Ground cover
# ---------------------------------------------------------------------------------------


def shrub(key, coll, M, size, tufts, tuft, light, dark, sprigs=12, specks=None, threshold=0.35):
    """A low bush, `size` its half width, half depth and height: many small `tufts` of
    foliage about `tuft` in radius heaped into a mound, with a few leafy `sprigs` sticking
    out, and optionally blossom: `specks` is (material, how many, size)."""
    rng = seeded(key)
    w, d, h = size
    s = Sculpt()
    for k in range(tufts):
        # From the crown of the mound spiralling down to a skirt on the ground.
        f = (k + 0.3) / tufts
        out = math.sin(f * math.pi / 2) * 0.64
        at = polar(1, k * 137.5 + rng.uniform(-20, 20))
        r = tuft * rng.uniform(0.85, 1.2)
        z = max(r * 0.4, (h - r * 0.7) * math.cos(f * math.pi / 2 * 0.95) * rng.uniform(0.85, 1.05))
        t = s.gem(light, (at.x * out * w, at.y * out * d, z), (r, r, r * 0.8), rng, 5, 0.25)
        if z < r * 0.9:
            # The skirt is rooted in the ground, with no gap for daylight under it.
            t.verts[1:] = [Vector((v.x, v.y, -0.06)) for v in t.verts[1:]]
            t.verts[0] = Vector((t.verts[0].x, t.verts[0].y, t.verts[0].z * 0.72))
    s.cull_buried()
    s.cull_below(0.1, down_only=True)
    for t in s.solids:
        t.keep(lambda f: not (t.normal(f).z < -0.3 and t.middle(f).z < h * 0.4))
    s.paint(rng, light, dark, threshold=threshold, noise=0.35)
    shell = Sculpt()
    shell.solids = list(s.solids)

    def spot(k, n, most):
        p = polar(most * math.sqrt((k + 0.5) / n), k * 137.5 + 40 + rng.uniform(-20, 20))
        p = Vector((p.x * w, p.y * d, 0))
        return p + Vector((0, 0, shell.top(p.x, p.y))), Vector((p.x / w, p.y / d, 0))

    for k in range(sprigs):
        p, out = spot(k, sprigs, 0.85)
        way = Vector((out.x * 1.3, out.y * 1.3, 0.7)).normalized() * tuft * rng.uniform(0.6, 1.0)
        side = way.cross(Vector((0.3, 0.2, 1))).normalized() * tuft * 0.3
        s.add(Solid([p - side - way * 0.3, p + side - way * 0.3, p + way], [(0, 1, 2)], light, "sprig"))
    if specks:
        mat, n, across = specks
        for k in range(n):
            p, _ = spot(k, n, 0.95)
            if p.z < 0.1:
                continue
            speck(s, mat, p + Vector((0, 0, 0.05)), across * rng.uniform(0.8, 1.2), rng)
    return s.finish("bush", coll, M, sharp_angle=33.0)


def speck(s, mat, at, size, rng):
    """One blossom: a single triangle lying face up, tipped a little."""
    a = rng.uniform(0, 6.28)
    verts = [at + Vector((size * math.cos(a + k * 2.094), size * math.sin(a + k * 2.094), rng.uniform(-0.35, 0.35) * size))
             for k in range(3)]
    s.add(Solid(verts, [(0, 1, 2)], mat, "speck"))


def blades(s, rng, mat, n, spread, height, width, lean=0.35, bend=0.0, centre=(0, 0)):
    """A clump of `n` blades from a patch `spread` in radius, leaning outwards."""
    for k in range(n):
        a = 360 * (k + rng.uniform(-0.3, 0.3)) / n * 2.0
        r = spread * math.sqrt(rng.uniform(0.02, 1.0))
        h = height * rng.uniform(0.6, 1.0)
        foot = polar(r, a, -0.03) + Vector((centre[0], centre[1], 0))
        tip = foot + polar(h * lean * rng.uniform(0.4, 1.3), a + rng.uniform(-40, 40), h)
        s.blade(mat, foot, tip, width * rng.uniform(0.8, 1.2), bend * h)


def flowers(key, coll, M, blossom, height=0.4):
    """Wildflowers over a metre or so: green blades with coloured specks above them."""
    rng = seeded(key)
    s = Sculpt()
    blades(s, rng, "grass", 18, 0.45, height * 0.85, 0.15, lean=0.6)
    for k in range(20):
        p = polar(0.55 * math.sqrt((k + 0.5) / 20), k * 137.5 + rng.uniform(-20, 20), height * rng.uniform(0.6, 1.05))
        speck(s, blossom, p, rng.uniform(0.055, 0.085), rng)
    return s.finish("flowers", coll, M)
