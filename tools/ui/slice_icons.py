"""Cuts the pictogram sheet into icons: each a white shape whose alpha is the picture,
all on squares of one size, in one strip, in the order of the sheet."""
import sys
import numpy as np
from PIL import Image
from scipy import ndimage

src, out, preview = sys.argv[1:4]
CELL = 64          # the side of an icon in the strip
PAD = 4            # room left round the shape
COLS, ROWS = 6, 3

im = Image.open(src).convert("RGBA")
a = np.asarray(im)[..., 3].astype(np.float32) / 255.0
print("size", im.size, "alpha min/max", a.min(), a.max(), "share opaque", (a > 0.5).mean())
solid = a > 0.25
# Join the pieces of one icon (wheels, smoke) before finding what is where.
joined = ndimage.binary_dilation(solid, iterations=14)
labels, n = ndimage.label(joined)
boxes = []
for sl in ndimage.find_objects(labels):
    ys, xs = sl
    part = solid[ys, xs]
    if part.sum() < 400:
        continue
    yy, xx = np.nonzero(part)
    boxes.append((xs.start + xx.min(), ys.start + yy.min(), xs.start + xx.max() + 1, ys.start + yy.max() + 1))
print("found", len(boxes))
h, w = a.shape
def cell(b):
    cx, cy = (b[0] + b[2]) / 2, (b[1] + b[3]) / 2
    return int(cy // (h / ROWS)), int(cx // (w / COLS))
boxes.sort(key=cell)
for b in boxes:
    print(cell(b), b, (b[2] - b[0], b[3] - b[1]))
assert len(boxes) == COLS * ROWS, "the sheet is not eighteen things"
side = max(max(b[2] - b[0], b[3] - b[1]) for b in boxes)
strip = Image.new("RGBA", (CELL * len(boxes), CELL), (255, 255, 255, 0))
for i, b in enumerate(boxes):
    alpha = Image.fromarray((np.clip(a[b[1]:b[3], b[0]:b[2]], 0, 1) * 255).astype(np.uint8))
    # All to one scale, so that the track is not made as tall as the lamp post.
    scale = (CELL - 2 * PAD) / side
    size = (max(1, round(alpha.width * scale)), max(1, round(alpha.height * scale)))
    alpha = alpha.resize(size, Image.LANCZOS)
    icon = Image.new("RGBA", size, (255, 255, 255, 255))
    icon.putalpha(alpha)
    strip.alpha_composite(icon, (i * CELL + (CELL - size[0]) // 2, (CELL - size[1]) // 2))
strip.save(out)
# To look at: on the green of a button, at the size it is drawn and larger.
shown = Image.new("RGBA", (strip.width, CELL + 40), (37, 52, 45, 255))
tint = Image.new("RGBA", strip.size, (242, 237, 222, 255)); tint.putalpha(strip.getchannel("A"))
shown.alpha_composite(tint, (0, 0))
small = tint.resize((strip.width * 20 // CELL, 20), Image.LANCZOS)
shown.alpha_composite(small, (8, CELL + 10))
shown.save(preview)
