"""Génère les icônes de l'application (PNG, ICO Windows, ICNS macOS, RGBA brut pour la fenêtre)."""
from PIL import Image, ImageDraw, ImageFilter
import os, sys

S = 1024
out = sys.argv[1] if len(sys.argv) > 1 else "assets"
os.makedirs(out, exist_ok=True)

# Fond : dégradé diagonal bleu → violet, carré arrondi façon macOS.
grad = Image.new("RGBA", (S, S))
px = grad.load()
c1, c2 = (0x4F, 0x8B, 0xFF), (0x7C, 0x4D, 0xFF)
for y in range(S):
    for x in range(S):
        t = (x + y) / (2 * S - 2)
        px[x, y] = tuple(int(c1[i] + (c2[i] - c1[i]) * t) for i in range(3)) + (255,)
mask = Image.new("L", (S, S), 0)
m = 100
ImageDraw.Draw(mask).rounded_rectangle((m, m, S - m, S - m), radius=190, fill=255)
icon = Image.new("RGBA", (S, S), (0, 0, 0, 0))
shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
ImageDraw.Draw(shadow).rounded_rectangle((m, m + 18, S - m, S - m + 18), radius=190, fill=(0, 0, 0, 110))
icon.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(22)))
icon.paste(grad, (0, 0), mask)

d = ImageDraw.Draw(icon)
W = (255, 255, 255, 255)
# Écran
d.rounded_rectangle((250, 290, 774, 640), radius=44, outline=W, width=38)
# Pied
d.rounded_rectangle((470, 640, 554, 720), radius=10, fill=W)
d.rounded_rectangle((380, 712, 644, 752), radius=20, fill=W)
# Symbole marche/arrêt au centre de l'écran
cx, cy, r = 512, 468, 92
d.arc((cx - r, cy - r, cx + r, cy + r), start=-60, end=240, fill=W, width=30)
d.rounded_rectangle((cx - 15, cy - r - 26, cx + 15, cy + 6), radius=15, fill=W)

icon.save(os.path.join(out, "icon.png"))
icon.save(os.path.join(out, "icon.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
icon.save(os.path.join(out, "AppIcon.icns"))
small = icon.resize((64, 64), Image.LANCZOS)
open(os.path.join(out, "icon-64.rgba"), "wb").write(small.tobytes())
print("icônes générées dans", out)
