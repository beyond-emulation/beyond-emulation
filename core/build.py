import argparse
import gzip
import hashlib
import os
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import time
import zipfile
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

HERE = Path(__file__).resolve().parent
PARALLEL = min(12, os.cpu_count() or 4)
QUIET = getattr(subprocess, "CREATE_NO_WINDOW", 0) | getattr(subprocess, "BELOW_NORMAL_PRIORITY_CLASS", 0)
SYSTEM = Path(os.environ.get("SystemRoot", "C:/Windows")) / "System32"
LONGEST_NAME = 90
LONGEST_PATH = 259
PATCHES = ("dosbox-x.patch", "core.patch", "without-dos-programs.patch")


@dataclass(frozen=True)
class File:
    name: str
    address: str
    size: int
    sha256: str
    unpacked: str = ""


@dataclass(frozen=True)
class Source:
    what: str
    version: str
    page: str
    licence: str
    files: tuple


def llvm(version, name, size, sha256, saved=""):
    return File(saved or name, f"https://github.com/llvm/llvm-project/releases/download/llvmorg-{version}/{name}", size, sha256)


def github(name, project, commit, size, sha256, unpacked):
    return File(name, f"https://codeload.github.com/{project}/tar.gz/{commit}", size, sha256, unpacked)


DOSBOX_X = "a1c8acb649eb224f92c78fdac580082a5aba8fce"
BESIDE_IT = "11b861aaeadba3df2c8ff29789f7255764334cc3"
JAFFAR = "847415121c3b06880d703dad0381fca9e92b21d3"
MUSL = "2063abc4e16c84218757b1db10d3cdf9f36ef3f8"
BIZHAWK = "beffd7807f71d9ac88af1ce429e1ebf76b1a57b6"
SOURCES = (
    Source("Compiler and linker, clang and lld", "LLVM 20.1.8", "https://github.com/llvm/llvm-project/releases/tag/llvmorg-20.1.8", "Apache-2.0 WITH LLVM-exception", (
        llvm("20.1.8", "clang%2Bllvm-20.1.8-x86_64-pc-windows-msvc.tar.xz", 939541912, "f229769f11d6a6edc8ada599c0cda964b7dee6ab1a08c6cf9dd7f513e85b107f", "llvm.tar.xz"),
    )),
    Source("C++ system libraries: compiler-rt, libunwind, libc++, libc++abi", "LLVM 18.1.8", "https://github.com/llvm/llvm-project/releases/tag/llvmorg-18.1.8", "Apache-2.0 WITH LLVM-exception", (
        llvm("18.1.8", "compiler-rt-18.1.8.src.tar.xz", 2469712, "e054e99a9c9240720616e927cb52363abbc8b4f1ef0286bad3df79ec8fdf892f"),
        llvm("18.1.8", "libunwind-18.1.8.src.tar.xz", 119316, "c31577d16978b0da0e472ef751f74893a5b459a7ea4a383b75f7ab93cf1e6877"),
        llvm("18.1.8", "libcxx-18.1.8.src.tar.xz", 4028732, "bdecf90be0072bc720fd5c9c8ab061cdb197edd0c8ad3e170dc3e6bfaa49f388"),
        llvm("18.1.8", "libcxxabi-18.1.8.src.tar.xz", 582748, "256c30d724eeb72713bc08ae1692f53aaf4ebe8a1d662c92bf59e69d6c53dce9"),
    )),
    Source("C system library, musl for the Waterbox", f"commit `{MUSL[:7]}`", f"https://github.com/nattthebear/musl/tree/{MUSL}", "MIT", (
        github("musl.tar.gz", "nattthebear/musl", MUSL, 1051898, "4f6e6f7b534360e21f746283d470f4029da3132d05cfb1f2103927992a873e86", "005b53f20a462926a9b114e6db44e52b99ab00f0fab31e91dcfa770cd13e3cb9"),
    )),
    Source("The emulator, DOSBox-X, branch main-ai", f"commit `{DOSBOX_X[:7]}`", f"https://github.com/joncampbell123/dosbox-x/tree/{DOSBOX_X}", "GPL-2.0-or-later", (
        github("dosbox-x.tar.gz", "joncampbell123/dosbox-x", DOSBOX_X, 138982485, "5dd4a90c1c3837154caf793d5fadeb60dfe78fef3e725c8c5e50824902949aac", "3e394b95ac55ff1d4e1d18c54758b1efc2a14bc4384ed49929cc1ead866d4a90"),
    )),
    Source("SDL2 and libco, the copies beside BizHawk's DOSBox-X (`third_party`)", f"commit `{BESIDE_IT[:7]}`", f"https://github.com/TASEmulators/dosbox-x/tree/{BESIDE_IT}", "Zlib (SDL2), public domain (libco)", (
        github("beside.tar.gz", "TASEmulators/dosbox-x", BESIDE_IT, 125017381, "d7b34791d4a92849be519bb1d29aa142db2a29eb2ad6a9b5354f1dcbc88f9aba", "69f5d1fb0ed41b1d59e7bc7d34f40d48278cfa6a48a1468d9665763fa3d3241e"),
    )),
    Source("jaffarCommon, headers", f"commit `{JAFFAR[:7]}`", f"https://github.com/SergioMartin86/jaffarCommon/tree/{JAFFAR}", "MIT", (
        github("jaffar.tar.gz", "SergioMartin86/jaffarCommon", JAFFAR, 26091002, "443a026c66cca0e5b1cf13c3d5fafeb7764b951899edebc42ba0dc31358ab633", "b6669dae1633bde9194b1712e43d9026bb9b201766996dd9f18e976ff512f69b"),
    )),
    Source("The guest side of the Waterbox, its host program `waterboxhost.dll` and the base settings, from BizHawk", f"commit `{BIZHAWK[:7]}`", f"https://github.com/TASEmulators/BizHawk/tree/{BIZHAWK}", "MIT", tuple(
        File(name.rsplit("/", 1)[1], f"https://raw.githubusercontent.com/TASEmulators/BizHawk/{BIZHAWK}/{name}", size, sha256) for name, size, sha256 in (
            ("waterbox/dosbox/Makefile", 21992, "233529dfc0227b959e0edbd1c3dea3b70aed8f9b58c32da20189c1310d2b3650"),
            ("waterbox/dosbox/bizhawk.cpp", 15910, "cc3b91d6e3767e303bd635c61cf60b471df6549d44117c36134edb92b3af025f"),
            ("waterbox/dosbox/bizhawk.hpp", 1054, "cf989533d22e6da1bf95a25dd03d7595f084532feea4014694608300abbb5667"),
            ("waterbox/emulibc/emulibc.c", 2529, "4b86754f2c5d8ebe759efa90f9e74a985098492ad011bfe197ba23a93e1173fd"),
            ("waterbox/emulibc/emulibc.h", 2644, "90eadc83d089550dfbbfe012839ba5804cbe46628c3264b0b7bbea1b0ccabb89"),
            ("waterbox/emulibc/waterboxcore.h", 995, "e7e8919e825fcc243af88d5ccfa127a10dae38a2aa3c7275524005048f27e2f9"),
            ("waterbox/linkscript.T", 10335, "3a5f16e86596f0bb4b254b0fa0c4ba68effbf8a438ef34bbfbe7b179692cd536"),
            ("Assets/dll/waterboxhost.dll", 406016, "e8e47426941a710c7ceea98fb0833b8387de1952f54ca0fa40001cd494507cee"),
            ("src/BizHawk.Emulation.Cores/Resources/dosbox-x.base.conf", 230933, "d152f9e4bdc51239ae69f1d1bf51d9ef4e16a34e6621f201cfdb1d939a568271"),
        )
    )),
)
NEVER_READ = ("include/gmock", "src/builtin", "src/hardware/RetroWaveLib", "src/libs/decoders/internal", "src/libs/fluidsynth", "src/libs/libchdr/lzma", "src/libs/libchdr/zstd")
GUEST = {"Makefile": "dosbox", "bizhawk.cpp": "dosbox", "bizhawk.hpp": "dosbox", "emulibc.c": "emulibc", "emulibc.h": "emulibc", "waterboxcore.h": "emulibc", "linkscript.T": "."}

