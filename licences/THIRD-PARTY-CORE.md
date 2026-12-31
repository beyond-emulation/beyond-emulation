# Parts by others in the core

`dosbox.wbx` is the core of Beyond Emulation: DOSBox-X, carried over to BizHawk's Waterbox by Sergio Martin and changed further by us in 2026. Every change is in the three patches in `core/`.

Two parts of it are under version 3 of the GNU General Public License. The built core as a whole is therefore under version 3: [GPL-3.0.txt](GPL-3.0.txt). There is no warranty.

Left out by `core/without-dos-programs.patch` and `core/left-out.txt`: the DOS programs that DOSBox-X carries on its drive Z:, its Japanese screen fonts, and the tables of the IBM Music Feature card. The MT-32 emulation comes without Roland's ROMs.

## DOSBox-X and the parts in its source tree

From https://github.com/joncampbell123/dosbox-x, branch `main-ai`, commit `a1c8acb649eb224f92c78fdac580082a5aba8fce` of December 30, 2026. The [previous build](../core-2026.12.01/README.md) uses `5ca87b10d73a5d1ed497ce0512f2db7992bcffcb`, version 2026.12.01.

| Part | Copyright | Licence | Place |
|---|---|---|---|
| DOSBox-X | 2002-2021 The DOSBox Team; The DOSBox-X Team, Jonathan Campbell and others | GPL-2.0-or-later | `src`, `include` |
| Port to the Waterbox | Sergio Martin, for TASEmulators | GPL-2.0-or-later | https://github.com/TASEmulators/dosbox-x, commit `11b861aaeadba3df2c8ff29789f7255764334cc3`; taken over in `dosbox-x.patch` |
| Our changes | 2026 Beyond Emulation | GPL-2.0-or-later | `dosbox-x.patch`, `core.patch`, `without-dos-programs.patch` |
| Window toolkit gui_tk | 2005-2013 Jörg Walter | **GPL-3.0-or-later** | `src/libs/gui_tk` |
| Function `itoa` | Lukás Chmela | **GPL-3.0** | `src/misc/savestates.cpp` |
| MUNT, MT-32 emulation | 2003-2009 Dean Beeler, Jerome Fisher; 2011-2026 Dean Beeler, Jerome Fisher, Sergey V. Mikayev | LGPL-2.1-or-later | `src/libs/mt32` |
| SHA-1 in MUNT | 2011 Micael Hildenborg | BSD-3-Clause | `src/libs/mt32/sha1` |
| Nuked OPL3 | 2013-2020 Nuke.YKT; 2026 Tony Gies | LGPL-2.1-or-later | `src/hardware/nukedopl.cpp` |
| Nuked CQM | 2026 Nuke.YKT | LGPL-2.1-or-later | `src/hardware/cqm.c` |
| ESFMu | 2023 Kagamiin~; 2013-2023 Nuke.YKT | LGPL-2.1-or-later | `src/hardware/esfmu` |
| OPL emulation | 2002-2021 The DOSBox Team; 1998-2001 Ken Silverman | LGPL-2.1-or-later | `src/hardware/opl.cpp` |
| reSID | 2004 Dag Lem | GPL-2.0-or-later | `src/hardware/reSID` |
| FM sound chips from MAME | Jarek Burczynski, Tatsuyuki Satoh | GPL-2.0-or-later | `src/hardware/mame/fmopl.cpp`, `ymf262.cpp`, `ymdeltat.cpp` |
| SN76496 and SAA1099 from MAME | Nicola Salmoria; Juergen Buchmueller, Manuel Abadia | BSD-3-Clause | `src/hardware/mame` |
| 3dfx Voodoo emulation | Aaron Giles | BSD-3-Clause | `src/hardware/voodoo_emu.cpp`, `voodoo_data.h` |
| Pro AudioSpectrum and EMU8000, from 86Box | Sarah Walker, Miran Grca, TheCollector1995, Jasmine Iwanek, win2kgamer | GPL-2.0-or-later | `src/hardware/pas.cpp`, `emu8k.cpp` |
| IBM Music Feature emulation | 2017-2020 Loris Chiocca; 1999-2000 Daisuke Nagano; 1997-1999 Jarek Burczynski | GPL-2.0-or-later | `src/hardware/imfc.cpp` |
| NE2000 network card, from Bochs | 2002 MandrakeSoft S.A. | LGPL-2.0-or-later | `src/hardware/ne2000.cpp` |
| HQ2x and HQ3x filters | Maxim Stepin; 2002-2021 The DOSBox Team | GPL-2.0-or-later | `src/gui/render_templates_hq2x.h` |
| PC-98 sound and drawing, from Neko Project II | its authors, not named in the files | BSD-3-Clause, according to DOSBox-X's CREDITS.md | `src/hardware/snd_pc98`, `vga_pc98_gdc_draw.cpp`, `src/ints/pc98_lio.cpp` |
| DOS/V and JEGA | 2019 takapyu; 2021 The DOSBox-X Team; nanshiki, Wengier | GPL-2.0-or-later | `src/ints/int_dosv.cpp` |
| Code pages and keyboard layouts | Henrique Peron; tools 1993-1996 Kosta Kostis, 2004 Aitor Santamaria Merino | GPL-2.0-or-later | `src/dos/dos_codepages.h`, `dos_keyboard_layout_data.h` |
| Port access passthroughio | 2023-2024 Daniël Hörchner | GPL-2.0-or-later | `src/libs/passthroughio` |
| QCOW disk images | 2016 Michael Greger | GPL-2.0-or-later | `src/ints/qcow2_disk.cpp` |
| Game Link | David Walters, Jörg Walter | GPL-2.0-or-later, according to DOSBox-X's CREDITS.md | `src/gamelink` |
| PhysicsFS | 2001-2026 Ryan C. Gordon and others; inside it LZMA SDK by Igor Pavlov and miniz by Rich Geldreich, both public domain | Zlib | `src/libs/physfs` |
| tinyfiledialogs 3.19.1 | 2014-2024 Guillaume Vareille | Zlib | `src/libs/tinyfiledialogs` |
| whereami | Gregory Pakosz | MIT or WTFPL | `src/gui/whereami.c` |
| ppscale | 2018-2020 Anton Shepelev | its own short permission | `src/output/ppscale.c` |
| CRC-32 table | 1986 Gary S. Brown | free use | `src/dos/crc32.h` |

