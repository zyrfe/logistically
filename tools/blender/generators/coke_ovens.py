"""Bank of beehive coke ovens, about 1870: a row of brick domes built into a stone
bench with a retaining wall, an arched door to each oven on the front, a larry track
along the top for charging the ovens with coal, and a sloping brick wharf in front
where the coke is drawn and loaded.

The front (the oven doors and the wharf) faces +Y. Origin at ground level in the
middle of the footprint (bank and wharf). `track_centre` marks where a loading track runs along the foot
of the wharf; `larry_track` the middle of the charging track on top.
"""

from logistically_blender import Part, empty
from logistically_build import recentre

KEY = "coke_ovens"
CLASS = "Structure"

OVENS = 8
PITCH = 4.0
HY = 2.6  # half depth of the bench
BENCH = 2.3
DOME_R = 1.75
DOME_TOP = 3.9
WHARF = 3.5
FACE_TO_TRACK = 1.8


def build(coll, M):
    b = Part("ovens")
    stone, brick, fire = M["stone"], M["brick"], M["firebrick"]
    hx = OVENS * PITCH / 2
    # Bench: a stone retaining wall at the front, earth fill behind and on top.
    b.block(stone, -hx - 0.3, hx + 0.3, HY - 0.6, HY, 0.0, BENCH)
    b.block(M["earth"], -hx - 0.3, hx + 0.3, -HY, HY - 0.6, 0.0, BENCH)
    b.prism(M["earth"], "X", [(-HY, BENCH), (-HY - 1.6, 0.0), (-HY, 0.0)], -hx - 0.3, hx + 0.3)
    b.block(stone, -hx - 0.3, hx + 0.3, HY - 0.7, HY + 0.05, BENCH, BENCH + 0.15)
    for k in range(OVENS):
        x = -hx + PITCH * (k + 0.5)
        # Dome, its charging hole, and the door with an arched brick surround.
        b.lathe(brick, "Z", (x, 0.0, 0.0),
                [(0.0, BENCH - 0.05), (DOME_R, BENCH - 0.05), (DOME_R * 0.93, BENCH + 0.55),
                 (DOME_R * 0.72, BENCH + 1.05), (DOME_R * 0.38, DOME_TOP - 0.1), (0.3, DOME_TOP)], 12)
        b.cylinder(M["soot"], "Z", (x, 0.0, DOME_TOP), 0.3, 0.04, 8)
        arch = [(x - 0.9, 0.0), (x + 0.9, 0.0), (x + 0.9, 0.95), (x + 0.45, 1.35), (x - 0.45, 1.35), (x - 0.9, 0.95)]
        door = [(x - 0.55, 0.15), (x + 0.55, 0.15), (x + 0.55, 0.85), (x + 0.3, 1.1), (x - 0.3, 1.1), (x - 0.55, 0.85)]
        lift = 0.75  # the oven floors are level with the top of the wharf
        b.prism(fire, "Y", [(u, v + lift) for u, v in arch], HY - 0.05, HY + 0.08)
        b.prism(M["soot"], "Y", [(u, v + lift) for u, v in door], HY + 0.08, HY + 0.1)
        # Pilaster between ovens.
        if k:
            xp = -hx + PITCH * k
            b.block(stone, xp - 0.25, xp + 0.25, HY, HY + 0.15, 0.0, BENCH)
    # Larry track on top, behind the domes' crowns.
    ty = -HY + 0.75
    b.block(M["timber"], -hx - 0.3, hx + 0.3, ty - 0.6, ty + 0.6, BENCH, BENCH + 0.12)
    for dy in (-0.45, 0.45):
        b.block(M["iron"], -hx - 0.3, hx + 0.3, ty + dy - 0.04, ty + dy + 0.04, BENCH + 0.12, BENCH + 0.22)
    # Coke wharf sloping down to the track, with a small heap of drawn coke.
    b.prism(brick, "X", [(HY, 0.0), (HY, 0.8), (HY + WHARF, 0.15), (HY + WHARF, 0.0)], -hx - 0.3, hx + 0.3)
    b.lathe(M["coal"], "Z", (-hx + PITCH * 2.5, HY + 1.8, 0.0), [(0.0, 0.4), (1.5, 0.4), (0.0, 1.2)], 8)
    obj = b.finish(coll)
    dx, dy = recentre(obj)
    empty("track_centre", (-dx, HY + WHARF + FACE_TO_TRACK - dy, 0.0), coll, parent=obj, size=1.0, display="SINGLE_ARROW")
    empty("larry_track", (-dx, ty - dy, BENCH + 0.22), coll, parent=obj, size=0.8)
