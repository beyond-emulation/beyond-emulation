use game::{read, write, Game};
use session::Moment;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path};

pub const CONTENTS: [&str; 6] = ["games", "store", "Source", "Readme.txt", "game.txt", "Play.exe"];

fn error(e: std::io::Error) -> String {
    e.to_string()
}

pub fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(from).map_err(|e| format!("{}: {e}", from.display()))?;
    if meta.is_symlink() {
        return Err(format!("refusing link {}", from.display()));
    }
    if meta.is_dir() {
        fs::create_dir_all(to).map_err(error)?;
        for entry in fs::read_dir(from).map_err(error)? {
            let entry = entry.map_err(error)?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else {
        write(to, &read(from)?)?;
    }
    Ok(())
}

fn relative(name: &str) -> Result<&Path, String> {
    let path = Path::new(name);
    if path.components().next().is_none() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("expected a relative folder name, got {name}"));
    }
    Ok(path)
}

fn localize(bytes: &mut [u8], prefix: &str, end: &str) {
    let size = prefix.len();
    if size <= end.len() {
        return;
    }
    let mut tail = bytes;
    while let Some(at) = tail.windows(size).position(|s| s.eq_ignore_ascii_case(prefix.as_bytes())) {
        let field = &mut tail[at..at + size];
        field.fill(b'/');
        field[0] = b'.';
        field[size - end.len()..].copy_from_slice(end.as_bytes());
        tail = &mut tail[at + size..];
    }
}

fn portable(kit: &Path, root: &Path) -> Result<(), String> {
    let source = root.join("Source");
    for part in ["Cargo.toml", "Cargo.lock", "crates", "tool", "core/core.patch"] {
        copy(&kit.join(part), &source.join(part))?;
    }
    let exe = std::env::current_exe().map_err(error)?.with_file_name("play.exe");
    if !exe.exists() {
        return Err("play.exe missing beside port.exe. Build this repository with cargo build --release".into());
    }
    let mut gui = read(&exe)?;
    let store = source.join("crates/game/src/store.rs");
    let text = fs::read_to_string(&store).map_err(error)?;
    if let Some(fallback) = text
        .lines()
        .find(|s| s.starts_with("const STORE:"))
        .and_then(|s| s.split('"').nth(1))
    {
        if Path::new(fallback).is_absolute() {
            localize(&mut gui, fallback, "store");
            write(&store, text.replace(fallback, "./store").as_bytes())?;
        }
    }
    for key in ["CARGO_HOME", "RUSTUP_HOME", "USERPROFILE", "CARGO_TARGET_DIR"] {
        if let Ok(value) = std::env::var(key) {
            if Path::new(&value).is_absolute() && value.len() > 4 {
                for sep in ["/", "\\"] {
                    localize(&mut gui, &value.replace(['\\', '/'], sep), "");
                }
            }
        }
    }
    write(&root.join("Play.exe"), &gui)
}

