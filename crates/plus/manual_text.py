import argparse, ctypes, io, os, subprocess, tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import fitz
from PIL import Image

ABOUT = """Writes Manual.txt beside Manual.pdf in each COPY (a folder with Play.exe): the text of every page of the manual,
with "=== printed page N" before it. Whoever answers the question box looks things up there.
It needs PyMuPDF, Pillow and Tesseract. The text belongs to the manual: never put it into git."""
WIDE, ACROSS, ENOUGH, BELOW_NORMAL, NO_WINDOW = 1.15, 2000, 40, 0x4000, 0x08000000
ONE_CORE = os.environ | {'OMP_THREAD_LIMIT': '1'}


def tesseract(picture):
    if picture.width < ACROSS:
        picture = picture.resize((ACROSS, picture.height * ACROSS // picture.width), Image.LANCZOS)
    held = io.BytesIO()
    picture.convert('L').save(held, 'PNG', compress_level=1, dpi=(300, 300))
    told = subprocess.run(['tesseract', 'stdin', 'stdout', '-l', 'eng'], input=held.getvalue(), capture_output=True, env=ONE_CORE, creationflags=NO_WINDOW)
    return told.stdout.decode('utf-8', 'replace')


def halves(width, height, is_whole):
    return [(0, 1)] if is_whole or width <= WIDE * height else [(0, 0.5), (0.5, 1)]


def of_folder(folder):
    files = sorted(one for one in folder.iterdir() if one.suffix.lower() in ('.jpg', '.jpeg', '.png'))
    return [lambda file=file: tesseract(Image.open(file)) for file in files]


def of_pdf(file, is_whole):
    def read(number, left, right):
        page = fitz.open(file)[number]
        room = page.rect
        part = fitz.Rect(room.x0 + room.width * left, room.y0, room.x0 + room.width * right, room.y1)
        text = page.get_text(clip=part)
        if len(text.split()) > ENOUGH:
            return text
        scale = ACROSS / part.width
        drawn = page.get_pixmap(matrix=fitz.Matrix(scale, scale), clip=part, colorspace=fitz.csGRAY)
        return tesseract(Image.frombytes('L', (drawn.width, drawn.height), drawn.samples))

    rooms = [(number, page.rect) for number, page in enumerate(fitz.open(file))]
    return [lambda number=number, half=half: read(number, *half) for number, room in rooms for half in halves(room.width, room.height, is_whole)]


def write(copy, jobs):
    known = copy / 'games' / (copy / 'game.txt').read_text(encoding='utf-8').strip() / 'window.toml'
    manual = tomllib.loads(known.read_text(encoding='utf-8')).get('manual', {}) if known.is_file() else {}
    folder, file, before = copy / 'Manual', copy / manual.get('file', 'Manual.pdf'), manual.get('before', 0)
    if not folder.is_dir() and not file.is_file():
        return print(copy.name, 'has no manual')
    pages = of_folder(folder) if folder.is_dir() else of_pdf(file, manual.get('whole', False))
    with ThreadPoolExecutor(jobs) as many:
        texts = list(many.map(lambda page: page(), pages))
    lines = []
    for number, text in enumerate(texts, 1 - before):
        kept = '\n'.join(line.strip() for line in text.splitlines() if line.strip())
        lines.append(f"=== {f'printed page {number}' if number > 0 else 'before printed page 1'}\n{kept}\n")
    (copy / 'Manual.txt').write_text('\n'.join(lines), encoding='utf-8', newline='\n')
    print(copy.name, len(texts), 'pages,', sum(map(len, texts)), 'letters', flush=True)


if __name__ == '__main__':
    args = argparse.ArgumentParser(description=ABOUT, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument('copies', nargs='+', type=Path)
    args.add_argument('--jobs', type=int, default=4)
    args = args.parse_args()
    kernel = ctypes.WinDLL('kernel32')
    kernel.SetPriorityClass(ctypes.c_void_p(-1), BELOW_NORMAL)
    for copy in args.copies:
        write(copy, args.jobs)
