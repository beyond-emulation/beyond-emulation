# Which copy of a game is accepted

Our additions act on exact places in the original program. So every file has to be one we know, compared by its SHA-256. The list for each game is `games/GAME/original.sha256`. Another edition is refused with the names of the files that are missing or different; nothing is changed in your copy.

`python make.py` without anything behind it shows the name to type for each game. You can give a folder or the zip file your copy came in. Files that are not on the list are ignored: installers, saved games, notes. What a game wants besides, a file with its settings for example, `make.py` makes itself; `games/GAME/original.toml` says what.

| Game | Edition we know | Files | Main program |
|---|---|---|---|
| Flames of Freedom (Midwinter II) | English, DOS | 231 | `FLAMES.EXE`, 555,712 bytes |
| Hard Nova | English, DOS, set up for VGA and AdLib | 69 | `MERC.EXE`, 44,920 bytes |
| Breach 2 | English, DOS, version 2.0 | 19 | `BREACH2.EXE`, 105,775 bytes |
| Ports of Call | English, DOS, the authors' free version 2.01 | 8 | `POCUS.EXE`, 111,609 bytes |
| Castlevania | English, DOS, the program for EGA | 138 | `CEGA.EXE`, 116,301 bytes |
| Wizardry: Proving Grounds of the Mad Overlord | English, DOS, from the CD "The Ultimate Wizardry Archives" of 1998 | 2 | `WIZ1.COM`, 1,808 bytes |

## The question at the start

Four of these games ask something at the start, and the answer stands on the papers from the box. We leave the question in and give no answers, so keep the papers of your copy at hand. It comes only when a game begins anew: close the window to stop, and the next start goes on where you were.

Many copies found in collections today have a program in which others took the question out or made it accept any answer. That program is accepted too. Both are named below by their SHA-256; `Get-FileHash FLAMES.EXE`, typed into the terminal in the folder of your copy, shows which one you have.

## Stop by closing the window

Do not leave a game through its own menu. The next start would begin anew, and what the game itself had saved would be gone: saved games, high scores, characters. The places you saved with F8 stay.

## Flames of Freedom (Midwinter II)

Two versions of `FLAMES.EXE` are accepted, 555,712 bytes each. They differ in one byte.

| | SHA-256 |
|---|---|
| The publisher's. At the start it asks a question whose answer stands in the manual; you answer it as in 1991 | `522e0fe84c36e59b76bec78a82f0b8a93a06a914bef474315a8b4a89acf7be59` |
| The one found in collections today, where that question was taken out by others long ago | `593f9af7172999bea5ac57870e9ba9d8daeb426d93b15c3d5eeb937a90183d35` |

## Hard Nova

Give the folder the game's own setup has made on the hard disk, for VGA graphics and an AdLib sound card. A copy set up for other cards has other files and is refused: `WARHUB.EXE` differs with each sound card, `GRAFX.EXE` and the pictures with EGA and Tandy. Set the game up once more with VGA and AdLib, and it fits.

Two versions of `DUME.EXE` are accepted, 10,469 bytes each. They differ in four bytes.

| | SHA-256 |
|---|---|
| The publisher's. At the start it shows a nebula and asks for its number, brightness, distance or constellation. The answer stands on the colour star map from the box; one wrong answer ends the game | `649a8491921d146745f9703f232e6f0de85f92b940cb988f989c9d550b6b5774` |
| The one found in collections today, changed by others long ago. It asks as well, but any answer will do: press Enter | `9d05c916dc957e4671aaee9674220a8b56825da78550c609772605a83586142e` |

## Breach 2

Only version 2.0 fits; the game shows the number on its title picture. Version 2.3, the one on sale today, is a different program and is refused.

Two versions of `BREACH2.EXE` are accepted, 105,775 bytes each. Unpacked they differ in three bytes.

| | SHA-256 |
|---|---|
| The publisher's. At the start it asks for a word from the manual, by page, line and number; three wrong answers end the game | `7c6e995d58cc35f5ae60dcf63ee4bc29f66a565127501a394a7fb10057fd1bed` |
| The one found in collections today, where that question was taken out by others long ago | `dab7cb584de90519d7f1d40ca7449922a48388cf92d07cd4c575ed39b75b7315` |

## Ports of Call

**It stops after one hour of play** unless its owner has registered it. The authors gave this version away and the registration too, but their page is gone. If your copy is registered, make.py takes that along.

It asks no question at the start. One version of `POCUS.EXE` is accepted, 111,609 bytes, as the authors published it in 1998.

| File | SHA-256 |
|---|---|
| `POCUS.EXE` | `83a1ab27e2de3a882d2eb3dcdc666340f42a8737fc576d7a5b06d8fb7cd3c122` |

## Castlevania

After its question the game wants to know: Joystick or Keyboard. **Take Keyboard, also with a gamepad**: arrow down, then Enter.

Two versions of `CEGA.EXE` are accepted, 116,301 bytes each. They differ in one byte.

| | SHA-256 |
|---|---|
| The publisher's. At the start it asks for a password, a number of four digits from the list in the middle of the manual; three wrong answers end the game | `4f557e1aa249b86af754d4c708e78c49b5f210a3dc5e99313a75a0c924945149` |
| The one found in collections today, changed by others long ago. It asks as well: press Enter | `0cdbb540070aec5e0d73d565dbb8ee2650fa293e73ce591a74a9a52e73604191` |

## Wizardry: Proving Grounds of the Mad Overlord

The game is two files. The older editions, on disks that start without DOS, are refused. It asks no question at the start.

| File | SHA-256 |
|---|---|
| `WIZ1.COM`, 1,808 bytes | `2310c2779bca46b5c2476a8d21fb8e40fa951957fbd3915efe7bcf313e4e0f8c` |
| `WIZ1.DSK`, 327,680 bytes | `daac18b01ef2eb3af5433a22c751cbf4eab615436236f3953cefeb8dfdc1b74a` |

`SAVE1.DSK` holds the characters. If your copy has one, yours come along; if not, you begin with the six that come with the game.

**Stop by closing the window.** After L)eave game the next start has the characters of the first day again.
