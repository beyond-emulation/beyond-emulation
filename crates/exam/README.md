# exam: the scoreboard

`port exam GAME` says how much of what a game remembers is understood. Nothing of a game is in this crate; a game's laws lie in `games/<game>/exam/*.law`. Recording core only (the commands choose it themselves).

## The ledger
- A byte is **remembered** (carried) if it was written in one pass of the game's loop and read in a later pass before it was written again. Measured from the events a tape holds (`session.listen`), no tape file needed.
- **A pass of the loop, found from the events:** the game looks at the world when it looks for a key, reads a port, or reads memory that the clock or keyboard interrupt wrote (a write made between a hardware interrupt's `Call` and `Back`, or by the machine itself). A pass ends when the game looks at the same thing from the same chain of routines (kept from `Enter` and `Leave`) a second time. `port exam GAME loop` shows the looks it found.
- Kinds, measured: *loaded from the disk and only read* (every write came from a service), *set by the game* (never changed twice in one play), *living* (changed at least twice in one play).
- A cluster: remembered bytes with no more than three other bytes between them; a living byte joins only if it changed in the same second as one of the last sixteen living bytes before it.

| Command | What it does |
|---|---|
| `exam GAME ledger [--play NAME --kept FOLDER --share K/N] [--ms N] [--out FILE] [--keep-records]` | the ledger of the `[points]` play (N ms of it), or of the stretches of a kept chain play whose number modulo N is K |
| `exam GAME whole [NAME] --jobs N --kept FOLDER --run RUNNAME [--keep-records]` | all stretches of the kept play in N processes, merged; prints the score. Run it under `tools/capped.py` |
| `exam GAME [--ledger FILE] [--lawed FILE] [--keep]` | the score of the newest whole run: bytes, clusters, share with a name (`names.toml`), share under a law, `clusters.txt` and the picture `memory.png`; `--keep` also writes `games/GAME/exam/whole.txt` and `memory.png` |
| `exam GAME loop [--ledger FILE]` | how the passes of the loop were found |

## Records, laws, the examiner
A **record** is a play cut into steps: the memory at the start, and for each step the key that was pressed and every byte that differs at its end. Records lie in `PORTKIT_OUT/GAME/exam/records/NAME.rec` (they hold the game's memory: never in git).

| Command | What it does |
|---|---|
| `exam GAME reach NAME --play P --stretch N --kept FOLDER [--then "+100 type a; +4000 mark ready"]` | plays a kept stretch and keeps the moment `exam-NAME` |
| `exam GAME reach NAME --points --ms N` | the same for a game whose kept play is its `[points]` play: N ms of it |
| `exam GAME walk RECORD --from MOMENT --keys up,down,left,right --steps 300 --seed 1 --ms 400 [--hold] [--frames]` | a random walk: each step one key (or none, shown as `-`), then 400 ms. `--hold` holds the key down for the step instead of typing it (games that read the keyboard itself). `--frames` cuts at frame ends instead of at the resting place |
| `exam GAME position RECORD [--top N]` | which values are the position, from a walk alone (below) |
| `exam GAME changes RECORD [--top N] [--examine A-B]` | which remembered bytes change at steps, in runs, with counts |
| `exam GAME table RECORD NAME=PLACE/BYTES.. [--changed] [--examine A-B]` | the values after every step; a place is `PART+OFFSET` or `@ADDRESS` |
| `exam GAME search RECORD HEXBYTES [--step N]` | where these bytes lie in memory after step N |
| `exam GAME laws FILE.law.. --record NAME.. [--records PREFIX] [--learn A-B] [--learn-on RECORD].. [--examine A-B] [--long] [--lawed FILE]` | the examiner (tables are learned from steps A-B of the examined record, or of the records given with `--learn-on`). Returns 1 if any prediction was wrong or a file was refused |
| `exam GAME try --from MOMENT [--set PLACE=VALUE].. [--sweep PLACE=A..B] [--scan PLACE/COUNT=VALUE] --key KEY[,KEY..] --ms N --read NAME=PLACE/BYTES.. [--record NAME]` | an experiment in a twin: load the moment, set values, press the keys one after the other, read the answer; with `--sweep` once for every value, with `--scan` once for each of COUNT places from PLACE on, the answers grouped; it says when the game left its resting place. `--record` keeps each try as a one-step record `NAME-N` the examiner can run laws over (one key only: a law takes one key a step) |
| `exam GAME check --from MOMENT [--ms N] [--plant HEXADDRESS]` | counts the remembered bytes a second time from the kept events, without the ledger's code, and names every byte the two counts disagree on; `--plant` makes the ledger forget one byte on purpose. Returns 1 if the counts differ |

**The examiner** keeps its own copy of the memory, taken at the first examined step. Every step it works out what the laws say from that copy and the key, compares each claimed byte that the ledger says is remembered with the original, and then writes the laws' values, not the original's, into its copy. It never takes the original's state again, except for the clock bytes a law file declares and for the answer to a question. Four numbers: changes predicted, unexplained, wrong, questions. A prediction that leans on a clock byte or on an answer is counted apart from one made from state and key alone.

**Where a step ends.** `walk` and `try` watch 160 frame ends, take the place and stack the game is at most often (its resting place) and end every step there, so that a step is a whole number of the game's own rounds.

**What only the world writes.** A record (format 3) lists the bytes that are written only inside a hardware interrupt, by the machine or by our typing. Only those may be declared `clock` in a law file; a law that declares any other byte a clock is refused, and so is every clock over an older record. `laws --leak` hands the examiner the original's memory before every step: the score a law would get if it could read the original, for comparison only.

**Planted faults** lie in `games/hardnova/exam/plants/`: `cheat.law` (the leader's place declared a clock) and `cheat2.law` (`now()` of a named value in a rule) must be refused; `plant2.law` (a floor tile never tried is guessed instead of asked) passes every kept walk and must be wrong on a staged case (`try --set MERC+03C4E=100 --key up --ms 400 --record plant2`).

## The position
`exam GAME position RECORD` finds the values a window over a fixed world hangs on, given nothing but a walk: no address of the window, no width, no key. A value could be a coordinate if it is a remembered byte or pair of bytes standing alone, moved at least ten times, and does not move by itself in steps without a key. For each such value and each distance up to 64 bytes either way it counts the bytes that slide: at nine in ten of the value's moves at which the byte changed (at least three), the byte took what the byte that distance away held before. Chance is the count at the middle distance. The value with the most sliding bytes above chance is the first coordinate; a second one must slide the same bytes by another distance and move at other steps. Values moving exactly like the first are listed as copies. If nothing slides, it says so and lists, as weaker evidence, the values with which the most memory comes back when they come back.

## A law file
One statement a line. Numbers are decimal or `0x..`; a place is `PART+HEXOFFSET` or `@HEXADDRESS`.

```
note any text
name leader.x MERC+00A14 1          a named value of 1 to 4 bytes (unsigned, low byte first)
clock ticks @46C 2                  a value the world gives: copied from the original every step, never scored
def tile(x, y) = @(at(room) + x + 20 * y)
let ahead = tile(leader.x, leader.y - 1)
learn floor(ahead) = now(leader.y) != leader.y when key == "up"
rule leader.y = leader.y - 1 when key == "up" and floor(ahead) == 1
rule @(at(view) + 24 * r + c) = tile(new(leader.x) - 11 + c, new(leader.y) - 5 + r) for r in 0..14 for c in 0..23
```

- `rule TARGET = VALUE [when TEST] [for V in A..B]..`: the next value of a name, or of the byte at an address `@(..)`. Rules run in order; all read the state before the step, `new(NAME)` and `new(@(..))` read what an earlier rule of this step has already said. A name that is the target of any rule is claimed every step: if no rule fires, the law says it stays.
- `learn NAME(KEY..) = VALUE [when TEST] [for ..]`: a table filled from the steps given with `--learn`. Only here may `now(NAME)` and `now(@(..))` read the original's memory after the step. A key seen with two different values is "not fixed". In a rule, `NAME(key)` gives the value; a key never shown stops the rule with a question (the original is asked, the answer is counted); a key that is not fixed makes the rule say nothing. `shown(NAME, key..)` is 1 if a fixed value is there, so a rule can stay silent without asking.
- `unknown` as a value: the law says "not shown" itself (a question).
- `let NAME = VALUE` is worked out once a step before the rules. `def` makes a function. `now(CLOCKNAME)` is allowed anywhere: the clock's value after the step.
- Values: `+ - * / %` (floored), `== != < <= > >=`, `and or not`, `if A then B else C`, `key` (compare with `"up"`, `"-"` is no key), `@(address)` or `byte(address)`, `word(address)`, `at(NAME)`.
- Refused at loading: `now(..)` of anything that is no clock outside a `learn` line.
