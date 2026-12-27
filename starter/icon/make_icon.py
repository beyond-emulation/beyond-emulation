import argparse
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

FINE = 1024
SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
NIGHT, DEEP = (27, 52, 82), (10, 20, 35)
OUTER = [((512, 96), (556, 262), (772, 372), (772, 610)), ((772, 610), (772, 790), (654, 902), (512, 902)), ((512, 902), (370, 902), (252, 790), (252, 610)), ((252, 610), (252, 486), (318, 420), (352, 330)), ((352, 330), (384, 392), (398, 420), (430, 440)), ((430, 440), (418, 318), (440, 190), (512, 96))]
INNER = [((524, 452), (540, 556), (648, 606), (648, 716)), ((648, 716), (648, 810), (588, 862), (512, 862)), ((512, 862), (436, 862), (376, 810), (376, 716)), ((376, 716), (376, 640), (414, 604), (434, 552)), ((434, 552), (450, 590), (462, 604), (482, 616)), ((482, 616), (474, 552), (486, 496), (524, 452))]


def curve(pieces, steps=60):
    points = []
    for a, b, c, d in pieces:
        for step in range(steps):
            t = step / steps
            u = 1 - t
            points.append(tuple(u**3 * a[i] + 3 * u * u * t * b[i] + 3 * u * t * t * c[i] + t**3 * d[i] for i in (0, 1)))
    return points


def slope(top, bottom):
    ramp = Image.linear_gradient("L").resize((FINE, FINE))
    return Image.composite(Image.new("RGB", ramp.size, bottom), Image.new("RGB", ramp.size, top), ramp)


def shape(points):
    mask = Image.new("L", (FINE, FINE), 0)
    ImageDraw.Draw(mask).polygon(points, fill=255)
    return mask


def main():
    parser = argparse.ArgumentParser(description="Draws the icon of the program.")
    parser.add_argument("--out", type=Path, default=Path(__file__).resolve().parent / "flames.ico")
    options = parser.parse_args()
    plate = Image.new("L", (FINE, FINE), 0)
    ImageDraw.Draw(plate).rounded_rectangle((20, 20, FINE - 20, FINE - 20), 190, fill=255)
    picture = slope(NIGHT, DEEP)
    outer, inner = shape(curve(OUTER)), shape(curve(INNER))
    glow = ImageChops.multiply(outer.filter(ImageFilter.GaussianBlur(70)), Image.new("L", outer.size, 150))
    picture.paste(Image.new("RGB", picture.size, (232, 92, 30)), mask=glow)
    picture.paste(slope((255, 170, 48), (222, 62, 24)), mask=outer)
    picture.paste(slope((255, 246, 196), (255, 196, 64)), mask=inner)
    picture = picture.convert("RGBA")
    picture.putalpha(plate)
    drawn = [picture.resize((size, size), Image.LANCZOS) for size in SIZES]
    drawn[-1].save(options.out, sizes=[(size, size) for size in SIZES], append_images=drawn[:-1])
    print(options.out, options.out.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
