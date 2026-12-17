"""Turn a CC0 distress texture (RGBA PNG, dark marks on white or transparent) into the plugin's
wear mask, cropped to its filled area.

Source: "Black Grunge Dust Speckle Texture", OpenClipart via freesvg.org, CC0 1.0
(https://freesvg.org/black-grunge-dust-speckle-texture).

Usage: python tools/make_wear_mask.py <in.png> assets/wear.png assets/wear.bin
  wear.png  greyscale+alpha PNG for the design canvas (black marks, transparent elsewhere)
  wear.bin  4-byte little-endian width and height, then one alpha byte per pixel, for the plugin
"""
import struct, sys, zlib


def read_png(path):
    d = open(path, 'rb').read()
    assert d[:8] == b'\x89PNG\r\n\x1a\n', 'not a PNG'
    i, idat = 8, b''
    while i < len(d):
        n = struct.unpack('>I', d[i:i + 4])[0]
        t = d[i + 4:i + 8]
        if t == b'IHDR':
            w, h, depth, ctype = struct.unpack('>IIBB', d[i + 8:i + 18])
            assert depth == 8 and ctype == 6, 'expects 8-bit RGBA'
        elif t == b'IDAT':
            idat += d[i + 8:i + 8 + n]
        i += 12 + n
    raw = zlib.decompress(idat)
    bpp, stride = 4, w * 4
    rows, prev = [], bytearray(stride)
    for y in range(h):
        f = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if f == 1: line[x] = (line[x] + a) & 255
            elif f == 2: line[x] = (line[x] + b) & 255
            elif f == 3: line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(line)
        prev = line
    return w, h, rows


def chunk(t, data):
    c = struct.pack('>I', len(data)) + t + data
    return c + struct.pack('>I', zlib.crc32(t + data) & 0xFFFFFFFF)


w, h, rows = read_png(sys.argv[1])
# ink = darkness x opacity
ink = [[(255 - (r[4 * x] + r[4 * x + 1] + r[4 * x + 2]) // 3) * r[4 * x + 3] // 255 for x in range(w)] for r in rows]
filled = [y for y in range(h) if sum(1 for v in ink[y] if v > 128) > w * 0.01]
y0, y1 = filled[0], filled[-1] + 1
crop = ink[y0:y1]
ch = len(crop)
print(f'source {w}x{h}, filled rows {y0}..{y1}, mask {w}x{ch}, ink coverage {sum(v > 128 for r in crop for v in r) / (w * ch):.1%}')

raw = b''.join(b'\x00' + bytes(v for x in range(w) for v in (0, crop[y][x])) for y in range(ch))
png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, ch, 8, 4, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')
open(sys.argv[2], 'wb').write(png)
open(sys.argv[3], 'wb').write(struct.pack('<II', w, ch) + bytes(v for r in crop for v in r))
print('wrote', sys.argv[2], len(png), 'bytes;', sys.argv[3], 8 + w * ch, 'bytes')
