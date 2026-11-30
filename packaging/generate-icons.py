#!/usr/bin/env python3
"""Regenerate Launchpad's icon exports (requires Pillow)."""

from pathlib import Path

from PIL import Image

root = Path(__file__).resolve().parent.parent
icons = root / "packaging/icons"
source = Image.open(icons / "source.png").convert("RGBA")
if source.width != source.height:
    raise ValueError("The icon source must be square")

for size in (16, 24, 32, 48, 64, 96, 128, 256, 512, 1024):
    image = source.resize((size, size), Image.Resampling.LANCZOS)
    image.save(icons / f"{size}x{size}.png")
    if size == 64:
        image.save(root / "web/src/assets/launchpad.png")
    if size == 512:
        image.save(icons / "launchpad.webp", lossless=True)

# Installable web app (web/public, served by the daemon without a session cookie).
web = root / "web/public/icons"
web.mkdir(parents=True, exist_ok=True)
for size, name in ((192, "icon-192.png"), (512, "icon-512.png"), (180, "apple-touch-icon.png")):
    source.resize((size, size), Image.Resampling.LANCZOS).save(web / name)
# Maskable: the artwork enlarged so its frame falls outside the mask and the plane stays inside the
# 80% safe zone, over the frame color for the corners.
background = source.getpixel((source.width // 2, source.height // 8))[:3]
maskable = Image.new("RGBA", (540, 540), background + (255,))
maskable.alpha_composite(source.resize((540, 540), Image.Resampling.LANCZOS))
maskable = maskable.crop((14, 14, 526, 526))
maskable.save(web / "maskable-512.png")
# Notification badge (Android): a white silhouette of the light parts of the artwork.
small = source.resize((96, 96), Image.Resampling.LANCZOS)
badge = Image.new("RGBA", small.size, (255, 255, 255, 0))
for y in range(small.height):
    for x in range(small.width):
        r, g, b, a = small.getpixel((x, y))
        if a > 128 and min(r, g, b) > 170:
            badge.putpixel((x, y), (255, 255, 255, 255))
badge.save(web / "badge-96.png")

# Android launcher (android/app/src/main/res): adaptive layers on a 108 dp canvas. The background is the frame's
# flat color; the foreground is the artwork without its frame, scaled so the plane stays inside the 66 dp safe zone
# under every launcher mask, its edges feathered into the background; the monochrome layer (themed icons) and the
# notification icon are white silhouettes of the light parts of the artwork.
android = root / "android/app/src/main/res"
interior = source.crop((int(source.width * 0.1), int(source.height * 0.1), int(source.width * 0.9), int(source.height * 0.9)))
fill = source.getpixel((source.width // 2, int(source.height * 0.14)))[:3]


def feathered(image, margin):
    mask = Image.new("L", image.size, 0)
    w, h = image.size
    for y in range(h):
        for x in range(w):
            d = min(x, y, w - 1 - x, h - 1 - y)
            mask.putpixel((x, y), 255 if d >= margin else int(255 * d / margin))
    out = image.copy()
    out.putalpha(Image.composite(image.getchannel("A"), Image.new("L", image.size, 0), mask))
    return out


def silhouette(image):
    """The plane alone, in white: its light wings, its mint body and its orange flame, smoothed."""
    from PIL import ImageFilter

    m = Image.new("L", image.size, 0)
    for y in range(image.height):
        for x in range(image.width):
            r, g, b, a = image.getpixel((x, y))
            far = (x - image.width / 2) ** 2 + (y - image.height / 2) ** 2 > (image.width * 0.45) ** 2
            if a > 128 and not far and (min(r, g, b) > 150 or (g > 170 and b > 140 and r < 190) or (r > 200 and b < 150)):
                m.putpixel((x, y), 255)
    m = m.filter(ImageFilter.MedianFilter(5 if image.width > 64 else 3)).filter(ImageFilter.GaussianBlur(max(0.6, image.width / 300)))
    out = Image.new("RGBA", image.size, (255, 255, 255, 0))
    out.putalpha(m)
    return out


# The artwork at 77 of 108 dp keeps the plane (about 85 % of the frame's width, measured from the source) inside
# the safe zone; its interior (80 % of it) is what shows.
for density, scale in (("mdpi", 1), ("hdpi", 1.5), ("xhdpi", 2), ("xxhdpi", 3), ("xxxhdpi", 4)):
    canvas = round(108 * scale)
    art = round(77 * 0.8 * scale)
    folder = android / f"mipmap-{density}"
    folder.mkdir(parents=True, exist_ok=True)
    layer = Image.new("RGBA", (canvas, canvas), fill + (255,))
    piece = feathered(interior.resize((art, art), Image.Resampling.LANCZOS), max(2, art // 10))
    layer.alpha_composite(piece, ((canvas - art) // 2, (canvas - art) // 2))
    layer.save(folder / "ic_launcher_foreground.png")
    mono = Image.new("RGBA", (canvas, canvas), (0, 0, 0, 0))
    mono.alpha_composite(silhouette(interior.resize((art, art), Image.Resampling.LANCZOS)), ((canvas - art) // 2, (canvas - art) // 2))
    mono.save(folder / "ic_launcher_monochrome.png")
    # Status bar icon: 24 dp, the silhouette alone.
    drawable = android / f"drawable-{density}"
    drawable.mkdir(parents=True, exist_ok=True)
    silhouette(interior.resize((round(24 * scale), round(24 * scale)), Image.Resampling.LANCZOS)).save(drawable / "ic_stat_launchpad.png")
(android / "values/ic_launcher_background.xml").write_text(
    '<?xml version="1.0" encoding="utf-8"?>\n<!-- Generated by packaging/generate-icons.py: the frame color of the artwork. -->\n'
    f'<resources>\n    <color name="ic_launcher_background">#{fill[0]:02X}{fill[1]:02X}{fill[2]:02X}</color>\n</resources>\n'
)
