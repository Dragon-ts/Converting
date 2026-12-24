"""Generate the desktop and Android app icon from one vector-like drawing."""
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "apps" / "desktop" / "assets"
RES = ROOT / "apps" / "android" / "src" / "main" / "res"


def arrow(draw: ImageDraw.ImageDraw, points: list[tuple[int, int]], color: tuple[int, int, int, int]):
    """Draw a thick arrow shaft plus arrow head using a smooth 4x canvas."""
    draw.line(points, fill=color, width=112, joint="curve")
    radius = 56
    for x, y in points:
        draw.ellipse((x - radius, y - radius, x + radius, y + radius), fill=color)


def make_icon(size: int = 2048) -> Image.Image:
    # Work on a large canvas, then downsample for clean anti-aliased edges.
    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle((104, 104, size - 104, size - 104), radius=390, fill=255)

    # Subtle vertical gradient: bright top-left, deeper bottom-right.
    panel = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    pixels = panel.load()
    top = (38, 119, 146)
    bottom = (23, 76, 94)
    for y in range(140, size - 80):
        t = (y - 140) / (size - 220)
        row = tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)) + (255,)
        for x in range(104, size - 104):
            pixels[x, y] = row
    canvas.paste(panel, (0, 0), mask)

    draw = ImageDraw.Draw(canvas)
    white = (250, 255, 253, 255)
    # Conversion arrows: top points right, bottom points left.
    arrow(draw, [(480, 770), (1390, 770)], white)
    draw.polygon([(1300, 580), (1660, 770), (1300, 960)], fill=white)
    arrow(draw, [(1568, 1250), (658, 1250)], white)
    draw.polygon([(748, 1060), (388, 1250), (748, 1440)], fill=white)
    return canvas


def main() -> None:
    ASSETS.mkdir(parents=True, exist_ok=True)
    source = make_icon()
    master = source.resize((512, 512), Image.Resampling.LANCZOS)
    master.save(ASSETS / "icon.png")
    source.resize((256, 256), Image.Resampling.LANCZOS).save(
        ASSETS / "icon.ico",
        format="ICO",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )

    densities = {
        "mipmap-mdpi": 48,
        "mipmap-hdpi": 72,
        "mipmap-xhdpi": 96,
        "mipmap-xxhdpi": 144,
        "mipmap-xxxhdpi": 192,
    }
    for folder, px in densities.items():
        target = RES / folder
        target.mkdir(parents=True, exist_ok=True)
        source.resize((px, px), Image.Resampling.LANCZOS).save(target / "ic_launcher.png")


if __name__ == "__main__":
    main()