MACHINE = ["--target=x86_64-unknown-linux-gnu", "-mcmodel=large", "-mstack-protector-guard=global", "-fno-pic", "-fno-pie", "-fcf-protection=none"]
CXX = "sys/include/c++/v1"
LIBRARY = [*MACHINE, "--sysroot=sys", "-nostdlibinc", "-isystem", "sys/include", "-w", "-O3", "-DNDEBUG"]
LIBRARY_CXX = [*LIBRARY, "-nostdinc++", "-fno-use-cxa-atexit", "-fvisibility-inlines-hidden", "-ffunction-sections", "-fdata-sections", "-D_LIBCPP_HAS_NO_PRAGMA_SYSTEM_HEADER", "-D__STDC_CONSTANT_MACROS", "-D__STDC_FORMAT_MACROS", "-D__STDC_LIMIT_MACROS"]
UNWIND = [*LIBRARY, "-ffunction-sections", "-fdata-sections", "-funwind-tables", "-D_DEBUG", "-UNDEBUG", "-D_LIBUNWIND_IS_NATIVE_ONLY", "-D_LIBUNWIND_IS_BAREMETAL", "-Ilib/unwind/include"]
BUILTINS = [*LIBRARY, "-DVISIBILITY_HIDDEN", "-DCOMPILER_RT_HAS_FLOAT16", "-fno-lto", "-std=c11", "-fno-builtin", "-fvisibility=hidden", "-fomit-frame-pointer"]
CXX_UNITS = """algorithm any bind call_once charconv chrono error_category exception filesystem/filesystem_clock filesystem/filesystem_error filesystem/path functional hash
legacy_pointer_safety memory memory_resource new_handler new_helpers optional print random_shuffle ryu/d2fixed ryu/d2s ryu/f2s stdexcept string system_error typeinfo valarray variant
vector verbose_abort atomic barrier condition_variable_destructor condition_variable future mutex_destructor mutex shared_mutex thread fstream ios ios.instantiations iostream locale
ostream regex strstream filesystem/directory_entry filesystem/directory_iterator filesystem/operations""".split()
CXXABI_UNITS = """cxa_aux_runtime cxa_default_handlers cxa_demangle cxa_exception_storage cxa_guard cxa_handlers cxa_vector cxa_virtual stdlib_exception stdlib_stdexcept
stdlib_typeinfo abort_message fallback_malloc private_typeinfo stdlib_new_delete cxa_exception cxa_personality cxa_thread_atexit""".split()
UNWIND_UNITS = "libunwind.cpp Unwind-EHABI.cpp Unwind-seh.cpp UnwindLevel1.c UnwindLevel1-gcc-ext.c Unwind-sjlj.c Unwind-wasm.c UnwindRegistersRestore.S UnwindRegistersSave.S".split()
BUILTIN_UNITS = """absvdi2 absvsi2 absvti2 adddf3 addsf3 addvdi3 addvsi3 addvti3 apple_versioning ashldi3 ashlti3 ashrdi3 ashrti3 bswapdi2 bswapsi2 clzdi2 clzsi2 clzti2 cmpdi2 cmpti2
comparedf2 comparesf2 ctzdi2 ctzsi2 ctzti2 divdc3 divdf3 divdi3 divmoddi4 divmodsi4 divmodti4 divsc3 divsf3 divsi3 divti3 extendsfdf2 extendhfsf2 ffsdi2 ffssi2 ffsti2 fixdfdi fixdfsi
fixdfti fixsfdi fixsfsi fixsfti fixunsdfdi fixunsdfsi fixunsdfti fixunssfdi fixunssfsi fixunssfti floatsidf floatsisf floattidf floattisf floatunsidf floatunsisf floatuntidf floatuntisf
int_util lshrdi3 lshrti3 moddi3 modsi3 modti3 muldc3 muldf3 muldi3 mulodi4 mulosi4 muloti4 mulsc3 mulsf3 multi3 mulvdi3 mulvsi3 mulvti3 negdf2 negdi2 negsf2 negti2 negvdi2 negvsi2 negvti2
os_version_check paritydi2 paritysi2 parityti2 popcountdi2 popcountsi2 popcountti2 powidf2 powisf2 subdf3 subsf3 subvdi3 subvsi3 subvti3 trampoline_setup truncdfhf2 truncdfsf2 truncsfhf2
ucmpdi2 ucmpti2 udivdi3 udivmoddi4 udivmodsi4 udivmodti4 udivsi3 udivti3 umoddi3 umodsi3 umodti3 gcc_personality_v0 clear_cache addtf3 comparetf2 divtc3 divtf3 extenddftf2 extendhftf2
extendsftf2 fixtfdi fixtfsi fixtfti fixunstfdi fixunstfsi fixunstfti floatditf floatsitf floattitf floatunditf floatunsitf floatuntitf multc3 multf3 powitf2 subtf3 trunctfdf2 trunctfhf2
trunctfsf2 cpu_model/x86 i386/fp_mode x86_64/floatdidf x86_64/floatdisf x86_64/floatundidf.S x86_64/floatundisf.S divxc3 extendxftf2 fixxfdi fixxfti fixunsxfdi fixunsxfsi fixunsxfti
floattixf floatuntixf mulxc3 powixf2 trunctfxf2 x86_64/floatdixf x86_64/floatundixf.S truncdfbf2 truncsfbf2""".split()
CXX_SETTINGS = {"_LIBCPP_ABI_VERSION": "1", "_LIBCPP_ABI_NAMESPACE": "__1", "_LIBCPP_HAS_MUSL_LIBC": "", "_LIBCPP_HAS_NO_VENDOR_AVAILABILITY_ANNOTATIONS": "", "_LIBCPP_HAS_NO_RANDOM_DEVICE": "",
                "_LIBCPP_HAS_NO_TIME_ZONE_DATABASE": "", "_LIBCPP_PSTL_CPU_BACKEND_THREAD": "", "_LIBCPP_HARDENING_MODE_DEFAULT": "2"}
