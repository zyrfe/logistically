"""Timber buffer stop at the end of a track, about 1870: a heavy beam at coupler
height on posts, raking struts back to sills on the ties, and a mound of earth behind.

Sits on the track, like a vehicle: origin on the track centreline at top of rail,
directly under the face of the buffer beam, which faces +Y towards approaching trains.
Everything behind the face is at -Y. Put the origin where a train's coupler face
should stop. The `buffer_face` empty is on the beam face at coupler height. Posts and
the mound reach 0.6 m below top of rail to bury themselves in the ground.
"""

from logistically_blender import COUPLER_HEIGHT, Part, empty

KEY = "buffer_stop"
CLASS = "Structure"

BELOW = -0.6  # how far the posts and mound go below top of rail


def build(coll, M):
    b = Part("buffer")
    timber, iron = M["timber"], M["iron"]
    z = COUPLER_HEIGHT
    # Buffer beam, red face, with a wooden block where the drawheads strike.
    b.block(M["signal_red"], -1.4, 1.4, -0.35, 0.0, z - 0.2, z + 0.2)
    b.block(timber, -0.35, 0.35, 0.0, 0.12, z - 0.16, z + 0.16)
    # Posts under the beam, sills along the outside of the rails, raking struts.
    for x in (-1.15, 1.15):
        b.block(timber, x - 0.13, x + 0.13, -0.32, -0.06, BELOW, z - 0.2)
        b.block(timber, x - 0.13, x + 0.13, -3.2, -0.06, -0.15, 0.05)
        b.beam(timber, (x, -0.4, z), (x, -2.9, -0.05), 0.24)
        b.beam(iron, (x, -0.1, z - 0.1), (x, -1.4, 0.02), 0.04)
        b.block(timber, x - 0.13, x + 0.13, -3.2, -2.95, BELOW, 0.05)
    b.block(timber, -1.3, 1.3, -1.6, -1.35, -0.15, 0.3)
    # Earth and old ties heaped behind.
    b.prism(M["earth"], "X", [(-1.2, BELOW), (-1.2, 0.35), (-2.6, 1.15), (-4.0, 1.0), (-5.6, BELOW)], -1.8, 1.8)
    for k, zz in enumerate((0.2, 0.45, 0.7)):
        y = -2.3 - 0.4 * k
        b.block(timber, -1.25, 1.25, y - 0.12, y + 0.12, zz - 0.2, zz)
    obj = b.finish(coll)
    empty("buffer_face", (0.0, 0.0, COUPLER_HEIGHT), coll, parent=obj, size=0.3, display="SINGLE_ARROW")
