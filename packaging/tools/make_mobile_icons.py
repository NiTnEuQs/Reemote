"""Icônes des apps mobiles : mipmaps Android (classiques + adaptatives) et AppIcon iOS 1024 px."""
from PIL import Image, ImageDraw
import os

def gradient(size):
    img = Image.new("RGB", (size, size))
    px = img.load()
    c1, c2 = (0x4F, 0x8B, 0xFF), (0x7C, 0x4D, 0xFF)
    for y in range(size):
        for x in range(size):
            t = (x + y) / (2 * size - 2)
            px[x, y] = tuple(int(c1[i] + (c2[i] - c1[i]) * t) for i in range(3))
    return img

def glyph(draw, S, k=1.0, cx=None, cy=None):
    """Écran + symbole marche/arrêt, dessinés pour une toile de S px (k = échelle)."""
    cx = S / 2 if cx is None else cx
    cy = S / 2 if cy is None else cy
    W = (255, 255, 255, 255)
    f = lambda v: v * S / 1024 * k
    ox, oy = cx - f(512), cy - f(512)
    P = lambda x, y: (ox + f(x), oy + f(y))
    draw.rounded_rectangle((*P(250, 290), *P(774, 640)), radius=f(44), outline=W, width=max(1, int(f(38))))
    draw.rounded_rectangle((*P(470, 640), *P(554, 720)), radius=f(10), fill=W)
    draw.rounded_rectangle((*P(380, 712), *P(644, 752)), radius=f(20), fill=W)
    r = 92
    draw.arc((*P(512 - r, 468 - r), *P(512 + r, 468 + r)), start=-60, end=240, fill=W, width=max(1, int(f(30))))
    draw.rounded_rectangle((*P(497, 468 - r - 26), *P(527, 474)), radius=f(15), fill=W)

root = "mobile"
# iOS : carré plein (iOS arrondit lui-même les coins), sans transparence.
ios = gradient(1024).convert("RGBA")
glyph(ImageDraw.Draw(ios), 1024, k=1.12)
d = f"{root}/ios/Reemote/Assets.xcassets/AppIcon.appiconset"
os.makedirs(d, exist_ok=True)
ios.convert("RGB").save(f"{d}/AppIcon.png")

# Android : on reprend l'icône du bureau (assets/icon.png), carré arrondi sans l'ombre.
src = Image.open("assets/icon.png").convert("RGBA").crop((100, 100, 925, 925))
res = f"{root}/android/app/src/main/res"
for name, px in {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}.items():
    d = f"{res}/mipmap-{name}"
    os.makedirs(d, exist_ok=True)
    src.resize((px, px), Image.LANCZOS).save(f"{d}/ic_launcher.png")
    # Couche adaptative de 108 dp : l'icône occupe 72 dp au centre (zone sûre), fond transparent.
    a = px * 108 // 48
    inner = px * 72 // 48
    fg = Image.new("RGBA", (a, a), (0, 0, 0, 0))
    fg.paste(src.resize((inner, inner), Image.LANCZOS), ((a - inner) // 2, (a - inner) // 2))
    fg.save(f"{d}/ic_launcher_foreground.png")
    bg = f"{d}/ic_launcher_background.png"
    if os.path.exists(bg):
        os.remove(bg)

os.makedirs(f"{res}/mipmap-anydpi-v26", exist_ok=True)
open(f"{res}/mipmap-anydpi-v26/ic_launcher.xml", "w").write(
    '<?xml version="1.0" encoding="utf-8"?>\n'
    '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
    '    <background android:drawable="@android:color/transparent" />\n'
    '    <foreground android:drawable="@mipmap/ic_launcher_foreground" />\n'
    '</adaptive-icon>\n')
print("ok")