NEWER_UNITS = """src/ints/bios_int13.cpp src/ints/imagedisk_d88.cpp src/ints/imagedisk_emptydrive.cpp src/ints/imagedisk_int13.cpp src/ints/imagedisk_msdosblockdev.cpp src/ints/imagedisk_nfd.cpp
src/ints/imagedisk_teledisk.cpp src/ints/imagedisk_vfd.cpp src/dos/dos_utf8names.cpp src/fpu/fpu_float80.cpp src/fpu/fpu_helpers.cpp src/hardware/vga_s3d.cpp src/hardware/cqm.c
src/hardware/pas.cpp src/hardware/cs4231.cpp src/hardware/emu8k.cpp src/hardware/wss.cpp src/hardware/mic_input_win32.cpp src/builtin/ipspatch.cpp src/builtin/ipsmake.cpp
src/cpu/amd3dnow.cpp src/cpu/core_kvm.cpp src/cpu/core_long.cpp src/cpu/core_v20.cpp src/cpu/core_z80.cpp src/cpu/cpu_state.cpp src/cpu/media_insn.cpp src/cpu/perf_jit.cpp
src/cpu/sse4.cpp src/cpu/sse_fp.cpp src/cpu/weitek.cpp src/fpu/fpu_soft80.cpp
src/hardware/ac97.cpp src/hardware/ahci.cpp src/hardware/apic.cpp src/hardware/aspi.cpp src/hardware/audiopci.cpp src/hardware/dosnet.cpp src/hardware/emu10k1.cpp
src/hardware/hdaudio.cpp src/hardware/hpet.cpp src/hardware/mic_input.cpp src/hardware/ndis.cpp src/hardware/odi.cpp src/hardware/pasdrv.cpp src/hardware/pc88.cpp
src/hardware/pc88_dosbox.cpp src/hardware/pktdrv.cpp src/hardware/rtl8139.cpp src/hardware/sb16_csp.cpp src/hardware/scsi.cpp src/hardware/usb.cpp src/hardware/usb_ehci.cpp
src/hardware/usb_ohci.cpp src/hardware/usb_tablet.cpp src/hardware/usb_uhci.cpp src/hardware/usb_xhci.cpp src/hardware/vga_mach8.cpp
src/hardware/voodoo_d3d.cpp src/hardware/voodoo_d3d11.cpp src/hardware/voodoo_vulkan.cpp
src/ints/pc98_n88basic.cpp src/ints/pc98_n88basic_con.cpp src/ints/pc98_n88basic_disk.cpp src/ints/pc98_n88basic_num.cpp src/ints/pc98_n88basic_snd.cpp""".split()
OUR_SETTINGS = """[sdl]
output=surface
waitonerror=false
[render]
scaler=none
[dosbox]
machine=svga_s3
memsize=4
memsizekb=0
synchronize time=false
[cpu]
core=normal
cputype=386
cycles=fixed 6000
[joystick]
joysticktype=none
"""
ABOUT_THE_SOURCE = """The complete source of the core, dosbox.wbx, as it was compiled:
{size} bytes, SHA-256 {sha256}

core           DOSBox-X and what is built into it, with all changes in it
lib            its system libraries; sys holds their headers, made from lib by build.py
commands.txt   every command that was run, in this order; the last one joins the parts that link.txt names
settings.conf  the settings the core starts with
build.py       does all of it by itself: it fetches the public sources, puts in the three patches, leaves out what left-out.txt names, and compiles

To run commands.txt in this folder, make an empty folder obj and a folder clang with bin/clang.exe, bin/ld.lld.exe and lib/clang/20/include of LLVM 20.1.8 for Windows.

The core as a whole is under version 3 of the GNU General Public License. The licences of its parts stand in their files and in the folder licences of the repository.
"""


