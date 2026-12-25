"""Rocks whole, drilled and blasted, for the scenery generators.

A rock is a few angular chunks, each a block with its corners cut off by random planes,
painted a face at a time in two or three tones. `ROCKS` has a function for each rock, and
`drilled` and `blasted` start from the same one, so the three states match.
"""

import math

from mathutils import Matrix, Vector

from logistically_flora import seeded
from logistically_sculpt import Sculpt, Solid, polar


def _clip(faces, n, d):
    """Cut a convex solid (a list of rings of points) by a plane, keeping n.p <= d."""
    out, rim = [], []
    for ring in faces:
        kept = []
        for a, b in zip(ring, ring[1:] + ring[:1]):
            da, db = n.dot(a) - d, n.dot(b) - d
            if da <= 0:
                kept.append(a)
            if da * db < 0:
                p = a.lerp(b, da / (da - db))
                kept.append(p)
                rim.append(p)
        if len(kept) >= 3:
            out.append(kept)
    if len(rim) < 3:
        return out
    c = sum(rim, Vector((0, 0, 0))) / len(rim)
    u = n.orthogonal().normalized()
    v = n.cross(u)
    ring = []
    for p in sorted(rim, key=lambda p: math.atan2((p - c).dot(v), (p - c).dot(u))):
        if all((p - q).length > 1e-4 for q in ring):
            ring.append(p)
    if len(ring) >= 3:
        out.append(ring)
    return out


