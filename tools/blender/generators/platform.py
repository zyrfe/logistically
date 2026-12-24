"""Low plank passenger platform, 20 m along the track, the same height as the depot's.

Tileable: the platform runs along Blender Y (its manifest length, exactly 20 m) with
flat ends and a constant cross-section, so copies placed end to end every 20 m read as
one platform. The track runs along the +X edge; turn the platform 180 degrees to put
it on the other side of the track. Origin at ground level in the middle. The
`track_centre` empty marks the nearest track's centreline (1.7 m from the edge, as at
the depot).
"""

from logistically_blender import Part, empty

KEY = "platform"
CLASS = "Structure"

LENGTH = 20.0
HALF_DEPTH = 2.0
TOP = 0.4
EDGE_TO_TRACK = 1.7


def build(coll, M):
    b = Part("platform")
    h = LENGTH / 2
    d = HALF_DEPTH
    # Cribbing under the deck: a gravel fill faced with boards on both long sides.
    b.block(M["gravel"], -d + 0.05, d - 0.05, -h, h, 0.0, TOP - 0.08)
    for x0, x1 in ((d - 0.06, d), (-d, -d + 0.06)):
        b.block(M["timber"], x0, x1, -h, h, 0.0, TOP - 0.08)
    # Deck planks laid along the platform, with dark gaps between them.
    n = 10
    pitch = 2 * d / n
    b.block(M["soot"], -d, d, -h, h, TOP - 0.08, TOP - 0.05)
    for k in range(n):
        x = -d + pitch * (k + 0.5)
        b.block(M["plank_light"], x - pitch / 2 + 0.015, x + pitch / 2 - 0.015, -h, h, TOP - 0.05, TOP)
    # A heavy coping timber along the track edge, painted white so it shows at dusk.
    b.block(M["signal_white"], d - 0.22, d + 0.02, -h, h, TOP - 0.25, TOP + 0.02)
    # Posts every 2.5 m, half a pitch in from each end so the rhythm continues across joints.
    y = -h + 1.25
    while y < h:
        for x in (d + 0.01, -d - 0.01):
            b.block(M["timber"], x - 0.06, x + 0.06, y - 0.08, y + 0.08, 0.0, TOP - 0.1)
        y += 2.5
    obj = b.finish(coll)
    empty("track_centre", (d + EDGE_TO_TRACK, 0.0, 0.0), coll, parent=obj, size=1.0, display="SINGLE_ARROW")
