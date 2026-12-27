import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

COLUMNS, ROWS, FIRST = 16, 6, 32
WIDE, HIGH = 160, 192
FINE = 4
EM = 183
BASE = 146
SIDE = 4
STRONGER = 6


def letter(face, sign):
    advance = face.getlength("M")
    room = Image.new("L", (round(advance), HIGH * FINE), 0)
    ImageDraw.Draw(room).text((0, BASE * FINE), sign, font=face, fill=255, anchor="ls", stroke_width=STRONGER, stroke_fill=255)
    fitted = room.resize((WIDE - 2 * SIDE, HIGH), Image.LANCZOS)
    cell = Image.new("L", (WIDE, HIGH), 0)
    cell.paste(fitted, (SIDE, 0))
    return cell


def main():
    parser = argparse.ArgumentParser(description="Draws the sheet of letters for the panels from a free fixed-width typeface.")
    parser.add_argument("typeface", type=Path, help="DejaVuSansMono.ttf")
    parser.add_argument("--out", type=Path, default=Path(__file__).resolve().parent / "font.png")
    options = parser.parse_args()
    face = ImageFont.truetype(str(options.typeface), EM * FINE)
    strength = Image.new("L", (COLUMNS * WIDE, ROWS * HIGH), 0)
    for place in range(COLUMNS * ROWS - 1):
        strength.paste(letter(face, chr(FIRST + place)), (place % COLUMNS * WIDE, place // COLUMNS * HIGH))
    sheet = Image.new("LA", strength.size, 255)
    sheet.putalpha(strength)
    sheet.convert("RGBA").save(options.out, optimize=True)
    print(options.out, sheet.size, options.out.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
