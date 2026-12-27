# Driving a game without a window

## Ask for a scene

Run these from the repository root with the `port` executable on the path. Keep SDL video and audio on the dummy drivers. Each invocation uses one game process at a time.

```text
python tools/capped.py 16 -- port play-auto GAME reach "a scene described in words" --name trip --calls 60
python tools/capped.py 16 -- port play-auto GAME replay trip twice
python tools/capped.py 16 -- port play-auto GAME compare trip
```

Only `reach` calls a model. It needs a signed-in Codex CLI with vision. Set `PORTKIT_CODEX` to the native executable if it is outside the usual Windows npm installation and the path. `PORTKIT_VISION_MODEL` selects a model and `PORTKIT_MODEL` labels the book entry. The CLI works in the run's output directory with no project settings, shell, web search, plugins or apps. The model receives the title, goal, game images, decision history and short local text documentation. It sees no saved routes, named values, machine addresses or game-specific scripts. The command sends these images and text to the configured model provider.

A PDF named after the game, `manual.pdf` or `guide.pdf` in the game or installed files folder is available to the player. Set `PORTKIT_MANUALS` to a directory of `Title (year).pdf` files or `PORTKIT_MANUAL` to a specific PDF. A request for one to four PDF pages uses Ghostscript in safe batch mode to make local PNGs for the next decision. Set `PORTKIT_GS` to the console executable if it is outside the path. Page requests spend a call but no game time. The decision log keeps the requested indices, the printed page reference supplied by the model and the resulting actions. Scans and captured game images stay in the output directory.

Supply just the scene for a name made from its words and a limit of 60 calls. Use a fresh `--name` to avoid overwriting a recording or moment. The call limit is 1 to 500. Each answer can request timed keyboard or mouse actions, undo earlier decisions by reproducing a prefix from cold, report success with visual evidence, or stop with a reason. A missing printed manual word ends the attempt. Ordinary numeric fields with no manual reference can be left blank once. A try begins at cold start or a backtrack. Accepted counts mean a decision parsed and could be carried out. First counts exclude corrections to rejected output.

Look under `PORTKIT_OUT/GAME/player/NAME/run-PID/` for the numbered current screens, contact sheets of intervening frames, responses, history, final picture and moment. The command also writes `play/NAME.reach.toml` to the game folder. The recording includes the model's claim, exact actions, timing and comparison data. It can retain a failed route with `reached = false`. When there was no mouse input, `play/NAME.play` is a relative key script for the other commands starting at game up.

On a claimed success the command automatically plays twice more from the shipped disk with no changes registered. The check rejects planted time and digest differences before use. It compares core and initial disk, every decision's end time, a digest over every frame's picture and sound prints, the count of distinct pictures, and the final RAM, video memory and disk hashes. It keeps the final moment as `NAME` for `port load GAME NAME`. A successful comparison establishes repeatability. The pictures still determine which scene was actually reached. Use `replay NAME off` for a single cold playback or `replay NAME twice` on another machine. Neither uses a previous moment or a model.

`compare NAME` runs 20 deterministic random keyboard controls for exactly the recorded elapsed game time, measured from game up. Seeds 1 to 20 select uniformly among core key names by xorshift, one key per 350 ms, held for 100 ms with the last interval clipped to fit. Each different full core picture print at a 10 ms frame boundary counts once. Animation can raise this number without making game progress. The table `player/NAME/random/plays.tsv` links the individual end pictures. The contact sheet `ends.png` shows them in row order.

Use `compare NAME --kinds run` on a recording-capable core to take an instruction tape of the kept route and all 20 controls in the same comparison. This uses `tape::Taking` so mouse input and simultaneous keys pass through the same driver. The recorded route must reproduce the original timing, frame digests and final memory and disk even on a new recorder core. The fraction in `places.tsv` divides the distinct instruction places in one play by the distinct places in the union of these 21 tapes. This denominator is a lower bound on the program's possible instruction places. No percentage of unreachable or never observed code is inferred.

Cold replay keeps the original core requirement. If a file named `SHA256.wbx` using that core's actual digest is present in the store's `core/` directory or the folder selected by `PORTKIT_CORES`, replay verifies its digest and uses it. Otherwise the current core must match. The comparison command always measures the current core. A moment needs the same core that wrote it.

