# The core

All six games use DOSBox-X's `main-ai` branch, built as a guest of BizHawk's Waterbox. The build is pinned to [`a1c8acb`](https://github.com/joncampbell123/dosbox-x/tree/a1c8acb649eb224f92c78fdac580082a5aba8fce) of December 30, 2026. The [December 1 build](../core-2026.12.01/README.md) remains available for older saves.

| Part | Where it comes from | Licence |
|---|---|---|
| DOSBox-X, by the DOSBox and DOSBox-X teams | https://github.com/joncampbell123/dosbox-x, commit `a1c8acb649eb224f92c78fdac580082a5aba8fce` | GPL-2.0-or-later, parts GPL-3.0 |
| The port to the Waterbox, by Sergio Martin | https://github.com/TASEmulators/dosbox-x, commit `11b861aaeadba3df2c8ff29789f7255764334cc3`; carried over to the newer DOSBox-X in `dosbox-x.patch` | GPL-2.0-or-later |
| Our changes | in `dosbox-x.patch`, and all of `core.patch` and `without-dos-programs.patch` | GPL-2.0-or-later |
| The guest side of the Waterbox | https://github.com/TASEmulators/BizHawk, commit `beffd7807f71d9ac88af1ce429e1ebf76b1a57b6`, folders `waterbox/dosbox` and `waterbox/emulibc`; `core.patch` changes `bizhawk.cpp` | MIT |
| Libraries beside DOSBox-X: SDL2, libco, jaffarCommon | the port's commit, folder `third_party` | Zlib, public domain, MIT |
| The host side, `waterboxhost.dll` | the same BizHawk commit, folder `waterbox/waterboxhost` | MIT |

Left out: the DOS programs that DOSBox-X carries on its drive Z:, because some of them are commercial or come without a licence; its Japanese screen fonts; the tables of the IBM Music Feature card. `without-dos-programs.patch` takes out what calls them, `left-out.txt` names the source files that are not compiled.

The built core is licensed under GPL version 3. See [Parts by others in the core](../licences/THIRD-PARTY-CORE.md) for the notices and individual licences.

## Building it

`make.py` in the folder above does this by itself. Alone:

```
python core/build.py
```

It needs 64-bit Windows and Python, nothing else: the compiler is fetched together with the sources. Every fetched file is checked against a checksum before it is used. The table of all of them: [../DEPENDENCIES.md](../DEPENDENCIES.md).

| | |
|---|---|
| Fetched, once | 1.2 GB |
| Space while building | 1.6 GB in `core/work`; the folder may be deleted afterwards |
| Memory | 1.4 GB |
| Time | about ten minutes on a fast PC, longer on others |

The finished files lie in `store/core`: the core, `dosbox.wbx`, and the same once more as `recording.wbx`; its host, `waterboxhost.dll`; the settings and an empty disk. The same sources always give the same core, byte for byte, on every PC: SHA-256 `50a3cc592a2e7c91840addff727056a9bd5a3276429791ff5fe0eb809525547e`.

If it stops, it says why in one sentence. Start it again; what is already fetched is kept.

`python core/build.py --sources` lists the downloads and their licences. After building, `python core/build.py --source FILE.zip` writes the source of the finished core, including the compile and link commands.

## What is ours

| File | What it does |
|---|---|
| `dosbox-x.patch`, 63 files, 220 places | DOSBox-X as a sealed machine: no window, no clock, no files of the PC, the same run from the same start |
| `core.patch`, 26 files, 116 places | the stops in the processor's loops, and the recorder (`src/allthing/at_tape.*`) |
| `without-dos-programs.patch`, 16 files, 44 places | the DOS programs and fonts of other owners taken out |
| `left-out.txt` | source files that are neither unpacked nor compiled |
| `build.py`, `NEWER_UNITS` | the new source files of main-ai that are compiled |

380 places in all, down from 456 when the changes were first carried over: fifteen files the compiler never reads went back to main-ai's state, and `src/allthing/at_timer.cpp` and `at_sealed.cpp` took over the delay, clock and folder calls. The patches go in in this order. Of the 86 source files that are new in main-ai since the December release 46 are compiled. The others are in no list: 5 for other systems and 35 in `src/tools`, main-ai's own tests.

Our changes do not change the machine: with main-ai's own processor, memory, port, timer and picture files in place of ours, 180 seconds of Hard Nova give the same 18,000 pictures, the same sound and the same memory.

## This is not DOSBox-X

Please do not report faults of this core to the DOSBox-X project or on its Discord; report them here, under "Issues". Nothing of ours is sent to DOSBox-X.

## Taking a newer state of main-ai

Merge the three patches onto it (three-way, base the state above), put the commit, size and the two checksums into `build.py`, add its new source files to `NEWER_UNITS` or `left-out.txt`. Then look at `core_normal*.cpp`, `core_normal/string.h` and `memory.cpp`: a new way to memory that goes past the recorder has to be hooked or switched off in the recording loops.
