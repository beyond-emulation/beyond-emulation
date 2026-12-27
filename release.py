import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE / "starter"), str(HERE / "core")]
from host import with_compiler
from stamp import stamp

TITLE = "Flames of Freedom"
CORE = ("dosbox.wbx", "waterboxhost.dll", "settings.conf", "blank.img")
HOME = Path.home()
NOT_SOURCE = {".git", "target", "store", "made", "out", "work", "__pycache__"}
HIDDEN = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def build(manifest, target, words=()):
    shown = {HERE: "source", Path(os.environ.get("CARGO_HOME", HOME / ".cargo")): "cargo", Path(os.environ.get("RUSTUP_HOME", HOME / ".rustup")): "rustup", target: "build"}
    flags = ["-C", "target-feature=+crt-static", "-C", "link-arg=/Brepro"] + [f"--remap-path-prefix={path}={name}" for path, name in shown.items()]
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    environment.pop("RUSTFLAGS", None)
    done = subprocess.run(["cargo", "build", "--release", "--locked", "--manifest-path", str(manifest), *words], env=with_compiler(environment), capture_output=True, text=True, creationflags=HIDDEN)
    if done.returncode:
        sys.exit(done.stderr[-4000:])


def script(name, *words):
    done = subprocess.run([sys.executable, str(HERE / "core" / name), *map(str, words)], capture_output=True, text=True, errors="replace", creationflags=HIDDEN)
    if done.returncode:
        sys.exit(f"{name} failed.\n{done.stdout[-2000:]}\n{done.stderr[-4000:]}")


def source_file(to, core):
    script("build.py", "--source", to, "--out", core)
    with zipfile.ZipFile(to, "a", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(HERE.rglob("*")):
            inner = path.relative_to(HERE)
            if path.is_file() and not NOT_SOURCE & set(inner.parts):
                archive.write(path, f"beyond-emulation/{inner.as_posix()}")
        for path in sorted((HERE / "core/work/get/host").rglob("*")):
            if path.is_file():
                archive.write(path, f"waterboxhost/{path.relative_to(HERE / 'core/work/get/host').as_posix()}")


def main():
    parser = argparse.ArgumentParser(description="Builds the release from this repository and the built core: the package that asks for the player's own copy, and beside it the complete source that belongs to it.")
    parser.add_argument("--core", type=Path, default=HERE / "store" / "core", help="folder with " + ", ".join(CORE))
    parser.add_argument("--version", default="0.1.0")
    parser.add_argument("--out", type=Path, default=HERE / "target" / "release-files")
    parser.add_argument("--target", type=Path, default=HERE / "target")
    options = parser.parse_args()
    missing = [name for name in CORE if not (options.core / name).is_file()]
    if missing:
        sys.exit(f"{options.core}: {', '.join(missing)} missing. Build the core first: python core/build.py")
    script("host.py", "--out", options.core)
    options.out.mkdir(parents=True, exist_ok=True)
    source = options.out / f"beyond-emulation-v{options.version}-source.zip"
    source.unlink(missing_ok=True)
    with ThreadPoolExecutor() as pool:
        jobs = [
            pool.submit(build, HERE / "Cargo.toml", options.target / "program", ("--bin", "play")),
            pool.submit(build, HERE / "starter" / "Cargo.toml", options.target / "starter"),
            pool.submit(source_file, source, options.core),
        ]
        for job in jobs:
            job.result()
    folder = options.out / "folder"
    if folder.exists():
        shutil.rmtree(folder)
    game = folder / "Game"
    (game / "store" / "core").mkdir(parents=True)
    shutil.copyfile(options.target / "starter" / "release" / "flames-of-freedom.exe", folder / f"{TITLE}.exe")
    shutil.copyfile(options.target / "program" / "release" / "play.exe", game / "Play.exe")
    for program in (folder / f"{TITLE}.exe", game / "Play.exe"):
        stamp(program, HERE / "starter" / "icon" / "flames.ico", TITLE, options.version)
    for name in CORE:
        shutil.copyfile(options.core / name, game / "store" / "core" / name)
    (game / "core.txt").write_bytes(hashlib.sha256((options.core / CORE[0]).read_bytes()).hexdigest().encode())
    shutil.copytree(HERE / "games" / "flames", game / "games" / "flames", ignore=shutil.ignore_patterns("original.sha256"))
    (game / "game.txt").write_bytes(b"flames")
    for name in ("Start card.html", "recomplauncher.json"):
        shutil.copyfile(HERE / "starter" / name, folder / name)
    text = (HERE / "starter" / "Readme.txt").read_text(encoding="utf-8").replace("{version}", options.version).replace("{source}", source.name)
    (folder / "Readme.txt").write_bytes(text.replace("\r\n", "\n").replace("\n", "\r\n").encode("utf-8-sig"))
    licences = game / "Licences"
    shutil.copytree(HERE / "licences", licences)
    shutil.copyfile(HERE / "LICENSE", licences / "LICENSE.txt")
    shutil.copyfile(HERE / "THIRD-PARTY.md", licences / "THIRD-PARTY.md")
    out = options.out / f"FlamesOfFreedom-v{options.version}-Windows-x64.zip"
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(folder.rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(folder).as_posix())
    for path in (out, source):
        print(f"{path}  {path.stat().st_size} bytes  SHA-256 {hashlib.sha256(path.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    main()
