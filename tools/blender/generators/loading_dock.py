"""Raised timber freight dock, 20 m along the track, its deck about level with a car
floor, for loading boxcars and stock from the side.

Tileable: the dock runs along Blender Y (its manifest length, exactly 20 m) with flat
ends and a constant cross-section, so copies placed end to end every 20 m read as one
dock. The track runs along the +X face; turn it 180 degrees for the other side. Origin
at ground level in the middle. The deck is 1.5 m above the origin. The `track_centre`
empty marks the nearest track's centreline, 1.65 m out from the face.
"""

from logistically_blender import Part, empty

KEY = "loading_dock"
CLASS = "Structure"

LENGTH = 20.0
HALF_DEPTH = 2.5
DECK = 1.5
FACE_TO_TRACK = 1.65


def build(coll, M):
    b = Part("dock")
    h = LENGTH / 2
    d = HALF_DEPTH
    timber, plank = M["timber"], M["plank_light"]
    # Crib filled with earth, faced with horizontal planks on both long sides.
    b.block(M["earth"], -d + 0.1, d - 0.1, -h, h, 0.0, DECK - 0.12)
    for s in (1, -1):
        x0, x1 = sorted((s * (d - 0.1), s * d))
        b.block(M["car_wood"], x0, x1, -h, h, 0.0, DECK - 0.12)
        # Plank seams on the face.
        for z in (0.3, 0.6, 0.9, 1.2):
            b.block(M["timber"], *sorted((s * d, s * (d + 0.01))), -h, h, z - 0.02, z)
    # Deck: dark bed and longitudinal planks with gaps.
    b.block(M["soot"], -d, d, -h, h, DECK - 0.12, DECK - 0.06)
    n = 14
    pitch = 2 * d / n
    for k in range(n):
        x = -d + pitch * (k + 0.5)
        b.block(plank, x - pitch / 2 + 0.015, x + pitch / 2 - 0.015, -h, h, DECK - 0.06, DECK)
    # Rubbing timber along the track face, and the face posts every 2.5 m.
    b.block(timber, d, d + 0.15, -h, h, DECK - 0.3, DECK)
    y = -h + 1.25
    while y < h:
        for s in (1, -1):
            x0, x1 = sorted((s * d, s * (d + 0.1)))
            b.block(timber, x0, x1, y - 0.1, y + 0.1, 0.0, DECK - 0.3 if s > 0 else DECK - 0.02)
        # A bollard-like timber kerb post on the back edge.
        b.block(timber, -d + 0.05, -d + 0.25, y - 0.1, y + 0.1, DECK, DECK + 0.2)
        y += 2.5
    obj = b.finish(coll)
    empty("track_centre", (d + FACE_TO_TRACK, 0.0, 0.0), coll, parent=obj, size=1.0, display="SINGLE_ARROW")
