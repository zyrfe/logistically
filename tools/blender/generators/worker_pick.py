"""Labourer of about 1870 with a pick swung up overhead.

Origin on the ground between the feet; faces +Y.
"""

import logistically_site as site

KEY = "worker_pick"
CLASS = "Prop"


def build(coll, M):
    site.worker(site.PICKING, lambda s: site.pick(s, (-0.08, 0.22, 1.7), (0.12, -0.2, 2.36), along=(0, 1, 0.4)), coll, M,
                trousers="felt", hat="weathered_dark")
