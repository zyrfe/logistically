"""Horse-drawn freight wagon, about 1870: a heavy box wagon with high rear wheels,
iron tyres and a driver's seat, drawn by a team of two horses in harness. Empty.

The horses face the front, +Y. Origin at ground level in the middle of the whole
outfit's footprint. `load` marks the middle of the wagon bed's floor, where cargo
sits; `wagon_front` and `wagon_rear` mark the axle centres on the ground.
"""

import math

from logistically_blender import Part, empty

KEY = "wagon_team"
CLASS = "Prop"

BED = (0.62, -3.6, -0.2, 1.05)  # half width, rear, front, floor height
REAR_AXLE = -3.1
FRONT_AXLE = -0.8
REAR_R = 0.7
FRONT_R = 0.5
TRACK = 0.85  # half track of the wheels
HORSE_Y = 2.2  # middle of the horses' bodies


def wheel(p, M, y, r, x):
    s = 1 if x > 0 else -1
    p.lathe(M["iron"], "X", (x, y, r), [(r - 0.06, -0.04), (r, -0.04), (r, 0.04), (r - 0.06, 0.04)], 10, wrap=True)
    p.cylinder(M["timber"], "X", (x - s * 0.03, y, r), 0.1, 0.22, 5)
    for k in range(6):
        a = 2 * math.pi * k / 6 + 0.26
        p.beam(M["plank_light"], (x, y + 0.09 * math.cos(a), r + 0.09 * math.sin(a)),
               (x, y + (r - 0.05) * math.cos(a), r + (r - 0.05) * math.sin(a)), 0.04)


def horse(p, M, x, coat):
    """A plain horse standing in harness, about 1.6 m at the withers."""
    y = HORSE_Y
    rings = []
    for dy, h, w, zc in ((-0.85, 0.2, 0.16, 1.27), (-0.6, 0.3, 0.25, 1.27), (0.0, 0.31, 0.25, 1.25),
                         (0.5, 0.31, 0.24, 1.3), (0.72, 0.2, 0.17, 1.4)):
        rings.append([(x + w * math.cos(a), y + dy, zc + h * math.sin(a))
                      for a in (math.radians(d) for d in range(0, 360, 60))])
    p.loft(M[coat], rings)
    # Neck and head.
    neck = [(0.0, y + 0.6, 1.42), (0.0, y + 0.98, 1.98)]
    head = [(0.0, y + 0.98, 2.0), (0.0, y + 1.42, 1.66)]
    for (a, b, wa, wb) in ((neck[0], neck[1], 0.17, 0.12), (head[0], head[1], 0.11, 0.07)):
        ra = [(x + wa * math.cos(t), a[1], a[2] + wa * 1.2 * math.sin(t)) for t in (0.0, 1.57, 3.14, 4.71)]
        rb = [(x + wb * math.cos(t), b[1], b[2] + wb * 1.2 * math.sin(t)) for t in (0.0, 1.57, 3.14, 4.71)]
        p.loft(M[coat], [ra, rb])
    p.block(M["horse_dark"], x - 0.03, x + 0.03, y + 0.6, y + 1.0, 1.6, 2.08)
    # Legs and tail.
    for dy in (-0.62, 0.42):
        for dx in (-0.13, 0.13):
            p.beam(M[coat], (x + dx, y + dy, 1.15), (x + dx, y + dy + 0.04, 0.0), 0.08, 0.1)
    p.beam(M["horse_dark"], (x, y - 0.88, 1.35), (x, y - 1.02, 0.7), 0.08, 0.12)
    # Collar and traces back to the singletree.
    p.lathe(M["harness"], "Y", (x, y + 0.62, 1.48), [(0.2, -0.05), (0.27, -0.05), (0.27, 0.05), (0.2, 0.05)], 8,
            wrap=True)
    for dx in (-0.24, 0.24):
        p.beam(M["harness"], (x + dx, y + 0.6, 1.3), (x + dx * 1.1, y - 1.35, 0.85), 0.03)


def build(coll, M):
    b = Part("wagon")
    hw, y0, y1, floor = BED
    red, wood = M["freight_red"], M["weathered"]
    # Box bed with flared top boards and an end gate.
    b.block(wood, -hw, hw, y0, y1, floor, floor + 0.08)
    for s in (1, -1):
        b.block(red, *sorted((s * hw, s * (hw - 0.05))), y0, y1, floor, floor + 0.62)
        b.beam(wood, (s * (hw + 0.05), y0, floor + 0.72), (s * (hw + 0.05), y1, floor + 0.72), 0.05, 0.18)
        for y in (y0 + 0.2, (y0 + y1) / 2, y1 - 0.2):
            b.block(M["iron"], *sorted((s * hw, s * (hw + 0.03))), y - 0.03, y + 0.03, floor, floor + 0.8)
    for y in (y0, y1):
        b.block(red, -hw, hw, *sorted((y, y + (0.05 if y == y0 else -0.05))), floor, floor + 0.62)
    # Seat on a riser at the front of the bed.
    b.block(wood, -0.55, 0.55, y1 - 0.55, y1 - 0.25, floor + 0.62, floor + 0.95)
    b.block(wood, -0.6, 0.6, y1 - 0.6, y1 - 0.2, floor + 0.95, floor + 1.0)
    # Running gear: reach, bolsters, axles, wheels, tongue and doubletree.
    b.block(M["timber"], -0.06, 0.06, REAR_AXLE - 0.3, FRONT_AXLE + 0.2, 0.65, 0.75)
    for y, r in ((REAR_AXLE, REAR_R), (FRONT_AXLE, FRONT_R)):
        b.block(M["timber"], -TRACK, TRACK, y - 0.07, y + 0.07, r - 0.06, r + 0.06)
        b.block(M["timber"], -hw, hw, y - 0.07, y + 0.07, r + 0.06, floor)
        for x in (-TRACK, TRACK):
            wheel(b, M, y, r, x)
    b.beam(M["timber"], (0.0, FRONT_AXLE + 0.1, FRONT_R), (0.0, HORSE_Y + 0.9, 1.05), 0.07)
    b.block(M["timber"], -0.75, 0.75, HORSE_Y - 1.38, HORSE_Y - 1.3, 0.8, 0.88)
    for x in (-0.38, 0.38):
        horse(b, M, x, "horse_bay" if x < 0 else "horse_dark")
    b.beam(M["harness"], (0.0, HORSE_Y + 0.9, 1.05), (-0.2, HORSE_Y + 0.62, 1.3), 0.03)
    b.beam(M["harness"], (0.0, HORSE_Y + 0.9, 1.05), (0.2, HORSE_Y + 0.62, 1.3), 0.03)
    # Reins from the bits back to the seat.
    for x in (-0.38, 0.38):
        b.beam(M["harness"], (x, HORSE_Y + 1.3, 1.72), (x * 0.3, y1 - 0.3, floor + 1.15), 0.02)
    obj = b.finish(coll)

    # Centre the whole outfit on the origin.
    import bpy
    bpy.context.view_layer.update()
    ys = [(obj.matrix_world @ v.co).y for v in obj.data.vertices]
    mid = (max(ys) + min(ys)) / 2
    for v in obj.data.vertices:
        v.co.y -= mid
    empty("load", (0.0, (y0 + y1) / 2 - mid, floor + 0.08), coll, parent=obj, size=0.4)
    empty("wagon_front", (0.0, FRONT_AXLE - mid, 0.0), coll, parent=obj, size=0.3)
    empty("wagon_rear", (0.0, REAR_AXLE - mid, 0.0), coll, parent=obj, size=0.3)
