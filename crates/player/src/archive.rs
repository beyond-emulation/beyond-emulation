use crate::observe::Reader;
use crate::route::{cold, drive};
use crate::{read, transfer, valid, Result};
use game::Game;
use machine::sha256;
use serde::Deserialize;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    save: String,
    initial: String,
    count: usize,
    last: String,
    clock: Option<transfer::Clock>,
    #[serde(default)]
    setup: String,
    #[serde(default)]
    before: String,
    #[serde(default)]
    finish: String,
    #[serde(default)]
    goal: String,
    #[serde(default)]
    how: String,
}

fn tick(driver: &Path, game: &Game, spec: &Archive, parent: &Path, end: u64, script: &str) -> Result<Vec<u8>> {
    let mut cmd = Command::new(driver);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .arg(&game.files)
        .arg(&game.starts[&spec.how].command)
        .arg(&spec.save)
        .arg(parent)
        .arg(end.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", driver.display()))?;
    let sent = child.stdin.take().unwrap().write_all(script.as_bytes());
    let reply = child.wait_with_output().map_err(|e| e.to_string())?;
    if !reply.status.success() {
        return Err(format!("{}: {}", reply.status, String::from_utf8_lossy(&reply.stderr)));
    }
    sent.map_err(|e| e.to_string())?;
    Ok(reply.stdout)
}

pub fn run(game: &Game, reader: &Reader, name: &str, driver: Option<&Path>) -> Result<bool> {
    valid(name)?;
    let spec: Archive = read(&game.path(&format!("play/{name}.toml")))?;
    if !game.starts.contains_key(&spec.how) {
        return Err(format!("unknown start {}", spec.how));
    }
    if driver.is_some() {
        reader.validate(&spec.before)?;
        reader.validate(&spec.goal)?;
    }
    let start = game::read(&game.files.join(&spec.save))?;
    if sha256::hex(&start) != spec.initial {
        return Err("initial save differs".into());
    }
    let data = game::read(&game.path(&format!("play/{name}.ticks")))?;
    let text = std::str::from_utf8(&data).map_err(|e| e.to_string())?;
    if spec.count < if driver.is_some() { 2 } else { 1 }
        || text.lines().count() != spec.count
        || text.lines().last().and_then(|l| l.split_whitespace().next()) != Some(&spec.last)
    {
        return Err("wrong archive length or last stretch".into());
    }
    let mut out = game.out.join("player").join("archive").join(name);
    if driver.is_none() {
        out.push("kit");
    }
    let mut parent = Path::new("-").to_owned();
    let mut previous = Vec::new();
    let mut ticks = 0u64;
    let mut inputs = 0;
    let mut elapsed = std::time::Instant::now();
    println!(
        "{}, cold {} from shipped disk",
        if driver.is_some() {
            "external instruction clock"
        } else {
            "kit core, changes off"
        },
        game.name
    );
    for (i, line) in text.lines().enumerate() {
        let row = line.splitn(4, ' ').collect::<Vec<_>>();
        let [leg, clock, expected, events] = row.as_slice() else {
            return Err(format!("bad row {}", i + 1));
        };
        valid(leg)?;
        let end = clock.parse().map_err(|_| format!("{leg}: bad tick"))?;
        let script = events.replace(';', "\n");
        let prefix = out.join(format!("{:04}-{leg}", i + 1));
        let save = if let Some(driver) = driver {
            tick(driver, game, &spec, &parent, end, &script)
        } else {
            let clock = spec.clock.as_ref().ok_or("archive needs [clock] data for kit replay")?;
            let changed = if i == 0 {
                vec![]
            } else {
                vec![(spec.save.clone(), std::mem::take(&mut previous))]
            };
            let mut session = cold(game, &spec.how, false, changed)?;
            clock.play(&mut session, reader, &script, end, &spec.save, &prefix)
        }
        .map_err(|e| format!("{leg}: {e}"))?;
        let actual = sha256::hex(&save);
        let output = prefix.with_extension("save");
        game::write(&output, &save)?;
        if actual != *expected {
            println!(
                "{i}/{} carried, first difference at {} {leg} tick {end}: expected {expected}, got {actual}, file {}",
                spec.count,
                i + 1,output.display()
            );
            return Ok(false);
        }
        if driver.is_none() {
            previous = save;
        } else if i + 1 == spec.count {
            previous = game::read(&parent)?;
        }
        parent = output;
        ticks += end;
        inputs += script.lines().count();
        println!(
            "{}/{} {leg} {end} {actual} {:.3}s",
            i + 1,
            spec.count,
            elapsed.elapsed().as_secs_f64()
        );
        elapsed = std::time::Instant::now();
    }
    println!("{ticks} recorded ticks, {inputs} events, {} saves matched", spec.count);
    if driver.is_none() {
        return Ok(true);
    }
    let mut passed = true;
    let mut baseline = None;
    for on in [false, true] {
        let mode = if on { "on" } else { "off" };
        let mut s = cold(game, &spec.how, on, vec![(spec.save.clone(), previous.clone())])?;
        drive(reader, &mut s, spec.setup.clone(), "", None)?;
        let before = reader.view(&mut s);
        let ready = reader.matches(&mut s, &spec.before);
        drive(reader, &mut s, spec.finish.clone(), "", None)?;
        let end = reader.view(&mut s);
        let reached = reader.matches(&mut s, &spec.goal);
        println!(
            "kit core final stretch, changes {mode}: {} {ready}, {} {reached}, {}",
            spec.before,
            spec.goal,
            before.diff(&end)
        );
        game::keep_picture(&out.join(format!("final-{mode}.png")), &reader.picture(&mut s))?;
        if let Some(ref original) = baseline {
            if original != &end {
                println!("final views differ: {}", end.diff(original));
                passed = false;
            }
        }
        baseline = Some(end);
        passed &= ready && reached;
    }
    Ok(passed)
}
