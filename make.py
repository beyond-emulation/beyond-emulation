import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tomllib
import zipfile
from collections import defaultdict
from pathlib import Path, PurePosixPath

HERE = Path(__file__).resolve().parent
STORE = HERE / "store"
PORT = HERE / "target/release/port.exe"
CORE = ("dosbox.wbx", "recording.wbx", "waterboxhost.dll", "settings.conf", "blank.img")
CORE_SHA256 = "50a3cc592a2e7c91840addff727056a9bd5a3276429791ff5fe0eb809525547e"
DEEPEST = 6


def accepted(game):
    prints, names = defaultdict(set), {}
    for line in (HERE / "games" / game / "original.sha256").read_text(encoding="utf-8").splitlines():
        value, name = line.split("  ", 1)
        prints[name.upper()].add(value)
        names[name.upper()] = name
    return prints, names


def additions(game):
    told = HERE / "games" / game / "original.toml"
    return tomllib.loads(told.read_text(encoding="utf-8"))["add"] if told.is_file() else []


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
    added = additions(game)
    own = {one["file"].upper(): one["file"] for one in added if one.get("own")}
    if not place.exists():
        sys.exit(f"{place} does not exist.")
    copy = {name: content(entry) for name, entry in fitting(offered(place), {*prints, *own}).items()}
    missing = sorted(names[name] for name in prints if name not in copy)
    different = sorted(names[name] for name in prints if name in copy and hashlib.sha256(copy[name]).hexdigest() not in prints[name])
    if missing or different:
        print(f"{len(prints) - len(missing) - len(different)} of {len(prints)} files are the ones this program knows.")
        for word, some in (("Missing", missing), ("Different", different)):
            if some:
                print(f"{word}: {', '.join(some[:12])}{f' and {len(some) - 12} more' if len(some) > 12 else ''}")
        sys.exit("This copy is another edition or not complete. See docs/YOUR-COPY.md.")
    files = {names.get(name) or own[name]: data for name, data in copy.items()}
    for one in added:
        if "from" in one:
            files.setdefault(one["file"], files[one["from"]])
        elif "hex" in one:
            files[one["file"]] = bytes.fromhex(one["hex"])
    folder, half = STORE / "games" / game, STORE / "games" / f"{game}.half"
    shutil.rmtree(half, ignore_errors=True)
    for name in (one["folder"] for one in added if "folder" in one):
        (half / name).mkdir(parents=True)
    for name, data in files.items():
        to = half / name
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_bytes(data)
    if folder.exists():
        shutil.rmtree(folder)
    half.rename(folder)
    print(f"Your copy: all {len(prints)} files are right.")
    if kept := sorted(own[name] for name in own if name in copy):
        print(f"Taken along as it is in your copy: {', '.join(kept)}")


def step(words, what):
    print(f"\n{what}", flush=True)
    try:
        done = subprocess.run([str(word) for word in words], cwd=HERE)
    except FileNotFoundError:
        sys.exit(f"{words[0]} was not found. See docs/BUILDING.md.")
    if done.returncode:
        sys.exit(f"{what} failed.")


def blocked_here():
    try:
        import winreg

        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\CI\Policy") as policy:
            return winreg.QueryValueEx(policy, "VerifiedAndReputablePolicyState")[0] == 1
    except (ImportError, OSError):
        return False


def current_core():
    folder = STORE / "core"
    return all((folder / name).is_file() for name in CORE) and all(
        hashlib.sha256((folder / name).read_bytes()).hexdigest() == CORE_SHA256
        for name in ("dosbox.wbx", "recording.wbx")
    )


def build_core():
    folder = STORE / "core"
    # A saved moment identifies its core by this digest. Keep older copies
    # available to the installer even when updating the build in place.
    for name in ("dosbox.wbx", "recording.wbx"):
        path = folder / name
        if path.is_file():
            data = path.read_bytes()
            digest = hashlib.sha256(data).hexdigest()
            if digest != CORE_SHA256 and not (folder / f"{digest}.wbx").exists():
                (folder / f"{digest}.wbx").write_bytes(data)
    step([sys.executable, HERE / "core" / "build.py", "--out", folder], "The core: fetching its sources and building it")
    if not current_core():
        sys.exit("The built core differs from the one described in core/README.md.")


def main():
    parser = argparse.ArgumentParser(description="Builds a playable folder of one game from this repository and your own copy of the game.")
    parser.add_argument("game", nargs="?", choices=known_games())
    parser.add_argument("--copy", type=Path, help="your copy: its folder, or the zip file it came in")
    parser.add_argument("--to", type=Path, help="where the playable folder goes (default: made/GAME)")
    options = parser.parse_args()
    if not options.game:
        parser.print_help()
        print(f"\n{'type':14}{'for the game':36}{'your copy':12}playable folder")
        for game in known_games():
            title = tomllib.loads((HERE / "games" / game / "game.toml").read_text(encoding="utf-8"))["title"]
            print(f"{game:14}{title:36}{'taken' if (STORE / 'games' / game).is_dir() else 'not yet':12}{'made/' + game if (HERE / 'made' / game / 'Play.exe').is_file() else 'not yet'}")
        print(f"\nThe core: {'main-ai built' if current_core() else 'main-ai will be built at the next game'}")
        return
    if not PORT.is_file() and blocked_here():
        sys.exit("Smart App Control is on in this Windows. It blocks programs that were just built on this PC, so the build would stop halfway. See docs/BUILDING.md, the paragraph on Smart App Control.")
    if options.copy:
        take(options.game, options.copy)
    elif not (STORE / "games" / options.game).is_dir():
        sys.exit(f"Say where your own copy is: python make.py {options.game} --copy FOLDER")
    if not current_core():
        build_core()
    step(["cargo", "build", "--release", "--locked"], "The program")
    to = (options.to or HERE / "made" / options.game).resolve()
    step([PORT, "install", options.game, "--to", to], "The playable folder")
    print(f"\nDone. Start {to / 'Play.exe'}")


if __name__ == "__main__":
    main()
