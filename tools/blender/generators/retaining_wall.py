"""Dry-stone retaining wall, 10 m, holding back the side of a cutting: a battered
face of coursed stone with a projecting footing course and a coping of large slabs.

Tileable: the wall runs along Blender Y (its manifest length, exactly 10 m) with flat
ends and a constant cross-section; coping joints repeat every 1.25 m, so copies placed
end to end every 10 m make one wall. The face looks towards +X, the track's side; the
held-back ground is at -X and should meet the coping. Origin at ground level in the
middle of the footprint. The wall is 3.0 m high and can be scaled along Z (0.5 to 2)
for deeper or shallower cuttings. `track_centre` marks the nearest track's centreline,
3.0 m out from the foot of the face.
"""

from logistically_blender import Part, empty

KEY = "retaining_wall"
CLASS = "Structure"

LENGTH = 10.0
HEIGHT = 3.0
FOOT_X = 0.9  # face foot, relative to the middle of the footprint
TOP_X = FOOT_X - HEIGHT / 6  # batter of 1 in 6
BACK_X = -0.9
TRACK = 3.0
COPING = 1.25


def build(coll, M):
    p = Part("wall")
    h = LENGTH / 2
    stone, dressed = M["stone"], M["rock"]
    # The body: battered face, vertical back, as one prism along Y.
    p.prism(stone, "Y", [(BACK_X, 0.0), (FOOT_X, 0.0), (TOP_X, HEIGHT - 0.2), (BACK_X, HEIGHT - 0.2)], -h, h)
    # Footing course standing out at the foot of the face.
    p.block(dressed, FOOT_X - 0.1, FOOT_X + 0.12, -h, h, -0.15, 0.3)
    # String course of through-stones at mid height, giving the face some texture.
    zc = HEIGHT * 0.5
    xc = FOOT_X - zc / 6
    p.block(dressed, xc - 0.1, xc + 0.06, -h, h, zc - 0.12, zc + 0.04)
    # Coping slabs, each 1.25 m long with a small gap so the joints read.
    y = -h
    while y < h - 1e-6:
        p.block(dressed, TOP_X - 0.55, TOP_X + 0.15, y + 0.02, y + COPING - 0.02, HEIGHT - 0.2, HEIGHT)
        y += COPING
    # A continuous bed under the coping so the gaps are only shallow joints.
    p.block(stone, TOP_X - 0.5, TOP_X + 0.1, -h, h, HEIGHT - 0.2, HEIGHT - 0.06)
    obj = p.finish(coll)
    empty("track_centre", (FOOT_X + TRACK, 0.0, 0.0), coll, parent=obj, size=0.5)
