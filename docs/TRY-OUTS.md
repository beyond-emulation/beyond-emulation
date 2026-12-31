# A try-out: one place in a game, opened with one click

You or your coding agent changed something, and somebody should judge it in the game. A try-out puts them at the right spot, says which keys to press, asks one question and keeps the answer. No new build, no saved game to look for.

It stands in the tab "Try out" of the companion window two seconds after you put it there, also while the game runs. When the player clicks it, their own game is saved and waits, the try-out opens, and its card stands beside it. "Back to my game" brings them back to exactly where they were. A try-out has saves and settings of its own; the player's are never touched.

## Make one

A folder in the playable folder of the game, with two files: `made/flames/Scenarios/driving/`. Any name will do; they stand in the order of their names.

**`start.moment`** is the place. Go there in the game, press F8, and copy `made/flames/Player/quick.moment`. It opens on every PC with the same edition of the game and the core used for that save. See [older saves](../core-2026.12.01/README.md).

**`scenario.toml`** is the card:

```toml
title = "Driving the Jeep with the mouse"
now = "You sit in a Jeep on the training ground. The game is paused until you press a key."
keys = [
  "any key : start the game",
  "W : drive",
  "mouse : steer",
]
question = "Does the Jeep turn the way you want?"
answers = ["Yes", "It turns too fast", "It turns too slowly"]
switches = { "High-resolution graphics" = false }
```

- `title` is what the player clicks, `now` one sentence about what they see.
- `keys`: at most eight lines, each "key : what happens".
- `answers` become buttons. Left out, they are Yes and No.
- `switches`: names exactly as the tab Changes shows them. Left out, everything is as the player has it.

Start as close as you can to what is to be judged, and ask one question in each. *Flames of Freedom* stands still until the first key; a game without that pause runs on at once, so choose a moment in which nothing happens.

Make the folder somewhere else on the same drive and move it into `Scenarios` when it is complete. A try-out with a fault is not shown; `Scenarios/errors.txt` says why.

## The answer

It lies in the same folder:

| File | What it is |
|---|---|
| `answer.toml` | `answer`: the button that was clicked last. `said`: everything the player typed |
| `answer.png`, `said-1.png` | the game at that moment |

Your agent can read both. To take a try-out away, move its folder out of `Scenarios` while nobody is in it. `make.py` leaves `Scenarios` alone.