def chunk(s, rng, centre, half, cuts=8, bite=(0.8, 1.0), turn=0.0, tilt=0.0, tilt_to=0.0, steep=False, tag="rock"):
    """An angular block, `half` its half sizes, with `cuts` corners and edges knocked off.
    With `steep` the cuts are near upright, leaving flat beds above and below."""
    h = Vector(half)
    c = [Vector((x * h.x, y * h.y, z * h.z)) for z in (-1, 1) for x, y in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
    faces = [[c[i] for i in f] for f in
             ((0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7))]
    for k in range(cuts):
        a = 2 * math.pi * (k + rng.uniform(0.1, 0.9)) / cuts * (1 if steep else 2)
        z = rng.uniform(-0.2, 0.3) if steep else rng.uniform(-0.35, 0.95)
        r = math.sqrt(1 - z * z)
        d = Vector((r * math.cos(a), r * math.sin(a), z))
        n = Vector((d.x / h.x, d.y / h.y, d.z / (max(h.x, h.y) if steep else h.z))).normalized()
        reach = math.sqrt(sum((n[i] * h[i]) ** 2 for i in range(3)))
        faces = _clip(faces, n, reach * rng.uniform(*bite))
    m = (Matrix.Translation(Vector(centre)) @ Matrix.Rotation(math.radians(tilt), 4, polar(1, tilt_to))
         @ Matrix.Rotation(math.radians(turn), 4, "Z"))
    verts, rings = [], []
    for ring in faces:
        idx = []
        for p in ring:
            i = next((i for i, q in enumerate(verts) if (p - q).length < 0.02 * h.length), None)
            if i is None:
                i = len(verts)
                verts.append(p)
            if i not in idx:
                idx.append(i)
        if len(idx) >= 3:
            rings.append(tuple(idx))
    return s.add(Solid([m @ v for v in verts], rings, "rock", tag, True).orient())


def stone(s, rng, at, size, mat, sides=3, tag="stone"):
    """A small angular stone open underneath: 7 triangles with 3 sides, 10 with 4."""
    c = Vector(at)
    phase = rng.uniform(0, 6.28)
    slant = rng.uniform(-0.3, 0.3)
    low, high = [], []
    for k in range(sides):
        a = phase + 2 * math.pi * (k + rng.uniform(-0.2, 0.2)) / sides
        r = size * rng.uniform(0.8, 1.25)
        t = rng.uniform(0.55, 0.9)
        d = Vector((math.cos(a), math.sin(a), 0))
        low.append(c + d * r - Vector((0, 0, size * 0.2)))
        high.append(c + d * r * t + Vector((0, 0, size * (rng.uniform(0.45, 0.8) + slant * math.cos(a)))))
    n = sides
    faces = [tuple(range(n, 2 * n))] + [(k, (k + 1) % n, n + (k + 1) % n, n + k) for k in range(n)]
    return s.add(Solid(low + high, faces, mat, tag).orient(c))


def weather(s, rng, base="rock", dark="rock_brown", top=None, cover=0.5, tags=("rock",)):
    """Paint chunks: mostly `base`, some faces and undersides `dark`, and `top` (moss, or a
    paler tone) on some of the faces that lie level."""
    for t in s.tagged(*tags):
        mats = []
        for f in t.faces:
            z = t.normal(f).z
            if top and z > 0.6 and rng.random() < cover:
                mats.append(top)
            else:
                mats.append(dark if rng.random() < (0.6 if z < 0.05 else 0.22) else base)
        t.mats = mats


# ---------------------------------------------------------------------------------------
# The rocks
# ---------------------------------------------------------------------------------------


def rock():
    """Boulder, 1.8 m across and 1 m high, a smaller one split off against it."""
    rng = seeded("rock")
    s = Sculpt()
    chunk(s, rng, (-0.1, 0, 0.25), (0.85, 0.75, 0.78), 11, turn=20, tilt=12, tilt_to=60)
    chunk(s, rng, (0.72, 0.42, 0.05), (0.42, 0.36, 0.42), 7, turn=50, tilt=20)
    weather(s, rng, top="moss", cover=0.45)
    return s


def rock_large():
    """A weathered mass 7 m across and 3.5 m high with blocks fallen from it."""
    rng = seeded("rock_large b")
    s = Sculpt()
    chunk(s, rng, (-0.6, 0.1, 1.2), (2.5, 2.0, 2.35), 12, (0.78, 0.98), turn=15, tilt=10, tilt_to=100)
    chunk(s, rng, (1.5, 0.5, 0.7), (1.7, 1.6, 1.75), 9, (0.78, 0.98), turn=-25, tilt=16, tilt_to=10)
    chunk(s, rng, (-1.7, -1.6, 0.35), (1.3, 0.95, 1.0), 8, turn=40, tilt=14)
    chunk(s, rng, (0.5, 1.75, 0.75), (1.15, 0.8, 1.15), 8, turn=12, tilt=18, tilt_to=190)
    chunk(s, rng, (-1.0, -0.5, 2.7), (1.35, 1.1, 0.75), 7, turn=35, tilt=14, tilt_to=30)
    chunk(s, rng, (2.7, -0.95, 0.15), (0.85, 0.7, 0.75), 7, turn=70, tilt=20)
    chunk(s, rng, (-2.9, 0.9, 0.1), (0.75, 0.6, 0.6), 7, turn=10, tilt=15)
    weather(s, rng, top="rock_light", cover=0.6)
    return s


def rock_slab():
    """A flat tilted ledge, 4 m long, of two beds with a broken edge."""
    rng = seeded("rock_slab")
    s = Sculpt()
    for at, half, turn in (((0.15, -0.1, 0.0), (2.0, 1.4, 0.3), 4), ((-0.25, 0.12, 0.42), (1.55, 1.15, 0.2), -7),
                           ((1.45, 1.2, -0.05), (0.6, 0.42, 0.26), 35), ((-1.75, -1.0, 0.0), (0.45, 0.4, 0.28), 60)):
        chunk(s, rng, at, half, 6, (0.8, 0.95), turn, tilt=11, tilt_to=80, steep=True)
    weather(s, rng, top="moss", cover=0.45)
    return s


def rock_outcrop():
    """Bedrock breaking out of a slope: beds of angular blocks stepping back and up, dipping
    gently, 9 m long (along X) and 3 m high. The steps face +Y; the back runs into the hill."""
    rng = seeded("rock_outcrop")
    s = Sculpt()
    z = -0.4
    for high, back, blocks in ((1.15, 0.5, ((-3.0, 1.5), (0.0, 1.55), (3.0, 1.45))),
                               (0.75, -0.2, ((-2.35, 1.6), (0.85, 1.5), (3.05, 0.8))),
                               (0.8, -0.85, ((-1.5, 1.35), (1.2, 1.3))),
                               (0.55, -1.35, ((-0.6, 1.3),))):
        for x, half in blocks:
            chunk(s, rng, (x, back + rng.uniform(-0.3, 0.3), z + high / 2 + x * 0.07),
                  (half, rng.uniform(1.35, 1.7), high * rng.uniform(0.5, 0.62)), 4, (0.84, 1.04), rng.uniform(-12, 12),
                  tilt=-4 + rng.uniform(-3, 3), tilt_to=90, steep=True)
        z += high * 0.96
    chunk(s, rng, (2.9, 1.95, 0.05), (0.6, 0.5, 0.45), 6, turn=30, tilt=20)
    chunk(s, rng, (-1.7, 2.1, 0.0), (0.45, 0.4, 0.4), 6, turn=70, tilt=15)
    weather(s, rng, top="moss", cover=0.5)
    return s


ROCKS = {"rock": rock, "rock_large": rock_large, "rock_slab": rock_slab, "rock_outcrop": rock_outcrop}


def _trim(s):
    s.cull_buried()
    s.cull_below(-0.02)
    # Undersides rest on the bed below or on the ground.
    for t in s.tagged("rock"):
        t.keep(lambda f: t.normal(f).z > -0.8)


def whole(key, coll, M):
    s = ROCKS[key]()
    _trim(s)
    return s.finish("rock", coll, M, sharp_angle=12.0)


# For each rock: the line of drill holes (from, to, how many), where the crew's things
# stand on the ground beside it, how long the steels stick out, and for the blast the
# half length and width of the heap, its height, and how many big and small pieces.
WORK = {
    "rock": (((-0.6, 0.05), (0.35, -0.05), 3), (1.55, 0.2), 0.85, (1.75, 1.5, 0.5), (6, 20)),
    "rock_large": (((-2.2, 0.0), (2.0, 0.6), 5), (4.2, 1.0), 1.5, (5.2, 4.4, 1.35), (8, 27)),
    "rock_slab": (((-1.35, 0.15), (1.35, -0.15), 5), (2.9, 0.4), 1.2, (3.2, 2.5, 0.62), (7, 25)),
    "rock_outcrop": (((-3.2, -0.2), (2.9, -0.5), 6), (0.9, 3.4), 1.5, (6.2, 4.0, 1.25), (8, 28)),
}


def flag(s, at, height=2.0, size=0.75, pole="timber", cloth="flag_red", turn=0.0):
    """A stake with a red flag blown out from it, oversize so that it is seen from afar."""
    x, y = at
    s.tube(pole, [(x, y, -0.2), (x + 0.04, y, height)], [0.045, 0.035], 4, end=pole, tag="kit")
    d = polar(1, turn)
    w = Vector((-d.y, d.x, 0)) * 0.1 * size
    top = Vector((x + 0.04, y, height - 0.03))
    drop = Vector((0, 0, -0.62 * size))
    a, b, c = top, top + d * size * 0.5 + w, top + d * size - w + Vector((0, 0, -0.08))
    s.add(Solid([a, a + drop, b + drop, b, c + drop * 0.9, c], [(0, 1, 2, 3), (3, 2, 4, 5)], cloth, "kit"))


def hammer(s, a, b, head=0.3, handle="timber", metal="steel"):
    """A sledge lying or leaning from a (the end of its handle) to b (its head)."""
    a, b = Vector(a), Vector(b)
    s.tube(handle, [a, b], [0.03, 0.03], 4, tag="kit")
    side = (b - a).cross(Vector((0, 0, 1))).normalized() * (head / 2)
    s.tube(metal, [b - side, b + side], [0.08, 0.08], 4, metal, metal, tag="kit", phase=math.pi / 4)


def keg(s, at, r=0.26, h=0.62, stave="timber", band="flag_red"):
    x, y = at
    s.tube(stave, [(x, y, -0.02), (x, y, h * 0.3)], [r * 0.85, r], 7, tag="kit")
    s.tube(band, [(x, y, h * 0.3), (x, y, h * 0.7)], [r, r], 7, tag="kit")
    s.tube(stave, [(x, y, h * 0.7), (x, y, h)], [r, r * 0.85], 7, end=stave, tag="kit")


def drilled(key, coll, M):
    """The same rock with the crew's work on it, ready for the powder."""
    s = ROCKS[key]()
    _trim(s)
    (x0, y0), (x1, y1), n = WORK[key][0]
    kx, ky = WORK[key][1]
    long = WORK[key][2]
    rng = seeded(key + " drilled")
    surface = Sculpt()
    surface.solids = list(s.solids)
    for k in range(n):
        t = k / (n - 1)
        x, y = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t + rng.uniform(-0.08, 0.08)
        z = surface.top(x, y)
        # Pale rock dust round the hole, and the steel standing in it.
        ring = [polar(rng.uniform(0.17, 0.26), a) + Vector((x, y, 0)) for a in (0, 72, 144, 216, 288)]
        s.sheet("steel", [Vector((p.x, p.y, max(z - 0.1, surface.top(p.x, p.y)) + 0.025)) for p in ring], tag="kit")
        tip = Vector((x + rng.uniform(-0.07, 0.07), y + rng.uniform(-0.07, 0.07), z + long * rng.uniform(0.8, 1.05)))
        s.tube("steel", [(x, y, z - 0.1), tip], [0.055, 0.055], 4, end="steel", tag="kit")
    keg(s, (kx, ky))
    flag(s, (kx + 0.25, ky - 0.6), 2.1 if long < 1 else 2.6, 0.8 if long < 1 else 1.05, turn=25)
    hammer(s, (kx - 0.1, ky + 0.95, 0.04), (kx + 0.6, ky + 0.7, 0.07))
    hammer(s, (kx + 0.75, ky - 0.35, 0.04), (kx + 0.32, ky - 0.05, 0.6))
    return s.finish("rock", coll, M, sharp_angle=12.0)


def blasted(key, coll, M):
    """The same rock shattered: a low spread of broken blocks, their fresh faces pale, on
    scorched ground, with a few big pieces thrown clear."""
    rng = seeded(key + " blasted")
    (rx, ry, h), (big, small) = WORK[key][3:]
    s = Sculpt()
    # Scorched, dug-up ground: a low mound with a ragged, streaked edge.
    n = 9
    verts = [Vector((0, 0, h * 0.5))]
    for k in range(n):
        verts.append(polar(1, 360 * k / n) * rng.uniform(0.34, 0.62) + Vector((0, 0, 1)))
    for k in range(n):
        verts.append(polar(1, 360 * (k + 0.5) / n) * (0.92 if k % 2 else 0.6) * rng.uniform(0.85, 1.1))
    verts = [verts[0]] + [Vector((v.x * rx, v.y * ry, h * 0.27 if v.z else -0.03)) for v in verts[1:]]
    faces, mats = [], []
    for k in range(n):
        a, b, c, d = 1 + k, 1 + (k + 1) % n, 1 + n + k, 1 + n + (k + 1) % n
        faces += [(0, a, b), (a, c, b), (b, c, d)]
        # Scorched in the middle and in streaks outwards, broken stuff between.
        mats += ["soot", "soot" if k % 2 else "rock_brown", "rock_brown"]
    s.add(Solid(verts, faces, mats, "ground").orient(Vector((0, 0, -9))))
    unit = h * 0.95
    for k in range(big):
        # Every third one is thrown clear of the heap.
        clear = k % 3 == 2
        r = rng.uniform(0.95, 1.1) if clear else rng.uniform(0.1, 0.6)
        p = polar(r, k * 137.5 + rng.uniform(-15, 15))
        e = unit * (rng.uniform(0.45, 0.6) if clear else rng.uniform(0.6, 0.85))
        z = e * 0.15 if clear else h * (0.42 - 0.35 * r)
        chunk(s, rng, (p.x * rx, p.y * ry, z), (e, e * rng.uniform(0.6, 0.9), e * rng.uniform(0.5, 0.75)), 3, (0.62, 0.9),
              rng.uniform(0, 360), rng.uniform(10, 40), rng.uniform(0, 360))
    for k in range(small):
        r = ((k + 0.7) / small) ** 0.65 * rng.uniform(0.85, 1.05)
        p = polar(r, k * 137.5 + 60 + rng.uniform(-20, 20))
        e = unit * rng.uniform(0.28, 0.58) * (1.15 - 0.5 * r)
        stone(s, rng, (p.x * rx, p.y * ry, max(0.0, h * (0.42 - 0.6 * r))), e, rng.choice(("rock", "rock_light", "rock_light", "rock_brown")))
    weather(s, rng, base="rock_light", dark="rock", top="rock_brown", cover=0.2)
    for t in s.tagged("rock"):
        t.mats = ["rock_brown" if m == "rock" and rng.random() < 0.3 else m for m in t.mats]
    _trim(s)
    return s.finish("rock", coll, M, sharp_angle=12.0)
