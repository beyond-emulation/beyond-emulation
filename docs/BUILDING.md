# Building

## What you need first

Windows 11, 64-bit, and about 13 GB of free space: 10 GB for the three programs below, 3 GB for this repository while it is built.

**First look whether Smart App Control is on.** Start, type "smart app control", press Enter. "Off" and "Evaluation" are fine. If it is on, Windows blocks every program that was just built on your own PC: the build stops with "An Application Control policy has blocked this file", and nothing gets a single program past it. Whether you switch it off is your decision. It takes a protection away for all programs, and on some versions of Windows it cannot be switched on again without resetting the PC; Windows says so before it asks.

Install the programs in this order, each one to its end before the next; together about 15 minutes on a fast line. None asks for an account. Each installer's own defaults are right unless something is named here.

1. **Python** 3.11 or newer: https://www.python.org/downloads/. Press the yellow button "Download Python install manager". If Edge says that the file could harm your device, choose "Keep". Open the file and press "Install Python". A black window asks a few questions: press Enter at each one until the window closes by itself. One of them ("Install CPython now?") installs Python itself, so do not close the window earlier.
2. **Visual Studio Build Tools**: https://visualstudio.microsoft.com/visual-cpp-build-tools/. Press "Download Build Tools", open the file, answer "Yes", then "Continue". Tick "Desktop development with C++" and press "Install". It is finished when the window says "All installations are up to date." Visual Studio Community with the same tick does as well.
3. **Rust**: https://rustup.rs. Click `rustup-init.exe`, open the file and press Enter. The line "rust-docs" can seem to stand still for a few minutes. It is finished at "Rust is installed now. Great!"

Then open a new window: Start, type "terminal", press Enter. `python --version` and `cargo --version` must each answer with a number. A window that was open before does not know the new programs.

## All in one step

Unpacking makes a folder "beyond-emulation-main" with a second one of the same name inside. Open the inner one, in which `make.py` lies (Windows may show it as "make"), right-click in its empty space, choose "Open in Terminal", and type, with the place of your own copy of the game:

```
python make.py flames --copy "D:\old games\flames"
```

The first game takes longest, because the core is built once. `python make.py` without a game shows what is there and what is missing.

The window that opens beside the game, your own manual in it and the box linked to your AI: [COMPANION.md](COMPANION.md).

## Step by step

| Step | Command | Makes |
|---|---|---|
| The core | `python core/build.py --out store/core` | `store/core/dosbox.wbx` and four files beside it |
| The program | `cargo build --release --locked` | `target/release/port.exe`, `target/release/play.exe` |
| The playable folder | `target\release\port install flames --to FOLDER` | `FOLDER\Play.exe` with everything it needs |

`store/games/GAME` holds the checked copy of your game files; `make.py` puts them there.

## The version that asks for your copy itself

`starter/` is a small program for people who do not build anything: it asks for the player's copy of *Flames of Freedom*, checks it and starts the game. `python release.py` puts it together with the program and the core into one zip under `target/release-files`, and the complete source that belongs to it beside it. It uses Rust 1.91.1 (`rustup toolchain install 1.91.1`): with it every file inside comes out the same as in our own package, byte for byte.
