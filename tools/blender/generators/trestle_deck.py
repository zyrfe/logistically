"""Timber trestle deck, 10 m: bridge ties on two pairs of heavy stringers carrying one
standard-gauge track, with guard timbers outside the rails. The rails themselves are
not modelled; the game draws them.

Tileable: the deck runs along Blender Y (its manifest length, exactly 10 m) with flat
ends and a constant cross-section, ties repeating every 0.5 m, so copies placed end to
end every 10 m make one deck. Origin on the track centreline at top of rail, in the
middle of the length. Tie tops are 0.15 m below top of rail (the rail's height); the
underside of the stringers is 0.85 m below top of rail, where the caps of
`trestle_bent` go. The stringers are meant to rest on a bent every 5 m: at each tile
joint (y = +-5) and at the middle (y = 0).
"""

from logistically_blender import Part

KEY = "trestle_deck"
CLASS = "Structure"

LENGTH = 10.0
TIE_TOP = -0.15
TIE_BOTTOM = -0.35
STRINGER_BOTTOM = -0.85
TIE_PITCH = 0.5


def build(coll, M):
    p = Part("deck")
    h = LENGTH / 2
    timber, tie = M["timber"], M["car_wood"]
    # Two pairs of stringers, one pair under each rail, and packing blocks between.
    for s in (1, -1):
        for x0, x1 in ((0.42, 0.68), (0.82, 1.08)):
            p.block(timber, *sorted((s * x0, s * x1)), -h, h, STRINGER_BOTTOM, TIE_BOTTOM)
    y = -h + TIE_PITCH / 2
    while y < h:
        p.block(tie, -1.6, 1.6, y - 0.11, y + 0.11, TIE_BOTTOM, TIE_TOP)
        y += TIE_PITCH
    # Guard timbers bolted down outside the rails, near the tie ends.
    for s in (1, -1):
        p.block(timber, *sorted((s * 1.15, s * 1.35)), -h, h, TIE_TOP, TIE_TOP + 0.15)
        p.block(M["iron"], *sorted((s * 1.15, s * 1.35)), -h, h, TIE_TOP + 0.15, TIE_TOP + 0.16)
    p.finish(coll)
