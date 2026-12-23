from pathlib import Path
import struct
import zlib

ROOT = Path(__file__).resolve().parents[1] / "src-tauri" / "icons"
ROOT.mkdir(parents=True, exist_ok=True)

BG = (11, 18, 32, 255)
FG = (59, 130, 246, 255)
FG2 = (96, 165, 250, 255)


def inside_triangle(px, py, ax, ay, bx, by, cx, cy):
    def sign(x1, y1, x2, y2, x3, y3):
        return (x1 - x3) * (y2 - y3) - (x2 - x3) * (y1 - y3)

    d1 = sign(px, py, ax, ay, bx, by)
    d2 = sign(px, py, bx, by, cx, cy)
    d3 = sign(px, py, cx, cy, ax, ay)
    has_neg = (d1 < 0) or (d2 < 0) or (d3 < 0)
    has_pos = (d1 > 0) or (d2 > 0) or (d3 > 0)
    return not (has_neg and has_pos)


def pixel(size, x, y):
    nx = x / size
    ny = y / size
    if 0.20 <= nx <= 0.30 and 0.34 <= ny <= 0.66:
        return FG2
    if inside_triangle(nx, ny, 0.40, 0.28, 0.76, 0.50, 0.40, 0.72):
        return FG
    return BG


def write_png(path: Path, size: int):
    rows = []
    for y in range(size):
        row = bytearray([0])
        for x in range(size):
            row.extend(pixel(size, x, y))
        rows.append(bytes(row))
    raw = b"".join(rows)

    def chunk(tag: bytes, data: bytes):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(raw, 9))
    png += chunk(b"IEND", b"")
    path.write_bytes(png)


def write_ico(path: Path, size: int = 48):
    width = height = size
    xor_size = width * height * 4
    mask_row = ((width + 31) // 32) * 4
    mask_size = mask_row * height
    image_size = xor_size + mask_size

    header = struct.pack("<IiiHHIIiiII", 40, width, height * 2, 1, 32, 0, image_size, 0, 0, 0, 0)
    xor = bytearray()
    for y in range(height - 1, -1, -1):
        for x in range(width):
            r, g, b, a = pixel(size, x, y)
            xor.extend((b, g, r, a))
    mask = b"\x00" * mask_size
    bmp = header + bytes(xor) + mask

    offset = 6 + 16
    ico = struct.pack("<HHH", 0, 1, 1)
    ico += struct.pack("<BBBBHHII", size if size < 256 else 0, size if size < 256 else 0, 0, 0, 1, 32, len(bmp), offset)
    ico += bmp
    path.write_bytes(ico)


for name, size in [("32x32.png", 32), ("128x128.png", 128), ("icon.png", 256)]:
    write_png(ROOT / name, size)
write_ico(ROOT / "icon.ico", 48)
write_ico(ROOT / "icon-256.ico", 256)
print("icons written to", ROOT)
