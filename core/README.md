# The core

The core is DOSBox-X, version 2026.12.01, changed and built as a guest of BizHawk's Waterbox: one file, `dosbox.wbx`, which always behaves the same from the same start.

| Part | Where it comes from | Licence |
|---|---|---|
| DOSBox-X, by the DOSBox and DOSBox-X teams | https://github.com/joncampbell123/dosbox-x, commit `5ca87b10d73a5d1ed497ce0512f2db7992bcffcb` | GPL-2.0-or-later, parts GPL-3.0 |
| The port to the Waterbox, by Sergio Martin | https://github.com/TASEmulators/dosbox-x, commit `11b861aaeadba3df2c8ff29789f7255764334cc3`; carried over to the newer DOSBox-X in `dosbox-x.patch` | GPL-2.0-or-later |
| Our changes | in `dosbox-x.patch`, and all of `core.patch` and `without-dos-programs.patch` | GPL-2.0-or-later |
| The guest side of the Waterbox | https://github.com/TASEmulators/BizHawk, commit `beffd7807f71d9ac88af1ce429e1ebf76b1a57b6`, folders `waterbox/dosbox` and `waterbox/emulibc`; `core.patch` changes `bizhawk.cpp` | MIT |
| Libraries beside DOSBox-X: SDL2, libco, jaffarCommon | the port's commit, folder `third_party` | Zlib, public domain, MIT |
| The host side, `waterboxhost.dll` | the same BizHawk commit, folder `waterbox/waterboxhost` | MIT |

Of the new lines in `dosbox-x.patch` about two in five are Sergio Martin's, word for word; the rest is ours. The complete list of parts with their copyright lines: [../licences/THIRD-PARTY-CORE.md](../licences/THIRD-PARTY-CORE.md).

This is not DOSBox-X. Please do not report faults of this core to the DOSBox-X project or on its Discord; report them here, under "Issues". Most of our changes were written by AI coding agents, and DOSBox-X takes no AI-generated code into its main version ([its rules](https://github.com/joncampbell123/dosbox-x/blob/5ca87b10d73a5d1ed497ce0512f2db7992bcffcb/CODE_OF_CONDUCT.md)).

Left out: the DOS programs that DOSBox-X carries on its drive Z:, because some of them are commercial or come without a licence; its Japanese screen fonts; the tables of the IBM Music Feature card. `without-dos-programs.patch` takes out what calls them, `left-out.txt` names the source files that are not compiled.

The built core as a whole is under version 3 of the GNU General Public License, because parts of DOSBox-X are.

## The next core: main-ai

The same core carried over to DOSBox-X's branch `main-ai` is in [main-ai/](main-ai/README.md), with what has passed on it so far. `make.py` keeps building the core described here until every game has passed on the new one.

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

The finished files lie in `store/core`: the core, `dosbox.wbx`, and the same once more as `recording.wbx`; its host, `waterboxhost.dll`; the settings and an empty disk. The same sources always give the same core, byte for byte, on every PC: SHA-256 `caa1756af2532382e998310f3c47177f0a3278aa0bf0451272e0685a5b260df7`.

If it stops, it says why in one sentence. Start it again; what is already fetched is kept.
