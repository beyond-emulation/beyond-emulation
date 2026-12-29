# The tool: its commands, the files of a game, and the interface of `machine`, `session` and `game`

## Build and run
- `cargo build --release` in the folder of this repository, then `target/release/port.exe` from there. One crate: `-p <crate>`.
- `port install GAME --to FOLDER --without "Sharp picture" --check` omits the named switches and any switches that require them. Repeat `--without NAME` as needed. They stay off when opening older saves. Reinstalling keeps `Player`, including `settings.toml` with the last window position, size, maximized and full-screen states.
- The first window uses the Castlevania measurement of 1710 × 1237 at 540,451 on 5120 × 2160. Other games use their picture and panel proportions, preferring a clean scale within 3% of that height. The shares scale with the monitor. A missing monitor falls back to the first placement.
- `--check` runs an isolated copy on a hidden desktop with muted audio. It measures the first window, moves and resizes it, then checks both measurements after reopening. Wizardry I uses its keyboard controls for the input check.
- `port run <game> --points`: the game with every change switched off against the comparison points of its `[points]`, and again from a moment in a fresh process (10 s for Hard Nova). Run it after every change that touches a session.
- Store: `PORTKIT_STORE`, else `store` beside `port.exe`, else `./store`. Game folders: `PORTKIT_GAMES`, else `games` beside `port.exe`, else the nearest `games` above the current folder. Output: `PORTKIT_OUT/<game>/`, else `out/<game>/`. The core's own lines: `PORTKIT_CORE_LOG=<file>`, else nowhere.
- Which core a session runs on: `With { core: Some(path) }` if given; a moment on the core it was made on, found by its print (`store/core/<print>.wbx`, `dosbox.wbx`, `recording.wbx`); a fresh start on `PORTKIT_CORE` (a name in `store/core` without `.wbx`, or a path), else on `dosbox.wbx`. Only the recording core, `recording.wbx` (`PORTKIT_CORE=recording`; `game::recording_core()`), can make a tape. Plays from a fresh start run equal on both; a moment stays on its own core, it cannot be carried over.
- The tool calls `command(args)` of your crate; `args[0]` is the command itself (window: play, window; twin: twin, judge; book: book, price; layer: change; find; player: play-auto; pack: install; rewrite), `args[1]` by custom the game. Return 0 passed, 1 failed, 2 wrong use. A crate that brings changes also offers `pub fn changes(game: &Game) -> Result<Offered, String>` (layer, rewrite); `Offered` is a list of (change, on at the start). The tool already registers both.

## The commands that drive a game
One game has one running state, `now.moment` in its output folder. Each command is a process of its own: it takes the state up, acts, puts it back. Returns 0 done, 1 not reached, 2 wrong use. `start`, `run`, `stop`, `trace` take keys: `--keys FILE`, `--press "+500 press enter; +200 mark NAME"` (words: `Script` below); a key still down when the command ends is let go. With `--picture FILE.png` (also `load`) they leave a picture.

| Command | What it does |
|---|---|
| `start GAME [HOW] [--file NAME=FILE]` | a fresh machine until the game is up; `--file` changes or adds a file on the game's disk |
| `run GAME [--ms N]` | goes on: N ms, or to the end of the keys, or 1 s |
| `stop GAME PLACE.. [--places FILE] [--within MS] [--pass N]` | goes on until the game is about to carry out one of the places (the Nth time); shows the registers. Not reached (60 s): the state stays as it was |
| `read GAME [WHAT..]` | without WHAT all registers. `AX`, `PLACE/BYTES`, `DS:SI+4/BYTES`, `@ADDRESS/BYTES`, `picture@OFFSET/BYTES` (the picture memory); BYTES in decimal, all else in hex |
| `write GAME WHERE=HEXBYTES.. AX=HEX..` | memory at any time, registers only at a stop |
| `trace GAME PLACE.. [--places FILE] [--ms N] [--lines N]` | goes on and tells each pass with its registers, then the count for each place and the places never passed; the state stays as it was. FILE: a place a line |
| `save GAME NAME`, `load GAME NAME` | keeps the state under a name, goes back to it |

