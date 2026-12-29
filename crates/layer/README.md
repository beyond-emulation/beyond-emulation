# Layer changes

Each game can supply a `layer.toml` and an `art/` directory. With neither, the layer offers no changes.

```text
port change GAME list
port change GAME on NAME
port change GAME off NAME
port change GAME add key NAME FROM TO
port change GAME add number NAME PLACE OLD NEW
```

Edits apply to future starts. The number command accepts decimal or `0x` bytes separated by commas, in memory order. OLD and NEW need the same length. The session checks the old bytes and handles undo. The key command remaps a physical key, including a held key. Use the core or browser spelling of each key.

## Data

Give each `[[change]]` a unique `name` and a `kind`. Optional `on` defaults to true. An optional `help` describes the binding. The help page uses the current switches and the actual keys.

Program locations use the `PART+OFFSET` or `PART:SEG:OFF` notation. Define a local field in `[fields]` with a location as the string value. The default is a little-endian word. Prefix a location with `byte:` or `long:` for another width. Append `@FIELD` to index by another field's value in bytes. The layer also reads `[result.NAME]` entries with `place` and `width` from `values.toml`. A local name takes precedence. Where a location ends in `>OFFSET` (hexadecimal) it is a far link: offset and segment lie at the place, the value lies OFFSET bytes behind the address they give. Several in a row (`PART+10>4>1A`) follow one link after another; with more than one, a link that is 0:0 makes the field missing. `sbyte:` is a byte that `{FIELD}` shows with its sign, tests still see 0 to 255. In texts `{FIELD:3}` is right-aligned in three places, `{FIELD:date}` turns minutes since 1 January into a day and a time, `{FIELD:about}` a day number into "EARLY MAY".

For a screen selected by code, set `enter` and `leave` to lists of places. An empty enter list starts active. For a screen selected by values, supply a `when` list of tests. All must hold. An `unless` list excludes the case where all its tests hold. Tests use `FIELD=VALUE` or `FIELD!=VALUE`. A value can be a decimal or `0x` number, an inclusive `LOW..HIGH` range, or alternatives separated by `|`. A missing field fails a test.

