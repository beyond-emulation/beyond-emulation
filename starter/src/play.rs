use crate::window;
use std::fs;
use std::path::Path;
use std::process::Command;

const A_LIBRARY_IS_MISSING: i32 = 0xC0000135u32 as i32;
const REFUSED: [&str; 5] = ["the moment was saved with", "the moment belongs to", "the disk of the moment", "saved state", "not a saved moment"];
const NO_SOUND: &str = "cannot open the sound device";

fn once(game: &Path) -> Result<(i32, String), String> {
    let said = game.join("Player/error.txt");
    let _ = fs::remove_file(&said);
    let status = Command::new(game.join("Play.exe")).current_dir(game).status().map_err(|e| format!("Windows did not start the game: {e}"))?;
    Ok((status.code().unwrap_or(1), fs::read_to_string(&said).unwrap_or_default().trim().to_string()))
}

fn set_aside(game: &Path) -> Option<String> {
    let last = game.join("Player/continue.moment");
    let name = (1..1000).map(|n| format!("continue-old-{n}.moment")).find(|name| !game.join("Player").join(name).exists())?;
    fs::rename(last, game.join("Player").join(&name)).ok().map(|_| name)
}

fn can_write(game: &Path) -> bool {
    let trial = game.join("Player/trial");
    let written = fs::create_dir_all(game.join("Player")).is_ok() && fs::write(&trial, b"").is_ok();
    let _ = fs::remove_file(trial);
    written
}

fn keep_the_core(game: &Path) {
    let cores = game.join("store/core");
    let Ok(print) = fs::read_to_string(game.join("core.txt")) else { return };
    let kept = cores.join(format!("{}.wbx", print.trim()));
    let half = cores.join("half");
    if !kept.is_file() && fs::copy(cores.join("dosbox.wbx"), &half).is_ok() {
        let _ = fs::rename(half, kept);
    }
}

pub fn play(game: &Path, silent: bool) -> Result<i32, String> {
    if !can_write(game) {
        return Err(format!("The game keeps its settings and saved games in its own folder, and Windows does not let it write there. Move the whole folder to another place, for example your desktop, not into \"Program Files\".\n\n{}", game.display()));
    }
    keep_the_core(game);
    let (mut code, mut why) = once(game)?;
    if code != 0 && REFUSED.iter().any(|words| why.contains(words)) {
        let Some(name) = set_aside(game) else { return Err(why) };
        if !silent && !window::ask("Your last position cannot be continued.", &format!("Another version of this program saved it. The game now begins afresh; the old position stays in the folder Player as {name}."), "Begin", &why) {
            return Ok(0);
        }
        (code, why) = once(game)?;
    }
    match code {
        0 => Ok(0),
        A_LIBRARY_IS_MISSING => Err("Windows says that a part of the program is missing. Unpack the whole package again, with all its files.".into()),
        _ if why.contains(NO_SOUND) => Err("Windows has no sound output that works at the moment. Connect speakers or headphones, or choose an output under Settings, Sound; then start again.".into()),
        _ if why.is_empty() => Err(format!("The game ended without saying why (code {code}).")),
        _ => Err(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_core_stays_when_a_newer_one_comes() {
        let game = std::env::temp_dir().join(format!("beyond-emulation-{}", std::process::id()));
        let cores = game.join("store/core");
        fs::create_dir_all(&cores).unwrap();
        for (print, core) in [("aa", "older"), ("bb", "newer"), ("bb", "newer")] {
            fs::write(game.join("core.txt"), format!("{print}\n")).unwrap();
            fs::write(cores.join("dosbox.wbx"), core).unwrap();
            keep_the_core(&game);
        }
        let kept = |name: &str| fs::read_to_string(cores.join(name)).ok();
        let found = (kept("aa.wbx"), kept("bb.wbx"), kept("dosbox.wbx"), kept("half"));
        fs::remove_dir_all(&game).unwrap();
        assert_eq!(found, (Some("older".into()), Some("newer".into()), Some("newer".into()), None));
    }
}
