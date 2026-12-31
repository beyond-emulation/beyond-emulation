# Beyond Emulation

![Beyond Emulation: emulation as the core, everything else built around it](docs/concept.png)

**Beyond remakes. Beyond recompilation.**

Beyond Emulation is a Windows program wrapped around a modified DOSBox-X core. The original game runs unchanged on that core. The program sits between you and the game and can change it for you, while you play or in advance: more readable text and fonts, a sharper picture and redone graphics, repairs of the game's own faults, cheats if you want them, today's keys, mouse and gamepad, a pace you set, saving anywhere.

Each addition has its own switch. All of them off is the game without us. What each game has today stands in the table below.

**This is a prototype. You need your own copy of each game.** Nothing of any original game is in this repository: no file, no picture, no sound, no text. Our own help pages name places and people of a game. The pictures on this page show a game and a page of its manual as they appear on the screen; neither is in the code. What we do not provide, and where to get it, stands in [DEPENDENCIES.md](DEPENDENCIES.md).

## The companion window

A second window that opens beside the game and knows where you are in it. All six games here have it.

- **The manual**, drawn by the program itself, turning by itself to the page that belongs to what is on your screen.
- **The game's menu:** the keys that work now, starting, saving and loading, every addition with its switch.
- **What now?**, in *Flames of Freedom*: our own help for the screen you are on, and what to do next.
- **Ask, a box linked to an AI session:** ask what a screen is for or what to do next, have something switched, or ask for a change to the game while you play.
- **Try out:** a place in the game that you or your coding agent prepared for somebody to judge, opened with one click.

![Flames of Freedom at the choice of an island; beside it the companion window with the page of the 1991 manual that shows the same map](docs/flames-companion.png)

*Flames of Freedom at the choice of an island. The companion window has turned by itself to the page of the 1991 manual about that screen.*

Two parts need something of yours:

- **Your manual.** We do not provide one, as we do not provide a game. Put your own PDF beside `Play.exe` as `Manual.pdf`. *Flames of Freedom* and *Wizardry* know which page belongs to which screen; the other four do not yet.
- **Your AI.** Install Claude Code, sign in with your own account, and type once, in the folder of this repository, `python crates/plus/answer.py made`. From then on a game links itself. Without it the box says that nobody is linked, and everything else works.

What is sent to the AI, what it can change and how another one takes its place: [docs/COMPANION.md](docs/COMPANION.md). How a try-out is made, two small files: [docs/TRY-OUTS.md](docs/TRY-OUTS.md).

A button "Detach" lets the window stand on its own. It was tried without a visible screen so far, not on a second one.

## The games

| Game | From | What is added |
|---|---|---|
| Flames of Freedom (Midwinter II) | Maelstrom Games, MicroProse, 1991 | The same few keys, mouse or gamepad in all 22 ways of moving; aiming and firing with the mouse; the 3D world drawn sharp and smooth at the size of the window; pages that say what to do next, for every vehicle, every island and the last battle, with numbers on the map for where to go; pace, pause, saving anywhere; your manual beside the game, turning with it; fifteen repairs |
| Hard Nova | Malibu Interactive, Electronic Arts, 1990 | Arrow keys or gamepad to walk, turn and fly; a key that holds time while you think; pace, pause, saving anywhere; position, money and keys beside the picture; one repair |
| Breach 2 | Omnitrend Software, Mindcraft, 1990 | Every order of a mission on one key or pad button; the health of each marine beside the picture; pause, saving anywhere |
| Ports of Call | Rolf-Dieter Klein, Martin Ulrich, 1998 | WASD, arrow keys or gamepad in the harbour, full ahead and full astern on one key each; pause, also while steering; saving anywhere |
| Castlevania | Distinctive Software, Konami, 1990 | Arrow keys, WASD or gamepad, whip and jump on one key each; pause, saving anywhere; two repairs |
| Wizardry: Proving Grounds of the Mad Overlord | Sir-Tech, 1981 | Two repairs: the spell KANDI finds a lost companion, and a companion lost while being raised from the dead is shown as lost; your manual beside the game, turning with it |