| Kind | Settings |
|---|---|
| `key` | `key` and destination `to` |
| `keys` | `bindings`, a list of `[FROM, TO]`: the key TO is held as long as FROM is, at least `tap` ms. `also` holds more of them for a place in the game: `when` tests, `bindings`, `help` (its line in the list of controls), `once = true` (TO is pressed once, however long FROM is held) and `quiet`, keys the game does not get there |
| `number` | `place`, `old` and `new` byte arrays, managed by the session switch across part loads |
| `type` | `bindings` array. Each row has `key`, a list of BIOS `words`, optional alternative `modifiers` and optional `when` |
| `pause` | `key` toggles a full stop. Optional `safe` places defer the stop to the frame boundary after the next matching pass. Press again to cancel or resume |
| `speed` | `key` cycles through positive `rates` as multiples of normal speed |
| `slots` | `save` and `load` keys and a `slot` name. The window processes these session requests and shows by itself what came of them: Game saved, Game loaded, No saved game yet, or why not |
| `away` | The machine stands still while the player is in another window. `say` is on the picture then, and it goes on by itself when he comes back. `back` is on the picture after a kept place was opened, until he presses any key, clicks, turns the wheel or moves a stick; a click counts in the game, a key still down 0.15 s later counts as held. With `line = true` in `window.toml` all words of the layer (`say`, `back`, the notes, the pace) and the signs of the window stand in a strip under the picture, in full screen in the black bar left of it, and nothing of them is painted on the game. `{here}` in it is the first `[[here]]` of the book that holds |
| `hold` | `key` toggles rules while the machine runs. Optional `available` tests gate input. `block` lists keys to consume while held. `suspend` tests preserve a hold across a temporary screen |
| `steer` | `directions` is a clockwise list of lists of interchangeable keys. Divide the `facing` field by `unit` to get its index. Type the `left`, `right` and `forward` BIOS words, spaced by `delay` ms. Optional `ready` tests gate forward motion. `stopped_by` names a hold |
| `pace` | The loop passing `at` runs at one steady rate. `rates` are steps a second, `first` the one it starts with, `slower` and `faster` the keys. The machine runs at `cycles` while the loop works, at the game's own speed while it waits and once the loop was left for half a second. `say` is the note on the picture (left out, the window shows the step as a sign) and `each` the text in the window's menu, with `{}` for the rate. Optional `long` places begin a job that takes longer than a step: from there to the next pass the machine runs `hurry` times faster |
| `axes` | Levers. At each pass of `at` the held keys and the sticks become one number in a field of the game. `axis` is a list of levers, `sets` holds several such lists (`when`, `help`, `axis`), the first whose `when` holds counts, one per vehicle or weapon; `say` in a set is a short note on the picture when its trigger is pulled; `stop` keys let every lever go. Settings of a lever below |
| `point` | A key puts the game's pointer on a spot and presses `press` for `tap` ms, `wait` ms later. `spots` have `keys`, `when` and `set` (field and value). Pressed too early it waits until the `ready` tests hold. With `click` (two fields, across and down) a left click in the picture puts the pointer there and presses the same key; `within` are the least and the most across and down the game itself lets its pointer reach. `follow` lets the pointer go along with the mouse. `acts` say what a button does on some screens (`when`) and in some part of the picture (`within`), the first that fits decides: `press` another key, `to` a dot the pointer goes to instead (a click on the words beside a picture means the picture), `say` words shown for a few seconds (without `press` the game gets nothing but the pointer). `help` of spots is shown where one of them would answer |
| `flag` | A switch without an effect of its own, for a lever's `home` or `mouse` to ask. With `choices`, one of the `numbers` for each and `first` it is a list in the window's menu |
| `picture` | `original` and `replacement` PNG paths under `art/`. Optional per-channel `tolerance` and number of allowed `misses` default to zero |
| `panel` | `title`, right-side `width` and `lines`. Use `{FIELD}` to display a live value, or a leading `>` for an accent line |
| `marks` | The numbers of the book's way on the game's own map. `when` and `unless` say when the map shows the land from above. `left`, `low` and `unit` name the fields with its left edge, its lower edge and its units a dot, `turn` is the line of the lower edge, `area` the dots of the map. `keep` lists places that stay free (`within`, optional `when`), `cover` the `ink` of the game's own name boxes and the length of a `run` of it that hides a number, `arrow` the `shape` and `inks` of the game's pointer, which stays on top. A click on a number means the point it stands for. It draws only and writes nothing into the game |
| `notes` | Short lines at the top of the picture. Each of the `notes` has a text `say`, with `{FIELD}` for a name out of `[names]`. With a place `at` of the program it comes when the game passes there and the tests `when` hold, and stays `ms`; with `end` too it stays until `ms` after that second place was passed. `while` lists tests that must go on holding. Without `at` it stands as long as `when` holds. A line that would not fit is refused when the file is read. It draws only and writes nothing into the game |
| `help` | `key` opens and closes a page with the given `title`. It stops the machine while open. Optional `book` lists files with further pages, see below |

A hold's `rules` are tables with an `at` place. Optional `when` and `unless` tests gate a memory write `set = ["FIELD", VALUE]`, a list of `typed` words or a near `jump` to another place in the same code segment. Use just `at` to register a stop without acting. For a vehicle controlled by keys, optional `throttle` has a speed field `value`, BIOS `words` indexed by speed with stop first, `delay` in ms and optional `ready` tests. Resuming asks for the stored speed.

A lever writes to the field `value`. `minus` and `plus` are lists of keys, `sticks` pad axes with a sign (`"+left_x"`, `"-lt"`), which count before the keys; `mute` lists sticks that silence the keys. `by` takes all four from a group in `[hands]`. `least` and `most` are the numbers for the two directions: two numbers are the smallest effect and the full one, in between in steps of `grain`; a longer list is taken as it stands. `rise` and `fall` are the steps from rest to full and back, `glide` lets a stick rise as slowly as a key. `own` makes the lever the only one to set the field, so nothing old stays in it. `hold` keeps the lever where it was when let go, as a throttle; it stops at rest until pressed again. `share` presses a button field in that share of the steps, `add` adds the number to the field at every step, `below` names a second field for the other direction. `home` brings a field back when the lever is let go: `value`, `to`, `near` (close enough), `with` (only while that switch is on), and with `reach` the lever's position is the distance from home. A lever with the same `by` and `value` keeps its position when the vehicle changes.

