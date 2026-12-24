"""Stock pen, about 1870: a plank-fenced corral with a gate at the back, a water
trough, and a fenced loading chute climbing to car-floor height at the track side.

The track side faces +Y. Origin at ground level in the middle of the footprint.
`track_centre` marks the nearest track's centreline; `ramp_top` is the top of the
loading chute at the car door, 1.5 m up; `gate` is the gateway in the back fence.
"""

from logistically_blender import Part, empty
from logistically_build import fence

KEY = "stock_pen"
CLASS = "Structure"

HX = 6.0
Y0, Y1 = -5.5, 3.0  # back and front fences of the pen
RAMP_END = 6.5
RAMP_TOP = 1.5
RAMP_HALF = 0.55
FACE_TO_TRACK = 1.65


def build(coll, M):
    b = Part("pen")
    wood, timber = M["weathered"], M["timber"]
    b.block(M["earth"], -HX, HX, Y0, Y1, 0.0, 0.03)
    # The corral fence, with a gateway in the back and an opening to the chute.
    fence(b, wood, [(-RAMP_HALF, Y1), (-HX, Y1), (-HX, Y0), (-1.5, Y0)], height=1.8, boards=5, spacing=2.0)
    fence(b, wood, [(1.5, Y0), (HX, Y0), (HX, Y1), (RAMP_HALF, Y1)], height=1.8, boards=5, spacing=2.0)
    # A gate standing half open.
    b.beam(wood, (1.5, Y0, 1.6), (0.3, Y0 - 1.0, 1.6), 0.05, 0.15)
    b.beam(wood, (1.5, Y0, 0.4), (0.3, Y0 - 1.0, 0.4), 0.05, 0.15)
    b.beam(wood, (1.5, Y0, 1.0), (0.3, Y0 - 1.0, 1.0), 0.05, 0.15)
    b.beam(wood, (1.5, Y0, 0.4), (0.3, Y0 - 1.0, 1.6), 0.05, 0.12)
    b.block(timber, 0.25, 0.35, Y0 - 1.05, Y0 - 0.95, 0.3, 1.7)
    # Water trough inside the back fence.
    b.block(timber, -4.5, -1.5, Y0 + 0.3, Y0 + 0.9, 0.0, 0.6)
    b.block(M["glass"], -4.4, -1.6, Y0 + 0.4, Y0 + 0.8, 0.6, 0.62)

    # Loading chute: a cleated ramp between high plank sides, out to the car door.
    b.loft(timber, [[(-RAMP_HALF, Y1 - 1.0, 0.0), (RAMP_HALF, Y1 - 1.0, 0.0), (RAMP_HALF, Y1 - 1.0, 0.03),
                     (-RAMP_HALF, Y1 - 1.0, 0.03)],
                    [(-RAMP_HALF, RAMP_END - 1.0, 0.0), (RAMP_HALF, RAMP_END - 1.0, 0.0),
                     (RAMP_HALF, RAMP_END - 1.0, RAMP_TOP), (-RAMP_HALF, RAMP_END - 1.0, RAMP_TOP)]])
    b.block(timber, -RAMP_HALF, RAMP_HALF, RAMP_END - 1.0, RAMP_END, 0.0, RAMP_TOP)
    slope = RAMP_TOP / (RAMP_END - Y1)
    for k in range(1, 9):
        y = Y1 - 1.0 + k * (RAMP_END - Y1) / 9
        z = max(0.03, (y - (Y1 - 1.0)) * slope)
        b.block(M["plank_light"], -RAMP_HALF, RAMP_HALF, y - 0.03, y + 0.03, z, z + 0.05)
    for s in (1, -1):
        x = s * (RAMP_HALF + 0.05)
        for y in (Y1 - 1.0, Y1, Y1 + 1.2, Y1 + 2.4, RAMP_END - 0.05):
            b.block(timber, x - 0.07, x + 0.07, y - 0.07, y + 0.07, 0.0, RAMP_TOP + 1.7)
        for k in range(5):
            z0 = 0.35 + k * 0.33
            b.beam(wood, (x, Y1 - 1.0, z0), (x, RAMP_END - 0.05, z0 + RAMP_TOP * 0.82), 0.05, 0.15)
        b.beam(wood, (x, Y1 - 1.0, 1.8), (x, RAMP_END - 0.05, RAMP_TOP + 1.6), 0.05, 0.15)
    obj = b.finish(coll)
    empty("track_centre", (0.0, RAMP_END + FACE_TO_TRACK, 0.0), coll, parent=obj, size=1.0, display="SINGLE_ARROW")
    empty("ramp_top", (0.0, RAMP_END, RAMP_TOP), coll, parent=obj, size=0.5)
    empty("gate", (0.0, Y0, 0.0), coll, parent=obj, size=0.5)
