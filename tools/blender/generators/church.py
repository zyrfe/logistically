"""Small frame church, about 1870: a steep-roofed white nave with pointed windows, a
square tower over the door with an open belfry, and a tall shingled spire.

The entrance faces +Y. Origin at ground level in the middle of the footprint. `door`
is the entrance at floor level.
"""

from logistically_blender import Part, empty
from logistically_build import corner_boards, door, gable_roof, steps, walls

KEY = "church"
CLASS = "Building"

HX, Y0, Y1 = 4.0, -8.0, 4.5
FLOOR = 0.6
EAVE = 5.2
RIDGE = 9.2
TW, TY0, TY1 = 1.7, 4.5, 7.6  # tower half width, back and front
TOWER_TOP = 11.2
BELFRY_TOP = 13.4
SPIRE = 20.5


def lancet(b, M, face, wall, u, sill, w=0.8, h=2.4):
    """A pointed window: rectangle and a gable head, framed."""
    s = 1 if face[0] == "+" else -1
    for mat, grow, d in ((M["window_frame"], 0.1, 0.04), (M["glass"], 0.0, 0.06)):
        hw = w / 2 + grow
        prof = [(u - hw, sill - grow), (u + hw, sill - grow), (u + hw, sill + h), (u, sill + h + hw * 1.1 + grow),
                (u - hw, sill + h)]
        a0, a1 = sorted((wall, wall + s * d))
        if face[1] == "Y":
            b.prism(mat, "Y", prof, a0, a1)
        else:
            b.prism(mat, "X", prof, a0, a1)


def build(coll, M):
    b = Part("building")
    wall, trim = M["paint_white"], M["window_frame"]
    b.block(M["stone"], -HX - 0.1, HX + 0.1, Y0 - 0.1, Y1 + 0.1, 0.0, FLOOR)
    walls(b, wall, -HX, HX, Y0, Y1, FLOOR, EAVE, RIDGE, "Y")
    gable_roof(b, M["shingle"], "Y", Y0 - 0.35, Y1 + 0.2, -HX, HX, EAVE, RIDGE, overhang=0.35)
    for face, x in (("+X", HX), ("-X", -HX)):
        for y in (-6.0, -3.2, -0.4, 2.4):
            lancet(b, M, face, x, y, 1.8)
    lancet(b, M, "-Y", Y0, 0.0, 2.2, w=1.0, h=2.6)
    for x in (-2.6, 2.6):
        lancet(b, M, "+Y", Y1, x, 1.8)

    # Tower, belfry with louvred openings, spire.
    b.block(M["stone"], -TW - 0.1, TW + 0.1, TY0, TY1 + 0.1, 0.0, FLOOR)
    b.block(wall, -TW, TW, TY0, TY1, FLOOR, TOWER_TOP)
    corner_boards(b, trim, -TW, TW, TY0, TY1, FLOOR, TOWER_TOP)
    b.block(trim, -TW - 0.15, TW + 0.15, TY0 - 0.15, TY1 + 0.15, TOWER_TOP - 0.1, TOWER_TOP + 0.1)
    bw = TW - 0.2
    cy = (TY0 + TY1) / 2
    hy = (TY1 - TY0) / 2 - 0.2
    b.block(wall, -bw, bw, cy - hy, cy + hy, TOWER_TOP, BELFRY_TOP)
    for s in (1, -1):
        b.block(M["doorway"], -0.6, 0.6, *sorted((cy + s * hy, cy + s * (hy + 0.04))), TOWER_TOP + 0.4, BELFRY_TOP - 0.4)
        b.block(M["doorway"], *sorted((s * bw, s * (bw + 0.04))), cy - 0.6, cy + 0.6, TOWER_TOP + 0.4, BELFRY_TOP - 0.4)
        for z in (TOWER_TOP + 0.8, TOWER_TOP + 1.3, TOWER_TOP + 1.8):
            b.block(trim, -0.6, 0.6, *sorted((cy + s * hy, cy + s * (hy + 0.07))), z, z + 0.06)
            b.block(trim, *sorted((s * bw, s * (bw + 0.07))), cy - 0.6, cy + 0.6, z, z + 0.06)
    b.block(trim, -bw - 0.15, bw + 0.15, cy - hy - 0.15, cy + hy + 0.15, BELFRY_TOP, BELFRY_TOP + 0.15)
    sb = bw + 0.05
    base = [(-sb, cy - hy - 0.05, BELFRY_TOP + 0.15), (sb, cy - hy - 0.05, BELFRY_TOP + 0.15),
            (sb, cy + hy + 0.05, BELFRY_TOP + 0.15), (-sb, cy + hy + 0.05, BELFRY_TOP + 0.15)]
    b.loft(M["shingle"], [base, [(0.0, cy, SPIRE)] * 4])
    b.cylinder(M["iron"], "Z", (0.0, cy, SPIRE + 0.4), 0.03, 0.9, 6)
    b.beam(M["iron"], (-0.25, cy, SPIRE + 0.55), (0.25, cy, SPIRE + 0.55), 0.04)

    door(b, M, "+Y", TY1, 0.0, FLOOR, w=1.4, h=2.6, mat="trim_brown")
    b.prism(trim, "Y", [(-0.78, FLOOR + 2.68), (0.78, FLOOR + 2.68), (0.0, FLOOR + 3.4)], TY1, TY1 + 0.05)
    lancet(b, M, "+Y", TY1, 0.0, 5.2, w=0.8, h=1.6)
    b.cylinder(M["window_frame"], "Y", (0.0, TY1 + 0.02, 8.6), 0.55, 0.05, 16)
    b.cylinder(M["soot"], "Y", (0.0, TY1 + 0.03, 8.6), 0.45, 0.05, 16)
    steps(b, M["stone"], -1.3, 1.3, TY1 + 0.1, FLOOR, "+Y")
    b.cylinder(M["iron"], "Z", (2.6, -6.8, 7.3), 0.09, 1.6, 8)
    obj = b.finish(coll)
    empty("door", (0.0, TY1 + 0.1, FLOOR), coll, parent=obj, size=0.5)
