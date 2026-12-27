#![windows_subsystem = "windows"]

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

fn launch(root: &Path) -> Result<i32, String> {
    let stage = std::env::var("PORTKIT_CHECK").ok();
    if stage.is_some() && !window::hidden() {
        return Err("the check needs a hidden desktop".into());
    }
    let player = root.join("Player");
    fs::create_dir_all(&player).map_err(|e| e.to_string())?;
    let _lock = match OpenOptions::new()
        .create(true)
        .write(true)
        .share_mode(0)
        .open(player.join("running"))
    {
        Ok(file) => file,
        Err(e) if e.raw_os_error() == Some(32) => return Ok(if stage.is_some() { 3 } else { 0 }),
        Err(e) => return Err(e.to_string()),
    };
    if stage.as_deref() == Some("duplicate") {
        return Err("the second instance acquired the player folder".into());
    }
    if stage.is_some() && std::env::var_os("PORTKIT_STORE").is_some() {
        return Err("the installed check inherited PORTKIT_STORE".into());
    }
    for key in ["PORTKIT_STORE", "PORTKIT_GAMES", "PORTKIT_OUT", "PORTKIT_CORE_LOG"] {
        std::env::remove_var(key);
    }
    std::env::set_current_dir(root).map_err(|e| e.to_string())?;
    if !root.join("store/core").is_dir() || game::store() != root.join("store") {
        return Err("the installed core is missing".into());
    }
    let id = fs::read_to_string(root.join("game.txt")).map_err(|e| e.to_string())?;
    let id = id.trim();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) {
        return Err("bad game.txt".into());
    }
    game::offer(layer::changes);
    game::offer(pack::routines);
    game::offer(names::changes);
    game::offer(wish::changes);
    game::offer(picture::changes);
    let mut game = game::Game::open(root.join("games").join(id).to_str().ok_or("bad player path")?)?;
    game.out = player;
    window::installed(&game, stage.as_deref())?;
    if let Some(stage) = stage {
        println!("finished {stage}");
    }
    Ok(0)
}

fn main() {
    let exe = std::env::current_exe().unwrap();
    let root = exe.parent().unwrap();
    let status = match launch(root) {
        Ok(code) => code,
        Err(e) => {
            let _ = fs::write(root.join("Player/error.txt"), &e);
            eprintln!("play: {e}");
            if std::env::var_os("PORTKIT_CHECK").is_none() {
                window::fail(&e);
            }
            1
        }
    };
    std::process::exit(status);
}
