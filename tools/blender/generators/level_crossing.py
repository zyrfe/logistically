"""Planked level crossing where a road crosses one track: planks laid flush with top of
rail between and outside the rails, with flangeways left open, earth approaches ramping
down to the ground on both sides, and a crossbuck sign (plain, no lettering) on a post
at each side of the road.

Origin on the track centreline at top of rail; the track runs along Y, the road along
X. The rails are not modelled (the game draws them), only their flangeway gaps. The
road is 5 m wide (y from -2.5 to 2.5); its approaches reach the ground, 0.42 m below
top of rail, at x = +-6.0, where `road_left` (-X) and `road_right` (+X) mark the road's
centreline on the ground.
"""

from logistically_blender import Part, empty

KEY = "level_crossing"
CLASS = "Structure"

ROAD = 2.5  # half width
GROUND = -0.42
INNER = 0.68  # inside planks reach this far from the centreline
OUTER = 0.84  # outside planks start here
OUTER_END = 2.0
RAMP_END = 6.0


def build(coll, M):
    p = Part("crossing")
    plank, earth, timber = M["plank_light"], M["earth"], M["timber"]
    # Planks, laid across the road's width along the track, in three panels.
    n = 10
    for k in range(n):
        y0 = -ROAD + 2 * ROAD * k / n + 0.01
        y1 = -ROAD + 2 * ROAD * (k + 1) / n - 0.01
        p.block(plank, -INNER, INNER, y0, y1, -0.08, 0.0)
        for s in (1, -1):
            p.block(plank, *sorted((s * OUTER, s * OUTER_END)), y0, y1, -0.08, 0.0)
    # Sleepers under the planks, only showing at the plank ends.
    p.block(timber, -OUTER_END - 0.1, OUTER_END + 0.1, -ROAD - 0.15, ROAD + 0.15, -0.2, -0.08)
    # Earth approaches: flat to the plank ends, then sloping to the ground.
    for s in (1, -1):
        ring = lambda x, z: [(x, -ROAD - 0.3, GROUND), (x, ROAD + 0.3, GROUND), (x, ROAD, z), (x, -ROAD, z)]
        p.loft(earth, [ring(s * OUTER_END, -0.02), ring(s * (OUTER_END + 1.0), -0.06), ring(s * RAMP_END, GROUND)])
    # Crossbucks on the right-hand verge of each approach.
    for s in (1, -1):
        x, y = s * 4.2, s * (ROAD + 0.8)
        p.block(M["paint_white"], x - 0.08, x + 0.08, y - 0.08, y + 0.08, GROUND - 0.1, GROUND + 3.3)
        zc = GROUND + 2.9
        for a in (1, -1):
            p.beam(M["paint_white"], (x + 0.1 * s, y - 0.75, zc - 0.45 * a), (x + 0.1 * s, y + 0.75, zc + 0.45 * a),
                   0.04, 0.22)
    obj = p.finish(coll)
    empty("road_left", (-RAMP_END, 0.0, GROUND), coll, parent=obj, size=0.5)
    empty("road_right", (RAMP_END, 0.0, GROUND), coll, parent=obj, size=0.5)
