"""A few stones lying together, the largest about 0.6 m.

Origin on the ground under the middle; the base goes a little below it to bed into slopes. No front; turn copies at random.
"""

from logistically_flora import seeded
from logistically_rocks import chunk, stone, weather
from logistically_sculpt import Sculpt

KEY = "rock_small"
CLASS = "Prop"


def build(coll, M):
    rng = seeded(KEY)
    s = Sculpt()
    chunk(s, rng, (0, 0, 0.1), (0.33, 0.26, 0.24), 7, turn=20, tilt=15)
    stone(s, rng, (0.42, 0.18, 0), 0.19, "rock", 4)
    stone(s, rng, (-0.3, 0.34, 0), 0.14, "rock_brown")
    stone(s, rng, (0.12, -0.42, 0), 0.11, "rock")
    weather(s, rng)
    s.cull_below(-0.02)
    s.finish("rock", coll, M, sharp_angle=12.0)
