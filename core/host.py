import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

from build import BIZHAWK, HERE, QUIET, File, Stopped, fetch

COMPILER = "1.91.1"
HOME = Path.home()
SOURCES = (
    ("Cargo.lock", 6379, "76821437d8a47e084e442c9d6fc4c85a3a05c3fe7c9713ae440dbcb6f16bf7bf"),
    ("Cargo.toml", 614, "2d8cbc02c4a6d86c28295a0e3de9161282ef1efc590cc53f9c91dc327399315f"),
    ("src/bin.rs", 1755, "30f3f3c0bdd514fa1117cb4f5f34a3c0576b36205214420b499f0161a031332b"),
    ("src/calling_convention_adapters.rs", 7521, "0821de03dd2dc0317a047b1028754fab60bf966869307d82d370689bf288cd85"),
    ("src/cinterface.rs", 14261, "6f1160baab1ba2f429e746e9fed8af081925d076c245f08354152e3cff8c6711"),
    ("src/context/Makefile", 51, "2c444f9171d05940138d76ac72ddd519b3e0066ef58f6499812fadc756dfcbdf"),
    ("src/context/interop.bin", 2088, "c3bf57a7d8597ef2254b3e2c35f66caf21b2521bb82c53e9abee73843fd2d437"),
    ("src/context/interop.s", 5426, "56ae171775d91570168e5b774895ba6cc1b6e7600a58572c1bcbaf10fa3cc3a3"),
    ("src/context/mod.rs", 5124, "fdd46ba98049e32cb85850d71e14cf537b9dcef962fba14de0b96b091c522a9f"),
    ("src/context/thunks.rs", 2783, "aa207aa68ad0e3eb0de915d9a213bb675d0b32279befe7acf9c467ebe78753c2"),
    ("src/elf.rs", 6901, "3b3db0d3c119cf6c460cbe563d4183e15624d460436af4ad959f0a1996dc88e8"),
    ("src/fs/empty_read.rs", 1083, "0ce65efb8bd4cb46bdea438a92030e83bca6dbe1218d01e626196f0d6cd299ce"),
    ("src/fs/mod.rs", 13146, "b0054daeeee6c504ebe1279241f1dfe5ec1b31fc4ca48ae0f2e4fa965bc3ee57"),
    ("src/fs/regular_file.rs", 3295, "15273f2a9a2a51b49f28321cedb2f2b92760f72e9e4350c9f28aac7cfc2a1164"),
    ("src/fs/sys_out.rs", 1237, "a363913a58dc5a05d0cfb8fbe5282730cea3b0c3ecf59268bfbfaa4f45bd83f1"),
    ("src/gdb.rs", 2649, "87d0c84506640ff48a955d76c80c5a89daa81871f6442754fdc3cc23121dac6c"),
    ("src/host.rs", 12035, "c3c74b5a340a7ccf2950034fcda5a78e32208688e80b858ed4939ce6640d8dfe"),
    ("src/lib.rs", 3054, "9f88f40794cea6382bbdce3b2698968de22c279a2c6c46cb84f5016bfe10472c"),
    ("src/memory_block/mod.rs", 27989, "9d5280f5cc8bf9f22f9c7da6bf4f2c8e4c8c359ee8dc36fb933a5f7c8a58d853"),
    ("src/memory_block/pageblock.rs", 1305, "ab1a768896449bce120c5cbe612301738b67c809b08f0f6096c1cbf1fbeef18c"),
    ("src/memory_block/pal.rs", 10970, "bf38e21948cbb28291204618e4ce6d3fba0f59ff203319aa1c265d48a2608db4"),
    ("src/memory_block/tests.rs", 16386, "543d24566f227bc92cddee369679be1e80436cbac8425ceb41c217fcf13b7173"),
    ("src/memory_block/tripguard.rs", 5225, "cc7202c1a3fd4747a10e5bc546c3c6aa12db27e34896b19a7ec97854088cdb13"),
    ("src/syscall_defs.rs", 18033, "398e7b3a46acce7573e60f4b2272c808320dce15d5ca5929d17e27c5ade6bf5e"),
    ("src/threading.rs", 9977, "741c53235460ba8d58878bc48c86c15b38841aaf20e3fc44e5f2de95dbfa9b33"),
)


def with_compiler(environment):
    found = subprocess.run(["rustc", "--version"], capture_output=True, text=True, creationflags=QUIET).stdout
    return environment if found.startswith(f"rustc {COMPILER} ") else environment | {"RUSTUP_TOOLCHAIN": COMPILER}


def main():
    parser = argparse.ArgumentParser(description=f"Builds waterboxhost.dll, the program that runs the core, from BizHawk's own source with the C runtime inside. Only a package for others needs it. Needs Rust {COMPILER} (rustup toolchain install {COMPILER}).")
    parser.add_argument("--work", type=Path, default=HERE / "work", help="the same folder as for build.py")
    parser.add_argument("--out", type=Path, default=HERE.parent / "store" / "core", help="folder for the finished file")
    options = parser.parse_args()
    work, out = options.work.resolve(), options.out.resolve()
    work.mkdir(parents=True, exist_ok=True)
    os.chdir(work)
    try:
        for name, size, sha256 in SOURCES:
            Path("get/host", name).parent.mkdir(parents=True, exist_ok=True)
            fetch(File(f"host/{name}", f"https://raw.githubusercontent.com/TASEmulators/BizHawk/{BIZHAWK}/waterbox/waterboxhost/{name}", size, sha256))
    except Stopped as stopped:
        sys.exit(f"\nSTOPPED. {stopped}\n\n{stopped.details}")
    shown = {work: "core", Path(os.environ.get("CARGO_HOME", HOME / ".cargo")): "cargo", Path(os.environ.get("RUSTUP_HOME", HOME / ".rustup")): "rustup"}
    flags = ["-C", "target-feature=+crt-static", "-C", "link-arg=/Brepro"] + [f"--remap-path-prefix={path}={name}" for path, name in shown.items()]
    environment = dict(os.environ, RUSTC_BOOTSTRAP="1", CARGO_TARGET_DIR=str(work / "host"), CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    environment.pop("RUSTFLAGS", None)
    done = subprocess.run(["cargo", "build", "--release", "--locked", "--manifest-path", str(work / "get/host/Cargo.toml")], env=with_compiler(environment), capture_output=True, text=True, errors="replace", creationflags=QUIET)
    if done.returncode:
        sys.exit(done.stderr[-4000:])
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(work / "host/release/waterboxhost.dll", out / "waterboxhost.dll")
    print(f"{out / 'waterboxhost.dll'}, {(out / 'waterboxhost.dll').stat().st_size} bytes")


if __name__ == "__main__":
    main()
