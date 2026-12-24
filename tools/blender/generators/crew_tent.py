"""Canvas wall tent for a construction crew: ridge pole, fly sheet, guy ropes, door
flaps tied back, and a sheet-iron stove pipe.

The door end faces +Y. Origin at ground level in the middle of the footprint.
"""

from logistically_blender import Part, empty

KEY = "crew_tent"
CLASS = "Prop"

HX, HY = 2.1, 2.6
WALL = 1.5
RIDGE = 3.0


def build(coll, M):
    b = Part("tent")
    canvas, rope, timber = M["canvas"], M["rope"], M["timber"]
    b.prism(canvas, "Y", [(-HX, 0.0), (HX, 0.0), (HX, WALL), (0.0, RIDGE), (-HX, WALL)], -HY, HY)

    # Fly sheet over the roof, a little proud and longer.
    fx = HX + 0.3
    fz = WALL - 0.12
    fly = [(-fx, fz), (0.0, RIDGE + 0.08), (fx, fz), (fx, fz - 0.04), (0.0, RIDGE + 0.03), (-fx, fz - 0.04)]
    b.prism(canvas, "Y", fly, -HY - 0.25, HY + 0.25)
    b.cylinder(timber, "Y", (0.0, 0.0, RIDGE + 0.1), 0.05, 2 * HY + 0.7, 8)
    for y in (-HY - 0.3, HY + 0.3):
        b.beam(timber, (0.0, y, 0.0), (0.0, y, RIDGE + 0.15), 0.07)

    # Door opening and flaps tied back.
    b.prism(M["canvas_shade"], "Y", [(-0.6, 0.0), (0.6, 0.0), (0.6, 1.9), (0.0, 2.45), (-0.6, 1.9)], HY, HY + 0.02)
    for s in (1, -1):
        b.beam(canvas, (s * 0.62, HY + 0.05, 2.35), (s * 0.95, HY + 0.12, 0.05), 0.05, 0.55, up=(0, 1, 0))

    # Guy ropes and stakes along both sides and off each end.
    for s in (1, -1):
        for y in (-2.2, -0.75, 0.75, 2.2):
            b.beam(rope, (s * fx, y, fz - 0.02), (s * (fx + 1.2), y, 0.05), 0.02)
            b.block(timber, s * (fx + 1.2) - 0.03, s * (fx + 1.2) + 0.03, y - 0.03, y + 0.03, 0.0, 0.25)
    for s in (1, -1):
        b.beam(rope, (0.0, s * (HY + 0.3), RIDGE + 0.1), (0.0, s * (HY + 1.6), 0.05), 0.02)
        b.block(timber, -0.03, 0.03, *sorted((s * (HY + 1.6) - 0.03, s * (HY + 1.6) + 0.03)), 0.0, 0.25)

    # Stove pipe through the roof.
    b.cylinder(M["iron"], "Z", (1.0, -1.5, 2.8), 0.08, 1.4, 8)
    b.lathe(M["iron"], "Z", (1.0, -1.5, 0), [(0.0, 3.5), (0.18, 3.55), (0.0, 3.65)], 8)

    obj = b.finish(coll)
    empty("door", (0.0, HY + 0.05, 0.0), coll, parent=obj, size=0.5)
