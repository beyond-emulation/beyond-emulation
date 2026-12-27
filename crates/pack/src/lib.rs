mod bundle;
mod proof;

pub use proof::proof;

pub fn routines(game: &Game) -> Result<game::Offered, String> {
    let (voice, masks) = voice::with_masks(game)?;
    let mut routines = rewrite::with_observers(game, masks)?;
    routines.extend(voice);
    Ok(routines)
}

use game::{read, Game};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const USAGE: &str = "usage: port install GAME [--to FOLDER] [--without NAME]... [--check | --picture | --check-save CARD | --check-cheat cheat-NAME]";

fn hidden(script: &Path, root: &Path, logs: &Path, stage: &str) -> Result<(), String> {
    let out = logs.join(stage);
    let status = Command::new("python")
        .creation_flags(CREATE_NO_WINDOW)
        .current_dir(root)
        .env_remove("PORTKIT_STORE")
        .env_remove("PORTKIT_GAMES")
        .env_remove("PORTKIT_OUT")
        .env_remove("PORTKIT_CORE_LOG")
        .env("PORTKIT_CHECK", stage)
        .arg("-B")
        .arg(script)
        .arg("--out")
        .arg(&out)
        .arg("--limit")
        .arg(if stage == "sound" { "390" } else if stage.starts_with("cheat-") { "240" } else { "90" })
        .arg("--")
        .arg(root.join("Play.exe"))
        .output()
        .map_err(|e| format!("hidden desktop: {e}"))?;
    let text = fs::read_to_string(out.join("output.txt")).unwrap_or_default();
    print!("{text}");
    println!("Desktop log {}", out.join("hidden.json").display());
    if !status.status.success() || !text.lines().any(|l| l == format!("finished {stage}")) {
        return Err(format!(
            "{stage} failed: {} {}",
            status.status,
            String::from_utf8_lossy(&status.stderr)
        ));
    }
    Ok(())
}

fn inspect(kit: &Path, game: &Game, installed: Option<&Path>, test: &str) -> Result<(), String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let run = std::env::temp_dir().join(format!("PortKit-{}-{stamp}", std::process::id()));
    let root = run.join("Installed game");
    if run
        .ancestors()
        .any(|p| p.join(".git").exists() || p.join("Cargo.toml").exists())
    {
        return Err("set TEMP to a folder outside worktrees before checking".into());
    }
    println!("Checking a fresh copy at {}", root.display());
    if let Some(installed) = installed {
        for name in bundle::CONTENTS {
            bundle::copy(&installed.join(name), &root.join(name))?;
        }
    } else {
        bundle::install(game, kit, &root, &[])?;
    }
    let script = kit.join("tools/hidden.py");
    if test.starts_with("cheat-") {
        println!("Cheat card only. This does not count toward port quality.");
        hidden(&script, &root, &run, test)?;
        return hidden(&script, &root, &run, &format!("resume-{test}"));
    }
    println!("Cheats off for play, resume and sound checks.");
    if let Some(card) = test.strip_prefix("save-") {
        hidden(&script, &root, &run, test)?;
        let player = root.join("Player");
        if read(&player.join("continue.moment"))?.is_empty() { return Err("first window did not save on close".into()); }
        hidden(&script, &root, &run, &format!("load-{card}"))
    } else if test == "--picture" {
        hidden(&script, &root, &run, "picture")
    } else {
        hidden(&script, &root, &run, "first")?;
        let saved = root.join("Player/continue.moment");
        let original = read(&saved)?;
        if original.is_empty() {
            return Err("no saved game after close".into());
        }
        if game.path("cheats.toml").is_file() {
            hidden(&script, &root, &run, "menus")?;
        }
        hidden(&script, &root, &run, "again")?;
        if original == read(&saved)? {
            return Err("second close left the game unchanged".into());
        }
        println!("PASS second close replaced the {} byte moment", original.len());
        hidden(&script, &root, &run, "sound")
    }
}

fn kit(game: &Game) -> Result<PathBuf, String> {
    game
        .folder
        .ancestors()
        .chain(std::env::current_dir().ok().as_deref())
        .flat_map(|p| [p.to_owned(), p.join("kit")])
        .find(|p| p.join("crates/pack/Cargo.toml").is_file())
        .ok_or_else(|| "cannot find the sources above the game folder or here".into())
}

fn run(args: &[String]) -> Result<(), String> {
    let game = Game::open(&args[1])?;
    let kit = kit(&game)?;
    let mut dest = game.out.join("installed");
    let mut test = None;
    let mut without = Vec::new();
    let mut words = args.iter().skip(2);
    while let Some(word) = words.next() {
        match word.as_str() {
            "--without" => without.push(words.next().ok_or(USAGE)?.clone()),
            "--to" => dest = PathBuf::from(words.next().ok_or(USAGE)?),
            "--check" | "--picture" if test.is_none() => test = Some(word.clone()),
            "--check-cheat" if test.is_none() => {
                let card = words.next().ok_or(USAGE)?;
                if !proof::card_name(card) { return Err(USAGE.into()); }
                test = Some(card.clone());
            }
            "--check-save" if test.is_none() => {
                let card = words.next().ok_or(USAGE)?;
                if card.is_empty() || card.contains(['/', '\\', ':']) { return Err(USAGE.into()); }
                test = Some(format!("save-{card}"));
            }
            _ => return Err(USAGE.into()),
        }
    }
    if test.as_deref() == Some("--check") {
        window::check_recipe(&game)?;
    }
    let dest = std::path::absolute(dest).map_err(|e| e.to_string())?;
    bundle::install(&game, &kit, &dest, &without)?;
    println!("Installed {} in {}", game.title, dest.display());
    if let Some(test) = test {
        inspect(&kit, &game, Some(&dest), &test)?;
    }
    Ok(())
}

pub fn command(args: &[String]) -> i32 {
    if args.len() < 2 || args[1].starts_with('-') {
        eprintln!("{USAGE}");
        return 2;
    }
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("install: {e}");
            if e == USAGE {
                2
            } else {
                1
            }
        }
    }
}
