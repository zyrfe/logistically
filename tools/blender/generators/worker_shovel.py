"""Labourer of about 1870 bent to a shovel, its blade on the ground ahead.

Origin on the ground between the feet; faces +Y.
"""

import logistically_site as site

KEY = "worker_shovel"
CLASS = "Prop"


def build(coll, M):
    site.worker(site.SHOVELLING, lambda s: site.shovel(s, (0.22, -0.08, 1.15), (-0.32, 1.12, 0.06)), coll, M, shirt="cloth_red")