class Stopped(Exception):
    def __init__(self, advice, details=""):
        super().__init__(advice)
        self.details = details


def table():
    print("| What | Version | Where from | Licence |\n|---|---|---|---|")
    for source in SOURCES:
        print(f"| {source.what} | {source.version} | {source.page} | {source.licence} |")


def right(path, file):
    with path.open("rb") as handle:
        if hashlib.file_digest(handle, "sha256").hexdigest() == file.sha256:
            return True
    if not file.unpacked:
        return False
    try:
        with gzip.open(path) as handle:
            return hashlib.file_digest(handle, "sha256").hexdigest() == file.unpacked
    except (OSError, EOFError):
        return False


def fetch(file):
    to = Path("get", file.name)
    if to.is_file() and right(to, file):
        return
    half = Path(f"{to}.part")
    half.unlink(missing_ok=True)
    curl = SYSTEM / "curl.exe"
    done = subprocess.run([str(curl if curl.is_file() else "curl"), "--location", "--fail", "--silent", "--show-error", "--retry", "5", "--output", str(half), file.address], capture_output=True, creationflags=QUIET)
    if done.returncode:
        raise Stopped("A source could not be fetched. Check the internet connection and start again; what is already here is kept.", f"{file.address}\n{done.stderr.decode(errors='replace')}")
    if not right(half, file):
        raise Stopped("A fetched source is not the file this build expects. Start again; if it happens twice, the source has changed at its place and this build has to be renewed.", f"{file.address}\n{half.stat().st_size} bytes, expected {file.size}, SHA-256 {file.sha256}")
    half.replace(to)


def left_out():
    return (HERE / "left-out.txt").read_text(encoding="utf-8").split()


def unpack(name, folder, wanted, without=()):
    with tarfile.open(Path("get", name)) as archive:
        for entry in archive:
            inner = entry.name.partition("/")[2]
            if entry.isfile() and re.match(wanted, inner) and inner not in without:
                to = Path(folder, inner)
                to.parent.mkdir(parents=True, exist_ok=True)
                with archive.extractfile(entry) as given, to.open("wb") as kept:
                    shutil.copyfileobj(given, kept, 1 << 20)


