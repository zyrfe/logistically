"""Spruce or fir, about 13 m: a dense dark cone built from four stacked tiers, branches
to the ground, a short trunk showing at the foot. One material. Placed in thousands, so
kept to a few dozen triangles.

Origin on the ground at the trunk. No front; turn copies at random.
"""

from logistically_blender import Part

KEY = "tree_conifer"
CLASS = "Prop"


def build(coll, M):
    p = Part("tree")
    f = M["foliage_conifer"]
    p.cylinder(f, "Z", (0.0, 0.0, 0.6), 0.22, 1.2, 5)
    # (radius, base, top) of each tier, overlapping like hanging boughs.
    for k, (r, z0, z1) in enumerate(((3.0, 0.7, 6.0), (2.4, 3.6, 8.8), (1.75, 6.4, 11.2), (1.05, 9.0, 13.2))):
        p.lathe(f, "Z", (0.0, 0.0, 0.0), [(0.0, z0 + 0.4), (r, z0), (0.0, z1)], 7, phase=0.45 * k)
    p.finish(coll)
