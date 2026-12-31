# What we do not provide

This repository holds our own work only. Everything below you get from its own place.

## The games

You need your own copy of the original DOS game. We do not provide one and we do not say where to download one. `make.py` compares your files with the checksums in `games/GAME/original.sha256`. Of a game itself this project keeps the names and checksums of its files and, in the repairs, the few original bytes that a repair replaces: it acts only where it finds them.

| Game | Edition we know | Files | Main program |
|---|---|---|---|
| Flames of Freedom (Midwinter II) | English, DOS | 231 | `FLAMES.EXE`, 555,712 bytes |
| Hard Nova | English, DOS, set up for VGA and AdLib | 69 | `MERC.EXE`, 44,920 bytes |
| Breach 2 | English, DOS, version 2.0 | 19 | `BREACH2.EXE`, 105,775 bytes |
| Ports of Call | English, DOS, the authors' free version 2.01 | 8 | `POCUS.EXE`, 111,609 bytes |
| Castlevania | English, DOS, the program for EGA | 138 | `CEGA.EXE`, 116,301 bytes |
| Wizardry: Proving Grounds of the Mad Overlord | English, DOS, from the CD "The Ultimate Wizardry Archives" of 1998 | 2 | `WIZ1.COM`, 1,808 bytes |

More about editions and copies: [docs/YOUR-COPY.md](docs/YOUR-COPY.md).

The manual of a game is not provided either. With your own PDF of it the companion window shows the page that belongs to your screen: [docs/COMPANION.md](docs/COMPANION.md).

## Programs to build with

| What | Version | Where from |
|---|---|---|
| Python | 3.11 or newer | https://www.python.org/downloads/ |
| Visual Studio Build Tools, "Desktop development with C++" | 2022 or newer | https://visualstudio.microsoft.com/visual-cpp-build-tools/ |
| Rust (the installer's own choice is the right kind) | 1.91 or newer | https://rustup.rs |

Microsoft's terms for the Build Tools ask for a licence of Visual Studio. Visual Studio Community has the same compiler and is free for a single person.

[docs/BUILDING.md](docs/BUILDING.md) goes through the three installers click by click.

## Sources of the core

`core/build.py` fetches these itself, checks each against a checksum and builds the core from them. We ship only our changes, as patches.

| What | Version | Where from | Licence |
|---|---|---|---|
| Compiler and linker, clang and lld | LLVM 20.1.8 | https://github.com/llvm/llvm-project/releases/tag/llvmorg-20.1.8 | Apache-2.0 WITH LLVM-exception |
| C++ system libraries: compiler-rt, libunwind, libc++, libc++abi | LLVM 18.1.8 | https://github.com/llvm/llvm-project/releases/tag/llvmorg-18.1.8 | Apache-2.0 WITH LLVM-exception |
| C system library, musl for the Waterbox | commit `2063abc` | https://github.com/nattthebear/musl/tree/2063abc4e16c84218757b1db10d3cdf9f36ef3f8 | MIT |
| The emulator, DOSBox-X, branch main-ai | commit `a1c8acb` | https://github.com/joncampbell123/dosbox-x/tree/a1c8acb649eb224f92c78fdac580082a5aba8fce | GPL-2.0-or-later |
| SDL2 and libco, the copies beside BizHawk's DOSBox-X (`third_party`) | commit `11b861a` | https://github.com/TASEmulators/dosbox-x/tree/11b861aaeadba3df2c8ff29789f7255764334cc3 | Zlib (SDL2), public domain (libco) |
| jaffarCommon, headers | commit `8474151` | https://github.com/SergioMartin86/jaffarCommon/tree/847415121c3b06880d703dad0381fca9e92b21d3 | MIT |
| The guest side of the Waterbox, its host program `waterboxhost.dll` and the base settings, from BizHawk | commit `beffd78` | https://github.com/TASEmulators/BizHawk/tree/beffd7807f71d9ac88af1ce429e1ebf76b1a57b6 | MIT |

## Libraries of the program

`cargo` fetches them from https://crates.io at the versions in `Cargo.lock`. The list with licences: [THIRD-PARTY.md](THIRD-PARTY.md).

## Only for the box "Ask" in the companion window

| What | For | Where from |
|---|---|---|
| Claude Code, with your own account | answers what you type into the box | https://code.claude.com/docs/en/setup |
| PyMuPDF, Pillow, Tesseract | `crates/plus/manual_text.py`: the text of your manual, so that the AI can search it | `python -m pip install pymupdf pillow`, https://github.com/tesseract-ocr/tesseract |

Playing needs none of them.

## Only for the comparison with an ordinary DOSBox-X

`port judge` runs a game in an unchanged DOSBox-X beside ours. It needs DOSBox-X 2026.12.01 for Windows from https://github.com/joncampbell123/dosbox-x/releases as `store/unchanged/dosbox-x.exe`, NumPy and ffmpeg. Playing does not need it.