fn copy_game(game: &Game, folder: &Path, without: &[String]) -> Result<(), String> {
    layer::cheats::read(game)?;
    copy(&game.folder, folder)?;
    let mut install = game.data("install.toml")?.unwrap_or_default();
    let names: Vec<String> = match install.remove("withhold") {
        Some(list) => list.try_into().map_err(|e| format!("install.toml withhold: {e}"))?,
        None => Vec::new(),
    };
    if names.is_empty() && without.is_empty() {
        return Ok(());
    }
    let mut layer = game.data("layer.toml")?.unwrap_or_default();
    let mut lend = game.data(game::LEND_FILE)?.unwrap_or_default();
    let withheld = !names.is_empty();
    for name in names {
        let mut found = lend.remove(&name).is_some();
        if let Some(changes) = layer.get_mut("change").and_then(|v| v.as_array_mut()) {
            let before = changes.len();
            changes.retain(|c| c.get("name").and_then(|v| v.as_str()) != Some(&name));
            found |= changes.len() != before;
        }
        if !found {
            return Err(format!("install.toml: cannot withhold unknown change {name}"));
        }
        if let Some(help) = install.get_mut("help").and_then(|v| v.as_table_mut()) {
            help.remove(&name);
        }
    }
    if !without.is_empty() {
        let mut known: std::collections::BTreeSet<String> = lend.keys().cloned().collect();
        for make in [layer::changes as game::Maker, super::routines, names::changes, wish::changes, picture::changes] {
            known.extend(make(game)?.into_iter().map(|(change, _)| change.name().to_owned()));
        }
        let mut omitted = std::collections::BTreeSet::new();
        for name in without {
            if !known.contains(name) {
                return Err(format!("unknown switch {name}"));
            }
            omitted.insert(name.clone());
        }
        if let Some(needs) = install.get_mut("needs").and_then(|v| v.as_table_mut()) {
            loop {
                let before = omitted.len();
                for (name, requires) in needs.iter() {
                    if requires.as_str().is_some_and(|id| omitted.contains(id)) {
                        omitted.insert(name.clone());
                    }
                }
                if omitted.len() == before { break; }
            }
            for name in &omitted { needs.remove(name); }
        }
        if let Some(help) = install.get_mut("help").and_then(|v| v.as_table_mut()) {
            for name in &omitted { help.remove(name); }
        }
        let click = install.get("game_click").and_then(|v| v.get("switches")).and_then(|v| v.as_array());
        if click.is_some_and(|list| list.iter().any(|v| v.as_str().is_some_and(|id| omitted.contains(id)))) {
            install.remove("game_click");
        }
        install.insert("without".into(), omitted.into_iter().collect::<Vec<_>>().into());
    }
    for (file, data) in [("install.toml", install), ("layer.toml", layer), (game::LEND_FILE, lend)] {
        if file != "install.toml" && !withheld {
            continue;
        }
        if game.path(file).is_file() {
            copy(&game.path(file), &folder.join("proofs").join(file))?;
        }
        if file == "install.toml" || game.path(file).is_file() {
            write(&folder.join(file), data.to_string().as_bytes())?;
        }
    }
    Ok(())
}

fn assemble(game: &Game, kit: &Path, root: &Path, without: &[String]) -> Result<(), String> {
    if !game.name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
        return Err("use letters, numbers, hyphens and underscores in the game folder name".into());
    }
    let files = relative(game.told["files"].as_str().ok_or("missing files")?)?;
    copy_game(game, &root.join("games").join(&game.name), without)?;
    copy(&game.files, &root.join("store/games").join(files))?;
    for file in ["waterboxhost.dll", "dosbox.wbx", "settings.conf", "blank.img"] {
        copy(&game::store().join("core").join(file), &root.join("store/core").join(file))?;
    }
    let core = game::recording_core();
    if let Some(name) = core.file_name().filter(|_| game.path("voice").is_dir()) {
        copy(&core, &root.join("store/core").join(name))?;
    }
    portable(kit, root)?;
    write(&root.join("game.txt"), game.name.as_bytes())?;
    let cheats = if game.path("cheats.toml").is_file() {
        "Cheats start off. Choosing one marks the title and saves with [Cheats used].\n\
         Use Saves to return to a saved moment with its own choices and mark.\n\
         To start clean, turn all cheats off and choose Start over in Cheats.\n"
    } else { "" };
    let readme = format!(
        "{}

Double-click Play.exe. Use Changes to turn features on or off.
Help lists every change. Alt+Enter switches full screen on and off.
Close the window to save and continue next time. Leave through DOS to end the session.
{cheats}Player holds your settings, saved games and any startup error.
Keep Player when updating. To move the game, copy this whole folder.

The Rust player and layer sources are in Source (GPL-2.0-or-later).
Build there with cargo build --release, then copy target/release/play.exe here.
The emulator patch is in Source/core. The original game files are included for private use.
Do not publish this private installation as a public distribution.
",
        game.title
    );
    write(&root.join("Readme.txt"), readme.replace('\n', "\r\n").as_bytes())
}

