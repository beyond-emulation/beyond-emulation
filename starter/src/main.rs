#![windows_subsystem = "windows"]

mod archive;
mod original;
mod play;
mod window;

use original::Verdict;
use std::path::{Path, PathBuf};

const EXPLANATION: &str = "This program contains no part of the original game of 1991. It needs the files of your own copy.\n\nChoose the file FLAMES.EXE in the folder of your copy, or the zip file it came in. Your files are only read and copied, never changed.";
const NOT_FOUND: i32 = 20;
const OTHER_EDITION: i32 = 21;

fn names(verdict: &Verdict) -> String {
    let some = |word: &str, list: &[&str]| {
        if list.is_empty() {
            return String::new();
        }
        let shown = list.iter().take(12).copied().collect::<Vec<_>>().join(", ");
        let rest = if list.len() > 12 { format!(" and {} more", list.len() - 12) } else { String::new() };
        format!("{word}: {shown}{rest}\n")
    };
    some("Missing", &verdict.missing) + &some("Different", &verdict.different)
}

fn why_not(verdict: &Verdict) -> (String, String) {
    let total = original::total();
    if verdict.different.is_empty() {
        ("Some files of the game are missing.".into(), format!("{} of {total} files are there and right. Choose a complete copy.", verdict.right.len()))
    } else {
        ("This is another edition of the game.".into(), format!("{} of {total} files are the ones this program knows, {} differ. It works only with the English DOS edition whose files it can check one by one.", verdict.right.len(), verdict.different.len()))
    }
}

fn take(place: &Path, store: &Path) -> Result<Result<(), (String, String, String)>, String> {
    let verdict = match original::look_at(place) {
        Ok(verdict) => verdict,
        Err(why) => return Ok(Err(("The game was not found there.".into(), why, String::new()))),
    };
    if !verdict.complete() {
        let (heading, text) = why_not(&verdict);
        return Ok(Err((heading, text, names(&verdict))));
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
    if original::lies_complete(&store) && given.is_empty() {
        return Ok(0);
    }
    let mut last = None;
    for place in given.iter().cloned().chain(beside(root)) {
        match take(&place, &store)? {
            Ok(()) => return Ok(0),
            Err(why) => last = Some(why),
        }
    }
    if silent {
        let (heading, text, details) = last.unwrap_or(("Flames of Freedom needs your own copy of the game.".into(), EXPLANATION.into(), String::new()));
        println!("{heading}\n{text}\n{details}");
        return Ok(if text.contains("differ") { OTHER_EDITION } else { NOT_FOUND });
    }
    let (mut heading, mut text, mut details) = last.unwrap_or(("Flames of Freedom needs your own copy of the game.".into(), EXPLANATION.into(), String::new()));
    while window::ask(&heading, &text, "Choose my copy", &details) {
        let Some(place) = window::choose() else { continue };
        match take(&place, &store)? {
            Ok(()) => return Ok(0),
            Err(why) => (heading, text, details) = why,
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
    let code = ready(&root, &game, &given, silent)?;
    if code != 0 || has("--prepare") {
        return Ok(code);
    }
    play::play(&game, silent)
}

fn main() {
    let code = run().unwrap_or_else(|why| {
        if window::someone_reads_the_output() {
            println!("{why}");
        } else {
            window::ask("Something went wrong.", &why, "Close", "");
        }
        1
    });
    std::process::exit(code);
}