For a transient effect during the route, append `--snapshot MS` to `compare NAME --kinds run`. Use the session clock printed in the decision log, including boot time. This saves `NAME-MS.moment` and `NAME-MS.png` in the game's output folder while the kept route is being measured.

## Direct control

Run `port play-auto GAME --help` for syntax. Each command is a separate process. The player's current machine, working path, last observation and named branches live under the game's output folder in `player/`. Normal play needs nothing else.

```text
port play-auto GAME start off
port play-auto GAME look --picture screen.png
port play-auto GAME mark approach
port play-auto GAME goal arrival "FIELD >= NUMBER && text WORDS"
port play-auto GAME press KEY HELD_MS AFTER_MS
port play-auto GAME look
port play-auto GAME back approach
port play-auto GAME do SCRIPT
port play-auto GAME tree
port play-auto GAME replay arrival
```

Use actual field names and decimal numbers. A condition can compare an unsigned field using `=`, `==`, `!=`, `<`, `<=`, `>` or `>=`. A missing field fails its comparison. `text WORDS` searches a recognized row ignoring case. `not-text WORDS` succeeds if no recognized row contains those words, including when no font is available. Combine clauses with ` && `. Quote the whole condition in the shell.

- `look` renders a text preview, recognized words and live fields, and compares them with the last look. It also works as the initial command. Fonts with learned glyphs and fields with a resolved place come from `values.toml` and optional `play/values.toml`. The latter can set `[picture]` with `dots = [WIDTH, HEIGHT]` for a fixed logical resolution on whole-number enlargement. Use a PNG when words are missing or ambiguous.
- `press` accepts a single key, `wait MS`, or a quoted session script with lines separated by semicolons. It takes timed press, down, up, type and mark instructions and absolute key ranges. An input mark is a timing point. Use the separate `mark NAME` command to save a branch. Keep chords within one input. Active inputs are released at its end.
- `goal` can be set before driving or at a goal already visible. The player checks at frame boundaries. A hit ends the input, saves a named moment and keeps all successful inputs from cold start. `back` to the current stretch's origin retains its goal and adds a try. Use `back start` at the root. Going elsewhere or using `abandon` books an active goal as missed. Each new mark begins a fresh timer. Elapsed minutes include time spent deciding. The book note includes tries and seconds.
- `do SCRIPT` reads the named table in `play/scripts.toml`. It runs `steps = [{when = "CONDITION", keys = "TIMED INPUT"}]` in order. Omit `when` to always act. `limit` bounds passes through the list and defaults to one. `until` ends the routine between steps. A pass with no matching steps stops. An unmet condition returns exit 1 with progress retained. The recording contains the expanded inputs.
- `replay` reads `player/mark-NAME.toml` in output, falling back to `play/NAME.route.toml` in game data. Copy the former to the latter to ship a route. No moment file is needed for replay. Both off and on start from the shipped disk. The player checks the origin, a fingerprint of the core picture and named values every frame, the end observations and each goal against the recording. It reports the first differing stretch, action and time. It compares the underlying game, excluding panel paint and audio. A difference returns exit 1. Use a single switch mode to run one side.

## Instruction-timed archives

`archive NAME` uses the core of this repository. Games without an adapter use this path for converted archives or `replay NAME` for ordinary routes. `archive NAME DRIVER` explicitly selects an external interpreter for its own instruction-timed recordings. Supply a trusted executable only when the game has one. Nothing here depends on that interpreter.

Each line of `play/NAME.ticks` gives the stretch name, exact stop tick, expected SHA-256 of the outgoing save and semicolon-separated input events. `play/NAME.toml` gives `save` (the DOS root filename), `initial` (its digest), `count`, `last` and optional start variant `how`.

For that conversion provide `[clock]` with `ticks_per_second`, `mouse = [WIDTH, HEIGHT]` for mouse events and optional `words` mapping input names to BIOS words. The first boot uses the shipped disk with changes off. Each `~N` waits for the session's input polls or blocking read. Relative millisecond delays follow the preceding event. A `shot` is a timing point. The first absolute tick is anchored at the end of the relative prelude. Later ticks and the stop tick are rounded to the nearest frame relative to that anchor. A `key` delivers one BIOS word. A `mouse` positions the pointer in game dots and updates button edges. The player reads the actual outgoing file from the emulated FAT16 disk and stops at the first differing digest. Only equal output goes into the next cold boot. See `player/archive/NAME/kit/` in game output for event logs, final pictures and actual saves.