fn saves(folder: &Path, by_core: &mut BTreeMap<String, usize>) -> Result<(), String> {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            saves(&path, by_core)?;
        } else if path.extension().is_some_and(|end| end == "moment") {
            if let Ok(moment) = Moment::from_bytes(&read(&path)?) {
                *by_core.entry(moment.origin.core).or_default() += 1;
            }
        }
    }
    Ok(())
}

fn keep_cores(dest: &Path, stage: &Path) -> Result<(), String> {
    let (cores, mut by_core) = (stage.join("store/core"), BTreeMap::new());
    for folder in ["Player", "Scenarios"] {
        saves(&dest.join(folder), &mut by_core)?;
    }
    for (print, count) in by_core {
        if Game::core_file(&cores, &print).is_some() {
            continue;
        }
        let kept = [game::store().join("core"), dest.join("store/core")].iter().find_map(|from| Game::core_file(from, &print));
        match kept {
            Some(path) => {
                copy(&path, &cores.join(format!("{print}.wbx")))?;
                println!("Saved games on an older core: {count}, its core {print} comes along");
            }
            None => println!("WARNING Saved games that cannot be opened: {count}, their core {print} is neither in the store nor in the installed copy"),
        }
    }
    Ok(())
}

fn only_entry(dir: &Path, name: &str) -> Result<Option<fs::Metadata>, String> {
    let mut entries = fs::read_dir(dir).map_err(error)?;
    let Some(entry) = entries.next().transpose().map_err(error)? else { return Ok(None) };
    if entry.file_name() != name || entries.next().is_some() {
        return Ok(None);
    }
    entry.metadata().map(Some).map_err(error)
}

fn leftover_lock(dest: &Path) -> Result<bool, String> {
    Ok(only_entry(dest, "Player")?.is_some_and(|m| m.is_dir() && !m.is_symlink())
        && only_entry(&dest.join("Player"), "running")?.is_some_and(|m| m.is_file() && m.len() == 0))
}

pub fn install(game: &Game, kit: &Path, dest: &Path, without: &[String]) -> Result<(), String> {
    if [
        game.folder.as_path(),
        game.files.as_path(),
        &kit.join("crates"),
        &kit.join("tool"),
        &game::store(),
    ]
    .iter()
    .any(|path| dest.starts_with(path))
    {
        return Err("choose a destination outside the game, store and source folders".into());
    }
    fs::create_dir_all(dest).map_err(error)?;
    let first = fs::read_to_string(dest.join("game.txt")).ok().as_ref() != Some(&game.name);
    if first && fs::read_dir(dest).map_err(error)?.next().is_some() && !leftover_lock(dest)?
    {
        return Err("choose an empty directory or an installation of this game".into());
    }
    let player = dest.join("Player");
    fs::create_dir_all(&player).map_err(error)?;
    let running = player.join("running");
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .share_mode(0)
        .open(&running)
        .map_err(|e| format!("close the player before installing: {e}"))?;
    let stage = dest.join(format!(".install-{}", std::process::id()));
    fs::create_dir(&stage).map_err(error)?;
    let old = stage.join("previous");
    fs::create_dir(&old).map_err(error)?;
    let mut moved = Vec::new();
    let result = assemble(game, kit, &stage, without).and_then(|()| keep_cores(dest, &stage)).and_then(|()| {
        for name in CONTENTS {
            let target = dest.join(name);
            if target.exists() {
                fs::rename(&target, old.join(name)).map_err(error)?;
            }
            moved.push(name);
            fs::rename(stage.join(name), target).map_err(error)?;
        }
        Ok(())
    });
    if result.is_err() {
        for name in moved.into_iter().rev() {
            if !stage.join(name).exists() {
                fs::rename(dest.join(name), stage.join(name)).map_err(error)?;
            }
            if old.join(name).exists() {
                fs::rename(old.join(name), dest.join(name)).map_err(error)?;
            }
        }
    }
    fs::remove_dir_all(stage).map_err(error)?;
    if first && result.is_ok() {
        drop(lock);
        let _ = fs::remove_file(running);
    }
    result
}
