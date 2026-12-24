"""Small wooden combination depot, about 1870: board-and-batten walls, deep bracketed
eaves, an operator's bay window looking up and down the line, freight room at one end.

The track side faces +Y. Origin at ground level in the middle of the footprint. The
`track_centre` empty marks where the nearest track's centreline should run.
"""

from logistically_blender import Part, empty

KEY = "depot"
CLASS = "Building"

HX, HY = 7.0, 3.0  # half footprint of the walls
FLOOR = 0.45
WALL_TOP = 3.75
RIDGE = 5.6
PITCH = (RIDGE - 4.0) / HY  # roof drop per metre from the ridge


def window(b, M, axis_face, x, y, sill=1.25, w=0.9, h=1.5, out=1):
    """A framed window on a wall face. axis_face 'Y' means a wall facing ±Y at y."""
    if axis_face == "Y":
        f0, f1 = sorted((y, y + out * 0.04))
        g0, g1 = sorted((y, y + out * 0.06))
        b.block(M["window_frame"], x - w / 2 - 0.08, x + w / 2 + 0.08, f0, f1, sill - 0.08, sill + h + 0.08)
        b.block(M["glass"], x - w / 2, x + w / 2, g0, g1, sill, sill + h)
    else:
        f0, f1 = sorted((x, x + out * 0.04))
        g0, g1 = sorted((x, x + out * 0.06))
        b.block(M["window_frame"], f0, f1, y - w / 2 - 0.08, y + w / 2 + 0.08, sill - 0.08, sill + h + 0.08)
        b.block(M["glass"], g0, g1, y - w / 2, y + w / 2, sill, sill + h)


def build(coll, M):
    b = Part("building")
    wall, trim = M["depot_wall"], M["depot_trim"]

    # Stone footing and the walls.
    b.block(M["stone"], -HX - 0.1, HX + 0.1, -HY - 0.1, HY + 0.1, 0.0, FLOOR)
    b.block(wall, -HX, HX, -HY, HY, FLOOR, WALL_TOP)
    b.prism(wall, "X", [(HY, WALL_TOP), (0.0, RIDGE - 0.15), (-HY, WALL_TOP)], -HX, HX)

    # Battens on the long walls, corner boards.
    for s in (1, -1):
        y0, y1 = sorted((s * HY, s * (HY + 0.03)))
        x = -HX + 0.45
        while x < HX - 0.2:
            b.block(trim, x - 0.03, x + 0.03, y0, y1, FLOOR, WALL_TOP)
            x += 0.9
        for cx in (-HX, HX):
            b.block(trim, cx - 0.1, cx + 0.1, *sorted((s * (HY - 0.1), s * (HY + 0.05))), FLOOR, WALL_TOP)

    # Roof: deep eaves on the track side, shallower at the back, overhanging gables.
    front_eave, back_eave = HY + 1.4, -HY - 0.8
    t = 0.15
    roof = [(front_eave, RIDGE - PITCH * front_eave), (0.0, RIDGE), (back_eave, RIDGE + PITCH * back_eave),
            (back_eave, RIDGE + PITCH * back_eave - t), (0.0, RIDGE - t), (front_eave, RIDGE - PITCH * front_eave - t)]
    b.prism(M["shingle"], "X", roof, -HX - 0.6, HX + 0.6)
    b.block(trim, -HX - 0.62, HX + 0.62, -0.08, 0.08, RIDGE - 0.02, RIDGE + 0.08)
    # Brackets under the eaves.
    for s, eave in ((1, front_eave), (-1, back_eave)):
        x = -HX + 0.3
        while x <= HX:
            yw, ye = s * HY, s * (abs(eave) - 0.3)
            z_roof = RIDGE - PITCH * abs(ye) - t
            b.beam(trim, (x, yw, z_roof - 0.9), (x, ye, z_roof), 0.1, 0.12)
            b.beam(trim, (x, yw, z_roof - 0.02), (x, ye, z_roof - 0.02), 0.1, 0.08)
            x += 2.3

    # Operator's bay on the track side, with windows on its three faces.
    bay = [(-1.3, HY), (1.3, HY), (0.85, HY + 0.7), (-0.85, HY + 0.7)]
    b.prism(wall, "Z", bay, FLOOR, 3.35)
    b.prism(M["shingle"], "Z", [(-1.45, HY), (1.45, HY), (0.95, HY + 0.82), (-0.95, HY + 0.82)], 3.35, 3.45)
    b.block(M["glass"], -0.65, 0.65, HY + 0.7, HY + 0.73, 1.3, 2.8)
    for s in (1, -1):
        b.beam(M["glass"], (s * 1.22, HY + 0.15, 2.05), (s * 0.93, HY + 0.62, 2.05), 0.03, 1.5)
    b.block(M["window_frame"], -2.2, 2.2, HY + 0.02, HY + 0.06, 3.47, 3.7)  # name board

    # Doors and windows: waiting room to the left, freight room to the right.
    b.block(trim, -4.0, -3.0, HY, HY + 0.05, FLOOR, 2.75)
    b.block(trim, 3.3, 5.3, HY, HY + 0.05, FLOOR, 2.95)
    b.block(M["iron"], 3.1, 5.5, HY + 0.05, HY + 0.1, 3.0, 3.06)
    for x in (-5.8, -2.0, 2.2):
        window(b, M, "Y", x, HY + 0.03)
    for x in (-5.0, -1.5, 2.0, 5.5):
        window(b, M, "Y", x, -HY - 0.03, out=-1)
    window(b, M, "X", -HX - 0.01, 0.0, out=-1)
    b.block(trim, HX, HX + 0.05, -0.6, 0.6, FLOOR, 2.75)

    # Brick chimney through the ridge, and a stove pipe.
    b.block(M["brick"], 1.6, 2.1, -0.25, 0.25, 4.6, RIDGE + 0.9)
    b.block(M["brick"], 1.55, 2.15, -0.3, 0.3, RIDGE + 0.8, RIDGE + 0.95)

    # Low plank platform under the deep eaves.
    b.block(M["car_wood"], -HX - 2.0, HX + 2.0, HY + 0.1, HY + 2.6, 0.0, FLOOR - 0.05)

    obj = b.finish(coll)
    empty("track_centre", (0.0, HY + 2.6 + 1.7, 0.0), coll, parent=obj, size=1.0, display="SINGLE_ARROW")
    empty("door", (-3.5, HY + 0.1, FLOOR), coll, parent=obj, size=0.5)
