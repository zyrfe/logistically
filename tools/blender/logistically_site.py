"""Things on a construction site: labourers, their tools, a cart horse. Shared by the
work-site prop generators. Coordinates follow README.md; everything faces +Y.
"""

import math

from mathutils import Vector

from logistically_sculpt import Sculpt, Solid


def shovel(s, grip, tip, face=(0, 0, 1), handle="plank_light", metal="steel", wide=0.27, blade=0.34):
    """A long-handled shovel from the end of its handle to the tip of its blade."""
    a, b = Vector(grip), Vector(tip)
    d = (b - a).normalized()
    neck = b - d * blade
    side = d.cross(Vector(face)).normalized() * (wide / 2)
    s.tube(handle, [a, neck], [0.024, 0.024], 4, tag="kit")
    s.sheet(metal, [neck - side * 0.9, b - side * 0.7 - d * blade * 0.25, b, b + side * 0.7 - d * blade * 0.25, neck + side * 0.9], "kit")


def pick(s, grip, head, along=(0, 1, 0), handle="plank_light", metal="steel", span=0.62):
    """A pick from the end of its handle to its head, whose two points run `along`."""
    a, b = Vector(grip), Vector(head)
    d = (b - a).normalized()
    u = Vector(along)
    u = (u - d * u.dot(d)).normalized() * (span / 2)
    s.tube(handle, [a, b + d * 0.04], [0.024, 0.03], 4, tag="kit")
    s.tube(metal, [b - u - d * 0.09, b, b + u - d * 0.09], [0.012, 0.045, 0.012], 4, tag="kit")


def person(s, pose, shirt="cloth_shirt", trousers="cloth_blue", hat="felt", skin="skin"):
    """A labourer of about 1870, 1.75 m, low-poly. `pose` gives points in metres: `hip`
    and `chest` (centres), `head`, and for each side (left first) `knees`, `feet`,
    `elbows` and `hands`."""
    hip, chest, head = (Vector(pose[k]) for k in ("hip", "chest", "head"))
    up = (chest - hip).normalized()
    neck = chest + up * 0.24
    # Trunk: wider than deep, tapering to the neck.
    rings = []
    for c, w, d in ((hip - up * 0.08, 0.17, 0.12), (hip + up * 0.12, 0.165, 0.115), (chest + up * 0.1, 0.225, 0.13), (neck, 0.09, 0.075)):
        fwd = Vector((1, 0, 0)).cross(up) * -1
        rings.append([c + Vector((w * math.cos(a), 0, 0)) + fwd * (d * math.sin(a)) for a in (math.radians(30 + 60 * k) for k in range(6))])
    verts = [v for r in rings for v in r]
    faces, mats = [], []
    for i in range(3):
        for k in range(6):
            faces.append((i * 6 + k, i * 6 + (k + 1) % 6, i * 6 + 6 + (k + 1) % 6, i * 6 + 6 + k))
            mats.append(trousers if i == 0 else shirt)
    faces += [tuple(range(5, -1, -1)), tuple(range(18, 24))]
    mats += [trousers, shirt]
    s.add(Solid(verts, faces, mats, "body").orient())
    for i, x in enumerate((-1, 1)):
        root = hip + Vector((x * 0.095, 0, -0.02))
        knee, foot = Vector(pose["knees"][i]), Vector(pose["feet"][i])
        s.tube(trousers, [root, knee, foot + Vector((0, 0, 0.1))], [0.098, 0.075, 0.062], 4, tag="body", phase=math.pi / 4)
        s.box(hat, foot + Vector((0, 0.05, 0.05)), (0.1, 0.27, 0.1), tag="body")
        shoulder = chest + up * 0.12 + Vector((x * 0.2, 0, 0))
        elbow, hand = Vector(pose["elbows"][i]), Vector(pose["hands"][i])
        s.tube(shirt, [shoulder, elbow], [0.07, 0.055], 4, tag="body")
        s.tube(skin, [elbow, hand], [0.05, 0.045], 4, end=skin, tag="body")
    # Head, looking along +Y, under a broad felt hat.
    lean = (head - neck).normalized()
    s.tube(skin, [neck - lean * 0.03, head - lean * 0.07, head + lean * 0.08], [0.06, 0.095, 0.095], 6, tag="body")
    s.tube(hat, [head + lean * 0.05, head + lean * 0.075, head + lean * 0.185], [0.2, 0.115, 0.085], 7, end=hat, start=hat, tag="body")