### Files added on main-ai since December 1

The table covers the new source files and headers under `src` and `include`, including platform-specific files that are outside the build. Of 51 new source files outside `src/tools`, `core/build.py` compiles 46. The tools and their test programs are separate from the emulator.

| Part | Copyright as stated in the new files | Licence | Place |
|---|---|---|---|
| Wine replacements for the Windows System and MS Sans Serif fonts | 2004 Huw D M Davies, Dmitry Timoshkov | LGPL-2.1-or-later | `include/gui_sysfont.h` |
| Windows 3.1 publishing interface | 2026 Matthew Hiltner | GPL-2.0-or-later | `include/win31_publish.h` |
| CPU state, KVM, long mode, Voodoo hardware renderers | 2002-2021 The DOSBox Team | GPL-2.0-or-later | `include/core_kvm.h`, `include/cpu_state.h`, `src/cpu/{core_kvm,core_long,cpu_state}.cpp`, `src/hardware/voodoo_{d3d,d3d11,hw,metal,vulkan}.*` |
| 3DNow!, V20, media instructions, segment limits, profiling and HX imports | 2026 The DOSBox-X Team | GPL-2.0-or-later | `include/media_insn.h`, `src/cpu/{amd3dnow,core_v20,media_insn,perf_jit}.*`, `core_dynrec/dyn_media_neon.h`, `core_normal/seglimit.h`, `src/misc/hx_dos_imports.cpp` |
| AHCI, APIC and HPET | 2002-2026 The DOSBox-X Team | GPL-2.0-or-later | `src/hardware/{ahci,apic,hpet}.cpp` |
| Mach8 video | 2026 The DOSBox Team | GPL-2.0-or-later | `src/hardware/vga_mach8.cpp` |
| Microphone input, common code and ALSA and Core Audio backends | 2024 DOSBox-X Team | DOSBox-X project licence, no separate terms in these files | `src/hardware/mic_input.{cpp,h}`, `mic_input_alsa.cpp`, `mic_input_coreaudio.cpp` |
| Z80, SSE, Weitek, PC-88, PC-98 BASIC, audio, storage, networking and USB | no separate author named | GPL-2.0-or-later | files bearing the GPL notice in `include`, `src/cpu`, `src/hardware` and `src/ints/pc98_n88basic*` |

