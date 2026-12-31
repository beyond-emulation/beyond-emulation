# The chart: what the Plus Page draws

One value, `chart::Chart`. A game fills it, the page draws it, neither knows the other. `Chart::read` and `written` turn it into text and back; `src/sample.toml` is a whole one. Build every part with `..Default::default()`: fields may be added, none is taken away.

| Field | Meaning |
|---|---|
| `revision` | a number that changes whenever anything in the chart changed; the page redraws on it |
| `depth` | how many levels the game has, 0 when unknown |
| `place` | none: no party in play. Level 0 (`TOWN`) is the town, `name` says where in words |
| `levels` | only levels the party has been on, any order |
| `Level.origin` | corner of 0, 0. South-west: y grows to the north (Wizardry). North-west: y grows to the south |
| `Level.squares` | only squares the party has seen. A square not in the list is blank paper |
| `Square.faces` | north, east, south, west. `Wall` for a secret door not found yet, `Secret` once found, `Unknown` when the game showed nothing |
| `Square.kind` | `Plain` until the party has met what is there |
| `Square.text` | what the pointer adds to the mark, for example "to level 2" |
| `party` | in marching order |
| `Member.is_down` | cannot act: asleep, stone, dead, ashes, lost |
| `Member.status` | the game's own word |
| `Member.points` | per school the points left for spell level 1, 2, 3 ... |
| `Member.spells` | names of the spells known |
| `Item.is_unknown` | not identified yet; `name` is what the party sees |
| `roster` | the others in town; may stay empty |
| `journal` | major events only (his ruling F17), any order. `number` runs from 1 and is never used twice; level 0 is the town |
| `keys` | the keys the game takes at this moment, in the order of its own screen: `key` as `machine::key_number` knows it (`r`, `enter`), `text` what it does (`Reorder`). The tab Controls lists them and a click presses them. Arrow keys are listed but not clickable: he walks by keyboard only (AN 12) |
| `casting` | only while the game asks for the name of a spell: `who` the place in `party` (from 0), `at` `camp`, `fight` or `chest`. The tab Spells then lights up and a click types the name and Enter |

The tab Spells needs a second thing, a table of the game that never changes: `spells.toml` in the game's folder, `[[spell]]` with `name` (as in `Member.spells`), `school` (as in `Points.school`), `level`, `at` (`camp, fight`), `text`. Without that file there is no such tab.