An external driver receives the game folder, boot command, save filename, previous result path or `-` for the first boot, and stop tick. It reads events from stdin and returns only the resulting save bytes on stdout. Each invocation must reach the exact tick and consume every event. The player checks each digest before passing the actual bytes forward. This mode also takes `setup`, `before`, `finish` and `goal` in the archive table to run the final stretch on the core of this repository from the newly earned penultimate save, once off and once on. The instruction-clock portion uses the archive's original interpreter and has none of our switches.

## Chaining boots through game saves

`port play-auto GAME chain NAME FROM [TO]` develops a route with switches off. The numbers are one-based and inclusive. Start with FROM 1. Each stretch performs a cold boot and plays the keyboard and pointer events. It looks at a goal immediately before the final save key, waits to the end of the stretch, checks any post-save condition and reads the actual save from the FAT16 disk. An unchanged file or a missed goal stops the chain. The next boot substitutes only the save the previous boot earned. The player never supplies an archived outgoing save or writes game values.

Use `player/chain/NAME/marks/N.view`, `.png` and `.log` in game output to see the goal frame and the readings before each action. The first three log columns are the event number, machine milliseconds and action. A plus means a new press or wait. A line beginning with an equals sign is a script reading. The remaining columns follow the header in the chain file. To go back, change the instructions for stretch N and rerun from N. It uses the preceding disk mark. Start a new output folder for a new attempt history. A goal hit books the elapsed time since first trying the stretch, including time spent deciding, with the cumulative try count in the note. Multiple successful branches can have the same name. Their times overlap when a later stretch sends you back.

`port play-auto GAME replay NAME both` starts each side at the shipped disk. Use `off` or `on` for one side. Replay ignores development marks, reports the first failed stretch and archives each side's observations and disk marks separately. Both requires both chains and equal post-save views. It reports the first differing view and continues while the goals hold. A local ordinary mark of the same name still takes precedence. No external driver or book history is needed.

The chain uses the clock, disk file, count and last name of a timed archive. It checks the initial disk digest. The historical outgoing digests remain exclusive to the archive command. Add these files beside the archive in `play/`.

* `NAME.chain` starts with a space-separated list of fields to log, optionally followed by ` | CONDITION` to check after saving. Each following line is `STRETCH GOAL` or `STRETCH GOAL | SCRIPT` in archive order. Goals use the same fields, comparisons and text clauses as ordinary play.
* The timed prelude must lead to an absolute mouse event at index zero. Number the subsequent events from one. Omitting the script retains every recorded input. A script replaces the inputs between the pointer and the final save event. A leading `boot=MS` overrides the first relative millisecond wait. `A:B` copies events A through B exclusive, retaining each event's delay to its successor. `A:` runs up to the save. Write `KEY/MS` for a BIOS press followed by a wait, `-/MS` for a wait, or `look/0` for a picture. The default delay is 350 ms. Append `*N` to repeat. The save key and its final delay always come from the recording.
* `NAME.rules` holds optional routines called with `!name` or `!name,ARG,ARG`. Use an empty file if none are needed. These are bounded, whitespace-separated stack programs. Decimal arguments start on the stack in order. A number, variable, field or `ms` pushes its value. `=var` pops into a variable. Routines start at `:label`, call with `!label` and finish with `return`. Calls share variables and the stack within a single invocation. `@label` jumps and `?label` jumps on a nonzero popped value. `assert` requires nonzero. `log` reports a popped value.
* Use postfix `+ - * / % & | min max == != < <= > >= abs sgn`. A comparison produces zero or one. `[a,b,c]` pops a zero-based index and pushes the selected number or performs the selected press. Key instructions in rules include the slash. `KEY/~` takes the delay from the stack. Use hexadecimal BIOS words for punctuation that is also syntax.
* `read.FIELD` pops a byte offset and reads at that displacement from the named place using the field width. `far.FIELD` uses the word at the named place as a DOS segment and reads a byte at the popped offset. Both are read-only.
* `clear` empties a grid. `X Y MASK tile` defines a traversable cell with barred edges given by bits 0 through 3 in north, east, south, west order. `X Y ID goal` adds a destination. `X Y avoid` forbids a cell. `reset` removes destinations and exclusions. `X Y path` finds a shortest path and pushes length, first direction and destination ID, or three negative ones if unreachable.