STANDING = dict(hip=(0, 0, 0.92), chest=(0, 0.01, 1.24), head=(0, 0.03, 1.58), knees=((-0.12, 0.03, 0.5), (0.12, 0.02, 0.5)),
                feet=((-0.14, 0, 0), (0.15, -0.03, 0)), elbows=((-0.34, -0.06, 1.12), (0.33, -0.04, 1.1)),
                hands=((-0.24, 0.14, 0.95), (0.33, 0.16, 1.02)))
SHOVELLING = dict(hip=(0, -0.12, 0.82), chest=(0, 0.1, 1.1), head=(0.02, 0.33, 1.36), knees=((-0.15, 0.17, 0.48), (0.16, -0.06, 0.44)),
                  feet=((-0.17, 0.14, 0), (0.18, -0.28, 0)), elbows=((-0.3, 0.24, 0.88), (0.36, 0.0, 0.92)),
                  hands=((-0.05, 0.52, 0.62), (0.14, 0.1, 1.0)))
PICKING = dict(hip=(0, -0.05, 0.88), chest=(0, -0.03, 1.2), head=(0, 0.07, 1.53), knees=((-0.15, 0.17, 0.49), (0.15, -0.08, 0.47)),
               feet=((-0.17, 0.18, 0), (0.18, -0.26, 0)), elbows=((-0.33, 0.18, 1.53), (0.31, 0.12, 1.62)),
               hands=((-0.06, 0.18, 1.77), (0.0, 0.05, 1.97)))


def wheel(p, M, x, y, r, rim="iron", spoke="plank_light"):
    """A cart wheel (on a `Part`) turning about X, light enough to use in numbers."""
    p.lathe(M[rim], "X", (x, y, r), [(r - 0.08, -0.04), (r, -0.04), (r, 0.04), (r - 0.08, 0.04)], 9, wrap=True)
    for k in range(4):
        a = math.pi * k / 4 + 0.2
        c, d = (r - 0.05) * math.cos(a), (r - 0.05) * math.sin(a)
        p.beam(M[spoke], (x, y - c, r - d), (x, y + c, r + d), 0.05)
    p.cylinder(M[spoke], "X", (x, y, r), 0.11, 0.2, 5)


def horse(p, M, x, y, coat="horse_bay"):
    """A cart horse (on a `Part`) standing in harness with its body centred at (x, y),
    1.6 m at the withers; its nose is 1.45 m ahead of `y`, its tail 1.05 m behind."""
    rings = []
    for dy, h, w, zc in ((-0.85, 0.2, 0.16, 1.27), (-0.55, 0.31, 0.26, 1.27), (0.45, 0.31, 0.25, 1.28), (0.74, 0.2, 0.17, 1.4)):
        rings.append([(x + w * math.cos(a), y + dy, zc + h * math.sin(a)) for a in (math.radians(60 * k) for k in range(6))])
    p.loft(M[coat], rings)
    for a, b, wa, wb in (((0.58, 1.42), (1.0, 2.0), 0.18, 0.12), ((0.94, 2.04), (1.43, 1.66), 0.12, 0.075)):
        ring = [[(x + r * math.cos(t), y + q[0], q[1] + r * 1.2 * math.sin(t)) for t in (0.0, 1.57, 3.14, 4.71)] for q, r in ((a, wa), (b, wb))]
        p.loft(M[coat], ring)
    p.beam(M["horse_dark"], (x, y + 0.55, 1.72), (x, y + 0.98, 2.16), 0.06, 0.14)
    for dy in (-0.62, 0.42):
        for dx in (-0.14, 0.14):
            step = 0.12 if (dy > 0) == (dx > 0) else -0.06
            p.beam(M[coat], (x + dx, y + dy, 1.15), (x + dx, y + dy + step, 0.0), 0.09, 0.11)
    p.beam(M["horse_dark"], (x, y - 0.86, 1.36), (x, y - 1.03, 0.7), 0.08, 0.12)
    p.lathe(M["harness"], "Y", (x, y + 0.6, 1.48), [(0.21, -0.05), (0.28, -0.05), (0.28, 0.05), (0.21, 0.05)], 7, wrap=True)


def worker(pose, tool, coll, M, **clothes):
    s = Sculpt()
    person(s, pose, **clothes)
    if tool:
        tool(s)
    return s.finish("worker", coll, M, sharp_angle=50.0)
