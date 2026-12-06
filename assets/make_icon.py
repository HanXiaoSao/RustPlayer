#!/usr/bin/env python3
"""Generate assets/icon.ico for RustPlayer.

Pure stdlib (no Pillow). Every size is rendered from the same vector-ish
description at 4x supersampling and box-filtered down, so the icon matches the
skeuomorphic skin: brushed metal plate, vinyl disc, amber play wedge.

ICO layout:
    16/24/32/48  -> uncompressed 32bpp BMP (max shell compatibility)
    64/128/256   -> PNG compressed (Vista+ supports PNG payloads in .ico)
"""
import math
import os
import struct
import zlib

SS = 4  # supersampling factor


# ---------------------------------------------------------------- helpers
def clamp(x, lo=0.0, hi=1.0):
    return lo if x < lo else hi if x > hi else x


def mix(a, b, t):
    return (a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t)


def over(buf, rgb, alpha):
    """Premultiplied 'source over' composite into buf=[r,g,b,a] (0..1)."""
    if alpha <= 0.0:
        return
    ia = 1.0 - alpha
    buf[0] = rgb[0] * alpha + buf[0] * ia
    buf[1] = rgb[1] * alpha + buf[1] * ia
    buf[2] = rgb[2] * alpha + buf[2] * ia
    buf[3] = alpha + buf[3] * ia


def sd_round_box(px, py, cx, cy, hx, hy, r):
    qx = abs(px - cx) - (hx - r)
    qy = abs(py - cy) - (hy - r)
    return (math.hypot(max(qx, 0.0), max(qy, 0.0))
            + min(max(qx, qy), 0.0) - r)


def sd_triangle(px, py, a, b, c):
    """Signed distance to a convex triangle (exact outside)."""
    gx = (a[0] + b[0] + c[0]) / 3.0
    gy = (a[1] + b[1] + c[1]) / 3.0
    d = -1e9
    for p, q in ((a, b), (b, c), (c, a)):
        ex, ey = q[0] - p[0], q[1] - p[1]
        nx, ny = -ey, ex                     # perpendicular
        ln = math.hypot(nx, ny) or 1.0
        nx, ny = nx / ln, ny / ln
        # make the normal point away from the centroid
        if (gx - p[0]) * nx + (gy - p[1]) * ny > 0:
            nx, ny = -nx, -ny
        d = max(d, (px - p[0]) * nx + (py - p[1]) * ny)
    return d


# ---------------------------------------------------------------- palette
PLATE_TOP = (0.40, 0.43, 0.48)
PLATE_BOT = (0.15, 0.16, 0.19)
DISC_EDGE = (0.16, 0.18, 0.21)
DISC_CORE = (0.035, 0.042, 0.050)
AMBER_HI = (1.00, 0.83, 0.52)
AMBER_LO = (0.87, 0.50, 0.06)