## Game folder `games/<name>/`
| File | Read by | | File | Read by |
|---|---|---|---|---|
| `game.toml`, `lend.toml`, `cards/lend-*` | `game` | | the other `cards/` | `twin` |
| `window.toml` | `window` | | `values.toml`, `sizes.toml` | `find` |
| `layer.toml`, `art/` | `layer` | | `play/` | `player` |
| `install.toml` | `pack` | | `rewrite/` | `rewrite` |

`lend.toml`: changed numbers and lent table entries, see below. `game.toml`: `title`, `files` (folder in the store), `parts` (program files, `["*.EXE"]`), `up` (the part that marks "the game is up"), `settings` (DOSBox-X lines), `joysticks` (0 to 2), `[start] command, cycles, settings`, other starts `[start.<name>]`, `[points] keys, expected, start`, `[script]` (a game whose rules are script code, see below). An unknown word in it is refused.

## `machine`: the core, no game in it
- One frame is 10 ms (`FRAME_MS`). `memory(RAM | VIDEO | DISK)`, `areas()`, `ram()` (writable), `picture()` (as the core draws it: a 320x200 game comes as 640x400), `sound()` (stereo, 44,100 a second), `cycles()`, `set_cycles(n)`, `ms()`.
- `registers() -> Regs`: numbers, index with `EAX..GS`, `EIP`, `FLAGS`, `LINEAR`; `REG_NAMES`. Up to 4,096 stops.
- Only on the recording core (`can_listen()`), on another one `None` or false: `time()` (processor cycles since power-on), `pass(cycles)` (the machine's clock goes on by so many cycles, over several ms too, while the game carries out nothing), `left()` (at a stop: the cycles left before the machine looks after its clock and interrupts again), `colours()` (the 256 colours, 0 to 63 for each part), `set_colour(n, [red, green, blue])` (the whole screen shows it within 30 ms).
- Only one machine is awake at a time in a process: `park()` one, then start, load or `wake()` the other. A machine is made, used and dropped on one thread.
- `key_number(name)`, `key_name(n)`: the core's names (`up`, `p`, `1`, `kp8`, `leftshift`) or a browser's (`ArrowUp`, `KeyP`). `typed_key(name)`: the BIOS word. `disk::for_folder`, `sha256::hex`.
- In the image of a whole disk: `disk::spans_of(image, "FOLDER/FILE") -> Option<Vec<Range>>` says where a file's bytes lie, `disk::write_into(&mut image, "FILE", at, bytes)` changes some of them; the file keeps its length.

## `session`: a running game with changes
- `Place`: `PART:SEG:OFF` or `PART+OFFSET`, hex, from text with `parse()`; the offset counts from where the part is loaded (in a COM, 100 is the first byte of the file). Never a memory address.
- `parts()`: `known()` (each file with its bytes, `header`, `lead`), `loaded()`, `linear(&place)`, `place_of(address)`. The session finds the parts itself after every program load, by DOS's own list (packed programs too) and by content.
- `advance()`: one frame to its end. `begin()`, `go_on()`, `next() -> Step`: `Frame`, `Before(place)`, `After(place)` at a probed place, before and after our changes act there. At a stop `registers()`, `set_registers()`, `here()`, `world()`.
- `looks()`: how often the game has looked for a key. `waits_for_a_key()`: true only while it really stands in a read. `script_here() -> Option<Place>`: at a stop, the script instruction about to be carried out.
- `run_for(ms)`, `run_to(&place, limit_ms) -> bool` (waits there), `run_up(limit_ms)`, `play(&mut script, to, limit_ms) -> Halt`: `Time`, `Place`, `Mark(word)`, `End`; `play_to(&mut script, &[places], limit_ms)` stops at whichever comes first.
- `Register` (`"ax"`, `"bl"`, `"esi"` with `parse()`): `get(&regs)`, `set(&mut regs, value)`. `Pointer` (`"ds:bx+f45"`): `linear(&regs)`. `Spot` (`"ds:[ds:600]+2E0"`): a pointer that also counts with words of the memory, `linear(&regs, ram)`, `word(&regs, ram)`. `hex_bytes("0A 0B")`.
- `watch(&[Place])` counts passes, `passed()`; `probe(&[Place])` makes `begin`, `go_on`, `next` return there.
- `key(name, down, repeat) -> bool`: every key of the player comes here first; not taken = it goes to the game. `blur()`, `held()`, `press(name, ms)` (straight to the game), `type_key(word)`, `mouse(x, y, move_x, move_y)`, `click(x, y, button, down) -> bool` (0 left, 1 right, 2 middle), `joystick(n, state)`.
- `dots() -> Picture`: the picture in the game's own dots (320x200 as 320x200). Every position counts in these dots, from the top left of the game's picture; the side rooms lie at negative or larger numbers. `size()`: dots with the side rooms.
- `picture((x, y), &mut Picture)`: the dots enlarged by whole numbers, with the changes' painting and side room; the window shows it as it is. 320x200 at (4, 5) is 4:3 exactly.
- `sound()`: silence while a change holds the world. `now()`: machine ms, stays while the world is held. `clock()`: goes on.
- `guard(Some(&What))`: from now on the session keeps every event that fits (`What` as for a tape, see `tape`), `guarded() -> Vec<Event>` hands out those since the last call, `who(&event)`, `script_of(&event)` say who did it; `guard(None)` ends it. The same events as on a tape of that time. Recording core only.
- `add(change, on)`, `switch(name, on)`, `switches()`, `told()` (a line for each change: its switch, how many of its numbers are in place, what it says of itself), `change::<T>(name)`, `renew()` (after a change's places or numbers changed), `asked() -> Vec<Ask>` (`Save`, `Load`, `Speed`, `Cycles`, `Quit`: the driver carries them out). `rooms()` (the memory changes hold in the machine right now), `is_untouched()` (nothing of ours lies in the machine: it is the original).
- `save() -> Moment`, also in the middle of a frame; `load(&Moment)` in a session with the same core, disk and settings. A change the session does not have is dropped and its numbers are put back; one the moment does not know goes back to its first state.
- `Script::new(text)`: keys from a file, times on the session's `clock`. `12000 12100 enter` (from, to) | `+500 press enter [ms]` (after the line before) | `~3 press enter` (after 3 looks for a key, or as soon as the game waits in a read) | `+0 down tab` | `+0 up tab` | `+0 type enter` | `+0 switch NAME on` | `+0 mark WORD` | `# remark`.

### The contract of a change (`trait Change`)
| Function | When, what |
|---|---|
| `name`, `keep(&mut Put)`, `restore(&mut Take)` | required: every change saves and loads its own state |
| `places() -> Vec<Place>`, `at(which, &mut World, &mut Regs)` | the game is about to carry out that place; changed registers are written back |
| `numbers() -> Vec<Number { place, old, new }>` | put into memory wherever `old` lies there, after each load of a part and before each frame; put back when switched off; never on the disk |
| `tick(&mut World)` | before each frame, also while the world is held |
| `key(&mut World, name, down, repeat) -> bool`, `blur()`, `click(..) -> bool` | true = taken, the game does not get it. `name` is always the core's name |
| `stands() -> bool` | true = the machine does not go on |
| `room() -> Room`, `paint(&World, &mut Canvas)` | side room in dots; painting at the asked scale. `Canvas`: `pixels, width, height, dots, layout { scale, game, left, right, top, bottom, taken }`; `taken` is the room changes before this one use |
| `picture() -> Option<&Picture>`, `sound() -> Option<&[i16]>` | our own picture in dots in place of the core's, our own sound of this frame (stereo, as many samples as the core's) in place of the core's; the first change that is on and gives one counts. The game goes on underneath |
| `switched(&mut World, on)` | after the switch was moved |
| `loaded(&mut World, part)` | a part was loaded afresh while the change is on; when it is switched on, once for each part that lies there. A change that is off is never handed the machine |
| `inside() -> bool`, `left()` | `inside`: the machine is still in something of ours, it cannot be taken back yet. `left`: it was taken back, forget where it lay |
| `told() -> String` | one line on how the change stands, shown by every command |

`World`: `find(&place)`, `base(part)`, `segment(part)`, `is_up()`, `byte/word/long(at)`, `set_byte/word/long`, `put(at, bytes)`, `keys_waiting()`, `type_key(word)`, `type_name(name)`, `press(name, ms)`, `own_room(bytes) -> Option<at>` (memory of our own in DOS's upper memory, out of the game's way; taken back when the change is switched off, once the machine is out of it), `lay(&place, bytes)` (put, and taken back when switched off), `leaving()`, `now`, `clock`, `asks`. `linear(segment, offset)` gives `at`.

`World`, for a change that does a routine's work itself: `picture_memory()`, `put_picture(offset, bytes)` (offsets as `picture@`), `looked()` (counts as a look of the game for a key), and `time()`, `pass(cycles)`, `left()`, `colours()`, `set_colour(..)` as in `machine`. A change that writes through `world.ram` itself calls `wrote(at, bytes)` afterwards, else its bytes are missing on a tape; `put`, `set_byte`, `put_picture` and the others do it by themselves.

### Lending: `lend.toml` (examples: `[stars]` and `[skill]` in `games/hardnova/lend.toml`)
- `[stars]`: a change, its name is its switch. `on = false`: at the start; without the line on. `numbers = [["SPACE:0192:0804", "5E", "7E"]]`: place, bytes there, new bytes; into memory after each load of the part, never onto the disk.
- `[[stars.tables]]`: `first = "SPACE+00F45"` entry 0 of the game's table, `bytes = 2` of one entry, `old = 48` entries the game has, `lent = ["0A 08", "1E 24"]` first content of the entries behind them (or a number: so many empty ones), `rules = [{ at = "SPACE:0192:0806", address = "ds:bx+f45", back = "SPACE:0192:080A" }]`.
- `at`: the instruction that uses the entry. `address`: its operand as a listing prints it; when it points past the old end, our entry is handed out. `back`: where the registers get their old values again; needed when the game goes on using them (a counter, `ds`), left out when an address is worked out once and used for long.
- The lent entries lie in memory of our own; only the segment register changes. With `room = "PART+OFFSET"`, a free spot of the game within reach of the segment, the offset register changes instead, and one rule can cover many uses.
- A list that stands in every record of the game: `records = 16` so many records, `apart = 192` bytes from one to the next; `first` and `room` are those of the first record. (`records` without `room` is built, but no game has used it yet.)
- A table without `bytes` is one of texts lying one behind the other: `lent = ["Endurance:*"]`, each with the game's own end mark. Its rule stands where the game holds the start of the table and the number of the text wanted: `{ at = "GRAFX:010F:09CA", address = "es:di", entry = "ah" }`, `entry` being the register with the number.
- A list the game saves: `saved = true` with `room`, bytes that the game saves and loads but does not use. We never fill them, so `lent` is only how many; what the game writes there stays, also with the change switched off. A room right behind the list needs no rule, only the changed number that counts the list.
- Not covered: a copy or disk write over the whole table in one go, unless the entries lie in a `saved` room.

### A game whose rules are script code: `[script]` in `game.toml` (example: `games/wizardry1/game.toml`)
The program file is only a loader; the rules lie as script code in a disk file and an interpreter carries them out. A place in it is `DISKFILE+OFFSET`, as `find` writes it in `sizes.toml`, and works like any other: `stop`, `read`, `write`, `trace`, `probe`, `watch`, `numbers` and `places` of a change. The session finds the pieces in memory by content.

| Word | Meaning (offsets in the file, hex) |
|---|---|
| `file` | the disk file |
| `interpreter = ["START+BYTES"]` | pieces that are machine code: the interpreter itself |
| `routines = ["START+BYTES", ..]` | pieces that are script code |
| `within = "PLACE+BYTES"` | the memory in which the running pieces lie. Give it when the game keeps whole copies elsewhere: those are then left alone |
| `fetch`, `position = "ds:si"` | the interpreter is about to take the next script instruction here, and where that instruction lies |
| `loaded = ["OFFSET", ..]` | the interpreter has just brought in a piece here. The pieces are also looked for after a file read that touches one, and at a program's start and end |
| `index = { at, entry, table, into, size, unit }` | the one instruction that reaches entries of all tables: where the entry's number lies, where the table's start lies, the segment register, the byte with the size of an entry (may be left out), bytes in one unit of it |

A stop inside script code costs about 1 microsecond for every script instruction carried out, only while such a stop is set.

### Lending in a script machine (example: `games/wizardry1/lend.toml`)
- `[[seven.lists]]`: `name`, `bytes`, `old`, `lent` as for a table, `room = "PLACE"`: a free spot within 64 KB of the script machine's segment, always needed. An entry number from `old` on is given ours.
- Which table is meant, one of two: `start = "ds:[ds:600]+2E0"` (the table lies there; good when many instructions use it), or `places = ["WIZ1.DSK+055D4", ..]` (the script's own indexing instructions; for a table that lies on the stack).
- `cleared = [..]`: script places where the game empties its list; ours goes back to its first content there.
- `jumps = [{ at = "WIZ1.DSK+0D8ED", from = 8 }]`: at this choice by number, `from` and above count one less (`less = 1`), because the longer list has moved the choices behind it.

### The check of a lending: `port twin GAME CARD`, a card with the word `lend`
`cards/lend-<name>.toml` (examples: `hardnova/cards/lend-stars.toml`, `wizardry1/cards/lend-seven.toml`). Every case in a process of its own, eight at once. Then every number, rule, way back, list, clearing and jump is left out once and one lent entry changed by one bit; each must be noticed by a case or be named in `silent`. `--whole` leaves these faults out. Returns 0 passed, 1 failed, 2 the check itself broke.

| Card | Meaning |
|---|---|
| `wish`, `lend` | one sentence; the change in `lend.toml` |
| `from = "FILE"` | the change is taken from this file in `cards/` instead: the same thing lent another way |
| `start`, `disk = ["FILE+OFFSET=HEX"]` | which start; bytes changed in the game's files before it |
| `silent = ["number PLACE", ..]` | faults no case can notice, by their name in the output |
| `boot` | keys (words of `Script`) up to the moment all picture cases begin from |
| `begin`, `look` | for plays: where the case's `set` is put in (only needed with `set`); where the game looks for a key (without it the session counts the looks itself) |
| `picture = ["START", "BYTES"]`, `memory = ["WHERE/BYTES"]` | for plays: what is compared, hex in the picture memory; the game's own numbers (without `memory` the `mem` lines of a play are passed over) |
| `[clock] places, answer` | where the game asks the BIOS clock, the register with the answer |

- A picture case (`name`, `set = ["PLACE=HEX"]`, `ms`, `passes`): the picture after `ms` must be the one the untouched game draws when the lent entries stand in its own table (once over its first entries, once over its last). Then: switched off again it is the untouched game; a moment kept between a rule and its way back goes on equal. Texts and `saved` lists need a play instead.
- A play (`name`, `play = FILE`): keys and prints, a line each: `LOOK key WORD`, `LOOK see PRINT` (picture), `LOOK mem PRINT` (numbers); LOOK counts the passes of `look`, or is `read` when the game waits in a read; PRINT is the start of a SHA-256. `after = CASE` goes on from that case's disk, `change = ["FILE+OFFSET=HEX"]` alters it first, `ends = ["WHERE=HEX"]` holds at the end, `clock = true` makes every clock answer one more than the last. `off = true`: the change is there but switched off, and every stop must equal the untouched game in memory, picture memory, time and disk; the game never writes into the rooms of the lent entries, and what lies in a `saved` room changes no picture.
- `port twin GAME CARD --record` writes the play files of all cases with `keys = "+2000 type space; +1500 mark end"`: each key goes in at the game's next look for one after so many ms (at once when it waits in a read), `mark` is a step without a key. Played with the change on, with `off = true` on the untouched game. A picture of each step lies in `PORTKIT_OUT/<game>/lend/<card>-<case>/`: look at them, because the check afterwards only says that nothing has changed since. Two things can speak against a recording: `ends`, and a second card with `from` that goes through the same plays (`hardnova/cards/lend-skill-apart.toml`; it found a fault the first card had recorded as right).
- `PORTKIT_SEEN=FILE.png` keeps the picture that differs.

## `game`: the folder and the store
- `Game::open(name or folder)`, `path(file)`, `data("layer.toml") -> Option<Table>`, `programs(&[])`, `told` (game.toml itself). `lend(&game, LEND_FILE, name, fault)` makes one change of `lend.toml` or another file, `faults(&game, LEND_FILE, name)` lists what can be left out of it.
- `start(how)` ("" is the main start), `start_with(&With { how, changed: files on the disk changed or added, disk: the whole disk, core, bare: no changes })`, `load(&Moment)`, `load_with`. A cold start from the disk a run left: `With { disk: Some(session.machine.memory(DISK).to_vec()), .. }`.
- `moment(name)`, `keep(name, &Moment)`, `moment_file(name)`: moments in the output folder, or at a path ending in `.moment`.
- `book(&Line { game, work, name, minutes, passed, note })`: a finished piece of work leaves its line in the book. The tool hands in `book`'s `record` with `set_book_sink` at its start; without it, or when the book refuses, the line goes into `book/lines.txt`. `store()`, `read(path)`, `write(path, bytes)`, `keep_picture(path, &Picture)` (PNG).

## `tape`: a recording of everything the game does

From here on it only grows. To begin: `PORTKIT_CORE=recording port start GAME`, then `port tape GAME --out FILE --ms 60000`.

A tape holds, in the order it happened: every read and write of the game's memory and of the picture memory, every port, every call of DOS and BIOS, every routine entered and left, and which instructions ran. Each event says who did it, where, how wide, which value and when. Taking the instruction itself out of memory is not an event.

It holds everything from the moment the first program of the game lies in memory. What comes before (the core lays down its BIOS and DOS) is not all on it: do not begin a tape at power-on.

### Commands
| Command | What it does |
|---|---|
| `tape GAME --out FILE [--from NAME] [--stay] [--keys FILE] [--press ".."] [--ms N] [--only WHERE/BYTES].. [--kinds LIST]` | goes on as `run` does, with the same keys, and writes a tape of it. `--from NAME` begins at a kept moment and leaves `now` alone (several at once are possible); `--stay` leaves `now` as it was. `--only`: just the reads and writes of these bytes (many times `--only` allowed). `--kinds`: some of `read,write,in,out,call,enter,run`; without it all |
| `tape show FILE [--at WHERE/BYTES].. [--place PLACE].. [--kinds LIST] [--step N] [--from EVENT] [--to EVENT] [--back] [--lines N]` | the events, a line each; `--at` those that touch these bytes, `--place` those of this instruction, `--step` those between look N and look N+1, `--back` the newest first |
| `tape who FILE WHERE/BYTES.. [--kinds LIST]` | every place that read or wrote these bytes: how often, how wide, first and last event |
| `tape last FILE WHERE/BYTES [--before EVENT]` | the last writer of each byte before that event |
| `tape steps FILE [--lines N]`, `tape ran FILE [--step N]` | the looks for a key; the instructions that ran |
| `tape said FILE "TEXT"` | finds a text as the screen shows it (`"HEALTH: 25 OF 25"`; blanks and small or large letters do not count) in what single instructions read one after the other, and for each number in it who read that value from where just before its first digit: that is where the game keeps it. Nothing there: the reads earlier in the same step |
| `run GAME --points --tape FILE` | the comparison points with everything recorded: the game must not notice |
| `tape check FILE [--plant all]` | is the tape complete: start memory plus every write gives the end memory, and every read shows what lies there at that moment. `--plant`: the same with a fault planted, one after the other; each must be caught |

WHERE as everywhere: `PLACE`, `@ADDRESS`, `picture@OFFSET`, and `port@NUMBER`. EVENT is the number `show` prints before a line.

### Library
```
let what = What::default();                                        everything
let what = What { kinds: "read,write".parse()?, only: vec!["HMS+01C20/192".parse()?], ..What::default() };
let tape = tape::record(&mut session, &mut script, Some(60_000), &file, &what)?;      ms, or None: to the end of the script
let taking = Taking::start(&mut session, &file, &what)?;           whatever drives the session now is on the tape
let tape = taking.end(&mut session)?;
let tape = Tape::open(&file)?;
```
| Call | What it gives |
|---|---|
| `tape.about()` | `About { game, core, disk, what, events, ms, frames, steps }`; the last three are ranges (from, to) |
| `tape.events()` | an iterator over `Event`, in order. Narrow it first, that is what is fast: `.within(&[Span])`, `.kinds(kinds)`, `.steps(5..9)`, `.numbers(a..b)`; `.back()` from the newest |
| `tape.event(number) -> Option<Event>`, `events.places(&[Place])` | one event; only what these instructions did |
| `tape.who(&event) -> &Doer`, `tape.doers()` | who did it; all doers, `by` is the index |
| `tape.script(&event) -> Option<&Place>` | the script instruction under way, in a game with `[script]` |
| `tape.place_of(&event) -> Option<Place>` | the bytes it touched, as a place, as the parts lay at that moment; `tape.linear(&place, number) -> Option<u32>` the other way |
| `tape.registers(&event) -> Option<Regs>` | at `Call` and `Back`: all registers |
| `tape.touched(&span, kinds) -> Vec<Touch>` | all places that read or wrote a span: `Touch { who: Doer, by, kind, count, widest, first, last }` |
| `tape.last_write(&span, before) -> Option<Event>` | the last write to any byte of the span before that event. For many questions in one walk: `let mut last = LastWrites::new()`, `last.see(&event)`, `last.of(area, at) -> Option<u64>` |
| `tape.steps() -> &[Mark]`, `tape.step_of(number)` | `Mark { step, number, ms, frame }`: one for each look for a key, `number` the first event after it |
| `tape.ran() -> Vec<Ran>`, `tape.ran_in(step)` | `Ran { place, steps, first }`: the places that ran and in how many steps |
| `tape.start() -> Memory`, `tape.end() -> Memory`, `tape.memory_at(number) -> Memory` | `Memory { ram, picture }`; `memory.follow(&event)` takes an event over |
| `tape.said(text) -> Vec<Said>` | `Said { first, last, numbers }`: the first and last letter's event; `Number { value, reads, just_before }` |
| `tape.check(plant: Option<Fault>) -> Checked` | the completeness check; `tape.left_out(n)`: n single writes left out, one after the other, and how many of them the check notices |

`Event` (a plain copy, no text in it; more fields can come):
| Field | Meaning |
|---|---|
| `number: u64` | which event of the tape, from 0 |
| `kind: Kind` | `Read`, `Write`; `In`, `Out` (ports); `Call`, `Back` (a service or interrupt begins, returns); `Enter`, `Leave` (a routine); `Run` (this instruction ran for the first time in this step) |
| `area: Area` | `Memory` (the processor's addresses), `Picture` (offset in the picture memory, as `picture@`), `Port`, `Void` (no memory behind it: a write to ROM, an empty address) |
| `at: u32` | address, offset or port. `Call`, `Back`: the interrupt's number. `Enter`: the routine's first instruction, `Leave`: where it goes back to, `Run`: the instruction |
| `bytes: u32`, `value: u32` | 1, 2 or 4, and the value read or written. `Call`, `Back`: AX. `Enter`, `Leave`: the stack (SS:SP as an address), the same for an `Enter` and its `Leave` |
| `by: u32`, `script: u32` | short numbers for `who` and `script`; equal numbers are the same doer |
| `ms: u64`, `cycle: u32`, `frame: u64`, `step: u64` | machine ms, processor cycles into that ms, frame, and `session.looks()` at that moment |

`Doer { place, service, change, address }`:
- An instruction of the game: `place` is that instruction.
- DOS or the BIOS at the game's request: `place` is the game's `INT` instruction, `service` is `Some(Service { number, function, hardware: false })`, `function` = AH at the call. A file read into the game's buffer is a write by that call; a file write reads the game's memory.
- The machine by itself (timer, keyboard): `place` none, `service` with `hardware: true`. The game's own interrupt routines are ordinary instructions of the game.
- One of our changes: `change` is its name.

An access to the screen window (A0000 to BFFFF) is two events: one in `Memory` with what the processor handed over or got, then one in `Picture` with the bytes that came to lie there (up to four, one for each plane) or were fetched. So the picture memory can be followed for every screen kind without knowing its modes.

A `Span` is `WHERE/BYTES`, read with `parse()`; `Span { at: Where, bytes }`, `Where::{Place(Place), Address(u32), Picture(u32), Port(u32)}`. A place that lies elsewhere after a new load is followed.

### The file
One file, first line `port tape 1`. Blocks of 262,144 events, packed, each with a list of the pages it touches, so a question about a few bytes opens a few blocks; the start memory at the front, the end memory, the doers, the steps and where the parts lay at the back. Only this crate reads and writes it. A tape without its end (the process was ended) is refused. Tapes contain the game's own data: they stay out of git and out of anything given away.

## `window.toml`: words for a game that is played for days (example: `games/flames/window.toml`)
- `away = "NAME"`: the switch of the kind `away` in `layer.toml` that holds while another window or a menu is in front.
- `pages = "NAME"`: the switch of the kind `help` whose pages the Help menu opens.
- `keeps = { minutes = 5 }`: the window keeps places by itself: one every so many minutes, one at every arrival (`[[here]]` of the book), one at every press of the save key. The Play menu lists them with place and date; the oldest go first. A place this version cannot open is put aside as `.refused` and the player is told. Going back to a place, by the save key or by the Play menu, leaves the player's switches and choices as they are now; a switch whose bytes do not fit the place stays off there and never keeps the place shut.
- `[[start]]`: an entry of the Play menu that starts the game anew. `label`; optional `keys`, a script as in `play/` that ends with `mark play`; `page = true` opens the first page of the book on arrival. An entry without `keys` runs `intro`. `first = true`: a copy without a kept place opens here and not at the end of `intro`; the installer's check rehearses it, also with its last key left out.
- `[manual]`: the original manual, in the tab Manual of the window beside the game. `file` (a PDF beside the program, or a folder of pictures with its name, which goes first), `label`, `before` (pages before printed page 1, a sheet of two pages counts as two), `whole = true` (wide sheets are single pages), `chapters = [["NAME", PAGE], ..]` (the list in the tab, and a submenu of Help that opens the page there). Several booklets: one `[[manual]]` each. Without the file there is no submenu, and the Help menu and the tab say that it is missing. `manual.toml` beside it says which printed page belongs to which screen, with the conditions of `book.toml`; in a game with several booklets a `[[page]]` names its booklet, `book = "LABEL"`, and one without that means the first. A `[[map]]` has the same form and names the page with the map of a place: that page goes along with a question, the window does not turn to it. `ask.md` is what the one who answers in the box Ask should know about the game, `advice.md` what was seen to win in it and what was seen to fail. More: [COMPANION.md](COMPANION.md).
- `about = ["LINE", ..]`: lines at the end of the Help menu.