The remaining new files have no separate licence header. These include the long-mode and SSE4 instruction headers, device declarations, `src/debug/debug_long.h`, `src/fpu/fpu_soft80*` and `src/output/output_vulkan*`. The replacement ROM in `include/pc88_rom.h` is generated from [DOSBox-X's assembler sources](https://github.com/joncampbell123/dosbox-x/tree/a1c8acb649eb224f92c78fdac580082a5aba8fce/src/tools/pc88rom). The project describes its origin in the README there.

## Libraries linked in

| Part | Copyright | Licence | Where from |
|---|---|---|---|
| SDL2 | 1997-2025 Sam Lantinga | Zlib | https://github.com/TASEmulators/dosbox-x, commit `11b861aaeadba3df2c8ff29789f7255764334cc3`, `third_party/SDL2`; two joystick files from DOSBox-X, `vs/sdl2` |
| yuv2rgb in SDL2 | 2016 Adrien Descamps | BSD-3-Clause | `src/video/yuv2rgb` there |
| Mathematics in SDL2 | 1993 Sun Microsystems, Inc. | free with its notice | `src/libm` there |
| libco 18 | byuu | public domain | `third_party/libco`, same commit |
| jaffarCommon | 2024 Sergio Martin | MIT | https://github.com/SergioMartin86/jaffarCommon, commit `847415121c3b06880d703dad0381fca9e92b21d3` |
| Guest side of the Waterbox | BizHawk team | MIT | https://github.com/TASEmulators/BizHawk, commit `beffd7807f71d9ac88af1ce429e1ebf76b1a57b6`, `waterbox/dosbox`, `waterbox/emulibc` |
| Linker script | 2014-2020 Free Software Foundation, Inc. | free with its notice | `waterbox/linkscript.T`, same commit |
| musl, changed for the Waterbox | 2005-2020 Rich Felker and others | MIT, small parts under other free terms | https://github.com/nattthebear/musl, commit `2063abc4e16c84218757b1db10d3cdf9f36ef3f8` |
| libc++, libc++abi, libunwind, compiler-rt builtins 18.1.8 | the contributors of LLVM | Apache-2.0 with LLVM exceptions; older parts also NCSA or MIT | https://github.com/llvm/llvm-project/releases/tag/llvmorg-18.1.8 |

## The host side

`waterboxhost.dll` loads the core. Copyright BizHawk team, MIT; source: `waterbox/waterboxhost` in the BizHawk commit named above. The libraries inside it: [HOST-LIBRARIES.txt](HOST-LIBRARIES.txt).

## Parts whose origin DOSBox-X does not state

| Part | What the source says | Place |
|---|---|---|
| Screen fonts 8x8 to 8x24 | GPL-2.0-or-later, 2002-2021 The DOSBox Team; who drew them is not said | `src/ints/int10_memory.cpp` |
| Glide header | notice of 3Dfx Interactive, Inc., 1995; only the interface is used | `include/sdk2_glide.h` |
| Marks of the unpacker EXEPACK, five of about 280 bytes | nothing; it is the code that Microsoft's packer puts into the programs it packs, here to recognise such programs | `src/dos/exepackv1.h` to `exepackv5.h` |

## Texts in this folder

| Licence | File |
|---|---|
| GPL 2.0, GPL 3.0, LGPL 2.1 | [GPL-2.0.txt](GPL-2.0.txt), [GPL-3.0.txt](GPL-3.0.txt), [LGPL-2.1.txt](LGPL-2.1.txt) |
| BSD, MIT, Zlib and the short permissions of single parts | [CORE-NOTICES.txt](CORE-NOTICES.txt) |
| SDL2, musl, BizHawk | [SDL2.txt](SDL2.txt), [musl.txt](musl.txt), [BizHawk.txt](BizHawk.txt) |
| LLVM | [LLVM-libcxx.txt](LLVM-libcxx.txt), [LLVM-libcxxabi.txt](LLVM-libcxxabi.txt), [LLVM-libunwind.txt](LLVM-libunwind.txt), [LLVM-compiler-rt.txt](LLVM-compiler-rt.txt) |