def render(size):
    """Return list of RGBA rows (top-down) for a `size` x `size` icon."""
    W = size * SS
    acc = [[0.0, 0.0, 0.0, 0.0] for _ in range(W * W)]

    tri = ((0.402, 0.335), (0.402, 0.665), (0.672, 0.500))
    tri_r = 0.020
    grooves = size >= 32
    fine = size >= 48
    # Below ~32 px the bevel/rim/groove detail collapses into mush, so the small
    # variants use a flatter plate and a fatter wedge: same design, legible down
    # to 16 px in the title bar and 24 px in the taskbar.
    small = size <= 32
    if small:
        tri = tuple((0.5 + (x - 0.5) * 1.14, 0.5 + (y - 0.5) * 1.14) for x, y in tri)

    for y in range(W):
        py = (y + 0.5) / W
        row = y * W
        for x in range(W):
            px = (x + 0.5) / W
            buf = [0.0, 0.0, 0.0, 0.0]

            # ---- metal plate -------------------------------------------
            d = sd_round_box(px, py, 0.5, 0.5, 0.470, 0.470, 0.195)
            cov = clamp(0.5 - d * W)
            if cov > 0.0:
                t = clamp((py - 0.03) / 0.94)
                if small:
                    # flat-ish plate: one gentle ramp, no invisible micro-bevels
                    col = mix((0.31, 0.34, 0.38), (0.20, 0.22, 0.25), t)
                    over(buf, col, cov)
                else:
                    col = mix(PLATE_TOP, PLATE_BOT, t)
                    # soft radial sheen near the top-left
                    hl = clamp(1.0 - math.hypot(px - 0.32, py - 0.05) / 0.72) ** 2
                    col = mix(col, (1.0, 1.0, 1.0), hl * 0.20)
                    over(buf, col, cov)

                    # 1px class bevel: light on the top half, shadow on the bottom
                    ring = clamp(0.5 - abs(d + 0.012) * W)
                    if ring > 0.0:
                        bevel = (0.92, 0.95, 1.0) if py < 0.5 else (0.03, 0.04, 0.05)
                        over(buf, bevel, ring * (0.42 if py < 0.5 else 0.35))

                    # rim light hugging the outer edge
                    out = clamp(0.5 - abs(d - 0.004) * W)
                    if out > 0.0:
                        over(buf, (0.10, 0.11, 0.13), out * 0.55)

            # ---- vinyl disc --------------------------------------------
            if cov > 0.0:
                disc_r = 0.290 if small else 0.318
                dd = math.hypot(px - 0.5, py - 0.5) - disc_r
                dc = clamp(0.5 - dd * W)
                if dc > 0.0:
                    # body: darker towards the rim
                    g = clamp(math.hypot(px - 0.5, py - 0.5) / disc_r)
                    body = mix(DISC_CORE, DISC_EDGE, g ** 1.6)
                    over(buf, body, dc)
                    # polished outer ring
                    if not small:
                        rim = clamp(0.5 - abs(dd + 0.016) * W)
                        if rim > 0.0:
                            over(buf, (0.58, 0.63, 0.70), rim * 0.45)
                    if grooves and not small:
                        for k, rr in enumerate((0.90, 0.80, 0.70, 0.60, 0.50)):
                            rd = abs(math.hypot(px - 0.5, py - 0.5) - 0.318 * rr)
                            gc = clamp(0.5 - (rd - 0.0035) * W)
                            if gc > 0.0:
                                light = k % 2 == 0
                                col = (0.55, 0.60, 0.66) if light else (0.0, 0.0, 0.0)
                                over(buf, col, gc * (0.10 if light else 0.35))

            # ---- play wedge --------------------------------------------
            if cov > 0.0:
                td = sd_triangle(px, py, *tri) - tri_r
                tc = clamp(0.5 - td * W)
                if tc > 0.0:
                    if small:
                        # one solid amber: gradients on a 16 px wedge only grey it out
                        over(buf, (1.00, 0.70, 0.22), tc)
                    else:
                        t = clamp((py - 0.33) / 0.34)
                        col = mix(AMBER_HI, AMBER_LO, t)
                        over(buf, col, tc)
                        # dark lip so the wedge stays readable on a tiny icon
                        lip = clamp(0.5 - abs(td + 0.008) * W)
                        if lip > 0.0:
                            over(buf, (0.35, 0.17, 0.01), lip * 0.55)
                        if fine:
                            # thin catch-light along the top edge of the wedge
                            cap = clamp(0.5 - abs(td + 0.016) * W)
                            if cap > 0.0 and py < 0.52:
                                over(buf, (1.0, 0.94, 0.80), cap * 0.30)

            acc[row + x] = buf

    # ---- box-filter down to the final size ------------------------------
    inv = 1.0 / (SS * SS)
    rows = []
    for y in range(size):
        row = bytearray()
        for x in range(size):
            r = g = b = a = 0.0
            for sy in range(SS):
                base = (y * SS + sy) * W + x * SS
                for sx in range(SS):
                    c = acc[base + sx]
                    r += c[0]
                    g += c[1]
                    b += c[2]
                    a += c[3]
            r, g, b, a = r * inv, g * inv, b * inv, a * inv
            if a > 1e-6:                     # un-premultiply
                r, g, b = r / a, g / a, b / a
            row += bytes((int(clamp(r) * 255 + 0.5),
                          int(clamp(g) * 255 + 0.5),
                          int(clamp(b) * 255 + 0.5),
                          int(clamp(a) * 255 + 0.5)))
        rows.append(bytes(row))
    return rows