For aiming and firing a lever has more. `buttons` are mouse buttons that count as keys: 0 left, 1 right, 2 middle. `mouse` has a `way` (`"+x"`, `"-y"`) and `with`, the flag whose number says how many dots of the mouse are one `grain`; what does not make a whole grain, or more than fits into one pass, stays for the next, so no movement is lost. `aim` lists sticks that turn the lever by the square of their position, at most `pace` grains a pass. `far` is the furthest number that mouse and `aim` reach in one pass, where the keys stop at the second number of `least` and `most`. `finer` names a field of the game; each 1 in it halves the way of mouse, stick and keys, for a sight that comes closer. `within` keeps a field that `add` changes between two numbers. A `grain` may be a broken number where the game divides by itself; the lever then writes the first number that has the effect. `again` makes the lever a trigger: a press writes the number once, held it is written again after `first` passes and then every `then` passes, `again = [first, then]`, and only while the field is 0, so another key that waits there is not lost. A trigger rests when the number in the field `of` (what it fires) changes while it is held, also from one set to another, until it is let go and pressed again or the old number is back; a trigger that was held before any set held rests as well.

`[typing]` with `from`, `to` and `rest` names the game's typing routine: between the two places, and `rest` ms after, every key but the function keys goes to the game.

## The book behind the help key

`book = ["islands.toml", "book.toml"]` in the `help` change names files in the game's folder. The first page stays the list of controls, D, the right arrow or a click turns the page, A goes back, Esc closes.

- `[[page]]`: `at` (its place in the book), `title`, optional `when` tests, `text`. Only the pages whose tests hold at that moment are shown. At most 15 lines, each as long as the picture is wide; a line that does not fit is refused at the start. A line beginning with `>` is a heading.
- `[names.FIELD]`: `NUMBER = "WORD"`. `{FIELD}` then shows the word, in pages, notes and panels alike.
- `[[here]]`: `when`, `text`, `mark`. The first that holds says in words where the player is. A `mark` that stays changed for three seconds counts as an arrival: the window keeps a place then.
- `[[way]]`: `when`, `marks = [["1", 972, 784], ["2", 570, 863]]`: a label, map units to the east, map units to the north. The first whose tests hold counts. A change of the kind `marks` puts them on the map.

## Drawing

The original PNG is a template in game dots. Transparent dots are ignored. The replacement uses the target scale directly. A dot hidden by a cursor or other object is left alone.

Panel and help use `[theme]`. Give the `font` PNG path under `art/`, atlas `grid` as columns and rows, and `first` character code. Glyphs run in code point order. The alpha channel controls coverage. For opaque sheets use white letters on black. Set `letter` width and height, `advance`, `line`, `pad` and `rule` in game dots. The RGB colors are `paper`, `heading`, `ink` and `accent`. Optional `wide` is the width of the game's picture in dots: with it a line of help or a page title that would not fit in one line is refused when the file is read, with its length and the most that fits.

## Headless trial adapter

`port change GAME bench --screen SCREEN --screens LIST --script FILE` reads the trial screen list and timed control events. The optional `[bench]` table supplies the disk file, display columns, screen gates and key groups, peek variable, dump length, time limit and picture scale. A list path can also come from `PORTKIT_SCREENS`. The adapter supplies the trial's fallback for unconsumed keys. It never opens a window or sound device.

Use `--events` with semicolon-separated events in place of a file. `TIME shot PATH` writes a PNG. `--from SLOT` starts at a saved moment. `--trail` records all machine pictures and sound samples, RAM and video memory every second, and final memory, disk and layer state. Saving restarts the trail for comparison with another process.

Build the forwarding executable for scripts accepting only an executable path with `cargo build --release --workspace --bins --examples`. Set `PORTKIT_GAME`, `PORTKIT_GAMES` and `PORTKIT_SCREENS`, then pass the release `examples/bench_keys` executable as `--exe`. It passes the script arguments through to the adjacent release build of `port change GAME bench`.
