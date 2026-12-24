"""Wooden freight house, about 1870: a long shed with its floor at car-floor height,
a covered dock along the track side with three sliding doors, a team door and ramp at
the back for wagons, and an office window at one end. Painted to match the depot.

The track side faces +Y. Origin at ground level in the middle of the footprint. The
floor and the dock are 1.5 m above the origin. `track_centre` marks the nearest
track's centreline; `door` is the middle track-side door at floor level; `team_door`
the street-side door.
"""

from logistically_blender import Part, empty
from logistically_build import battens, corner_boards, gable_roof, sliding_door, steps, walls, window

KEY = "freight_shed"
CLASS = "Building"

HX, HY = 8.0, 3.5
FLOOR = 1.5
EAVE = 5.0
RIDGE = 6.9
DOCK = 2.2  # dock depth on the track side
FACE_TO_TRACK = 1.65


def build(coll, M):
    b = Part("building")
    wall, trim = M["depot_wall"], M["depot_trim"]
    # Timber crib under the floor and the walls above it.
    b.block(M["car_wood"], -HX - 0.1, HX + 0.1, -HY - 0.1, HY + 0.1, 0.0, FLOOR)
    walls(b, wall, -HX, HX, -HY, HY, FLOOR, EAVE, RIDGE, "X")
    corner_boards(b, trim, -HX, HX, -HY, HY, FLOOR, EAVE)
    for face, y in (("+Y", HY), ("-Y", -HY)):
        battens(b, trim, face, y, -HX, HX, FLOOR, EAVE, spacing=0.9)

    # Track-side dock with its posts, under a deep eave.
    y1 = HY + DOCK
    b.block(M["plank_light"], -HX - 1.0, HX + 1.0, HY, y1, FLOOR - 0.1, FLOOR)
    b.block(M["car_wood"], -HX - 1.0, HX + 1.0, HY, y1 - 0.05, 0.0, FLOOR - 0.1)
    b.block(M["timber"], -HX - 1.0, HX + 1.0, y1 - 0.05, y1 + 0.1, FLOOR - 0.35, FLOOR)
    gable_roof(b, M["shingle"], "X", -HX - 1.1, HX + 1.1, -HY, HY, EAVE, RIDGE, overhang=0.5)
    # The deep eave over the dock as a separate lower slope, on brackets.
    pitch = (RIDGE - EAVE) / HY
    z_out = EAVE - pitch * (DOCK + 0.2)
    b.prism(M["shingle"], "X", [(HY + 0.3, EAVE - 0.3 * pitch), (y1 + 0.2, z_out), (y1 + 0.2, z_out - 0.12),
                                (HY + 0.3, EAVE - 0.3 * pitch - 0.12)], -HX - 1.1, HX + 1.1)
    for x in (-HX - 0.6, -HX / 2, 0.0, HX / 2, HX + 0.6):
        b.beam(trim, (x, HY, EAVE - 1.2), (x, y1 - 0.2, z_out - 0.1), 0.12)

    # Three sliding doors on the track side, two on the street side.
    for x in (-5.0, 0.0, 5.0):
        sliding_door(b, M, "+Y", HY, x, FLOOR, 2.2, 2.5, "freight_red")
    for x in (-3.5, 3.5):
        sliding_door(b, M, "-Y", -HY, x, FLOOR, 2.2, 2.5, "freight_red")
    # Street-side team dock and a ramp up to it at one end.
    b.block(M["plank_light"], -6.0, 6.0, -HY - 1.6, -HY, FLOOR - 0.1, FLOOR)
    b.block(M["car_wood"], -6.0, 6.0, -HY - 1.55, -HY, 0.0, FLOOR - 0.1)
    b.loft(M["plank_light"], [[(6.0, -HY - 1.6, FLOOR), (6.0, -HY, FLOOR), (6.0, -HY, 0.0), (6.0, -HY - 1.6, 0.0)],
                              [(10.5, -HY - 1.6, 0.02), (10.5, -HY, 0.02), (10.5, -HY, 0.0), (10.5, -HY - 1.6, 0.0)]])
    # Office end: window and door with steps.
    window(b, M, "+X", HX, -1.2, FLOOR + 0.9)
    window(b, M, "-X", -HX, 0.0, FLOOR + 0.9)
    window(b, M, "-X", -HX, 0.0, (EAVE + RIDGE) / 2 - 0.2, w=0.6, h=0.7, muntins=False)
    b.block(trim, HX, HX + 0.05, 1.0, 2.0, FLOOR, FLOOR + 2.1)
    b.block(M["plank_light"], HX + 0.05, HX + 1.0, 0.9, 2.1, FLOOR - 0.1, FLOOR)
    steps(b, M["plank_light"], 0.9, 2.1, HX + 1.0, FLOOR, "+X")
    # Stove pipe.
    b.cylinder(M["iron"], "Z", (-HX + 1.5, -1.0, RIDGE - 0.2), 0.09, 1.4, 8)

    obj = b.finish(coll)
    empty("track_centre", (0.0, y1 + 0.1 + FACE_TO_TRACK, 0.0), coll, parent=obj, size=1.0, display="SINGLE_ARROW")
    empty("door", (0.0, HY + 0.1, FLOOR), coll, parent=obj, size=0.5)
    empty("team_door", (-3.5, -HY - 0.1, FLOOR), coll, parent=obj, size=0.5)
