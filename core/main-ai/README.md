# The next core: DOSBox-X's branch main-ai

The core in the folder above is built on DOSBox-X 2026.12.01. This folder holds the same core carried over to `main-ai`, the branch of DOSBox-X where AI-assisted work is welcome and which has its own releases since December 2026. It holds everything the release of December 1 has and several hundred changes more.

| | |
|---|---|
| Pinned state | https://github.com/joncampbell123/dosbox-x, branch `main-ai`, commit `a1c8acb649eb224f92c78fdac580082a5aba8fce` (2026-12-30) |
| The built core (SHA-256) | `50a3cc592a2e7c91840addff727056a9bd5a3276429791ff5fe0eb809525547e`, `dosbox.wbx` and `recording.wbx`, one file under two names, 20,346,352 bytes |
| Checked | whole builds in different folders gave this file, byte for byte |

## Where it stands

`make.py` does not use it yet. It keeps building the core of the folder above until every game here has passed its checks on the new one. Then this becomes the core, and the present one stays beside it for games saved with F8, because a saved moment belongs to the core it was made on.

| Game | On the new core |
|---|---|
| Hard Nova | passed: its comparison points, its recorded play to the ending stretch by stretch, saving and loading, sound |
| Ports of Call, Breach 2 | passed |
| Wizardry | its plays passed; the five-minute sound check is still to come |
| Castlevania, Flames of Freedom | being checked |

What we measured so far:

- Every game is up one second sooner: ready after 10 thousandths of a second where the present core needs 1,010. The cause is a repair of the clock chip in main-ai.
- main-ai's own DOS test programs: of 120 runs, 113 give the right number on this core, against 40 on the present one.
- main-ai's DOS asks the keyboard once more before it shows a typed key. Keys recorded at fixed moments arrive slightly late after the first Enter, so recorded plays are timed anew; the core is left as main-ai has it.
- A recorded fight can go another way, because the same keys meet the dice at another moment.

## Building it

```
python core/main-ai/build.py --work FOLDER --out FOLDER
```

It fetches 1.2 GB once, checks every file against its checksum, puts the three patches in, compiles and joins. It needs 64-bit Windows and Python, nothing else. `FOLDER` of `--work` has to be a short path. In `--out` lie `dosbox.wbx`, `recording.wbx`, `waterboxhost.dll`, `settings.conf` and `blank.img`.

`python core/main-ai/build.py --sources` prints what is fetched, with every licence. After a build, `python core/main-ai/build.py --work FOLDER --source FILE.zip` writes the complete source of the core just built into one file.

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

## Licences

The parts and their licences are those of the table in the folder above, with DOSBox-X at the commit named here. The list of copyright lines in `licences/THIRD-PARTY-CORE.md` was made for the present core; it is not yet renewed for the source files that are new in main-ai. The built core as a whole is under version 3 of the GNU General Public License.

## This is not DOSBox-X

Please do not report faults of this core to the DOSBox-X project or on its Discord; report them here, under "Issues". Nothing of ours is sent to DOSBox-X.

## Taking a newer state of main-ai

Merge the three patches onto it (three-way, base the state above), put the commit, size and the two checksums into `build.py`, add its new source files to `NEWER_UNITS` or `left-out.txt`. Then look at `core_normal*.cpp`, `core_normal/string.h` and `memory.cpp`: a new way to memory that goes past the recorder has to be hooked or switched off in the recording loops.