*Flames of Freedom* is the furthest along: a 3D game, with every way of moving and every weapon on the same few keys, mouse or gamepad.

## Try it

On Windows 11 with Python, the Visual Studio build tools and Rust ([how to get them](docs/BUILDING.md)). It does not work while "Smart App Control" is on; the same page says how to look. Fetch this repository with the green button "Code", "Download ZIP", and unpack it, or, if you have git:

```
git clone https://github.com/beyond-emulation/beyond-emulation
```

Unpacking makes a folder "beyond-emulation-main" with a second one of the same name inside. Open the inner one, in which `make.py` lies (Windows may show it as "make"), right-click in its empty space, choose "Open in Terminal", and type, with the place of your own copy of the game:

```
python make.py flames --copy "D:\old games\flames"
```

It checks your copy file by file, fetches the public sources of the core and builds it, builds the program, and puts a playable folder into `made/flames`. Start `Play.exe` there. Your copy is only read.

*Flames of Freedom* begins with its own opening of 1991: SPACE skips the credits, then press M, J or K. The window beside it says on every screen what to do next. Its tab "Play" starts a campaign with one click, or the training, where you sit in a Jeep and nothing counts.

For another game, put its name in place of `flames`: `hardnova`, `breach2`, `portsofcall`, `castlevania`, `wizardry1`.

The first time takes about ten minutes on a fast PC with a fast line, longer on others. The window counts seven steps for the core; in the first one nothing moves while 1.2 GB are fetched. Lines that begin with "warning" do no harm. It is finished when the last line says "Done. Start" and the place of `Play.exe`.

Which copies are accepted: [docs/YOUR-COPY.md](docs/YOUR-COPY.md).

## How it works

- **The core** is an emulator, DOSBox-X, changed so that our program can stop it at any instruction of the game, read and write its memory, and save the whole machine at any moment. It runs inside BizHawk's Waterbox, so the same start always gives the same result.
  The same core on DOSBox-X's newer branch `main-ai` is in [core/main-ai](core/main-ai/README.md); the games move to it one by one as they pass their checks on it.
- **The layer** acts at exact places in the original program while it runs. The game's files stay as they are. What it does for a game is written in a few small text files under `games/`.
- **The tool**, `port`, is how a game gets there: it runs a game without a window, finds places and numbers in it, tries a change against the unchanged game and compares memory, picture and sound. Its commands: [docs/TOOL.md](docs/TOOL.md).
- **The player**, `Play.exe`, is the window with the menus and the companion window beside it.

## This is not DOSBox-X

The core is our own changed copy of DOSBox-X. The people of the DOSBox-X project did not make it and do not support it. Please do not report faults of this program to them or on their Discord. Report them here, under "Issues". Most of our changes were written by AI coding agents, and DOSBox-X takes no AI-generated code into its main version ([its rules](https://github.com/joncampbell123/dosbox-x/blob/5ca87b10d73a5d1ed497ce0512f2db7992bcffcb/CODE_OF_CONDUCT.md)).

## State

It has run on Windows 11, 64-bit. Not tried yet: Windows 10, Linux, Steam Deck.

## How it was made

Most of the code was written by AI coding agents, directed and judged by one person who plays the games.

## Licence

Our own work, the program, the layer, the tool and our changes to the core, is free software under the GNU General Public License, version 2 or any later version: [LICENSE](LICENSE). Copyright (C) 2026 Beyond Emulation.

The core also contains parts under version 3 of that licence. The built core, and every package that holds it, is therefore under version 3: [licences/GPL-3.0.txt](licences/GPL-3.0.txt).

The core is DOSBox-X by the DOSBox and DOSBox-X teams, carried over to BizHawk's Waterbox by Sergio Martin. All parts by others: [THIRD-PARTY.md](THIRD-PARTY.md) and [licences/THIRD-PARTY-CORE.md](licences/THIRD-PARTY-CORE.md).

There is no warranty. The games belong to their makers and publishers and are not part of this project.
