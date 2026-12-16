"""Generate assets/icon.ico (and icon.png) for MatrixRain from the glyph atlas.

Composition: dark rounded tile, a column of falling glyphs (faded ones above and below) and one
large glowing accent glyph in the middle.

Usage: python gen_icon.py <atlas.png> <out_icon.ico> <out_icon.png>
"""
import sys
from PIL import Image, ImageDraw, ImageFilter

SIZE = 256
TILE = 128
INSET = 32
GLYPH = 64
COLS = 8


def glyph_mask(atlas_alpha: Image.Image, index: int) -> Image.Image:
    x = (index % COLS) * TILE + INSET
    y = (index // COLS) * TILE + INSET
    return atlas_alpha.crop((x, y, x + GLYPH, y + GLYPH))


def main() -> None:
    atlas_path, ico_path, png_path = sys.argv[1], sys.argv[2], sys.argv[3]
    atlas = Image.open(atlas_path).convert("RGBA")
    alpha = atlas.split()[3]

    # Rounded dark tile.
    base = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    d = ImageDraw.Draw(base)
    d.rounded_rectangle([8, 8, SIZE - 8, SIZE - 8], radius=44, fill=(4, 10, 6, 255))
    d.rounded_rectangle([8, 8, SIZE - 8, SIZE - 8], radius=44, outline=(22, 70, 34, 255), width=5)

    def stamp(glyph_index: int, center, target_px: int, rgb, a: float) -> Image.Image:
        mask = glyph_mask(alpha, glyph_index).resize((target_px, target_px), Image.LANCZOS)
        layer = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
        m = mask.point(lambda v: int(v * a))
        colored = Image.new("RGBA", (target_px, target_px), (*rgb, 255))
        colored.putalpha(m)
        layer.paste(colored, (center[0] - target_px // 2, center[1] - target_px // 2), colored)
        return layer

    # Glow underneath the main glyph.
    glow_mask = glyph_mask(alpha, 32).resize((170, 170), Image.LANCZOS)
    glow = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    gcol = Image.new("RGBA", (170, 170), (90, 235, 130, 255))
    gcol.putalpha(glow_mask.point(lambda v: int(v * 0.85)))
    glow.paste(gcol, (SIZE // 2 - 85, SIZE // 2 - 85), gcol)
    glow = glow.filter(ImageFilter.GaussianBlur(14))
    base = Image.alpha_composite(base, glow)
    base = Image.alpha_composite(base, glow)

    # Faded column glyphs above and below the main glyph
    # (atlas order: ア=0, ツ=18, ネ=23, ミ=33, ロ=41, ン=44).
    for glyph_index, cy, a, rgb in [
        (23, 34, 0.22, (70, 170, 95)),
        (18, 62, 0.45, (80, 200, 110)),
        (0, 92, 0.7, (95, 225, 125)),
        (33, 196, 0.5, (80, 200, 110)),
        (18, 226, 0.22, (70, 170, 95)),
    ]:
        base = Image.alpha_composite(base, stamp(glyph_index, (SIZE // 2, cy), 40, rgb, a))

    # Main glyph.
    base = Image.alpha_composite(base, stamp(32, (SIZE // 2, SIZE // 2), 150, (190, 255, 210), 1.0))

    base.save(png_path)
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    base.save(ico_path, format="ICO", sizes=[(s, s) for s in sizes])
    print(f"wrote {png_path} and {ico_path}")


if __name__ == "__main__":
    main()