def lines_of(data):
    return re.findall(rb"[^\n]*\n|[^\n]+", data)


def read_patch(path):
    lines = path.read_bytes().split(b"\n")
    files, at = [], 0
    while at < len(lines):
        if lines[at].startswith(b"--- "):
            old, new = (None if line[4:] == b"/dev/null" else line[6:].decode() for line in lines[at:at + 2])
            files.append((old, new, []))
            at += 2
            continue
        spot = re.match(rb"@@ -(\d+)(?:,(\d+))? \+\d+(?:,(\d+))? @@", lines[at])
        at += 1
        if not spot:
            continue
        sizes = [int(size) if size else 1 for size in spot.groups()[1:]]
        before, after = [], []
        while len(before) < sizes[0] or len(after) < sizes[1] or lines[at].startswith(b"\\"):
            kind, text = lines[at][:1], lines[at][1:] + b"\n"
            for side, kinds in ((before, b" -"), (after, b" +")):
                if kind == b"\\" and last in kinds:
                    side[-1] = side[-1].removesuffix(b"\n")
                elif kind != b"\\" and kind in kinds:
                    side.append(text)
            last = kind
            at += 1
        files[-1][2].append((int(spot[1]) - bool(before), before, after))
    if len(files) != sum(line.startswith(b"diff --git ") for line in lines):
        raise Stopped(f"{path.name} holds a kind of change this script cannot make.")
    return files


def apply(patch, tree):
    for old, new, pieces in read_patch(patch):
        path = Path(tree, new or old)
        if not new:
            path.unlink()
            continue
        lines, result, taken = lines_of(path.read_bytes()) if old else [], [], 0
        for start, before, after in pieces:
            if lines[start:start + len(before)] != before:
                raise Stopped(f"{patch.name} does not fit the source it belongs to. Fetch this repository again; the file may have been changed on the way.", f"{new}, line {start + 1}")
            result += lines[taken:start] + after
            taken = start + len(before)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"".join(result + lines[taken:]))


def run(words):
    keep = {name: os.environ[name] for name in ("SystemRoot", "TEMP", "TMP") if name in os.environ}
    return subprocess.run(words, executable=Path(words[0]).resolve(), capture_output=True, creationflags=QUIET, env=keep)


def compile_all(units):
    jobs = [["clang/bin/clang.exe", *flags, "-c", source, "-o", f"obj/{number:04}-{Path(source).name}.o"] for number, (flags, source) in enumerate(units, len(list(Path("obj").iterdir())))]
    with open("commands.txt", "a", encoding="utf-8") as log:
        log.writelines(subprocess.list2cmdline(job) + "\n" for job in jobs)
    with ThreadPoolExecutor(PARALLEL) as pool:
        try:
            for job, done in zip(jobs, pool.map(run, jobs)):
                if done.returncode:
                    raise Stopped("A part of the core could not be compiled. Delete the work folder and start again; if it happens again, send us the lines below.", subprocess.list2cmdline(job) + "\n" + (done.stdout + done.stderr).decode(errors="replace")[:6000])
        except BaseException:
            pool.shutdown(cancel_futures=True)
            raise
    return [job[-1] for job in jobs]


def guarded(name, text):
    return f"#if defined(__NEED_{name}) && !defined(__DEFINED_{name})\n{text}\n#define __DEFINED_{name}\n#endif\n"


def write(path, text):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def text_of(path):
    return Path(path).read_text(encoding="utf-8")


def leave_out():
    for name in NEVER_READ:
        shutil.rmtree(Path("core", name), ignore_errors=True)
    fonts = Path("core/include/jfont.h")
    fonts.write_bytes(re.sub(rb"#ifdef INCJFONT\r?\n.*?\n#endif\r?\n", b"", fonts.read_bytes(), flags=re.S))


def headers():
    shutil.copytree("lib/musl/include", "sys/include")
    for kind in ("generic", "waterbox"):
        shutil.copytree(f"lib/musl/arch/{kind}/bits", "sys/include/bits", dirs_exist_ok=True)
    types = text_of("lib/musl/arch/waterbox/bits/alltypes.h.in") + text_of("lib/musl/include/alltypes.h.in")
    types = re.sub(r"^TYPEDEF (.*) ([^ ]*);$", lambda found: guarded(found[2], f"typedef {found[1]} {found[2]};"), types, flags=re.M)
    types = re.sub(r"^(STRUCT|UNION)\s+(\w+) (.*);$", lambda found: guarded(f"{found[1].lower()}_{found[2]}", f"{found[1].lower()} {found[2]} {found[3]};"), types, flags=re.M)
    write("sys/include/bits/alltypes.h", types)
    calls = text_of("lib/musl/arch/waterbox/bits/syscall.h.in")
    write("sys/include/bits/syscall.h", calls + calls.replace("__NR_", "SYS_"))
    write("sys/include/linux/futex.h", "#define FUTEX_WAIT_PRIVATE 128\n#define FUTEX_WAKE_PRIVATE 129\n")
    write("sys/include/linux/serial.h", "#define ASYNC_LOW_LATENCY 8192\nstruct serial_struct { int type, line, port, irq, flags, rest[13]; };\nstruct serial_icounter_struct { int cts, dsr, rng, dcd, rest[16]; };\n")
    write("sys/musl/version.h", f'#define VERSION "{text_of("lib/musl/VERSION").strip()}-waterbox"\n')
    shutil.copytree("lib/unwind/include", "sys/include", dirs_exist_ok=True)
    shutil.copytree("lib/cxx/include", CXX)
    shutil.copytree("lib/cxxabi/include", CXX, dirs_exist_ok=True)
    shutil.copyfile("lib/cxx/vendor/llvm/default_assertion_handler.in", f"{CXX}/__assertion_handler")
    site = re.sub(r"#cmakedefine (\w+).*", lambda found: f"#define {found[1]} {CXX_SETTINGS[found[1]]}".strip() if found[1] in CXX_SETTINGS else f"/* #undef {found[1]} */", text_of("lib/cxx/include/__config_site.in"))
    write(f"{CXX}/__config_site", re.sub(r"@\w+@", "", site))


