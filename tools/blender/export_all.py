"""Re-export every .blend in assets/blender/ that is newer than its .glb.

    blender -b -P tools/blender/export_all.py -- [--force] [--check]

--force   re-export everything.
--check   export nothing; fail if any .glb is missing or older than its .blend, or if
          the manifest does not match what the .blend files measure.

Also drops manifest entries whose .blend no longer exists.
"""

import glob
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import logistically_blender as tb  # noqa: E402
import logistically_export as tx  # noqa: E402
import logistically_manifest as mf  # noqa: E402


def is_stale(blend, models):
    key = tx.key_for(blend)
    glb = tx.glb_path_for(key)
    if key not in models or not os.path.exists(glb):
        return True
    return os.path.getmtime(blend) > os.path.getmtime(glb)


def main():
    args = tb.script_args()
    force, check = "--force" in args, "--check" in args
    blends = sorted(glob.glob(os.path.join(tb.BLEND_DIR, "*.blend")))
    models = mf.load(tb.MANIFEST_PATH)
    keys = {tx.key_for(b) for b in blends}
    failed, problems, done = [], [], []

    for key in sorted(set(models) - keys):
        if check:
            problems.append(f"{key}: in the manifest but there is no assets/blender/{key}.blend")
        else:
            print(f"export_all: dropping {key} from the manifest (its .blend is gone)")
            del models[key]

    for blend in blends:
        key = tx.key_for(blend)
        if check:
            if is_stale(blend, models):
                problems.append(f"{key}: .glb missing or older than its .blend")
            try:
                warnings, drift = tx.export_file(blend, models, write=False)
            except tx.ExportError as err:
                problems.append(f"{key}: {err}")
                continue
            if drift:
                problems.append(f"{key}: manifest out of date: {drift}")
            for w in warnings:
                print(f"export_all: {key}: warning: {w}")
            continue
        if not force and not is_stale(blend, models):
            continue
        try:
            warnings, _ = tx.export_file(blend, models)
        except tx.ExportError as err:
            failed.append(key)
            print(f"export_all: {key}: ERROR: {err}")
            continue
        mf.save(tb.MANIFEST_PATH, models)
        done.append(key)
        for w in warnings:
            print(f"export_all: {key}: warning: {w}")
        print(f"export_all: wrote models/{key}.glb  ({tx.summary(key, models[key])})")

    if check:
        for p in problems:
            print(f"export_all: check: {p}")
        print(f"export_all: check: {len(blends)} sources, {len(problems)} problems")
        sys.exit(1 if problems else 0)

    mf.save(tb.MANIFEST_PATH, models)
    print(f"export_all: {len(done)} exported, {len(blends) - len(done) - len(failed)} up to date, "
          f"{len(failed)} failed")
    sys.exit(1 if failed else 0)


main()
