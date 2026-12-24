"""Homestead farm, about 1870: a small white farmhouse, a red gable barn with a hay
door and a lean-to, a privy, a wind pump over the well, and a rail fence along the
front with a gate. One plot, about 24 by 22 m.

The front (the road, the gate and the house's front) faces +Y. Origin at ground level
in the middle of the plot. `door` is the farmhouse door; `barn_door` the barn's big
door; `gate` the gateway in the front fence.
"""

import math

from logistically_blender import Part, empty
from logistically_build import chimney, door, fence, gable_roof, shed_roof, sliding_door, walls, window

KEY = "farmstead"
CLASS = "Building"

PX, PY = 12.0, 11.0  # half plot


def build(coll, M):
    b = Part("farm")
    # Farmhouse, front left.
    hx0, hx1, hy0, hy1 = -10.0, -4.0, 2.0, 7.0
    b.block(M["stone"], hx0 - 0.05, hx1 + 0.05, hy0 - 0.05, hy1 + 0.05, 0.0, 0.5)
    walls(b, M["paint_white"], hx0, hx1, hy0, hy1, 0.5, 3.4, 5.6, "X")
    gable_roof(b, M["shingle"], "X", hx0 - 0.3, hx1 + 0.3, hy0, hy1, 3.4, 5.6, overhang=0.35)
    door(b, M, "+Y", hy1, -7.0, 0.5, mat="trim_green")
    for x in (-8.8, -5.2):
        window(b, M, "+Y", hy1, x, 1.3, w=0.8, h=1.2, shutters="trim_green")
    window(b, M, "-X", hx0, 4.5, 1.3, w=0.8, h=1.2)
    window(b, M, "-X", hx0, 4.5, 3.7, w=0.6, h=0.8, muntins=False)
    window(b, M, "+X", hx1, 4.5, 1.3, w=0.8, h=1.2)
    window(b, M, "-Y", hy0, -8.0, 1.3, w=0.8, h=1.2)
    chimney(b, M["brick"], -4.9, 4.5, 4.4, 6.3, w=0.5)
    b.block(M["plank_light"], -8.0, -6.0, hy1, hy1 + 1.0, 0.0, 0.45)

    # Barn, back right, with a lean-to on its +X side.
    bx0, bx1, by0, by1 = -1.0, 8.0, -10.0, 1.0
    b.block(M["stone"], bx0 - 0.05, bx1 + 0.05, by0 - 0.05, by1 + 0.05, 0.0, 0.3)
    walls(b, M["freight_red"], bx0, bx1, by0, by1, 0.3, 4.6, 8.0, "Y")
    gable_roof(b, M["shingle"], "Y", by0 - 0.4, by1 + 0.4, bx0, bx1, 4.6, 8.0, overhang=0.4)
    sliding_door(b, M, "+Y", by1, 3.5, 0.3, 3.2, 3.6, "freight_red")
    b.block(M["window_frame"], 2.75, 4.25, by1, by1 + 0.06, 5.2, 6.6)
    b.block(M["doorway"], 2.9, 4.1, by1 + 0.06, by1 + 0.08, 5.35, 6.45)
    b.block(M["timber"], 3.3, 3.7, by1, by1 + 1.0, 7.1, 7.3)
    walls(b, M["weathered"], bx1, bx1 + 3.0, by0 + 1.0, by1 - 2.0, 0.0, 2.6)
    shed_roof(b, M["shingle"], bx1, bx1 + 3.3, by0 + 0.7, by1 - 1.7, 4.0, 2.5, low_side="+X")
    b.block(M["doorway"], bx1 + 3.0, bx1 + 3.04, -6.0, -4.0, 0.0, 2.2)
    # Hay heap beside the barn.
    b.lathe(M["sawdust"], "Z", (-4.5, -6.0, 0.0), [(0.0, 0.0), (2.0, 0.0), (1.6, 1.6), (0.6, 2.8), (0.0, 3.0)], 10)

    # Privy behind the house.
    walls(b, M["weathered"], -10.5, -9.3, -3.5, -2.3, 0.0, 2.2)
    shed_roof(b, M["shingle"], -10.65, -9.15, -3.65, -2.15, 2.5, 2.2, low_side="-Y")
    b.block(M["weathered_dark"], -10.2, -9.6, -2.3, -2.27, 0.0, 1.9)

    # Wind pump over the well.
    wx, wy = -1.5, 5.0
    for sx in (1, -1):
        for sy in (1, -1):
            b.beam(M["timber"], (wx + sx * 1.0, wy + sy * 1.0, 0.0), (wx + sx * 0.2, wy + sy * 0.2, 9.0), 0.12)
    for z in (3.0, 6.0):
        r = 1.0 - 0.8 * z / 9.0
        b.block(M["timber"], wx - r - 0.06, wx + r + 0.06, wy - r - 0.06, wy + r + 0.06, z - 0.05, z + 0.05)
    hub = (wx, wy + 0.4, 9.6)
    b.cylinder(M["iron"], "Y", (wx, wy, 9.6), 0.12, 1.0, 8)
    blades = 12
    for k in range(blades):
        a = 2 * math.pi * k / blades
        tip = (wx + 1.6 * math.cos(a), hub[1], hub[2] + 1.6 * math.sin(a))
        mid = (wx + 0.4 * math.cos(a), hub[1], hub[2] + 0.4 * math.sin(a))
        b.beam(M["paint_white"], mid, tip, 0.22, 0.03, up=(0, 1, 0))
    b.beam(M["sheet_iron"], (wx, wy - 0.4, 9.6), (wx, wy - 2.2, 9.8), 0.04, 0.8, up=(1, 0, 0))
    b.block(M["timber"], wx - 0.6, wx + 0.6, wy - 0.6, wy + 0.6, 0.0, 0.6)
    b.block(M["timber"], wx + 0.8, wx + 2.6, wy - 0.3, wy + 0.3, 0.0, 0.5)

    # Rail fence along the front with a gate gap, and down both sides.
    gx = 0.5
    fence(b, M["weathered"], [(-PX, -PY), (-PX, PY), (gx - 2.0, PY)], height=1.2, boards=3, spacing=3.0)
    fence(b, M["weathered"], [(gx + 2.0, PY), (PX, PY), (PX, -PY)], height=1.2, boards=3, spacing=3.0)
    obj = b.finish(coll)
    empty("door", (-7.0, hy1 + 0.1, 0.5), coll, parent=obj, size=0.5)
    empty("barn_door", (3.5, by1 + 0.1, 0.3), coll, parent=obj, size=0.5)
    empty("gate", (gx, PY, 0.0), coll, parent=obj, size=0.5)
