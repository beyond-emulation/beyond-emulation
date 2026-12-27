# Which copy of a game is accepted

Our additions act on exact places in the original program. So every file has to be one we know, compared by its SHA-256. The list for each game is `games/GAME/original.sha256`. Another edition is refused with the names of the files that are missing or different; nothing is changed in your copy.

`python make.py` without anything behind it shows the name to type for each game. You can give a folder or the zip file your copy came in. Files that are not on the list are ignored: installers, saved games, notes.

| Game | Edition we know | Files | Main program |
|---|---|---|---|
| Flames of Freedom (Midwinter II) | English, DOS | 231 | `FLAMES.EXE`, 555,712 bytes |

## The question at the start

The game asks something at the start, and the answer stands on the papers from the box. We leave the question in and give no answers, so keep the papers of your copy at hand. It comes only when a game begins anew: close the window to stop, and the next start goes on where you were.

Many copies found in collections today have a program in which others took the question out or made it accept any answer. That program is accepted too. Both are named below by their SHA-256; `Get-FileHash FLAMES.EXE`, typed into the terminal in the folder of your copy, shows which one you have.

## Stop by closing the window

Do not leave a game through its own menu. The next start would begin anew, and what the game itself had saved would be gone: saved games, high scores, characters. The places you saved with F8 stay.

## Flames of Freedom (Midwinter II)

Two versions of `FLAMES.EXE` are accepted, 555,712 bytes each. They differ in one byte.

| | SHA-256 |
|---|---|
| The publisher's. At the start it asks a question whose answer stands in the manual; you answer it as in 1991 | `522e0fe84c36e59b76bec78a82f0b8a93a06a914bef474315a8b4a89acf7be59` |
| The one found in collections today, where that question was taken out by others long ago | `593f9af7172999bea5ac57870e9ba9d8daeb426d93b15c3d5eeb937a90183d35` |
