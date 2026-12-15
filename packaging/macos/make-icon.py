"""Dessine l'icône de l'application (pad orange sur fond sombre) en PNG 1024 px, sans dépendance."""
import struct, sys, zlib

N = 1024
def px(x, y):
    # fond arrondi sombre
    r = 200
    cx = min(max(x, r), N - 1 - r); cy = min(max(y, r), N - 1 - r)
    if (x - cx) ** 2 + (y - cy) ** 2 > r * r:
        return (0, 0, 0, 0)
    # grille 4 x 4 de pads
    m, g = 150, 40
    cell = (N - 2 * m - 3 * g) / 4
    for i in range(4):
        for j in range(4):
            x0 = m + i * (cell + g); y0 = m + j * (cell + g)
            if x0 <= x < x0 + cell and y0 <= y < y0 + cell:
                lit = (i, j) in [(0, 3), (1, 1), (2, 3), (3, 0), (2, 2)]
                return (255, 150, 40, 255) if lit else (70, 70, 74, 255)
    return (30, 30, 32, 255)

rows = b"".join(b"\0" + b"".join(bytes(px(x, y)) for x in range(N)) for y in range(N))
def chunk(t, d):
    return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