def musl_units():
    chosen = {}
    for folder in [*sorted(Path("lib/musl/src").iterdir()), Path("lib/musl/crt")]:
        for path in sorted(folder.glob("*.c"), key=lambda path: path.name.lower()):
            chosen[folder.name, path.stem] = path
        for path in sorted((folder / "waterbox").glob("*"), key=lambda path: path.name.lower()):
            if path.suffix in (".c", ".s", ".S"):
                chosen[folder.name, path.stem] = path
    flags = [*MACHINE, "-Os", "-std=c99", "-ffreestanding", "-nostdinc", "-D_XOPEN_SOURCE=700", "-fvisibility=hidden", "-fno-stack-protector", "-fno-builtin", "-w",
             "-Ilib/musl/arch/waterbox", "-Ilib/musl/arch/generic", "-Isys/musl", "-Ilib/musl/src/include", "-Ilib/musl/src/internal", "-Isys/include"]
    return {key: (flags + ["-DCRT"] * (key[0] == "crt"), path.as_posix()) for key, path in chosen.items()}


def libraries():
    musl = musl_units()
    cxx = [*LIBRARY_CXX, "-std=c++23", "-faligned-allocation", "-fvisibility=hidden", "-DLIBCXX_BUILDING_LIBCXXABI", "-D_LIBCPP_BUILDING_LIBRARY",
           "-D_LIBCPP_REMOVE_TRANSITIVE_INCLUDES", "-Ilib/cxx/src", f"-I{CXX}", "-Ilib/cxxabi/include"]
    cxxabi = [*LIBRARY_CXX, "-std=c++23", "-fstrict-aliasing", "-funwind-tables", "-D_DEBUG", "-UNDEBUG", "-DLIBCXXABI_BAREMETAL", "-DLIBCXXABI_SILENT_TERMINATE", "-DLIBCXX_BUILDING_LIBCXXABI",
              "-D_LIBCPP_BUILDING_LIBRARY", "-D_LIBCXXABI_BUILDING_LIBRARY", "-Ilib/unwind/include", "-Ilib/cxx/src", f"-I{CXX}", "-Ilib/cxxabi/include"]
    unwind = {".cpp": ["-nostdinc++", "-fno-use-cxa-atexit", "-fvisibility-inlines-hidden", "-std=c++17", "-fno-rtti", "-fstrict-aliasing", "-fno-exceptions"], ".c": ["-std=c99"], ".S": []}
    units = [(cxx, f"lib/cxx/src/{name}.cpp") for name in CXX_UNITS] + [(cxxabi, f"lib/cxxabi/src/{name}.cpp") for name in CXXABI_UNITS]
    units += [(UNWIND + unwind[Path(name).suffix], f"lib/unwind/src/{name}") for name in UNWIND_UNITS]
    units += [unit for key, unit in musl.items() if key[0] != "crt"]
    units += [(BUILTINS, f"lib/rt/lib/builtins/{name}" + ("" if name.endswith(".S") else ".c")) for name in BUILTIN_UNITS]
    made = compile_all(units + [musl["crt", name] for name in ("crt1", "crti", "crtn")])
    return made[-3:], made[:-3]


def place(name):
    if name != "dosbox-x" and not name.startswith("dosbox-x/"):
        return f"core/waterbox/dosbox/{name}".removesuffix("/.")
    inner = name.removeprefix("dosbox-x").strip("/")
    ours = "src/allthing/" + inner.removeprefix("third_party/")
    return f"core/{ours if inner.startswith('third_party/') and Path('core', ours).is_file() else inner}".rstrip("/")


