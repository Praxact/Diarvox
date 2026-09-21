"""Render OffRecord app icon: lucide audio-waveform (white) on black rounded tile.

Traces the exact lucide path geometry (24-grid, sampled arcs) with round
joins/caps, supersampled 2x for smooth edges. Outputs icon.png (1024),
icon.ico (multi-size) and icon.icns for src-tauri/icons/.
"""
import math
import os

from PIL import Image, ImageDraw

SIZE = 2048          # supersampled canvas
PAD = 400            # glyph padding on each side
S = (SIZE - 2 * PAD) / 24.0   # 24-grid -> px scale
STROKE = 112         # ~2 grid units, bumped slightly for small-size legibility
RADIUS = int(SIZE * 0.225)
BLACK = (0, 0, 0, 255)
WHITE = (255, 255, 255, 255)

OUT_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "icon-out")
os.makedirs(OUT_DIR, exist_ok=True)


def arc(cx, cy, r, a0, a1, step=3.0):
    """Sample a circular arc. Angles in screen coords (deg, 0=east, +clockwise)."""
    pts = []
    if a1 < a0:
        a = a0
        while a >= a1:
            pts.append((cx, cy, a))
            a -= step
        pts.append((cx, cy, a1))
    else:
        a = a0
        while a <= a1:
            pts.append((cx, cy, a))
            a += step
        pts.append((cx, cy, a1))
    out = []
    for cx_, cy_, a in pts:
        rad = math.radians(a)
        # screen coords: +angle = clockwise => x=cos, y=sin (y down)
        out.append((cx_ + r * math.cos(rad), cy_ + r * math.sin(rad)))
    return out


def line(x0, y0, x1, y1, step=0.25):
    dist = math.hypot(x1 - x0, y1 - y0)
    n = max(1, int(dist / step))
    return [(x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n) for i in range(n + 1)]


def build_path():
    """Lucide audio-waveform path, traced segment by segment (24-grid units)."""
    pts = []
    pts += [(2, 13)]
    pts += arc(2, 11, 2, 90, 0)[1:]
    pts += line(4, 11, 4, 7)[1:]
    pts += arc(6, 7, 2, 180, 360)[1:]
    pts += line(8, 7, 8, 20)[1:]
    pts += arc(10, 20, 2, 180, 0)[1:]
    pts += line(12, 20, 12, 4)[1:]
    pts += arc(14, 4, 2, 180, 360)[1:]
    pts += line(16, 4, 16, 17)[1:]
    pts += arc(18, 17, 2, 180, 0)[1:]
    pts += line(20, 17, 20, 13)[1:]
    pts += arc(22, 13, 2, 180, 270)[1:]
    return pts


def stroke_polygon(pts, w):
    """Geometric stroke: offset outline (no joint renderer involved)."""
    n = len(pts)
    left, right = [], []
    for i, (x, y) in enumerate(pts):
        x0, y0 = pts[max(0, i - 1)]
        x1, y1 = pts[min(n - 1, i + 1)]
        dx, dy = x1 - x0, y1 - y0
        L = math.hypot(dx, dy) or 1.0
        nx, ny = -dy / L * w / 2, dx / L * w / 2
        left.append((x + nx, y + ny))
        right.append((x - nx, y - ny))
    return left + right[::-1]


def to_px(pts):
    # drop consecutive (near-)duplicates: zero-length segments punch
    # rendering artifacts into wide stroked polylines
    clean = []
    for x, y in pts:
        if clean and math.hypot(x - clean[-1][0], y - clean[-1][1]) < 1e-6:
            continue
        clean.append((x, y))
    return [(PAD + x * S, PAD + y * S) for x, y in clean]
    # drop consecutive (near-)duplicates: zero-length segments punch
    # rendering artifacts into wide stroked polylines
    clean = []
    for x, y in pts:
        if clean and math.hypot(x - clean[-1][0], y - clean[-1][1]) < 1e-6:
            continue
        clean.append((x, y))
    return [(PAD + x * S, PAD + y * S) for x, y in clean]


def main():
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([0, 0, SIZE - 1, SIZE - 1], radius=RADIUS, fill=BLACK)

    px = to_px(build_path())
    d.polygon(stroke_polygon(px, STROKE), fill=WHITE)
    # round caps
    for ex, ey in (px[0], px[-1]):
        r = STROKE / 2
        d.ellipse([ex - r, ey - r, ex + r, ey + r], fill=WHITE)

    icon = img.resize((1024, 1024), Image.LANCZOS)

    png_path = os.path.join(OUT_DIR, "icon.png")
    ico_path = os.path.join(OUT_DIR, "icon.ico")
    icns_path = os.path.join(OUT_DIR, "icon.icns")
    icon.save(png_path)
    icon.save(ico_path, sizes=[(16, 16), (24, 24), (32, 32), (48, 48),
                               (64, 64), (128, 128), (256, 256)])
    try:
        icon.save(icns_path)
        print("icns: ok")
    except Exception as e:  # Pillow ICNS support varies; ico+png are the essentials
        print(f"icns: skipped ({e})")

    # verify
    for p in (png_path, ico_path):
        with Image.open(p) as im:
            print(p, im.format, im.size)
    print("done ->", OUT_DIR)


if __name__ == "__main__":
    main()
