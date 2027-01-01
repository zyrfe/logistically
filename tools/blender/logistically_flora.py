"""Trees standing and felled, and ground cover, for the scenery generators.

Each species is one function that describes a standing tree (`Tree`): a trunk, limbs and
a crown of small lumps of foliage. `standing` and `felled` both start from it, so the two
always match in size and colour. All randomness is seeded by the species' name.

`far` makes the same tree again in a couple of dozen triangles, for forest seen from far
off: it measures the standing tree and wraps it in a few plain solids (`FAR` says which).

Foliage is painted in two tones, light where a face looks at the sky, and every lump is
faceted, which is what makes a crown read as clumps of leaves rather than a ball.
"""

import math
import random
import zlib

from mathutils import Matrix, Vector

from logistically_sculpt import Sculpt, Solid, polar


def seeded(name):
    return random.Random(zlib.crc32(name.encode()))


class Tree:
    """A standing tree. `path` and `radii` are the trunk from the ground up; `cut` is the
    height it is sawn through at; `lift` is how high the trunk lies above the ground under
    the middle of the crown once it is down, `crown_at` how far up the tree that is.
    `flutes`, one for each point of the path, is how deep the hollows between the trunk's
    ridges go there, as a part of its radius (`sides` must be even); one side of each ridge
    is painted `groove`. `twist` turns the trunk about itself, in degrees a metre. `settle`
    is how much of its height above the trunk a felled crown keeps."""

    def __init__(self, bark, light, dark, path, radii, sides=6, cut=0.5, lift=1.0, crown_at=6.0, broken=False,
                 flutes=None, groove=None, twist=0.0, settle=0.86):
        self.bark, self.light, self.dark = bark, light, dark
        self.path, self.radii, self.sides = [Vector(p) for p in path], list(radii), sides
        self.cut, self.lift, self.crown_at, self.broken = cut, lift, crown_at, broken
        self.flutes, self.groove, self.twist, self.settle = flutes, groove, twist, settle
        self.rest = Sculpt()  # limbs and crown

    def at(self, z):
        """The trunk's centre and radius at a height."""
        for (a, ra), (b, rb) in zip(zip(self.path, self.radii), zip(self.path[1:], self.radii[1:])):
            if z <= b.z:
                t = (z - a.z) / (b.z - a.z)
                return a.lerp(b, t), ra + (rb - ra) * t
        return self.path[-1], self.radii[-1]

    def bole(self, s, points, radii, **kw):
        """A length of the trunk, with its flutes and twist."""
        t = s.tube(self.bark, points, radii, self.sides, **kw)
        if self.groove:
            walls = self.sides * (len(points) - 1)
            t.mats[:walls] = [self.groove if i % 2 else m for i, m in enumerate(t.mats[:walls])]
        n = 0
        for p, r in zip(points, radii):
            if r <= 0:
                n += 1
                continue
            deep = 0.0
            if self.flutes:
                for (a, fa), (b, fb) in zip(zip(self.path, self.flutes), zip(self.path[1:], self.flutes[1:])):
                    if a.z <= p.z <= b.z:
                        deep = fa + (fb - fa) * (p.z - a.z) / (b.z - a.z)
            turn = Matrix.Rotation(math.radians(self.twist * p.z), 3, "Z")
            for k in range(self.sides):
                if deep or self.twist:
                    t.verts[n + k] = p + turn @ (t.verts[n + k] - p) * (1 - deep * (k % 2))
            n += self.sides
        return t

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

    def tuft(self, centre, size, rng, small=False, jitter=0.26, sides=5):
        if not isinstance(size, (tuple, list)):
            size = (size, size, size * 0.8)
        # No two clumps the same shape: stretched one way, squeezed the other.
        k = rng.uniform(0.86, 1.16)
        size = (size[0] * k, size[1] / k, size[2] * rng.uniform(0.9, 1.1))
        if small:
            self.rest.gem(self.light, centre, size, rng, sides, jitter)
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

    def pompom(self, centre, r, rng, spikes=4, flat=0.75):
        """A tuft of long needles: a burr with points all round it."""
        t = self.rest.gem(self.light, centre, (r, r, r * flat), rng, 2 * spikes, 0.12)
        c = Vector(centre)
        for k in range(2 * spikes):
            v = t.verts[2 + k] - c
            t.verts[2 + k] = c + (Vector((v.x, v.y, v.z - 0.15 * r)) if k % 2 else Vector((v.x * 0.55, v.y * 0.55, v.z + 0.1 * r)))
        t.hides = False

    def moss(self, at, length, width, rng):
        """A beard of grey moss hanging from a point, seen from every side."""
        at, a = Vector(at), rng.uniform(0, 360)
        ring = [at + polar(width * rng.uniform(0.7, 1.2), a + 120 * k) for k in range(3)]
        tip = at + Vector((rng.uniform(-0.1, 0.1), rng.uniform(-0.1, 0.1), -length))
        self.rest.add(Solid(ring + [tip], [(1, 0, 3), (2, 1, 3), (0, 2, 3)], "moss_grey", "moss"))

    # -- the two states ----------------------------------------------------------------

    def _paint(self, s, rng):
        s.paint(rng, self.light, self.dark)
        # Boughs are steep all round, so chance does more of the work.
        s.paint(rng, self.light, self.dark, ("bough",), threshold=0.42, noise=0.5)

    def standing(self, name):
        rng = seeded(name + " paint")
        s = Sculpt()
        self.bole(s, self.path, self.radii, tag="trunk", end=self.bark if self.broken else None,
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
        self.bole(s, [c] + [self.path[i] for i in keep], [r] + [self.radii[i] for i in keep],
                  start="log_end", end=self.bark if self.broken else None, tag="trunk",
                  ragged=0.45 if self.broken else 0.0, rng=rng)
        s.solids += [t for t in self.rest.solids if t.tag != "knee"]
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
                return Vector((v.x, v.y, soft + (v.z - soft) * self.settle))
            z = soft * math.exp((v.z - soft) / soft)
            return Vector((v.x * (1 + 0.18 * (1 - z / soft)), v.y, z * 1.06 - 0.08))

        s.move(down, "trunk")
        s.move(crush, "limb", "crown", "bough", "frond")
        for t in s.tagged("moss"):
            # It goes on hanging, or lies on the ground where it reaches it.
            at = sum(t.verts[:3], Vector((0, 0, 0))) / 3
            to = crush(at)
            t.verts = [Vector((q.x, q.y, max(q.z, 0.04))) for q in (to + v - at for v in t.verts)]
        for t in s.tagged("trunk"):
            t.verts = [Vector((v.x, v.y, max(v.z, -0.05))) for v in t.verts]
        s.cull_below(0.05 + 0.03 * self.lift)
        self._paint(s, rng)
        # The stump, with the hinge of torn wood the tree broke away from on its far side.
        foot = [i for i, p in enumerate(self.path) if p.z < self.cut - 0.05]
        self.bole(s, [self.path[i] for i in foot] + [c], [self.radii[i] for i in foot] + [r], end="log_end", tag="stump")
        s.solids += self.rest.tagged("knee")
        s.add(Solid([c + Vector((-r * 0.7, r * 0.35, -0.01)), c + Vector((r * 0.7, r * 0.35, -0.01)),
                     c + Vector((r * 0.15, r * 0.5, r * 0.55))], [(0, 1, 2)], "log_end", "stump"))
        return s


class Thicket(Tree):
    """Several stems from one root and no trunk. Cut, it is a row of stubs and a low heap of
    brushwood beyond them. `stems` are lists of points from the ground up; `heap` is how
    high the cuttings lie."""

    def __init__(self, bark, light, dark, stems, r, heap):
        super().__init__(bark, light, dark, [(0, 0, -0.1), (0, 0, 1)], [r, r])
        self.stems = [[Vector(p) for p in stem] for stem in stems]
        self.r, self.heap = r, heap

    def _stem(self, s, points, taper=0.35, **kw):
        n = len(points) - 1
        s.tube(self.bark, points, [self.r * (1 - (1 - taper) * i / n) for i in range(n + 1)], 3, **kw)

    def standing(self, name):
        s = Sculpt()
        for stem in self.stems:
            self._stem(s, stem)
        s.solids += self.rest.solids
        s.cull_buried()
        s.cull_below(0.0)
        self._paint(s, seeded(name + " paint"))
        return s

    def felled(self, name):
        rng = seeded(name + " paint")
        reach = max(abs(v.y) for t in self.rest.solids for v in t.verts)
        tall = max(v.z for t in self.rest.solids for v in t.verts)
        gap = max(p.y for stem in self.stems for p in stem[:1]) + 3 * self.r

        def lay(v):
            """Up becomes along +Y, and the whole is pressed flat, lower toward its ends."""
            along = max(0.0, min(1.0, v.z / tall))
            return Vector((v.x * (0.55 + 0.45 * math.sin(math.pi * min(1.0, 0.2 + along * 0.6))), gap + v.z,
                           self.heap * (0.42 - 0.62 * v.y / reach) * (1 - 0.4 * (2 * along - 1) ** 2)))

        s = Sculpt()
        s.solids += self.rest.solids
        s.move(lay)
        s.cull_buried()
        s.cull_below(0.02)
        self._paint(s, rng)
        for k, stem in enumerate(self.stems):
            up = [stem[0] + (p - stem[0]) for p in stem]
            down = [Vector((p.x, gap + p.z, max(self.r, lay(p).z * (0.5 + 0.5 * (i > 0))))) for i, p in enumerate(up)]
            self._stem(s, [down[0]] + down[1:], start="log_end", tag="lying")
            t = min(0.9, rng.uniform(0.18, 0.3) / (stem[1].z - stem[0].z))
            self._stem(s, [stem[0], stem[0].lerp(stem[1], t)], taper=0.9, end="log_end", tag="stump")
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


def spruce():
    """Black or white spruce of the north, about 18 m tall and 3.5 m across: a dark spire of
    short boughs from near the ground, thin and ragged toward the top."""
    rng = seeded("tree_spruce")
    t = Tree("bark", "foliage_spruce_light", "foliage_spruce", [(0, 0, -0.1), (0, 0, 0.6), (0.12, 0.05, 9.0), (0.0, 0.1, 18.0)],
             [0.3, 0.19, 0.12, 0.0], sides=5, cut=0.45, lift=0.6, crown_at=4.0)
    z = 1.15
    for k, r in enumerate((1.5, 1.75, 1.62, 1.5, 1.52, 1.2, 1.28, 0.95, 1.0, 0.6, 0.7, 0.42)):
        t.tier(z, r, 2.5 - 0.06 * k, rng, 6 if k < 4 else 5 if k < 8 else 4, droop=0.38, valley=0.62, lean=0.2)
        z += 1.36 + rng.uniform(-0.15, 0.15)
    return t


def conifer_giant():
    """Redwood or old Douglas fir, about 60 m: a massive fluted trunk, 2.5 m through, bare for
    its lower half but for a few dead stubs, then a deep, narrow crown with gaps in it."""
    rng = seeded("tree_conifer_giant")
    t = Tree("bark_redwood", "foliage_redwood_light", "foliage_redwood",
             [(0, 0, -0.2), (0, 0, 1.3), (0.1, 0, 6.0), (0.3, 0.1, 30.0), (0.0, 0.2, 59.0)],
             [2.15, 1.38, 1.15, 0.8, 0.0], sides=12, cut=2.2, lift=2.6, crown_at=36.0,
             flutes=[0.3, 0.2, 0.16, 0.08, 0.0], groove="bark_redwood_dark")
    for z, a, r in ((20.5, 40, 2.6), (24.0, 190, 3.0), (26.5, 300, 3.2)):
        t.limb(z, t.at(z)[0] + polar(r, a, -0.4), 0.2)
    z = 28.6
    for k, r in enumerate((3.4, 5.2, 4.3, 6.0, 4.8, 5.7, 4.2, 5.4, 4.0, 4.7, 3.4, 4.0, 2.7, 2.9, 1.7)):
        t.tier(z, r, 5.0 - 0.09 * k, rng, 7 if r > 4.5 else 6 if r > 3 else 5, droop=0.36, valley=0.62, lean=0.22)
        z += 1.98 + rng.uniform(-0.45, 0.45)
    return t


def cypress():
    """Bald cypress, about 28 m: a trunk that flares into buttresses at the foot, with knees
    standing round it, and a flat, spreading top of thin pads hung with grey moss."""
    rng = seeded("tree_cypress")
    t = Tree("bark_cypress", "foliage_cypress_light", "foliage_cypress",
             [(0, 0, -0.2), (0, 0, 1.3), (0.05, 0, 4.0), (0.25, 0.1, 15.0), (0.1, 0.2, 26.3)],
             [2.0, 1.12, 0.66, 0.48, 0.16], sides=8, cut=2.6, lift=1.7, crown_at=20.0,
             flutes=[0.45, 0.32, 0.1, 0.0, 0.0], groove="bark_cypress_dark")
    for z, a, r, w in ((15.6, 200, 2.7, 1.8), (17.2, 60, 3.2, 2.0), (18.8, 310, 3.6, 2.2), (20.4, 165, 4.0, 2.4),
                       (21.8, 25, 4.4, 2.5), (23.0, 255, 4.4, 2.6), (24.0, 110, 4.2, 2.6), (24.5, 335, 4.0, 2.5)):
        c, _ = t.at(z)
        tip = c + polar(r, a, 1.0)
        t.limb(z, tip, 0.17, mid=c + polar(r * 0.5, a + 10, 0.75))
        pad = tip + Vector((0, 0, 0.35))
        t.tuft(pad, (w * 1.05, w, 0.95), rng, small=True, jitter=0.18, sides=6)
        if z > 18:
            t.tuft(c + polar(r * 0.45, a + 48, 1.7), (w * 0.85, w * 0.85, 0.85), rng, small=True, jitter=0.18)
        t.moss(pad + polar(w * 0.55, a + 80, -0.35), rng.uniform(1.8, 2.6), 0.36, rng)
        t.moss(pad + polar(w * 0.55, a - 60, -0.35), rng.uniform(1.4, 2.2), 0.32, rng)
    t.tuft((0.1, 0.2, 26.8), (3.8, 3.6, 1.05), rng, jitter=0.12)
    for k in range(3):
        t.tuft(polar(3.0, 120 * k + 30, 26.5), (2.1, 2.0, 0.85), rng, small=True)
    for a, r, h in ((25, 2.9, 1.0), (75, 3.7, 0.6), (160, 2.7, 0.75), (215, 3.5, 1.1), (300, 3.0, 0.8), (335, 4.0, 0.5)):
        t.rest.tube("bark_cypress", [polar(r, a, -0.1), polar(r, a, h)], [0.18 + 0.16 * h, 0.0], 4, tag="knee")
    return t


def pine_tall():
    """Longleaf pine, about 30 m: a long, straight, bare trunk and a small open crown of
    burrs of long needles at the ends of short crooked limbs."""
    rng = seeded("tree_pine_tall")
    t = Tree("bark_pine", "foliage_longleaf_light", "foliage_longleaf",
             [(0, 0, -0.1), (0, 0, 0.9), (0.1, 0.05, 12.0), (0.0, 0.1, 21.0), (0.25, 0.0, 28.6)],
             [0.5, 0.34, 0.26, 0.2, 0.07], sides=5, cut=0.7, lift=1.0, crown_at=23.0)
    for z, a, r, w in ((19.8, 215, 2.1, 1.2), (21.2, 60, 2.5, 1.45), (22.4, 320, 2.5, 1.5), (23.5, 170, 2.6, 1.5),
                       (24.7, 40, 2.3, 1.5), (25.8, 270, 2.1, 1.4), (26.8, 140, 1.7, 1.35)):
        c, _ = t.at(z)
        tip = c + polar(r, a, 0.9)
        t.limb(z, tip, 0.09, mid=c + polar(r * 0.6, a + 14, 0.15))
        t.pompom(tip + Vector((0, 0, 0.1)), w, rng)
        t.pompom(tip + polar(w * 0.95, a + rng.choice((-100, 100)), rng.uniform(0.4, 0.9)), w * 0.75, rng)
    t.pompom((0.25, 0.0, 28.8), 1.55, rng, 5, 0.8)
    t.limb(16.5, (1.2, 0.5, 16.6), 0.06)
    return t


def oak_live():
    """Live oak, about 15 m tall and 28 m across: a short thick trunk, huge limbs reaching out
    nearly level, a dense dark crown like a low dome, and moss hanging all round under it."""
    rng = seeded("tree_oak_live")
    t = Tree("bark", "foliage_live_oak_light", "foliage_live_oak", [(0, 0, -0.1), (0, 0, 1.2), (0.1, 0.05, 3.4), (0.2, 0.0, 8.0)],
             [1.6, 0.98, 0.85, 0.4], sides=7, cut=0.8, lift=2.6, crown_at=6.5, settle=0.4)
    t.tuft((0, 0, 9.4), (9.2, 9.2, 3.7), rng, jitter=0.1)
    for k in range(7):
        a = 51.4 * k + rng.uniform(-9, 9)
        r = rng.uniform(9.8, 10.9)
        z = rng.uniform(5.6, 6.8)
        elbow = polar(r * 0.5, a + rng.uniform(-10, 10), rng.uniform(4.0, 4.6))
        t.limb(rng.uniform(2.3, 3.2), polar(r, a, z), 0.46, mid=elbow)
        w = rng.uniform(3.2, 3.7)
        t.tuft(polar(r, a, z + 1.0), (w, w, w * 0.6), rng, small=True, jitter=0.15, sides=6)
        w = rng.uniform(3.3, 3.8)
        t.tuft(polar(r * 0.88, a + 26, z + 2.2), (w, w, w * 0.62), rng, small=True, jitter=0.15)
        t.moss(elbow.lerp(polar(r, a, z), 0.8), rng.uniform(1.8, 2.8), 0.42, rng)
        t.moss(elbow.lerp(polar(r, a, z), 0.25), rng.uniform(1.4, 2.0), 0.34, rng)
    for k in range(5):
        w = rng.uniform(3.4, 4.0)
        t.tuft(polar(5.6, 72 * k + rng.uniform(-10, 10), rng.uniform(10.9, 11.6)), (w, w, w * 0.62), rng, small=True, jitter=0.15, sides=6)
    t.tuft((0.4, -0.3, 13.0), (3.7, 3.6, 2.0), rng, small=True, jitter=0.15)
    return t


def _stems(rng, n, foot, out, height, bent=True):
    """Stems, crooked if `bent`, leaning out all round from one root."""
    stems = []
    for k in range(n):
        a = 360 * k / n + rng.uniform(-18, 18)
        h = height * rng.uniform(0.85, 1.1)
        elbow = [polar(foot + (out - foot) * rng.uniform(0.45, 0.7), a + rng.uniform(-25, 25), h * 0.5)] if bent else []
        stems.append([polar(foot, a, -0.08), *elbow, polar(out, a, h)])
    return stems


def oak_scrub():
    """Scrub oak, about 4 m tall and 5 m across: crooked stems from one root and a low, dense,
    lumpy grey-green crown."""
    rng = seeded("tree_oak_scrub")
    t = Thicket("bark", "foliage_scrub_oak_light", "foliage_scrub_oak", _stems(rng, 5, 0.22, 1.35, 2.1), 0.1, 1.15)
    t.tuft((0, 0, 2.2), (2.0, 1.95, 1.3), rng, jitter=0.12)
    _crown(t, rng, (0, 0, 2.1), (2.35, 2.35, 1.6), 13, 0.92, core=False, low=-0.55)
    return t


def brush():
    """Chaparral (manzanita, chamise), about 2 m tall and 3 m across: a dense rounded shrub of
    dull olive on reddish stems that show beneath it."""
    rng = seeded("tree_brush")
    t = Thicket("bark_manzanita", "foliage_brush_light", "foliage_brush", _stems(rng, 4, 0.16, 1.0, 0.9, bent=False), 0.05, 0.6)
    t.tuft((0, 0, 1.0), (1.22, 1.2, 0.82), rng, jitter=0.1)
    _crown(t, rng, (0, 0, 0.98), (1.38, 1.38, 0.9), 11, 0.55, core=False, low=-0.6)
    return t


def palmetto():
    """Cabbage palm, about 8 m: a straight trunk rough with old leaf bases, a round head of fan
    leaves, and a skirt of dead ones hanging beneath it."""
    rng = seeded("tree_palmetto")
    t = Tree("bark_palm", "foliage_palmetto_light", "foliage_palmetto",
             [(0, 0, -0.1), (0.02, 0, 0.5), (0.08, 0.02, 2.6), (0.1, 0.05, 4.7), (0.05, 0.05, 5.5), (0.05, 0.05, 6.75)],
             [0.3, 0.2, 0.18, 0.18, 0.27, 0.0], cut=0.4, lift=0.75, crown_at=6.2)
    heart = Vector((0.05, 0.05, 6.35))

    def fan(way, reach, width, light, dark):
        """One leaf on its stalk, folded along the middle; its top light and its back dark."""
        way = way.normalized()
        side = way.cross(Vector((0, 0, 1)))
        side = side.normalized() if side.length > 0.05 else Vector((1, 0, 0))
        up = side.cross(way)
        foot, tip = heart + way * 0.12, heart + way * reach - Vector((0, 0, 0.1 * reach))
        mid = heart + way * reach * 0.62
        left, right = mid - side * width + up * 0.14, mid + side * width + up * 0.14
        # A thin solid, not two sheets back to back, which would flicker through each other.
        t.rest.add(Solid([foot, left, tip, right], [(0, 1, 3), (2, 3, 1), (0, 1, 2), (0, 2, 3)], [light, light, dark, dark], "frond").orient())

    for k, d in enumerate(_shell(rng, 25, low=-0.55)):
        fan(d, rng.uniform(1.6, 1.9), rng.uniform(0.5, 0.62), "foliage_palmetto_light", "foliage_palmetto")
    for k in range(8):
        fan(polar(0.5, 45 * k + rng.uniform(-12, 12), -0.95), rng.uniform(1.3, 1.75), 0.32, "frond_dead", "frond_dead")
    return t


def juniper():
    """Juniper of dry hills, about 5 m tall and 4 m across: a twisted, shreddy trunk forking low
    under a dense, irregular, blue-green crown."""
    rng = seeded("tree_juniper")
    t = Tree("bark_juniper", "foliage_juniper_light", "foliage_juniper",
             [(0, 0, -0.1), (0.05, 0, 0.35), (0.3, 0.1, 1.2), (0.0, 0.2, 2.2), (0.15, 0.0, 3.4)],
             [0.42, 0.27, 0.22, 0.16, 0.06], cut=0.35, lift=0.75, crown_at=2.8, flutes=[0.4, 0.35, 0.3, 0.2, 0.0],
             groove="bark_juniper_dark", twist=70.0)
    t.limb(0.7, (-0.95, -0.35, 2.1), 0.14, mid=(-0.6, -0.05, 1.15))
    t.limb(1.2, (1.15, 0.4, 2.2), 0.1)
    t.tuft((0.05, 0.0, 2.9), (1.25, 1.2, 1.35), rng, jitter=0.15)
    for x, y, z, w, h in ((-1.05, -0.4, 2.15, 0.85, 0.95), (1.15, 0.35, 2.2, 0.8, 0.9), (0.2, 1.15, 2.1, 0.8, 0.85),
                          (0.35, -1.15, 1.95, 0.8, 0.8), (-0.75, 0.75, 2.8, 0.8, 0.95), (0.85, -0.55, 3.0, 0.75, 1.0),
                          (-0.55, -0.7, 3.4, 0.7, 0.95), (0.55, 0.65, 3.45, 0.7, 0.95), (0.0, 0.0, 4.05, 0.75, 1.0),
                          (1.3, -0.5, 1.6, 0.6, 0.55), (-1.2, 0.35, 1.55, 0.65, 0.55)):
        t.tuft((x, y, z), (w, w, h), rng, small=True, jitter=0.22)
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
    "tree_spruce": spruce,
    "tree_conifer_giant": conifer_giant,
    "tree_cypress": cypress,
    "tree_pine_tall": pine_tall,
    "tree_oak_live": oak_live,
    "tree_oak_scrub": oak_scrub,
    "tree_brush": brush,
    "tree_palmetto": palmetto,
    "tree_juniper": juniper,
}


