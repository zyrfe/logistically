"""Stiff-leg yard derrick, about 1870: a timber mast and boom worked by a hand winch,
held upright by two raking stiff legs to timber sills, for lifting heavy pieces
between wagons, cars and the ground.

The boom points to the front, +Y. Origin at ground level at the foot of the mast.
The `jib` object (mast, boom, winch and hook) turns about its local Z axis at its
origin, the mast's foot; the stiff legs and sills stay put, behind it at -X and -Y,
so the boom can swing through about 270 degrees on the open side. `hook` marks the
hook, 6.0 m out from the mast.
"""

import math

from logistically_blender import Part, empty

KEY = "hand_crane"
CLASS = "Structure"

MAST = 9.0
BOOM = 8.0
BOOM_ANGLE = 40.0
STAY = 7.0  # how far out the stiff legs reach


def build(coll, M):
    b = Part("base")
    timber, iron = M["timber"], M["iron"]
    b.block(M["stone"], -0.8, 0.8, -0.8, 0.8, 0.0, 0.35)
    b.cylinder(iron, "Z", (0.0, 0.0, 0.4), 0.3, 0.1, 10)
    # Two stiff legs from the mast top to the ends of two sills at right angles.
    for (dx, dy) in ((-1.0, 0.0), (0.0, -1.0)):
        end = (dx * STAY, dy * STAY, 0.0)
        b.beam(timber, (0.0, 0.0, 0.2), (end[0], end[1], 0.2), 0.35, 0.3)
        b.beam(timber, (dx * 0.3, dy * 0.3, MAST + 0.1), (end[0] * 0.98, end[1] * 0.98, 0.4), 0.3)
        b.block(M["stone"], end[0] - 0.6, end[0] + 0.6, end[1] - 0.6, end[1] + 0.6, 0.0, 0.5)
        b.beam(iron, (end[0] * 0.5, end[1] * 0.5, 0.35), (end[0] * 0.5, end[1] * 0.5, MAST * 0.5), 0.05)
    base = b.finish(coll)

    j = Part("jib")
    j.block(timber, -0.17, 0.17, -0.17, 0.17, 0.45, MAST)
    j.cylinder(iron, "Z", (0.0, 0.0, MAST + 0.15), 0.22, 0.3, 10)
    j.cylinder(iron, "Z", (0.0, 0.0, MAST + 0.45), 0.05, 0.4, 6)
    a = math.radians(BOOM_ANGLE)
    foot = (0.0, 0.25, 1.0)
    tip = (0.0, foot[1] + BOOM * math.cos(a), foot[2] + BOOM * math.sin(a))
    for x in (-0.12, 0.12):
        j.beam(timber, (x, foot[1], foot[2]), (x * 0.5, tip[1], tip[2]), 0.18)
    j.cylinder(iron, "X", tip, 0.22, 0.3, 10)
    # Topping lift from the mast head to the boom tip, and the fall to the hook.
    j.beam(iron, (0.0, 0.1, MAST - 0.1), tip, 0.04)
    j.beam(iron, (0.0, 0.25, MAST - 0.3), (0.0, foot[1] + 0.5, foot[2] + 0.4), 0.03)
    hook_z = 2.6
    j.beam(iron, (0.0, tip[1], tip[2] - 0.2), (0.0, tip[1], hook_z + 0.35), 0.035)
    j.block(iron, -0.15, 0.15, tip[1] - 0.12, tip[1] + 0.12, hook_z + 0.1, hook_z + 0.4)
    j.lathe(iron, "X", (0.0, tip[1] + 0.05, hook_z - 0.05), [(0.1, -0.03), (0.16, -0.03), (0.16, 0.03), (0.1, 0.03)], 8,
            wrap=True)
    # Hand winch on the mast: frame, drum and two cranks.
    for x in (-0.45, 0.45):
        j.block(timber, x - 0.06, x + 0.06, 0.2, 1.1, 0.45, 1.6)
    j.cylinder(timber, "X", (0.0, 0.65, 1.2), 0.2, 0.8, 10)
    for x in (-0.55, 0.55):
        j.beam(iron, (x, 0.65, 1.2), (x, 0.95, 1.5), 0.04)
        j.beam(iron, (x, 0.95, 1.5), (x * 1.4, 0.95, 1.5), 0.04)
    j.finish(coll, location=(0.0, 0.0, 0.0), parent=base)
    empty("hook", (0.0, tip[1], hook_z), coll, parent=base, size=0.4)
