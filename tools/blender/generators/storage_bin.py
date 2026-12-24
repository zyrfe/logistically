"""Timber storage bin for dry bulk (coal, ore, grain, sand), about 1870: a square
plank bin with iron-tied corner posts and a pyramid roof, standing on four braced
legs, with a hopper bottom and a gate underneath for filling a wagon or a chute.

The front (the gate's lever and the ladder's side away from it) faces +Y. Origin at
ground level under the middle of the bin. `outlet` is the gate's mouth under the
hopper; `inlet` the filling hatch on the roof.
"""

from logistically_blender import Part, empty
from logistically_build import hip_roof, ladder

KEY = "storage_bin"
CLASS = "Structure"

H = 2.6  # half width of the bin
FLOOR = 3.4
TOP = 8.4
APEX = 9.9
OUTLET_Z = 2.5


def build(coll, M):
    b = Part("bin")
    timber, wood, iron = M["timber"], M["weathered"], M["iron"]
    legs = H - 0.15
    for sx in (1, -1):
        for sy in (1, -1):
            x, y = sx * legs, sy * legs
            b.block(M["stone"], x - 0.3, x + 0.3, y - 0.3, y + 0.3, 0.0, 0.3)
            b.block(timber, x - 0.15, x + 0.15, y - 0.15, y + 0.15, 0.3, TOP + 0.1)
    for s in (1, -1):
        b.beam(timber, (-legs, s * legs, 0.4), (legs, s * legs, FLOOR - 0.3), 0.08, 0.2)
        b.beam(timber, (s * legs, -legs, 0.4), (s * legs, legs, FLOOR - 0.3), 0.08, 0.2)
        b.block(timber, -H, H, s * legs - 0.12, s * legs + 0.12, FLOOR - 0.3, FLOOR)
    # The bin, with plank seams and iron tie bands.
    b.block(wood, -H + 0.05, H - 0.05, -H + 0.05, H - 0.05, FLOOR, TOP)
    for z in (FLOOR + 0.9, FLOOR + 2.4, FLOOR + 3.9):
        b.block(iron, -H, H, -H, H, z - 0.05, z + 0.05)
    hip_roof(b, M["shingle"], -H, H, -H, H, TOP, APEX, overhang=0.35)
    b.block(wood, -0.4, 0.4, -0.4, 0.4, APEX - 0.6, APEX + 0.15)
    b.block(M["shingle"], -0.5, 0.5, -0.5, 0.5, APEX + 0.15, APEX + 0.22)
    # Hopper bottom and the gate.
    top = [(-H + 0.05, -H + 0.05, FLOOR), (H - 0.05, -H + 0.05, FLOOR), (H - 0.05, H - 0.05, FLOOR),
           (-H + 0.05, H - 0.05, FLOOR)]
    bot = [(-0.35, -0.35, OUTLET_Z + 0.25), (0.35, -0.35, OUTLET_Z + 0.25), (0.35, 0.35, OUTLET_Z + 0.25),
           (-0.35, 0.35, OUTLET_Z + 0.25)]
    b.loft(wood, [bot, top])
    b.block(iron, -0.42, 0.42, -0.42, 0.42, OUTLET_Z, OUTLET_Z + 0.25)
    b.block(iron, -0.45, 0.45, 0.42, 0.5, OUTLET_Z - 0.05, OUTLET_Z + 0.3)
    b.beam(iron, (0.3, 0.5, OUTLET_Z + 0.15), (0.3, 1.6, OUTLET_Z + 0.7), 0.05)
    ladder(b, timber, -1.2, -H - 0.45, -H - 0.1, 0.0, TOP + 0.5)
    obj = b.finish(coll)
    empty("outlet", (0.0, 0.0, OUTLET_Z), coll, parent=obj, size=0.4, display="SINGLE_ARROW")
    empty("inlet", (0.0, 0.0, APEX + 0.22), coll, parent=obj, size=0.4)