def standing(key, coll, M):
    return SPECIES[key]().standing(key).finish("tree", coll, M, sharp_angle=33.0)


def felled(key, coll, M):
    return SPECIES[key]().felled(key).finish("tree", coll, M, sharp_angle=33.0)


# ---------------------------------------------------------------------------------------
# Trees from far off
# ---------------------------------------------------------------------------------------


def _ring(verts, axis, z, band, sides, phase, fill):
    """The outline of a crown at a height: how far the vertices within `band` of it reach in
    each of `sides` directions. The ring sits on the vertices, not outside them."""
    near = [v for v in verts if abs(v.z - z) <= band] or verts
    out = []
    for k in range(sides):
        d = polar(1, phase + 360 * k / sides)
        reach = max((v - axis).dot(d) for v in near)
        out.append(Vector((axis.x, axis.y, 0)) + d * max(reach * fill, 0.05) + Vector((0, 0, z)))
    return out


def _lobe(s, verts, light, dark, foot, rings, top, sides, under=None, phase=90.0, mixed=0):
    """A closed faceted solid round `verts`: a point at `foot`, `rings` of (height, fill), and
    a point at `top`. Faces that look up are light and those that look down `under`; of the
    steep ones between, `mixed` in every four are light."""
    axis = Vector((sum(v.x for v in verts) / len(verts), sum(v.y for v in verts) / len(verts), 0))
    zs = [foot] + [z for z, _ in rings] + [top]
    points = [Vector((axis.x, axis.y, foot))]
    for i, (z, fill) in enumerate(rings):
        band = max(zs[i + 2] - z, z - zs[i]) * 0.5
        points += _ring(verts, axis, z, band, sides, phase + 180 / sides * i, fill)
    points.append(Vector((axis.x, axis.y, top)))
    last, faces, mats = len(points) - 1, [], []
    for k in range(sides):
        n = (k + 1) % sides
        faces.append((0, 1 + n, 1 + k))
        for i in range(len(rings) - 1):
            a, b = 1 + i * sides, 1 + (i + 1) * sides
            faces += [(a + k, a + n, b + k), (a + n, b + n, b + k)]
        a = 1 + (len(rings) - 1) * sides
        faces.append((a + k, a + n, last))
    t = Solid(points, faces, dark, "crown", True)
    steep = 0
    for f in t.faces:
        up = t.normal(f).z
        if up < -0.25:
            mats.append(under or dark)
        elif up > 0.55:
            mats.append(light)
        else:
            mats.append(light if steep * mixed % 4 < mixed else dark)
            steep += 1
    t.mats = mats
    return s.add(t)