def core_units():
    recipe = re.sub(r"\\\s*\n", " ", text_of("core/waterbox/dosbox/Makefile"))
    first, *listed = re.search(r"^SRCS\s*=(.*)$", recipe, re.M)[1].split()
    flags = [f"-I{place(flag[2:])}" if flag.startswith("-I") else flag for flag in re.search(r"^CCFLAGS\s*:=(.*)$", recipe, re.M)[1].split()]
    common = [*MACHINE, "--sysroot=sys", "-fvisibility=hidden", "-O3", "-flto", "-DNDEBUG", "-Icore/waterbox/emulibc", *flags, "-Icore/src/cpu"]
    cxx = ["-std=c++20", "-nostdinc++", "-isystem", CXX, "-fno-use-cxa-atexit", "-fvisibility-inlines-hidden"]
    added = [f"core/{new}" for old, new, _ in read_patch(HERE / "core.patch") if not old and new.endswith(".cpp")]
    ours = [path.as_posix() for path in sorted(Path("core/src/allthing/").glob("*.cpp")) if path.as_posix() not in added]
    units = [place(first), *added, *map(place, listed), "core/waterbox/emulibc/emulibc.c", *ours, *(f"core/{name}" for name in NEWER_UNITS)]
    without = {f"core/{name}" for name in left_out()}
    return [(common + (cxx if unit.endswith((".cpp", ".cxx")) else ["-std=gnu17"]), unit) for unit in units if unit not in without]


def link(start, units, library):
    begin, first, end = start
    words = ["-static", "--eh-frame-hdr", "--error-limit=0", "-z", "max-page-size=65536", "-O2", "-T", "core/waterbox/linkscript.T", "-o", "dosbox.wbx", begin, first, *units, "--start-lib", *library, "--end-lib", end]
    write("link.txt", "\n".join(words) + "\n")
    with open("commands.txt", "a", encoding="utf-8") as log:
        log.write("clang/bin/ld.lld.exe @link.txt\n")
    done = run(["clang/bin/ld.lld.exe", "@link.txt"])
    if done.returncode:
        raise Stopped("The parts could not be joined into the core. Close other programs, so that more memory is free, and start again.", (done.stdout + done.stderr).decode(errors="replace")[:6000])


def settings():
    base = [line for line in Path("get/dosbox-x.base.conf").read_bytes().splitlines() if line.strip() and not line.startswith(b"#")]
    return b"\n".join(base) + b"\n" + OUR_SETTINGS.encode()


