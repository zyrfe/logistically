"""Stone-stack blast furnace, about 1870: a battered square masonry stack with arched
work openings, a brick tunnel head on top, a charging bridge running back to the
stock house on a timber trestle, a casting house at the front, and an engine house
with its chimney and the hot-blast main.

The front (the casting house, where iron is tapped) faces +Y. Origin at ground level in
the middle of the whole footprint; `stack` marks the foot of the stack's centre. `charging` is the top of the stack where the bridge arrives;
`casting` the casting-house floor.
"""

from logistically_blender import Part, empty
from logistically_build import bent, gable_roof, recentre, walls, window

KEY = "blast_furnace"
CLASS = "Structure"

BASE = 5.0  # half width of the stack at the ground
TOP = 3.2  # and at the top
STACK = 12.0
HEAD = 15.0
BRIDGE_END = -17.0


def build(coll, M):
    b = Part("furnace")
    stone, brick, timber, iron = M["stone"], M["brick"], M["timber"], M["sheet_iron"]
    ring = lambda r, z: [(-r, -r, z), (r, -r, z), (r, r, z), (-r, r, z)]  # noqa: E731
    b.loft(stone, [ring(BASE, 0.0), ring(BASE - 0.2, 4.0), ring(TOP, STACK)])
    b.block(stone, -TOP - 0.3, TOP + 0.3, -TOP - 0.3, TOP + 0.3, STACK, STACK + 0.4)
    # Arched work openings in three faces, dark inside.
    for face in ("+Y", "+X", "-X"):
        prof = [(-1.3, 0.0), (1.3, 0.0), (1.3, 2.6), (0.0, 3.8), (-1.3, 2.6)]
        if face == "+Y":
            b.prism(M["firebrick"], "Y", [(u * 1.25, v * 1.15) for u, v in prof], BASE - 0.1, BASE + 0.05)
            b.prism(M["soot"], "Y", prof, BASE + 0.05, BASE + 0.08)
        else:
            s = 1 if face == "+X" else -1
            b.prism(M["firebrick"], "X", [(u * 1.25, v * 1.15) for u, v in prof], *sorted((s * (BASE - 0.1), s * (BASE + 0.05))))
            b.prism(M["soot"], "X", prof, *sorted((s * (BASE + 0.05), s * (BASE + 0.08))))
    # Tunnel head with charging doors, and an iron gas stack.
    b.lathe(brick, "Z", (0, 0, 0), [(0.0, STACK + 0.4), (2.2, STACK + 0.4), (2.0, HEAD), (0.0, HEAD)], 14)
    for y in (-2.05, 2.05):
        b.block(M["soot"], -0.7, 0.7, y - 0.06, y + 0.06, STACK + 0.6, STACK + 2.0)
    b.cylinder(iron, "Z", (0.0, 0.0, HEAD + 2.0), 0.9, 4.0, 12)
    # Charging deck round the top with a railing.
    b.block(M["plank_light"], -TOP - 0.3, TOP + 0.3, -TOP - 1.5, -TOP - 0.3, STACK + 0.25, STACK + 0.4)

    # Charging bridge on trestle bents back to the stock house.
    deck = STACK + 0.4
    b.block(timber, -1.2, 1.2, BRIDGE_END, -TOP - 1.5, deck - 0.4, deck)
    b.block(M["plank_light"], -1.1, 1.1, BRIDGE_END, -TOP - 1.5, deck, deck + 0.05)
    for s in (1, -1):
        b.beam(timber, (s * 1.1, BRIDGE_END, deck + 1.0), (s * 1.1, -TOP - 1.5, deck + 1.0), 0.08)
    for y in (-8.0, -12.5):
        bent(b, timber, 1.0, y, 0.0, deck - 0.4, batter=1.2)
    x0, x1, y0, y1 = -4.0, 4.0, BRIDGE_END - 6.0, BRIDGE_END
    walls(b, M["weathered"], x0, x1, y0, y1, 0.0, deck + 0.4, deck + 2.6, "Y")
    gable_roof(b, M["roof_tin"], "Y", y0 - 0.3, y1 + 0.3, x0, x1, deck + 0.4, deck + 2.6, overhang=0.3, t=0.1)
    b.block(M["doorway"], -1.0, 1.0, y1, y1 + 0.04, deck, deck + 2.2)
    b.block(M["doorway"], -1.8, 1.8, y1, y1 + 0.04, 0.0, 3.5)

    # Casting house in front of the hearth.
    cy0, cy1 = BASE - 0.3, BASE + 8.0
    for x in (-5.0, 5.0):
        for k in range(4):
            y = cy0 + 0.3 + k * (cy1 - cy0 - 0.4) / 3
            b.block(timber, x - 0.15, x + 0.15, y - 0.15, y + 0.15, 0.0, 4.5)
        b.block(M["weathered"], *sorted((x, x * 1.02)), cy0, cy1, 2.5, 4.5)
    gable_roof(b, M["roof_tin"], "Y", cy0, cy1 + 0.4, -5.0, 5.0, 4.5, 7.0, overhang=0.5, t=0.1)
    b.prism(M["weathered"], "Y", [(-5.0, 4.5), (0.0, 6.9), (5.0, 4.5)], cy1 - 0.1, cy1)
    b.block(M["earth"], -4.8, 4.8, cy0, cy1, 0.0, 0.08)

    # Engine house with its chimney, and the hot-blast main to the stack.
    ex0, ex1, ey0, ey1 = -16.0, -8.0, -4.0, 4.0
    walls(b, stone, ex0, ex1, ey0, ey1, 0.0, 6.0, 8.4, "Y")
    gable_roof(b, M["shingle"], "Y", ey0 - 0.3, ey1 + 0.3, ex0, ex1, 6.0, 8.4, overhang=0.35)
    for y in (-2.0, 2.0):
        window(b, M, "+X", ex1, y, 2.0, w=1.0, h=2.6)
    window(b, M, "+Y", ey1, -12.0, 2.0, w=1.2, h=2.8)
    b.block(brick, -14.5, -12.5, -6.5, -4.5, 0.0, 1.5)
    b.loft(brick, [[(-14.3, -6.3, 1.5), (-12.7, -6.3, 1.5), (-12.7, -4.7, 1.5), (-14.3, -4.7, 1.5)],
                   [(-14.0, -6.0, 20.0), (-13.0, -6.0, 20.0), (-13.0, -5.0, 20.0), (-14.0, -5.0, 20.0)]])
    b.cylinder(iron, "X", (-6.5, 0.0, 3.5), 0.45, 3.2, 10)
    b.cylinder(iron, "Z", (-BASE + 0.1, 0.0, 2.3), 0.45, 2.4, 10)
    b.lathe(iron, "Z", (-BASE + 0.1, 0.0, 0.0), [(0.0, 3.0), (0.55, 3.0), (0.55, 4.0), (0.0, 4.0)], 10)
    obj = b.finish(coll)
    dx, dy = recentre(obj)
    empty("stack", (-dx, -dy, 0.0), coll, parent=obj, size=0.8)
    empty("charging", (-dx, -TOP - 0.9 - dy, STACK + 0.4), coll, parent=obj, size=0.8)
    empty("casting", (-dx, (cy0 + cy1) / 2 - dy, 0.0), coll, parent=obj, size=0.8)