# How each species is simplified: `trunk` is the height a bare trunk of three sides is shown
# to (None where the crown hides it), `lobes` the solids its crown becomes, each a dict of
# `_lobe`'s arguments with the heights as parts of the tree's height. `within` limits a
# lobe to the part of the crown between two heights. `bulk` draws every outline in, because
# the full crown has gaps and points and the plain solid has none; it is set so that the two
# cover as much of the picture, and `mixed` so that their colours come out the same.
FAR = {
    "tree_broadleaf": dict(bulk=0.95, mixed=3, trunk=0.5, lobes=[
        dict(foot=0.38, rings=[(0.52, 1), (0.8, 0.95)], top=1.0, sides=6),
    ]),
    "tree_broadleaf_small": dict(bulk=0.85, mixed=3, trunk=0.5, lobes=[
        dict(foot=0.36, rings=[(0.52, 1), (0.8, 0.95)], top=1.0, sides=6),
    ]),
    "tree_broadleaf_wide": dict(bulk=0.75, mixed=3, trunk=0.45, lobes=[
        dict(foot=0.36, rings=[(0.52, 1), (0.82, 0.95)], top=1.0, sides=6),
    ]),
    "tree_birch": dict(bulk=0.85, mixed=3, trunk=0.4, lobes=[
        dict(foot=0.26, rings=[(0.48, 1), (0.78, 0.95)], top=1.0, sides=6),
    ]),
    "tree_pine": dict(bulk=0.75, mixed=0, trunk=0.8, lobes=[
        dict(foot=0.46, rings=[(0.62, 1)], top=0.8, sides=5, within=(0.4, 0.72)),
        dict(foot=0.68, rings=[(0.84, 1)], top=1.0, sides=5, within=(0.72, 1.0)),
    ]),
    "tree_conifer": dict(bulk=0.75, mixed=2, trunk=None, lobes=[
        dict(foot=-0.007, rings=[(0.09, 1)], top=0.7, sides=6, within=(0, 0.35)),
        dict(foot=0.4, rings=[(0.45, 1)], top=1.0, sides=6, within=(0.4, 0.7)),
    ]),
    "tree_conifer_tall": dict(bulk=0.9, mixed=2, trunk=0.5, lobes=[
        dict(foot=0.33, rings=[(0.38, 1)], top=0.85, sides=5, within=(0.3, 0.62)),
        dict(foot=0.58, rings=[(0.63, 1)], top=1.0, sides=5, within=(0.58, 0.85)),
    ]),
    "tree_sapling_conifer": dict(bulk=0.75, mixed=2, trunk=None, lobes=[
        dict(foot=-0.016, rings=[(0.1, 1)], top=1.0, sides=6),
    ]),
    "tree_sapling_broadleaf": dict(bulk=1.0, mixed=4, trunk=0.6, lobes=[
        dict(foot=0.42, rings=[(0.7, 1)], top=1.0, sides=5),
    ]),
    "tree_spruce": dict(bulk=0.75, mixed=1, trunk=None, lobes=[
        dict(foot=-0.006, rings=[(0.06, 1)], top=0.75, sides=5, within=(0, 0.35)),
        dict(foot=0.44, rings=[(0.48, 1)], top=1.0, sides=5, within=(0.45, 0.75)),
    ]),
    "tree_conifer_giant": dict(bulk=0.7, mixed=2, trunk=0.6, lobes=[
        dict(foot=0.43, rings=[(0.5, 1), (0.74, 0.95)], top=1.0, sides=5),
    ]),
    "tree_cypress": dict(bulk=0.9, mixed=0, trunk=0.85, lobes=[
        dict(foot=0.55, rings=[(0.7, 1)], top=0.82, sides=5, within=(0.55, 0.8)),
        dict(foot=0.78, rings=[(0.92, 1)], top=1.0, sides=6, within=(0.8, 1.0)),
    ]),
    "tree_pine_tall": dict(bulk=0.7, mixed=4, trunk=0.85, lobes=[
        dict(foot=0.62, rings=[(0.75, 1)], top=0.88, sides=5, within=(0.6, 0.82)),
        dict(foot=0.78, rings=[(0.88, 1)], top=1.0, sides=5, within=(0.82, 1.0)),
    ]),
    "tree_oak_live": dict(bulk=0.95, mixed=2, trunk=0.45, lobes=[
        dict(foot=0.3, rings=[(0.46, 1), (0.8, 0.95)], top=1.0, sides=6),
    ]),
    "tree_oak_scrub": dict(bulk=0.9, mixed=4, trunk=None, lobes=[
        dict(foot=-0.02, rings=[(0.45, 1), (0.8, 0.95)], top=1.0, sides=5),
    ]),
    "tree_brush": dict(bulk=0.95, mixed=2, trunk=None, lobes=[
        dict(foot=-0.04, rings=[(0.45, 1), (0.8, 0.95)], top=1.0, sides=5),
    ]),
    "tree_palmetto": dict(bulk=0.95, mixed=0, trunk=0.8, lobes=[
        dict(foot=0.58, rings=[(0.78, 1)], top=1.0, sides=6, under="frond_dead"),
    ]),
    "tree_juniper": dict(bulk=0.9, mixed=3, trunk=None, lobes=[
        dict(foot=-0.02, rings=[(0.4, 1), (0.72, 0.9)], top=1.0, sides=5),
    ]),
}


