"""Export one .blend source to assets/models/<key>.glb and update the manifest.

    blender -b -P tools/blender/export.py -- assets/blender/<key>.blend

The key is the .blend's file name. See README.md for the conventions it checks.
"""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import logistically_blender as tb  # noqa: E402
import logistically_export as tx  # noqa: E402
import logistically_manifest as mf  # noqa: E402


def main():
    args = [a for a in tb.script_args() if not a.startswith("--")]
    if len(args) != 1:
        print("usage: export.py -- assets/blender/<key>.blend")
        sys.exit(2)
    path = os.path.abspath(args[0])
    if not os.path.exists(path):
        print(f"export: no such file {path}")
        sys.exit(2)
    models = mf.load(tb.MANIFEST_PATH)
    key = tx.key_for(path)
    try:
        warnings, _ = tx.export_file(path, models)
    except tx.ExportError as err:
        print(f"export: {key}: ERROR: {err}")
        sys.exit(1)
    mf.save(tb.MANIFEST_PATH, models)
    for w in warnings:
        print(f"export: {key}: warning: {w}")
    print(f"export: wrote models/{key}.glb  ({tx.summary(key, models[key])})")


main()
