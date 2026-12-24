"""Large works hall, about 1870: a long brick building with pilasters, tall windows
under stone lintels, a clerestory monitor along the ridge, big doors in the gable end
and a tall square brick chimney. The large counterpart of `works_shed`, for any
business without a model of its own.

The front (the big doors) faces +Y. Origin at ground level in the middle of the
footprint. `door` is the big doorway at ground level.
"""

from logistically_blender import Part, empty
from logistically_build import door, gable_roof, sliding_door, walls, window

KEY = "works_hall"
CLASS = "Building"

HX, HY = 9.0, 15.0
EAVE = 7.0
RIDGE = 10.2
MON = 2.2  # monitor half width
MON_TOP = 11.6


def build(coll, M):
    b = Part("building")
    brick, stone = M["brick"], M["stone"]
    b.block(stone, -HX - 0.15, HX + 0.15, -HY - 0.15, HY + 0.15, 0.0, 0.5)
    walls(b, brick, -HX, HX, -HY, HY, 0.5, EAVE, RIDGE, "Y")
    b.block(stone, -HX - 0.1, HX + 0.1, -HY - 0.1, HY + 0.1, EAVE - 0.3, EAVE)
    # Pilasters and tall windows along both sides.
    for s in (1, -1):
        face = "+X" if s > 0 else "-X"
        y = -HY
        while y <= HY + 0.01:
            b.block(brick, *sorted((s * HX, s * (HX + 0.25))), y - 0.3, y + 0.3, 0.5, EAVE - 0.3)
            y += 3.75
        for k in range(8):
            yy = -HY + 1.875 + 3.75 * k
            window(b, M, face, s * HX, yy, 1.6, w=1.4, h=3.6, frame="window_frame")
            b.block(stone, *sorted((s * HX, s * (HX + 0.12))), yy - 0.9, yy + 0.9, 5.3, 5.55)
    gable_roof(b, M["roof_tin"], "Y", -HY - 0.3, HY + 0.3, -HX, HX, EAVE, RIDGE, overhang=0.4)

    # Monitor along the ridge, glazed both sides.
    pitch = (RIDGE - EAVE) / HX
    base = RIDGE - pitch * MON - 0.1
    b.block(M["weathered_dark"], -MON, MON, -HY + 1.5, HY - 1.5, base, MON_TOP - 0.6)
    for s in (1, -1):
        b.block(M["glass"], *sorted((s * MON, s * (MON + 0.03))), -HY + 1.7, HY - 1.7, MON_TOP - 1.35, MON_TOP - 0.7)
        for k in range(14):
            yy = -HY + 1.7 + k * (2 * HY - 3.4) / 13
            b.block(M["window_frame"], *sorted((s * MON, s * (MON + 0.05))), yy - 0.04, yy + 0.04,
                    MON_TOP - 1.35, MON_TOP - 0.7)
    gable_roof(b, M["roof_tin"], "Y", -HY + 1.2, HY - 1.2, -MON, MON, MON_TOP - 0.6, MON_TOP, overhang=0.4, t=0.1)

    # Gable ends: big doors and a round window at the front, windows at the back.
    sliding_door(b, M, "+Y", HY, -2.5, 0.5, 4.2, 4.6, "trim_brown")
    door(b, M, "+Y", HY, 5.0, 0.5, w=1.0, h=2.3, mat="trim_brown")
    b.block(stone, -HX - 0.1, HX + 0.1, HY, HY + 0.12, EAVE - 0.3, EAVE)
    b.cylinder(M["window_frame"], "Y", (0.0, HY + 0.02, 8.5), 0.85, 0.05, 16)
    b.cylinder(M["glass"], "Y", (0.0, HY + 0.04, 8.5), 0.7, 0.05, 16)
    for x in (4.5, -6.0):
        window(b, M, "+Y", HY, x, 2.2 if x < 0 else 3.4, w=1.4, h=2.4)
    for x in (-5.0, 0.0, 5.0):
        window(b, M, "-Y", -HY, x, 1.6, w=1.4, h=3.6)

    # Chimney at a back corner, with a boiler-house flue.
    cx, cy = HX + 1.6, -HY + 3.0
    b.block(brick, cx - 1.0, cx + 1.0, cy - 1.0, cy + 1.0, 0.0, 1.5)
    b.loft(brick, [[(cx - 0.8, cy - 0.8, 1.5), (cx + 0.8, cy - 0.8, 1.5), (cx + 0.8, cy + 0.8, 1.5), (cx - 0.8, cy + 0.8, 1.5)],
                   [(cx - 0.55, cy - 0.55, 18.5), (cx + 0.55, cy - 0.55, 18.5), (cx + 0.55, cy + 0.55, 18.5),
                    (cx - 0.55, cy + 0.55, 18.5)]])
    b.block(M["soot"], cx - 0.72, cx + 0.72, cy - 0.72, cy + 0.72, 18.3, 18.9)
    b.block(brick, HX, cx - 0.8, cy - 0.4, cy + 0.4, 0.5, 2.0)
    obj = b.finish(coll)
    empty("door", (-2.5, HY + 0.1, 0.5), coll, parent=obj, size=0.5)
