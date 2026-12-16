"""Build the 55-glyph atlas for MatrixRain from the open-licensed M PLUS 1 Code font.

Glyphs are half-width katakana + digits, horizontally mirrored (as in the classic
Matrix rain look), rendered white with the shape in the alpha channel, on an 8 x 7 grid
of 128 px tiles with the 64 px glyph centred (32 px glow padding on every side).

Usage: python make_atlas.py <font.ttf> <out_atlas.png>
"""
import sys
from PIL import Image, ImageDraw, ImageFont

GLYPHS = list("アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン") + list("0123456789")
TILE = 128
INSET = 32
GLYPH = 64
COLS = 8
ROWS = 7
SUPERSAMPLE = 4


def render_glyph(font_path: str, ch: str) -> Image.Image:
    """White-on-transparent 64x64 glyph, fitted to the 64 px cell with a 2 px margin."""
    size = 256
    font = ImageFont.truetype(font_path, size)
    try:
        font.set_variation_by_axes([620])  # semi-bold; font supports 100..700
    except Exception:
        pass
    # Measure at the supersampled size, then scale the glyph to fit the cell.
    canvas = Image.new("L", (size * 2, size * 2), 0)
    d = ImageDraw.Draw(canvas)
    d.text((size, size), ch, fill=255, font=font, anchor="mm")
    bbox = canvas.getbbox()
    if bbox is None:
        return Image.new("L", (GLYPH, GLYPH), 0)
    crop = canvas.crop(bbox)
    fit = (GLYPH - 4) * SUPERSAMPLE
    scale = fit / max(crop.width, crop.height)
    w = max(1, round(crop.width * scale))
    h = max(1, round(crop.height * scale))
    glyph_hi = crop.resize((w, h), Image.LANCZOS)
    out_hi = Image.new("L", (GLYPH * SUPERSAMPLE, GLYPH * SUPERSAMPLE), 0)
    out_hi.paste(glyph_hi, ((GLYPH * SUPERSAMPLE - w) // 2, (GLYPH * SUPERSAMPLE - h) // 2))
    out = out_hi.resize((GLYPH, GLYPH), Image.LANCZOS)
    out = out.transpose(Image.FLIP_LEFT_RIGHT)
    return out


def main() -> None:
    font_path = sys.argv[1]
    out_path = sys.argv[2]
    assert len(GLYPHS) == 55, len(GLYPHS)
    alpha = Image.new("L", (COLS * TILE, ROWS * TILE), 0)
    for i, ch in enumerate(GLYPHS):
        g = render_glyph(font_path, ch)
        x = (i % COLS) * TILE + INSET
        y = (i // COLS) * TILE + INSET
        alpha.paste(g, (x, y))
    white = Image.new("L", alpha.size, 255)
    out = Image.merge("RGBA", [white, white, white, alpha])
    out.save(out_path)
    print(f"wrote {out_path} {out.size} glyphs={len(GLYPHS)}")


if __name__ == "__main__":
    main()
