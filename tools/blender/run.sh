#!/bin/sh
# Run one of the Logistically Blender scripts headless.
#
#   tools/blender/run.sh generate [--force] [key ...]
#   tools/blender/run.sh export assets/blender/<key>.blend
#   tools/blender/run.sh export_all [--force] [--check]
#
# Finds Blender through $BLENDER, then the usual install locations, then PATH.
set -eu

here=$(cd "$(dirname "$0")" && pwd)

if [ $# -lt 1 ]; then
    echo "usage: $0 <generate|export|export_all> [args...]" >&2
    exit 2
fi
script="$here/$1.py"
shift
if [ ! -f "$script" ]; then
    echo "run.sh: no such script: $script" >&2
    exit 2
fi

blender="${BLENDER:-}"
if [ -z "$blender" ]; then
    for candidate in \
        "/Applications/Blender.app/Contents/MacOS/Blender" \
        "$HOME/Applications/Blender.app/Contents/MacOS/Blender" \
        "/snap/bin/blender" \
        "/usr/bin/blender" \
        "/usr/local/bin/blender"; do
        if [ -x "$candidate" ]; then
            blender="$candidate"
            break
        fi
    done
fi
if [ -z "$blender" ] && command -v blender >/dev/null 2>&1; then
    blender=$(command -v blender)
fi
if [ -z "$blender" ]; then
    echo "run.sh: Blender not found. Set BLENDER to the Blender executable." >&2
    exit 1
fi

exec "$blender" --background --factory-startup --python-exit-code 1 --python "$script" -- "$@"