def _box(verts):
    return [(min(v[i] for v in verts), max(v[i] for v in verts)) for i in range(3)]


def _bare(t, s, tall):
    """A dead tree from far off is its trunk and its longest limbs."""
    s.tube(t.bark, [t.path[0], t.path[2], t.path[-1]], [r * 1.2 for r in (t.radii[1], t.radii[2], t.radii[-1])], 3, tag="trunk")
    for limb in sorted(t.rest.tagged("limb"), key=lambda q: -(q.verts[-1] - q.verts[0]).length)[:4]:
        ring = limb.verts[-4:]
        tip, root = sum(ring, Vector((0, 0, 0))) / 4, limb.verts[0]
        axis, r = t.at(root.z)
        s.tube(t.light, [axis, tip], [0.13, 0.0], 3)


def far(key, coll, M):
    """The standing tree's outline and colours in a dozen to thirty triangles. It takes the
    tree's own measure, so its height, spread and foot are the same and one can be put in
    the other's place without a jump."""
    t = SPECIES[key]()
    whole = t.standing(key)
    shape = [s.verts[i] for s in whole.solids for f in s.faces for i in f]
    crown = [s.verts[i] for s in whole.tagged("crown", "bough", "frond") for f in s.faces for i in f]
    tall = max(v.z for v in shape)
    s = Sculpt()
    if key not in FAR:
        _bare(t, s, tall)
    else:
        plan = FAR[key]
        for lobe in plan["lobes"]:
            lobe = dict(lobe)
            lo, hi = lobe.pop("within", (-1, 1))
            part = [v for v in crown if lo * tall <= v.z <= hi * tall + 1e-6]
            lobe["rings"] = [(z * tall, fill * plan["bulk"]) for z, fill in lobe["rings"]]
            _lobe(s, part, t.light, t.dark, **{**lobe, "foot": lobe["foot"] * tall, "top": lobe["top"] * tall, "mixed": plan["mixed"]})
    # Its box must be the tree's own: the highest point goes to the tree's height, and on each
    # side the point that reaches furthest is drawn out to where the longest bough reaches.
    want = _box(shape)
    k = tall / max(v.z for q in s.solids for v in q.verts)
    s.move(lambda v: Vector([min(max(v[i], want[i][0]), want[i][1]) for i in (0, 1)] + [v.z * k]))
    points = [v for q in s.solids for v in q.verts]
    for i in (0, 1):
        for furthest, reach in zip((min, max), want[i]):
            furthest(points, key=lambda v: v[i])[i] = reach
    if key in FAR and FAR[key]["trunk"]:
        top, r = t.at(FAR[key]["trunk"] * tall)
        # Three sides look as wide as a round trunk when they are a fifth further out.
        foot = t.at(min(1.3, tall * 0.1))[1]
        s.tube(t.bark, [t.path[0], top], [foot * 1.25, r * 1.2], 3, tag="trunk")
    for v in (v for q in s.solids for v in q.verts if v.z < 0):
        v.z = want[2][0]
    return s.finish("tree", coll, M, sharp_angle=12.0)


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
