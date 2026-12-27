use crate::{sign, window};
use std::fs;
use std::path::Path;
use std::process::{Child, Command};
use windows_sys::Win32::Foundation::HWND;

const A_LIBRARY_IS_MISSING: i32 = 0xC0000135u32 as i32;
const NO_SOUND: &str = "cannot open the sound device";
const LOOKS: u32 = 1200;

fn bring_forward(program: &mut Child, mut sign: Option<HWND>) {
    let mut kept = None;
    for _ in 0..LOOKS {
        if !matches!(program.try_wait(), Ok(None)) {
            break;
        }
        if let Some(game) = window::of(program.id()) {
            if window::has_the_keyboard(game) {
                break;
            }
            if kept.is_none() {
                window::keep_on_top(game, true);
                window::give_the_keyboard(game);
                sign.take().into_iter().for_each(sign::take_down);
                kept = Some(game);
            }
        }
        sign::wait_a_little();
    }
    sign.take().into_iter().for_each(sign::take_down);
    if let Some(game) = kept {
        window::keep_on_top(game, false);
    }
}

fn once(game: &Path, silent: bool) -> Result<(i32, String), String> {
    let said = game.join("Player/error.txt");
    let _ = fs::remove_file(&said);
    let not_started = |e| format!("Windows did not start the game: {e}");
    let sign = (!silent).then(sign::show);
    let mut program = match sign::while_it_stands(|| Command::new(game.join("Play.exe")).current_dir(game).spawn()) {
        Ok(program) => program,
        Err(why) => {
            sign.into_iter().for_each(sign::take_down);
            return Err(not_started(why));
        }
    };
    bring_forward(&mut program, sign);
    let status = program.wait().map_err(not_started)?;
    Ok((status.code().unwrap_or(1), fs::read_to_string(&said).unwrap_or_default().trim().to_string()))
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
    if window::bring_back(&game.join("Play.exe")) {
        return Ok(0);
    }
    if !can_write(game) {
        return Err(format!("The game keeps its settings and saved games in its own folder, and Windows does not let it write there. Move the whole folder to another place, for example your desktop, not into \"Program Files\".\n\n{}", game.display()));
    }
    keep_the_core(game);
    let (code, why) = once(game, silent)?;
    match code {
        0 => Ok(0),
        A_LIBRARY_IS_MISSING => Err(format!("Windows says that a part of the program is missing.\n\n{}", crate::AGAIN)),
        _ if why.contains(NO_SOUND) => Err("Windows has no sound output that works at the moment. Connect speakers or headphones, or choose an output under Settings, Sound; then start again.".into()),
        _ if why.is_empty() => Err(format!("The game ended without saying why (code {code}).")),
        _ if silent => Err(why),
        _ => Ok(code),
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
