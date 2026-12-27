#![windows_subsystem = "windows"]

mod archive;
mod original;
mod play;
mod sign;
mod window;

use original::Verdict;
use std::path::{Path, PathBuf};

const EXPLANATION: &str = "This program contains no part of the original game of 1991. It needs the files of your own copy.\n\nChoose the file FLAMES.EXE in the folder of your copy, or the zip file it came in. Your files are only read and copied, never changed.";
const ONLY_THIS_FILE: &str = "Windows has taken only this one program out of the zip file; the rest is still in there.\n\nRight-click the zip file, choose \"Extract All\", and start Flames of Freedom in the folder that then opens.";
const AGAIN: &str = "Run the setup program again, or unpack the whole zip file again; your saved games stay.";
const PARTS: [&str; 5] = ["Play.exe", "store/core/dosbox.wbx", "store/core/waterboxhost.dll", "store/core/settings.conf", "store/core/blank.img"];
const NOT_FOUND: i32 = 20;
const OTHER_EDITION: i32 = 21;
const NOT_UNPACKED: i32 = 22;
const FEW: usize = 10;

struct Refusal {
    code: i32,
    heading: String,
    text: String,
    files: String,
}

fn first(list: &[&str], most: usize) -> String {
    let rest = if list.len() > most { format!(" and {} more", list.len() - most) } else { String::new() };
    list.iter().take(most).copied().collect::<Vec<_>>().join(", ") + &rest
}

fn names(verdict: &Verdict) -> String {
    let line = |word: &str, list: &[&str]| if list.is_empty() { String::new() } else { format!("{word}: {}\n", first(list, 12)) };
    line("Missing", &verdict.missing) + &line("Different", &verdict.different)
}

fn why_not(verdict: &Verdict) -> Refusal {
    let (right, total) = (verdict.right.len(), original::total());
    let (code, heading, text) = if verdict.different.is_empty() {
        (NOT_FOUND, "Some files of the game are missing.", format!("{right} of {total} files are there and right. Missing: {}.\n\nChoose a complete copy.", first(&verdict.missing, 3)))
    } else if verdict.different.len() <= FEW {
        (OTHER_EDITION, "Some files of the game are different.", format!("{right} of {total} files are there and right. Different: {}.\n\nIt works only with the English DOS edition, every file as it was sold. Choose another copy.", first(&verdict.different, 3)))
    } else {
        (OTHER_EDITION, "This is another edition of the game.", format!("{right} of {total} files are the ones this program knows. Different: {}.\n\nIt works only with the English DOS edition whose files it can check one by one.", first(&verdict.different, 3)))
    };
    Refusal { code, heading: heading.into(), text, files: names(verdict) }
}

fn lost(gone: &[&str]) -> Refusal {
    let text = format!("Missing: {}. A virus scanner may be the reason.\n\n{AGAIN} Or choose your own copy of the game.", first(gone, 3));
    Refusal { code: NOT_FOUND, heading: "Some files of the game are missing.".into(), text, files: format!("Missing: {}\n", first(gone, 12)) }
}

fn take(place: &Path, store: &Path) -> Result<Result<(), Refusal>, String> {
    let verdict = match original::look_at(place) {
        Ok(verdict) => verdict,
        Err(text) => return Ok(Err(Refusal { code: NOT_FOUND, heading: "The game was not found there.".into(), text, files: String::new() })),
    };
    if !verdict.complete() {
        return Ok(Err(why_not(&verdict)));
    }
    original::put(&verdict, store)?;
    Ok(Ok(()))
}

fn beside(root: &Path) -> Vec<PathBuf> {
    let mut places = vec![root.join("original")];
    if let Ok(entries) = std::fs::read_dir(root) {
        places.extend(entries.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|end| end.eq_ignore_ascii_case("zip"))));
    }
    places.retain(|place| place.exists());
    places
}

fn ready(root: &Path, game: &Path, given: &[PathBuf], silent: bool) -> Result<i32, String> {
    let store = game.join("store/games/flames");
    let gone = original::gone(&store);
    if gone.is_empty() && given.is_empty() {
        return Ok(0);
    }
    let mut refused = None;
    let places = given.iter().map(|place| (place.clone(), true)).chain(beside(root).into_iter().map(|place| (place, false)));
    for (place, chosen) in places {
        match take(&place, &store)? {
            Ok(()) => return Ok(0),
            Err(why) if refused.is_none() && (chosen || !why.files.is_empty()) => refused = Some(why),
            Err(_) => {}
        }
    }
    let mut now = refused.unwrap_or_else(|| match gone.len() {
        some if (1..original::total()).contains(&some) => lost(&gone),
        _ => Refusal { code: NOT_FOUND, heading: "Flames of Freedom needs your own copy of the game.".into(), text: EXPLANATION.into(), files: String::new() },
    });
    if silent {
        println!("{}\n{}\n{}", now.heading, now.text, now.files);
        return Ok(now.code);
    }
    while window::ask(&now.heading, &now.text, "Choose my copy", &now.files) {
        let Some(place) = window::choose() else { continue };
        let sign = sign::show();
        let taken = sign::while_it_stands(|| take(&place, &store));
        sign::take_down(sign);
        match taken? {
            Ok(()) => return Ok(0),
            Err(why) => now = why,
        }
    }
    Ok(NOT_FOUND)
}

fn run() -> Result<i32, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = program.parent().ok_or("no folder")?.to_path_buf();
    let game = Some(root.join("Game")).filter(|inner| inner.is_dir()).unwrap_or_else(|| root.clone());
    let (words, given): (Vec<PathBuf>, Vec<PathBuf>) = std::env::args_os().skip(1).map(PathBuf::from).partition(|word| word.to_string_lossy().starts_with("--"));
    let has = |word: &str| words.iter().any(|one| one.as_os_str() == word);
    let silent = has("--silent");
    if has("--check") {
        let place = given.first().ok_or("--check needs a folder, a zip file or FLAMES.EXE")?;
        let verdict = original::look_at(place)?;
        println!("{} of {} files right\n{}", verdict.right.len(), original::total(), names(&verdict));
        return Ok(if verdict.complete() { 0 } else if verdict.different.is_empty() { NOT_FOUND } else { OTHER_EDITION });
    }
    let gone: Vec<&str> = PARTS.into_iter().filter(|part| !game.join(part).is_file()).collect();
    if gone.len() == PARTS.len() {
        if silent {
            println!("{ONLY_THIS_FILE}");
        } else {
            window::ask("Unpack the zip file first.", ONLY_THIS_FILE, "", "");
        }
        return Ok(NOT_UNPACKED);
    }
    if !gone.is_empty() {
        return Err(format!("A part of the program is missing: {}. A virus scanner may be the reason.\n\n{AGAIN}", gone.join(", ")));
    }
    let code = ready(&root, &game, &given, silent)?;
    if code != 0 || has("--prepare") {
        return Ok(code);
    }
    play::play(&game, silent)
}

fn main() {
    window::stay_sharp();
    let code = run().unwrap_or_else(|why| {
        if window::someone_reads_the_output() {
            println!("{why}");
        } else {
            window::ask("Something went wrong.", &why, "", "");
        }
        1
    });
    std::process::exit(code);
}
