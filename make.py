import argparse
import hashlib
import shutil
import subprocess
import sys
import zipfile
from collections import defaultdict
from pathlib import Path, PurePosixPath

HERE = Path(__file__).resolve().parent
STORE = HERE / "store"
CORE = ("dosbox.wbx", "waterboxhost.dll", "settings.conf", "blank.img")
DEEPEST = 6


def accepted(game):
    prints, names = defaultdict(set), {}
    for line in (HERE / "games" / game / "original.sha256").read_text(encoding="utf-8").splitlines():
        value, name = line.split("  ", 1)
        prints[name.upper()].add(value)
        names[name.upper()] = name
    return prints, names


def known_games():
    return sorted(path.parent.name for path in (HERE / "games").glob("*/original.sha256"))


def offered(place):
    if place.is_file() and place.suffix.lower() == ".zip":
        with zipfile.ZipFile(place) as archive:
            return {entry.filename.replace("\\", "/"): archive.read(entry) for entry in archive.infolist() if not entry.is_dir()}
    folder = place if place.is_dir() else place.parent
    found = (path for path in folder.rglob("*") if path.is_file() and len(path.relative_to(folder).parts) <= DEEPEST)
    return {path.relative_to(folder).as_posix(): path for path in found}


def content(entry):
    return entry if isinstance(entry, bytes) else entry.read_bytes()


def fitting(files, wanted):
    below = defaultdict(dict)
    for name, entry in files.items():
        parts = PurePosixPath(name).parts
        for depth in range(len(parts)):
            inner = "/".join(parts[depth:]).upper()
            if inner in wanted:
                below[parts[:depth]][inner] = entry
    return max(below.values(), key=len, default={})


def take(game, place):
    prints, names = accepted(game)
    if not place.exists():
        sys.exit(f"{place} does not exist.")
    copy = {name: content(entry) for name, entry in fitting(offered(place), prints).items()}
    missing = sorted(names[name] for name in prints if name not in copy)
    different = sorted(names[name] for name, data in copy.items() if hashlib.sha256(data).hexdigest() not in prints[name])
    if missing or different:
        print(f"{len(copy) - len(different)} of {len(prints)} files are the ones this program knows.")
        for word, some in (("Missing", missing), ("Different", different)):
            if some:
                print(f"{word}: {', '.join(some[:12])}{f' and {len(some) - 12} more' if len(some) > 12 else ''}")
        sys.exit("This copy is another edition or not complete. See docs/YOUR-COPY.md.")
    folder, half = STORE / "games" / game, STORE / "games" / f"{game}.half"
    shutil.rmtree(half, ignore_errors=True)
    for name, data in copy.items():
        to = half / names[name]
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_bytes(data)
    if folder.exists():
        shutil.rmtree(folder)
    half.rename(folder)
    print(f"Your copy: all {len(prints)} files are right.")


def step(words, what):
    print(f"\n{what}", flush=True)
    try:
        done = subprocess.run([str(word) for word in words], cwd=HERE)
    except FileNotFoundError:
        sys.exit(f"{words[0]} was not found. See docs/BUILDING.md.")
    if done.returncode:
        sys.exit(f"{what} failed.")


def missing_core():
    return [name for name in CORE if not (STORE / "core" / name).is_file()]


def main():
    parser = argparse.ArgumentParser(description="Builds a playable folder of one game from this repository and your own copy of the game.")
    parser.add_argument("game", nargs="?", choices=known_games())
    parser.add_argument("--copy", type=Path, help="your copy: its folder, or the zip file it came in")
    parser.add_argument("--to", type=Path, help="where the playable folder goes (default: made/GAME)")
    options = parser.parse_args()
    if not options.game:
        parser.print_help()
        print("\nGame          your copy        playable folder")
        for game in known_games():
            print(f"{game:14}{'taken' if (STORE / 'games' / game).is_dir() else 'not yet':17}{'made/' + game if (HERE / 'made' / game / 'Play.exe').is_file() else 'not yet'}")
        print(f"\nThe core: {'not built yet, made at the first game' if missing_core() else 'built'}")
        return
    if options.copy:
        take(options.game, options.copy)
    elif not (STORE / "games" / options.game).is_dir():
        sys.exit(f"Say where your own copy is: python make.py {options.game} --copy FOLDER")
    if missing_core():
        step([sys.executable, HERE / "core" / "build.py", "--out", STORE / "core"], "The core: fetching its sources and building it")
    step(["cargo", "build", "--release", "--locked"], "The program")
    to = (options.to or HERE / "made" / options.game).resolve()
    step([HERE / "target/release/port.exe", "install", options.game, "--to", to], "The playable folder")
    print(f"\nDone. Start {to / 'Play.exe'}")


if __name__ == "__main__":
    main()
