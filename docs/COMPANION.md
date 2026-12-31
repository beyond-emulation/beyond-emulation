# The companion window

It opens beside the game by itself and follows it.

| Tab | What stands there |
|---|---|
| Map | in *Wizardry*, the squares your party has explored |
| Party | in *Wizardry*, your characters and their equipment |
| Journal | in *Wizardry*, what the party has seen and done |
| Spells | in *Wizardry*, what your characters can cast. Click a spell when the game asks for its name |
| Manual | your own manual of the game, turned to the page about the screen you are on |
| What now? | our own help for that screen, so far in *Flames of Freedom* only |
| Ask | a box for your questions and wishes, answered by an AI session on your PC |
| Controls | the keys that work on that screen |
| Play | starting, full screen, saving, loading, every kept place |
| Changes | every addition with its switch, the cheats, and what was changed for you |
| Try out | only when there is something to try: [TRY-OUTS.md](TRY-OUTS.md) |

The cross closes it; the menu at the top of the game's window is then back, and its line "Plus page" opens it again. "Detach" lets it stand on its own: drag it by its top row. "Attach" brings it back to the game. That was tried without a visible screen so far, not on a second one.

For builders, the [chart format](../crates/chart/MODEL.md) describes what the game sends to these four tabs. [A sample](../crates/chart/src/sample.toml) shows the format. The spell descriptions come from `games/wizardry1/spells.toml`.

## Your manual

The manual of a game belongs to its publisher and is not provided here. Put your own beside `Play.exe`, for *Flames of Freedom* into `made/flames`:

- a PDF named `Manual.pdf`, or
- a folder `Manual` with one picture (JPG or PNG) for each page, in the order of their names.

It stays there when `make.py` runs again. The program draws it itself, with the PDF part of Windows. *Flames of Freedom* and *Wizardry* know their manual; while the file is missing, the tab says so. The other four games have no table `[manual]` in their `window.toml` yet, so they show none; [TOOL.md](TOOL.md) says what goes into it.

**Several booklets**, a rule book and a map for example: in `games/GAME/window.toml` write one table `[[manual]]` for each in place of `[manual]`, with `file = "Booklets/Map.pdf"` (its place beside `Play.exe`), `label = "Map"`, `before` and `chapters`, and run `make.py` for the game again. When two or more of them are there, each gets a button. A `[[page]]` in `manual.toml` whose page is not in the first booklet says so with `book = "Map"`; a game without `manual.toml` shows its booklets and does not turn them.

**If the wrong page comes up**, your scan has more or fewer pages before page 1 than ours. In `games/GAME/window.toml`, under `[manual]`, `before` is the number of pages before printed page 1; a sheet with two pages side by side counts as two. The chapters stand below it. `games/GAME/manual.toml` says which printed page belongs to which screen. After a change run `make.py` for the game again.

## Ask: the box linked to your AI

Without this step everything else works, and the tab says that nobody is linked.

1. Install [Claude Code](https://code.claude.com/docs/en/setup) and sign in once: type `claude` in a terminal. It needs your own account with a Claude subscription; an API key is never used. Tried with version 2.1.358.
2. In the folder of this repository, once:

```
python crates/plus/answer.py made
```

Leave that window open and start a game, or close it: from now on a game starts this program by itself, without a window, a few seconds after it opens, and it ends ten minutes after the last game was closed. If you move this folder, do step 2 again.

It asks Claude Opus 5.6. For another model add its name in step 2, `--model claude-sonnet-5-6` for example.

What you can type:

- **A question**: what is this screen for, what do I do next, how do I get out of here.
- **Advice**: what is best to do now, how do I get past this. The first sentence says what to do, the second why. Where a page of your manual carries it, the tab Manual opens there.
- **Something the menu can do**: switch the high-resolution graphics off.
- **A change to the game**: let T pause the game as well. Claude hands in new lines for the text files in `games/GAME`. The program checks them, takes them in at the same spot, and takes them back by itself if the game stops over them. "Put it back" in the tab Changes undoes it. Such a change stays when `make.py` renews the game.
- **More than that**: a wish that needs a new program is written into `Player/ask/wishes.md`, and every change into `Player/ask/changes.md`. That is your list for the next session with your coding agent.

**What leaves your PC.** With each question the picture of the game's window, the page of your manual, the state of the game, its keys and its menu go to Claude, through your own account. Claude can read the files in the game's folder and in this repository; it cannot write there. Nothing of the game is sent before you ask.

`games/GAME/ask.md` holds what the AI should know about one game, and `games/GAME/advice.md` is for advice: what you saw win and what you saw fail, with the numbers that decide it. What you only worked out says so in its own line. The box takes advice from there first, then from the help pages and the manual; whatever was not seen to work ends with "Not tried by us." *Flames of Freedom* has one to copy from. Keep it short: it is read with every question.

`python crates/plus/manual_text.py made/flames` writes the words of your manual beside it as `Manual.txt`, and those of every further booklet beside that one, so that the AI can search them. That needs PyMuPDF, Pillow and Tesseract.

To take the link away, delete `made/answerer.txt`.

## Another AI in its place

The link is a folder, `made/GAME/Player/ask`, and anything that can read and write files can answer:

| File | Who writes it | What it is |
|---|---|---|
| `open` | the game | is there while the game runs |
| `linked` | you | the name that the tab shows. Write it anew every few seconds: older than ten seconds means nobody is there |
| `0001/question.toml` | the game | the question, the place, the screen, the keys, the menu, the state of the game |
| `0001/picture.png`, `0001/page-1.png`, `0001/page-2.png` | the game | the game's window, the page of the manual for this screen, and the page that is open if it is another one; `pages` in `question.toml` names them |
| `0001/map.png` | the game | the page with the map of the place, named by `map_page`; only where `manual.toml` has a `[[map]]` for it, and no game here has one yet |
| `0001/writing.md` | you | the answer as far as it is written |
| `0001/page.txt` | you | a page that the tab Manual shall open with your answer, written the way `pages` writes it, `page 69` for example |
| `0001/answer.md` | you | the finished answer, written last. A line `key \| what happens` becomes a line of the key list |
| `0001/do.txt` | you | lines of the menu to be done, such as `Changes > High-resolution graphics = off` |
| `0001/done.txt` | the game | what came of them |

`made/answerer.txt` holds the command with which a game starts the one who answers, one word on each line. `crates/plus/answer.py` is the working example, changes to the text files included.
