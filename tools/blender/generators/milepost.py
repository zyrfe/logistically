"""Milepost: a squared timber post painted white with a pyramid cap and two angled
faces for the numbers (left blank; the game may draw them), set on a stone base.

The number faces look both ways along the track (+Y and -Y), so a driver from either
direction can read one. Origin at ground level on the post's axis. Stands about 2.5 m
from the track centreline. 1.6 m high.
"""

from logistically_blender import Part

KEY = "milepost"
CLASS = "Prop"


def build(coll, M):
    p = Part("milepost")
    white, black = M["paint_white"], M["iron"]
    p.block(M["stone"], -0.2, 0.2, -0.2, 0.2, -0.1, 0.15)
    p.block(white, -0.09, 0.09, -0.09, 0.09, 0.15, 1.1)
    # Head: wider, with its faces turned to the two directions along the line.
    p.block(white, -0.12, 0.12, -0.16, 0.16, 1.1, 1.45)
    p.loft(white, [[(-0.13, -0.17, 1.45), (0.13, -0.17, 1.45), (0.13, 0.17, 1.45), (-0.13, 0.17, 1.45)],
                   [(0.0, 0.0, 1.6)] * 4], cap_end=False)
    # Two black strokes on each number face, standing for the painted figures.
    for s in (1, -1):
        for x in (-0.045, 0.025):
            p.block(black, x, x + 0.02, *sorted((s * 0.16, s * 0.165)), 1.2, 1.36)
    p.finish(coll)
