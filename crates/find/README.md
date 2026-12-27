# Find

Use `port find GAME value|uses|sizes|kind|screen NAME`. Putting the verb before GAME also works. When omitted, NAME defaults to the verb. The tool reads `[search.NAME]` in the game folder's `values.toml`, or `sizes.toml` for sizes. Command options override the corresponding fields for this invocation. The tool writes results back as TOML and reserializes the file, including unrelated tables, so keep notes as data. It preserves other searches but drops formatting and comments.

## Prepare and replay

The dynamic commands start the bare game, wait for its program to load, then run `setup` as a session script. End it with a delayed mark to wait for a specific picture. Use `--start NAME` for another start or `--replace DOSFILE=PATH` for a different input file on the emulated disk. The store is read only.

- `--save MOMENT` saves the starting point immediately after setup. `--prepare --save MOMENT --shot` stops there and writes a PNG of the game's dots.
- `--from MOMENT` loads that starting point instead of running setup. Saved moments include disk changes.
- `keys` is a session script, `ms` its duration. `--keys PATH` reads a script from a file. Relative times start from this moment. Absolute times use the session clock. Use one command per line.
- `--shot` writes pictures to the game output folder. For a sequence of acts it also writes the picture after each act.

## Value

Set `width` in bytes from 1 to 4 and optionally `before`. Specify `keys`, `ms` and `expect`, or give `acts`, an array of tables, each with its own script and duration. Each act can give an absolute `expect`, signed `delta`, or `trend` of `up`, `down`, `same` or `changed`. Values are unsigned little endian. `part` narrows the memory search to a loaded program.

The active and idle timelines share a saved moment. One session replays them in turn. A match must follow the predictions and remain constant at every idle checkpoint. The result records the count and up to `limit` observations (default 32). Only a unique candidate gets a `place`. A unique match can still be a display copy.

For a number on the picture, set `labels` to a table mapping field names to literal text immediately before their decimal digits. `anchors` is an optional list of text fragments that must occur in the letter stream. The tool ranks byte readers by the number of labels with actual digits. It then looks for reads in the gaps just before those digits and picks the reader explaining the most observations, preferring the earliest read on ties. `width` can constrain the numeric reads. `part` selects the drawing program. Large searches replay batches from a common moment with the letter reader in every batch. Adjust `max_reads` or shorten the recording if the trace fills.

`[result.NAME]` records the readers and their coverage. `[result.FIELD]` records each unambiguous number and its place. `names` can list length-prefixed strings read by the letter reader. With `name_width` set to the padded text length, the tool looks for equally spaced records with printable, period-padded names. A regular run indicates possible records and says nothing about which ones are active.

## Uses

Use `port find GAME uses RECORDING --value FIELD --from MOMENT` with a script and duration for RECORDING. Without `--value`, the tool looks up NAME itself in `[result]`. To trace an explicit range, give `--place PART+HEX --width BYTES`. `[uses.NAME]` contains executed operand sites with read and write counts. Both operations count for a read-modify-write. Only the observed path is covered.

The operand tracer uses decoded x86 sites, register values and real-mode segment arithmetic. `bits` selects the decoder mode. `code_begin` and `code_end` restrict candidate sites to an interval of offsets in the selected part. Loaded bytes seed the probes, with on-disk bytes for other parts in the uses search. Dynamic overlays, self-modifying code, protected-mode selectors, stack operations, repeated string ranges, conditional operands and host services can leave gaps or extra candidates. A script interpreter needs a separate script-level analysis.

## Screen

Give a font name with `font` or use NAME. Under `[font.NAME]` set these fields in the game's own dots.

- `paper` is a string containing the x and y of a background pixel separated by a space.
- `height` is the glyph height. `gap` is the minimum number of blank columns separating words.
- `samples` is a list of strings containing x, y and known text separated by spaces. Each sample teaches successive shapes on that line. Use the displayed case. The first run saves masks in `glyphs`. Set `learn = true` in the search when adding samples.
- `rows` is a list of strings containing x, y and width separated by spaces.

The reader splits ink at blank columns and matches exact masks. Touching characters, internal blank columns and patterned backgrounds need different samples or regions. Unknown shapes appear as question marks. `[screen.NAME]` holds words with their x and y and the matched count. A value search with `font` reads the resulting picture too. The player can call `find::words(&picture, &font_table)` to get a vector of `Word { x, y, text }` from a learned font.

## Sizes

Give `file` and `count` for the original program or disk. UCSD volume entries lead to code segments, procedure dictionaries and instructions. The search follows lexical parents, groups indexed addresses by frame, word and stride, and compares the span to the next named word or frame end. In `[result.NAME]`, each pair in `lists` goes from an address calculation to its index instruction. Disk offsets count from the beginning of the image. The field `to be read` collects the sites for manual inspection. Unresolved frames and unrelated lists can have the same length.

Native x86 scans use image-relative places, infer spans from indexed displacements, and also report references to an optional numeric `displacement`. Comparisons, possible loop bounds, case tables and menu digits are candidates. Mixed data and code, computed limits and packed executables reduce coverage.

## Kind

This scan reads the top level of the game files, optionally narrowed with `file`. It looks for UCSD procedures, executable formats, run-time and interpreter markers, compiler stack frames and mouse interrupt bytes. Add `signatures` as an array of tables with `type` (`compiler`, `script` or `engine`), `name` and `bytes` (space-separated hex with `??` for relocation bytes). The evidence is static. In particular, absence of a marker cannot establish hand-written code or rule out a mouse.
