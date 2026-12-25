"""Labourer of about 1870 in shirtsleeves and a felt hat, 1.75 m, standing with a shovel at rest.

Origin on the ground between the feet; faces +Y.
"""

import logistically_site as site

KEY = "worker_standing"
CLASS = "Prop"


def build(coll, M):
    site.worker(site.STANDING, lambda s: site.shovel(s, (0.34, 0.17, 1.35), (0.36, 0.2, 0.0), face=(0, 1, 0)), coll, M)
