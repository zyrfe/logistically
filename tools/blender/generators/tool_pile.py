"""Gang's tools on a small rack about 2 m long (along X): shovels, picks and a sledge leaning on
a rail, with a crowbar and a keg of spikes at its foot.

Origin on the ground in the middle; the tools lean from the +Y side.
"""

import logistically_site as site
from logistically_rocks import hammer, keg
from logistically_sculpt import Sculpt

KEY = "tool_pile"
CLASS = "Prop"


def build(coll, M):
    s = Sculpt()
    for x in (-0.95, 0.95):
        s.tube("timber", [(x, -0.3, 0.0), (x, 0.0, 1.05)], [0.045, 0.04], 4, end="timber")
        s.tube("timber", [(x, 0.3, 0.0), (x, 0.0, 1.05)], [0.045, 0.04], 4, end="timber")
    s.tube("timber", [(-1.1, 0.0, 1.0), (1.1, 0.0, 1.0)], [0.045, 0.045], 4, "timber", "timber")
    site.shovel(s, (-0.72, 0.52, 0.02), (-0.75, -0.12, 1.42), face=(0, 1, 0.4))
    site.shovel(s, (-0.42, 0.5, 0.02), (-0.36, -0.1, 1.38), face=(0, 1, 0.4))
    site.pick(s, (-0.12, 0.5, 0.02), (-0.08, 0.08, 1.05), along=(1, 0, 0.1))
    site.pick(s, (0.3, 0.55, 0.02), (0.36, 0.08, 1.03), along=(1, 0, -0.15))
    hammer(s, (0.7, 0.5, 0.02), (0.68, 0.07, 1.05), handle="plank_light")
    s.tube("steel", [(-0.9, 0.75, 0.04), (0.7, 0.9, 0.04)], [0.03, 0.03], 4, "steel", "steel")
    keg(s, (1.25, 0.45), 0.18, 0.42, band="steel")
    s.finish("tools", coll, M)
