# Renders logo.png and riffle.ico: one octave of piano keys bent into a ring.
from PIL import Image, ImageDraw
S = 2048; k = S / 256; K = (12, 12, 12)
im = Image.new("RGB", (S, S), K); d = ImageDraw.Draw(im); w = 360 / 7
def ring(a0, a1, r0, r1, f):
    m = Image.new("L", (S, S)); e = ImageDraw.Draw(m); box = lambda r: [(128 - r) * k, (128 - r) * k, (128 + r) * k, (128 + r) * k]
    e.pieslice(box(r1), a0 - 90, a1 - 90, fill=255); e.ellipse(box(r0), fill=0); im.paste(f, mask=m)
for i in range(7): ring(i * w + 1.6, (i + 1) * w - 1.6, 34, 94, (255,) * 3)
for i in (1, 2, 4, 5, 6):
    ring(i * w - 10, i * w + 10, 58, 96, K); ring(i * w - 6.5, i * w + 6.5, 62, 94, (106,) * 3)
r = Image.new("L", (S, S)); ImageDraw.Draw(r).rounded_rectangle([0, 0, S - 1, S - 1], 58 * k, fill=255); im.putalpha(r)
im.resize((256, 256), Image.LANCZOS).save("assets/logo.png")
im.resize((1024, 1024), Image.LANCZOS).save("assets/riffle.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