# ---------------------------------------------------------------- encoders
def _filter_rows(rows, ftype):
    """Apply one PNG row filter (0 none, 1 sub, 2 up, 4 paeth) to every row."""
    out = []
    prev = bytes(len(rows[0]))
    for row in rows:
        line = bytearray([ftype])
        for i in range(len(row)):
            a = row[i - 4] if i >= 4 else 0
            b = prev[i]
            c = prev[i - 4] if i >= 4 else 0
            if ftype == 0:
                pr = 0
            elif ftype == 1:
                pr = a
            elif ftype == 2:
                pr = b
            else:  # paeth
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
            line.append((row[i] - pr) & 0xFF)
        out.append(bytes(line))
        prev = row
    return b"".join(out)


def png_bytes(size, rows):
    # Gradients carry ~1 LSB of resampling noise per channel, which doubles the
    # deflate payload for free. Snapping the large PNG entries to 4-LSB steps is
    # invisible on screen (1.5% of full scale) and halves their size; the 16-48 px
    # entries stay as BMP bitmaps, so nothing that small is ever quantised.
    qrows = []
    for r in rows:
        b = bytearray(r)
        for i in range(0, len(b), 4):
            for k in range(3):
                b[i + k] = min(255, (b[i + k] // 4) * 4 + 2)
        qrows.append(bytes(b))

    body = None
    for ftype in (4, 2, 1, 0):          # paeth wins on smooth gradients
        packed = zlib.compress(_filter_rows(qrows, ftype), 9)
        if body is None or len(packed) < len(body):
            body = packed

    def chunk(tag, data):
        payload = tag + data
        return struct.pack(">I", len(data)) + payload + \
            struct.pack(">I", zlib.crc32(payload) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) +
            chunk(b"IDAT", body) + chunk(b"IEND", b""))


def bmp_bytes(size, rows):
    mask_row = ((size + 31) // 32) * 4
    px = bytearray()
    for r in reversed(rows):                 # bottom-up
        for i in range(0, len(r), 4):
            px += bytes((r[i + 2], r[i + 1], r[i], r[i + 3]))
    mask = bytearray()
    for r in reversed(rows):
        line = bytearray(mask_row)
        for x in range(size):
            if r[x * 4 + 3] == 0:
                line[x >> 3] |= 0x80 >> (x & 7)
        mask += line
    hdr = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0,
                      len(px), 0, 0, 0, 0)
    return hdr + bytes(px) + bytes(mask)


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    entries = []
    for s in (16, 24, 32, 48):
        entries.append((s, bmp_bytes(s, render(s))))
    for s in (64, 128, 256):
        entries.append((s, png_bytes(s, render(s))))

    out = bytearray(struct.pack("<HHH", 0, 1, len(entries)))
    offset = 6 + 16 * len(entries)
    for s, data in entries:
        out += struct.pack("<BBBBHHII", s & 0xFF, s & 0xFF, 0, 0, 1, 32,
                           len(data), offset)
        offset += len(data)
    for _, data in entries:
        out += data

    path = os.path.join(here, "icon.ico")
    with open(path, "wb") as f:
        f.write(out)
    print("wrote %s (%d bytes, %d images)" % (path, len(out), len(entries)))
    for s, d in entries:
        print("   %3dx%-3d %6d bytes" % (s, s, len(d)))


if __name__ == "__main__":
    main()