def blank_disk():
    source = Path("core/src/dos/dos_programs.cpp").read_bytes()

    def bytes_of(name):
        listed = re.search(name + rb"\[\d*\] = \{(.*?)\};", source, re.S)[1]
        return bytearray(int(value, 16) for value in re.findall(rb"0x([0-9A-Fa-f]{2})", re.sub(rb"//[^\n]*", b"", listed)))

    cylinders, heads, sectors, hidden, table_size = 615, 4, 17, 17, 164
    size = cylinders * heads * sectors - hidden
    last, turn = divmod(hidden + size - 1, heads * sectors)
    disk = bytearray(93200)
    disk[:512] = bytes_of(b"freedos_mbr")
    struct.pack_into("<8BII", disk, 0x1BE, 0x80, 1, 1, 0, 4, turn // sectors, turn % sectors + 1 | last >> 2 & 0xC0, last & 0xFF, hidden, size)
    boot = bytes_of(b"this_is_not_a_bootable_partition")
    boot[:62] = struct.pack("<3s8sHBHBHHBHHHIIBBBI11s8s", b"\xeb\x3c\x90", b"MSDOS5.0", 512, 1, 1, 2, 512, size, 0xF8, table_size, sectors, heads, hidden, 0, 0x80, 0, 0x29, 0x001226FD, b"NO NAME    ", b"FAT16   ")
    disk[hidden * 512:hidden * 512 + 512] = boot
    for copy in range(2):
        at = (hidden + 1 + copy * table_size) * 512
        disk[at:at + 4] = b"\xf8\xff\xff\xff"
    return bytes(disk)


def source(to, out):
    core, finished = Path("dosbox.wbx"), out / "dosbox.wbx"
    whole = core.is_file() and not any(Path("core", name).exists() for name in left_out())
    if not whole or (finished.is_file() and finished.read_bytes() != core.read_bytes()):
        raise Stopped("The source is taken from the work folder of the finished core, and that is not here. Build the core first: python core/build.py, and leave the folder core/work as it is.", str(core.resolve()))
    made = core.read_bytes()
    files = [path for folder in ("core", "lib", "sys") for path in sorted(Path(folder).rglob("*")) if path.is_file()] + [Path("commands.txt"), Path("link.txt")]
    to.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(to, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        archive.writestr("dosbox/README.txt", ABOUT_THE_SOURCE.format(size=len(made), sha256=hashlib.sha256(made).hexdigest()))
        archive.writestr("dosbox/settings.conf", settings())
        for name in ("build.py", "left-out.txt", *PATCHES):
            archive.write(HERE / name, f"dosbox/{name}")
        for path in files:
            archive.write(path, f"dosbox/{path.as_posix()}")
    print(f"{to}, {to.stat().st_size} bytes")


def step(number, text):
    print(f"{number} of 7  {text}", flush=True)


def build(out):
    began = time.time()

    def took():
        nonlocal began
        print(f"        done in {time.time() - began:.0f} seconds", flush=True)
        began = time.time()

    files = [file for source in SOURCES for file in source.files]
    step(1, f"Fetching the sources: {sum(file.size for file in files) / 1e9:.1f} GB, once, nothing moves until all of it is here")
    Path("get").mkdir(exist_ok=True)
    for file in files:
        fetch(file)
    took()
    step(2, "Unpacking the compiler: about 2 minutes, once")
    if not Path("clang/complete").is_file():
        shutil.rmtree("clang", ignore_errors=True)
        unpack("llvm.tar.xz", "clang", r"bin/(clang|ld\.lld)\.exe$|lib/clang/20/include/")
        Path("clang/complete").touch()
    took()
    step(3, "Unpacking the sources and putting our changes in: about a minute")
    for folder in ("core", "lib", "sys", "obj"):
        shutil.rmtree(folder, ignore_errors=True)
    Path("obj").mkdir()
    for name in ("commands.txt", "link.txt", "dosbox.wbx"):
        Path(name).unlink(missing_ok=True)
    unpack("dosbox-x.tar.gz", "core", r"(src|include)/|vs/(sdl/src/cdrom(/dummy)?|sdl2/src(/(dynapi|joystick(/(dummy|virtual))?))?)/[^/]*\.[ch]$", left_out())
    unpack("beside.tar.gz", "core", r"third_party/(libco|SDL2/include|SDL2/src(/\w+(/(dlopen|dummy|generic|hidapi|linux|software|unix|virtual|yuv2rgb))?)?)/[^/]*\.[ch]$", left_out())
    unpack("jaffar.tar.gz", "core/third_party/jaffarCommon", "include/")
    unpack("musl.tar.gz", "lib/musl", "(arch|crt|include|src)/|VERSION$")
    unpack("compiler-rt-18.1.8.src.tar.xz", "lib/rt", "lib/builtins/")
    unpack("libunwind-18.1.8.src.tar.xz", "lib/unwind", "(include|src)/")
    unpack("libcxx-18.1.8.src.tar.xz", "lib/cxx", "(include|src|vendor/llvm)/")
    unpack("libcxxabi-18.1.8.src.tar.xz", "lib/cxxabi", "(include|src)/")
    for name, folder in GUEST.items():
        to = Path("core/waterbox", folder, name)
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_bytes(Path("get", name).read_bytes().replace(b"\r\n", b"\n"))
    for patch in PATCHES:
        apply(HERE / patch, "core")
    leave_out()
    headers()
    took()
    step(4, "Compiling the system libraries: about a minute")
    start, library = libraries()
    took()
    step(5, "Compiling the emulator: 2 to 4 minutes")
    units = compile_all(core_units())
    took()
    step(6, "Joining everything into one file: 2 to 3 minutes, nothing moves")
    link(start, units, library)
    took()
    step(7, "Writing the finished files")
    core = Path("dosbox.wbx").read_bytes()
    results = {"dosbox.wbx": core, "recording.wbx": core, "waterboxhost.dll": Path("get/waterboxhost.dll").read_bytes(), "settings.conf": settings(), "blank.img": blank_disk()}
    out.mkdir(parents=True, exist_ok=True)
    for name, data in results.items():
        (out / name).write_bytes(data)
        print(f"        {name}, {len(data)} bytes, SHA-256 {hashlib.sha256(data).hexdigest()}")
    took()


def main():
    parser = argparse.ArgumentParser(description="Fetches the public sources of the core, puts our changes in and builds it. Needs 64-bit Windows and nothing but Python.")
    parser.add_argument("--work", type=Path, default=HERE / "work", help="folder for the sources and everything in between; may be deleted afterwards")
    parser.add_argument("--out", type=Path, default=HERE.parent / "store" / "core", help="folder for the finished files")
    parser.add_argument("--sources", action="store_true", help="print what is fetched, as a table, and stop")
    parser.add_argument("--source", type=Path, metavar="FILE.zip", help="write the complete source of the core that was just built into one file, and stop")
    options = parser.parse_args()
    sys.stdout.reconfigure(errors="replace")
    if options.sources:
        table()
        return
    work, out, to = options.work.resolve(), options.out.resolve(), options.source and options.source.resolve()
    try:
        if len(str(work)) + 1 + LONGEST_NAME > LONGEST_PATH:
            raise Stopped("The folder lies too deep for Windows. Move this repository to a shorter place, for example C:\\beyond-emulation, and start again.", f"{work}: {len(str(work))} characters, at most {LONGEST_PATH - LONGEST_NAME - 1}")
        work.mkdir(parents=True, exist_ok=True)
        os.chdir(work)
        Path("busy").unlink(missing_ok=True)
        with open("busy", "w"):
            if to:
                source(to, out)
            else:
                build(out)
    except Stopped as stopped:
        sys.exit(f"\nSTOPPED. {stopped}\n\n{stopped.details}")
    except OSError as fault:
        sys.exit(f"\nSTOPPED. A file could not be written. Is the same command running in a second window, or is the disk full?\n\n{fault}")


if __name__ == "__main__":
    main()
