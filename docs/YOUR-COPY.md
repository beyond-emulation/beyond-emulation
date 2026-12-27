# Which copy of a game is accepted

Our additions act on exact places in the original program. So every file has to be one we know, compared by its SHA-256. The list for each game is `games/GAME/original.sha256`. Another edition is refused with the names of the files that are missing or different; nothing is changed in your copy.

You can give a folder or the zip file your copy came in. Files that are not on the list are ignored: installers, saved games, notes.

| Game | Edition we know | Files | Main program |
|---|---|---|---|
| Flames of Freedom (Midwinter II) | English, DOS | 231 | `FLAMES.EXE`, 555,712 bytes |

## Flames of Freedom (Midwinter II)

Two versions of `FLAMES.EXE` are accepted, 555,712 bytes each. They differ in one byte.

| | SHA-256 |
|---|---|
| The publisher's. At the start it asks a question whose answer stands in the manual; you answer it as in 1991 | `522e0fe84c36e59b76bec78a82f0b8a93a06a914bef474315a8b4a89acf7be59` |
| The one found in collections today, where that question was taken out by others long ago | `593f9af7172999bea5ac57870e9ba9d8daeb426d93b15c3d5eeb937a90183d35` |
