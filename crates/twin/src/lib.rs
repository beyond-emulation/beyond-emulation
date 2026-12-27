mod card;
mod compare;
mod disk;
mod judge;
mod passes;
mod rule;
mod twin;

use game::{read, Game};
use machine::typed_key;
use serde::de::DeserializeOwned;
use std::path::Path;
use std::process::{Command, Stdio};

type Result<T> = std::result::Result<T, String>;

fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.env("SDL_AUDIODRIVER", "dummy").env("SDL_VIDEODRIVER", "dummy").stdin(Stdio::null());
    cmd
}

fn data<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = read(path)?;
    toml::from_str(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", path.display()))
}

fn word(key: &str) -> Result<u16> {
    key.strip_prefix("0x")
        .and_then(|s| u16::from_str_radix(s, 16).ok())
        .or_else(|| typed_key(key))
        .ok_or_else(|| format!("no BIOS word for {key}"))
}

fn events(keys: &str) -> Result<Vec<(u64, &str)>> {
    let mut out = vec![];
    for line in keys.split_whitespace() {
        let (time, key) = line.split_once('/').ok_or_else(|| format!("expected ms/key at {line}"))?;
        let time = time.parse().map_err(|_| format!("bad key time {line}"))?;
        if out.last().is_some_and(|&(last, _)| time < last) {
            return Err(format!("out of order at {line}"));
        }
        out.push((time, key));
    }
    Ok(out)
}

pub fn counts_passes(args: &[String]) -> bool {
    let [_, game, card, ..] = args else { return false };
    Game::open(game).is_ok_and(|game| passes::applies(&game, card))
}

pub fn command(args: &[String]) -> i32 {
    let usage = || {
        eprintln!("port twin GAME CARD [--faults] | port judge GAME [--seconds N | --minutes N] [--cycles N]");
        2
    };
    let [cmd, game, rest @ ..] = args else { return usage() };
    let game = match Game::open(game) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let done = match (cmd.as_str(), rest) {
        ("twin", [name, options @ ..]) if passes::applies(&game, name) => {
            let (part, faults) = match options {
                [] => (None, false),
                [flag] if flag == "--faults" => (None, true),
                [flag, at] if flag == "--part" => (Some(at), false),
                [flag, at, more] if flag == "--part" && more == "--faults" => (Some(at), true),
                _ => return usage(),
            };
            let Ok(part) = part.map(|at| at.parse()).transpose() else { return usage() };
            passes::run(&game, name, faults, part)
        }
        ("twin", [name]) => twin::run(&game, name, false, None),
        ("twin", [name, flag]) if flag == "--faults" => twin::run(&game, name, true, None),
        ("twin", [name, flag, index, arm, pin]) if flag == "--reference" => {
            let Ok(n) = index.parse() else { return usage() };
            twin::reference(&game, name, n, arm, pin)
        }
        ("twin", [name, flag, index, pin]) if flag == "--case" => {
            let Ok(n) = index.parse() else { return usage() };
            twin::run(&game, name, false, Some((n, pin)))
        }
        ("judge", options) => {
            let (mut seconds, mut cycles) = (None, None);
            for pair in options.chunks(2) {
                let [key, value] = pair else { return usage() };
                let Ok(n) = value.parse::<u32>() else { return usage() };
                if n == 0 {
                    return usage();
                }
                match key.as_str() {
                    "--seconds" if seconds.is_none() => seconds = Some(u64::from(n)),
                    "--minutes" if seconds.is_none() => seconds = Some(u64::from(n) * 60),
                    "--cycles" if cycles.is_none() => cycles = Some(n),
                    _ => return usage(),
                }
            }
            judge::run(&game, seconds.unwrap_or(600), cycles)
        }
        _ => return usage(),
    };
    match done {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{cmd} FAIL {e}");
            1
        }
    }
}
