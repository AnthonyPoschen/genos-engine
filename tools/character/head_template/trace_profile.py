"""trace_profile.py PHOTO X0,Y0,X1,Y1 THRESHOLD OUT.csv: trace the face profile of a side photograph.

The face looks right (+x in the image). Per image row in the box, the profile is the
rightmost pixel darker than THRESHOLD after a 2.5 px blur; a running median over 9 rows
drops single-row outliers (dust, hair). Writes "row,col" in the photo's own pixels, top
down. The primary photograph's box and threshold are in assets/source/head/MEASUREMENTS.md.
"""
import sys
import numpy as np
from PIL import Image, ImageFilter

src = sys.argv[1]
x0, y0, x1, y1 = (int(v) for v in sys.argv[2].split(","))
thr = float(sys.argv[3])
a = np.asarray(Image.open(src).convert("L").crop((x0, y0, x1, y1)).filter(ImageFilter.GaussianBlur(2.5))).astype(float)
rows = []
for r in range(a.shape[0]):
    xs = np.nonzero(a[r] < thr)[0]
    rows.append(xs.max() if len(xs) else np.nan)
rows = np.array(rows, dtype=float)
med = np.array([np.nanmedian(rows[max(0, i - 4):i + 5]) for i in range(len(rows))])
keep = np.abs(rows - med) <= 4.0
with open(sys.argv[4], "w") as f:
    f.write("row,col\n")
    for i in range(len(rows)):
        if keep[i] and not np.isnan(rows[i]):
            f.write(f"{y0 + i},{x0 + rows[i]:.0f}\n")
