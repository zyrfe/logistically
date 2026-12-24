"""Small country grain elevator, about 1870: a tall timber crib bin house with a
gabled headhouse on top for the elevator leg, a drive-through shed where wagons
tip their grain, a small office, and a loading spout over the track.

The track side faces +Y. Origin at ground level in the middle of the bin house.
`track_centre` marks the track's centreline. The `spout` object turns about its local
X axis at its hinge, its origin: as modelled it is raised 40 degrees and clear of
trains; turning it by -75 degrees lowers it to 35 degrees below level, its mouth then
about 2.6 m above the origin and 1.3 m short of the track centreline, in the door of a
boxcar standing there. `chute_mouth` (a child of `spout`) is the spout's end. `door` is the
driveway's entrance at ground level.
"""

import math

from logistically_blender import Part, empty, rot
from logistically_build import battens, corner_boards, door, gable_roof, shed_roof, walls, window

KEY = "grain_elevator"
CLASS = "Building"

HX, HY = 4.5, 4.5
EAVE = 14.0
HEAD = (2.0, 3.2, 18.0, 20.0)  # half width, half length, eave, ridge
HINGE = (1.5, HY + 0.15, 5.0)
SPOUT_LEN = 4.2
RAISED = 40.0
WORKING = -35.0


def build(coll, M):
    b = Part("building")
    wall, trim = M["freight_red"], M["window_frame"]
    b.block(M["stone"], -HX - 0.1, HX + 0.1, -HY - 0.1, HY + 0.1, 0.0, 0.6)
    walls(b, wall, -HX, HX, -HY, HY, 0.6, EAVE)
    corner_boards(b, trim, -HX, HX, -HY, HY, 0.6, EAVE, w=0.2)
    for face, y in (("+Y", HY), ("-Y", -HY)):
        battens(b, M["trim_brown"], face, y, -HX, HX, 0.6, EAVE, spacing=0.75)
    for face, x in (("+X", HX), ("-X", -HX)):
        battens(b, M["trim_brown"], face, x, -HY, HY, 0.6, EAVE, spacing=0.75)
    b.block(trim, -HX - 0.05, HX + 0.05, -HY - 0.05, HY + 0.05, EAVE - 0.25, EAVE)
    # Low hipped roof over the bins, and the headhouse.
    b.loft(M["shingle"], [[(-HX - 0.4, -HY - 0.4, EAVE), (HX + 0.4, -HY - 0.4, EAVE), (HX + 0.4, HY + 0.4, EAVE),
                           (-HX - 0.4, HY + 0.4, EAVE)],
                          [(-HEAD[0], -HEAD[1], EAVE + 1.6), (HEAD[0], -HEAD[1], EAVE + 1.6), (HEAD[0], HEAD[1], EAVE + 1.6),
                           (-HEAD[0], HEAD[1], EAVE + 1.6)]])
    hw, hl, he, hr = HEAD
    walls(b, wall, -hw, hw, -hl, hl, EAVE + 1.6, he, hr, "Y")
    gable_roof(b, M["shingle"], "Y", -hl - 0.3, hl + 0.3, -hw, hw, he, hr, overhang=0.3)
    for face, y in (("+Y", hl), ("-Y", -hl)):
        window(b, M, face, y, 0.0, he - 1.5, w=0.7, h=1.0)
    for face, x in (("+X", hw), ("-X", -hw)):
        window(b, M, face, x, 0.0, he - 1.4, w=0.7, h=0.9, muntins=False)
    for face, y in (("+Y", HY), ("-Y", -HY)):
        for x in (-2.0, 2.0):
            window(b, M, face, y, x, EAVE - 2.5, w=0.6, h=0.8, muntins=False)

    # Driveway shed through which wagons pass, on the -X side.
    dx0 = -HX - 4.0
    walls(b, wall, dx0, -HX, -HY + 0.5, HY - 0.5, 0.0, 4.8)
    shed_roof(b, M["shingle"], dx0 - 0.3, -HX, -HY + 0.2, HY - 0.2, 5.9, 4.8, low_side="-X")
    for face, y in (("+Y", HY - 0.5), ("-Y", -HY + 0.5)):
        b.block(M["doorway"], dx0 + 0.6, -HX - 0.6, *sorted((y, y + (0.04 if face == "+Y" else -0.04))), 0.0, 3.8)
    # Office on the +X side with a stove pipe.
    walls(b, M["paint_cream"], HX, HX + 3.0, -2.0, 1.5, 0.0, 3.2)
    shed_roof(b, M["shingle"], HX, HX + 3.3, -2.3, 1.8, 3.9, 3.1, low_side="+X")
    door(b, M, "+Y", 1.5, HX + 1.2, 0.0, mat="trim_brown")
    window(b, M, "+X", HX + 3.0, -0.3, 1.0, w=0.8, h=1.1)
    b.cylinder(M["iron"], "Z", (HX + 1.0, -1.0, 4.0), 0.08, 1.4, 8)
    # Spout bracket on the track side.
    b.block(M["iron"], HINGE[0] - 0.25, HINGE[0] + 0.25, HY, HY + 0.2, HINGE[2] - 0.2, HINGE[2] + 0.3)
    obj = b.finish(coll)

    s = Part("spout")
    up = rot("X", RAISED)
    s.cylinder(M["sheet_iron"], "Y", (0.0, SPOUT_LEN / 2, 0.0), 0.16, SPOUT_LEN, 8, xf=up)
    s.cylinder(M["sheet_iron"], "Y", (0.0, SPOUT_LEN - 0.1, 0.0), 0.2, 0.2, 8, xf=up)
    spout = s.finish(coll, location=HINGE, parent=obj)
    a = math.radians(RAISED)
    empty("chute_mouth", (HINGE[0], HINGE[1] + SPOUT_LEN * math.cos(a), HINGE[2] + SPOUT_LEN * math.sin(a)),
          coll, parent=spout, size=0.3, display="SINGLE_ARROW")
    reach = SPOUT_LEN * math.cos(math.radians(WORKING))
    empty("track_centre", (0.0, HINGE[1] + reach + 1.3, 0.0), coll, parent=obj, size=1.0, display="SINGLE_ARROW")
    empty("door", (dx0 + 2.0, HY - 0.5, 0.0), coll, parent=obj, size=0.5)
