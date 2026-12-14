"""Generate a seamless 512x512 grunge/distress texture (RGBA PNG, stdlib only).

Light pixels = worn paint and scratches, dark pixels = grime. Overlay it on the plastic.
Deterministic (fixed seed) so the design canvas and the plugin share the same texture.
Usage: python tools/gen_grunge.py assets/grunge.png assets/grunge.bin
The .bin is one byte per pixel for the plugin: bit 7 set = dark grime, bits 0-6 = alpha / 2.
"""
import math, random, struct, sys, zlib

N = 512
rnd = random.Random(1978)


def periodic_noise(cells, seed):
    r = random.Random(seed)
    lat = [[r.random() for _ in range(cells)] for _ in range(cells)]
    step = N / cells
    out = [[0.0] * N for _ in range(N)]
    for y in range(N):
        gy = y / step
        y0 = int(gy) % cells
        y1 = (y0 + 1) % cells
        ty = gy - int(gy)
        ty = ty * ty * (3 - 2 * ty)
        row = out[y]
        for x in range(N):
            gx = x / step
            x0 = int(gx) % cells
            x1 = (x0 + 1) % cells
            tx = gx - int(gx)
            tx = tx * tx * (3 - 2 * tx)
            a = lat[y0][x0] + (lat[y0][x1] - lat[y0][x0]) * tx
            b = lat[y1][x0] + (lat[y1][x1] - lat[y1][x0]) * tx
            row[x] = a + (b - a) * ty
    return out


def fbm(seed, cells=(4, 8, 16, 32, 64)):
    layers = [periodic_noise(c, seed + i) for i, c in enumerate(cells)]
    amp = [0.5 ** i for i in range(len(cells))]
    tot = sum(amp)
    return [[sum(l[y][x] * a for l, a in zip(layers, amp)) / tot for x in range(N)] for y in range(N)]


wear = fbm(1)     # where paint is worn
grime = fbm(50)   # where dirt collects
grain = fbm(99, cells=(32, 64, 128))

light = [[0.0] * N for _ in range(N)]  # alpha of light (worn) layer
dark = [[0.0] * N for _ in range(N)]   # alpha of dark (grime) layer

for y in range(N):
    for x in range(N):
        w, g, n = wear[y][x], grime[y][x], grain[y][x]
        # speckle: density rises with the wear field
        if rnd.random() < 0.012 + 0.22 * max(0.0, w - 0.52) ** 1.2:
            light[y][x] = max(light[y][x], 0.35 + 0.5 * rnd.random())
        # worn patches with broken, grainy edges
        if w > 0.63 and n > 0.45 + 0.25 * rnd.random():
            light[y][x] = max(light[y][x], min(0.55, (w - 0.63) * 3.2))
        # grime blotches and fine dark grit
        if g > 0.6:
            dark[y][x] = max(dark[y][x], min(0.45, (g - 0.6) * 1.6) * (0.6 + 0.4 * n))
        if rnd.random() < 0.006:
            dark[y][x] = max(dark[y][x], 0.35 + 0.3 * rnd.random())

# scratches: thin wandering strokes that wrap around the tile edges
for i in range(55):
    x, y = rnd.uniform(0, N), rnd.uniform(0, N)
    ang = rnd.gauss(-0.5, 0.5) if i % 3 else rnd.uniform(0, math.pi)
    length = rnd.uniform(10, 80)
    strength = rnd.uniform(0.25, 0.7)
    target = light if rnd.random() < 0.8 else dark
    for s in range(int(length)):
        ang += rnd.gauss(0, 0.04)
        x += math.cos(ang)
        y += math.sin(ang)
        if rnd.random() < 0.15:
            continue  # broken stroke
        px, py = int(x) % N, int(y) % N
        fade = math.sin(math.pi * s / length)
        target[py][px] = max(target[py][px], strength * fade)

raw = bytearray()
for y in range(N):
    raw.append(0)
    for x in range(N):
        la, da = light[y][x], dark[y][x]
        if la >= da:
            raw += bytes((255, 243, 232, int(la * 255)))
        else:
            raw += bytes((38, 22, 12, int(da * 255)))


def chunk(t, d):
    c = struct.pack('>I', len(d)) + t + d
    return c + struct.pack('>I', zlib.crc32(t + d) & 0xFFFFFFFF)


png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', N, N, 8, 6, 0, 0, 0))
png += chunk(b'IDAT', zlib.compress(bytes(raw), 9)) + chunk(b'IEND', b'')
open(sys.argv[1], 'wb').write(png)
print('wrote', sys.argv[1], len(png), 'bytes')
if len(sys.argv) > 2:
    packed = bytearray()
    for y in range(N):
        for x in range(N):
            la, da = light[y][x], dark[y][x]
            packed.append(int(la * 127) if la >= da else 0x80 | int(da * 127))
    open(sys.argv[2], 'wb').write(packed)
    print('wrote', sys.argv[2], len(packed), 'bytes')
