use game::{read, store, Game, With};
use machine::{sha256, RAM, VIDEO};
use session::{Moment, Script, Session, What};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Instant;
use tape::Taking;

pub const AGAIN: &str = "points";

struct Point {
    ms: u64,
    prints: [String; 2],
}

struct Trail(u64);

struct Taped<'a> {
    file: &'a Path,
    taking: Option<Taking>,
}

fn mix(sum: u64, word: u64) -> u64 {
    (sum ^ word).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)
}

impl Trail {
    fn add(&mut self, words: impl Iterator<Item = u64>) {
        self.0 = words.fold(self.0, mix);
    }

    fn frame(&mut self, session: &Session) {
        let (width, height, dots) = session.machine.picture();
        let mut lanes = [1u64, 2, 3, 4];
        let eights = dots.chunks_exact(8);
        let rest = eights.remainder();
        for eight in eights {
            for (lane, two) in lanes.iter_mut().zip(eight.chunks_exact(2)) {
                *lane = mix(*lane, two[0] as u64 | (two[1] as u64) << 32);
            }
        }
        self.add([width as u64, height as u64].into_iter().chain(lanes).chain(rest.iter().map(|&dot| dot as u64)));
        self.add(session.sound().iter().map(|&sample| sample as u16 as u64));
    }
}

pub fn record(game: &Game, mut script: Script, times: &str) -> Result<bool, String> {
    let mut session = game.start_with(&With { bare: true, ..With::default() })?;
    for time in times.split(',') {
        let sec = time.parse::<u64>().map_err(|_| "expected seconds separated by commas")?;
        while session.now() < sec * 1000 {
            script.step(&mut session)?;
            session.advance()?;
        }
        let [ram, video] = [RAM, VIDEO].map(|area| sha256::hex(session.machine.memory(area)));
        println!("{sec} {ram} {video}");
    }
    Ok(true)
}

fn points(game: &Game) -> Result<(String, Script, Vec<Point>), String> {
    let table = game.told.get("points").and_then(|points| points.as_table()).ok_or(format!("game.toml of {} has no [points]", game.name))?;
    let text = |key: &str| table.get(key).and_then(|value| value.as_str()).ok_or(format!("[points] has no {key}"));
    let file = |key: &str| {
        let name = text(key)?;
        let path = name.strip_prefix("game:").map_or_else(|| store().join(name), |p| game.path(p));
        Ok::<String, String>(String::from_utf8_lossy(&read(&path)?).into_owned())
    };
    let point = |line: &str| {
        let mut words = line.split_whitespace().map(str::to_string);
        let second: u64 = words.next()?.parse().ok()?;
        Some(Point { ms: second * 1000, prints: [words.next()?, words.next()?] })
    };
    let expected = file("expected")?;
    let points = expected.lines().filter(|line| !line.trim().is_empty()).map(|line| point(line).ok_or(format!("not a point: {line}"))).collect::<Result<_, _>>()?;
    Ok((text("start")?.to_string(), Script::new(&file("keys")?)?, points))
}

fn afresh(game: &Game) -> Result<Child, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut fresh = Command::new(me);
    fresh.arg("run").arg(&game.folder).args(["--points", "--from", AGAIN]).stdout(Stdio::piped()).stderr(Stdio::piped());
    fresh.spawn().map_err(|e| e.to_string())
}

fn go_through(session: &mut Session, script: &mut Script, points: &[Point], save: Option<(&Game, u64)>, taped: &mut Option<Taped>) -> Result<(usize, u64, Option<Child>), String> {
    let (mut equal, mut trail, mut fresh) = (0, Trail(0), None);
    for point in points {
        while session.now() < point.ms {
            if let Some(taped) = taped.as_mut().filter(|taped| taped.taking.is_none() && !session.parts().loaded().is_empty()) {
                println!("the tape begins at {} ms, with the first program of the game in memory", session.now());
                taped.taking = Some(Taking::start(session, taped.file, &What::default())?);
            }
            if let Some((game, _)) = save.filter(|(_, at)| session.now() == *at) {
                game.keep(AGAIN, &session.save()?)?;
                fresh = Some(afresh(game)?);
                trail = Trail(0);
            }
            script.step(session)?;
            session.advance()?;
            trail.frame(session);
        }
        let same = [RAM, VIDEO].map(|area| sha256::hex(session.machine.memory(area))) == point.prints;
        equal += same as usize;
        println!("{:>4} s  memory and picture memory {}", point.ms / 1000, if same { "equal" } else { "DIFFERENT" });
    }
    Ok((equal, trail.0, fresh))
}

pub fn run(game: &Game, from: Option<&str>, tape: Option<&Path>) -> Result<bool, String> {
    let clock = Instant::now();
    let (how, mut script, points) = points(game)?;
    let last = points.last().map_or(0, |point| point.ms);
    let middle = last / 2;
    let (mut session, points, save) = match from {
        Some(name) => {
            let moment: Moment = game.moment(name)?;
            let session = game.load(&moment)?;
            let now = session.now();
            (session, points.into_iter().filter(|point| point.ms > now).collect::<Vec<_>>(), None)
        }
        None => (game.start_with(&With { how: &how, ..With::default() })?, points, Some((game, middle))),
    };
    for (name, _) in session.switches() {
        session.switch(&name, false)?;
    }
    println!("core {}, disk {}", session.origin().core, session.origin().disk);
    let mut taped = tape.map(|file| Taped { file, taking: None });
    let gone = go_through(&mut session, &mut script, &points, save, &mut taped);
    if let Some(taking) = taped.and_then(|taped| taped.taking) {
        let about = taking.end(&mut session)?.about().clone();
        println!("all of it on a tape: {} events, looks {} to {}", about.events, about.steps.0, about.steps.1);
    }
    let (equal, trail, fresh) = gone?;
    println!("every picture and sound sample after {} s: {trail:016x}", middle / 1000);
    println!("parts found: {}", session.parts().loaded().iter().map(|part| session.parts().name(part)).collect::<Vec<_>>().join(" "));
    println!("{} stops set, {} looks for a key, {} s of machine time in {:.1} s", session.stops(), session.looks(), session.now() / 1000, clock.elapsed().as_secs_f64());
    let passed = equal == points.len() && !points.is_empty();
    println!("POINTS: {} {equal} of {} equal the untouched game", if passed { "PASS" } else { "FAIL" }, points.len());
    let Some(fresh) = fresh else { return Ok(passed) };
    println!("the same from the moment saved at {} s, in a fresh process:", middle / 1000);
    let told = fresh.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&told.stdout);
    print!("{text}{}", String::from_utf8_lossy(&told.stderr));
    let same = text.contains(&format!("{trail:016x}"));
    println!("FRESH PROCESS: {} every picture and sound sample {}", if told.status.success() && same { "PASS" } else { "FAIL" }, if same { "equal" } else { "DIFFERENT" });
    Ok(passed && told.status.success() && same)
}
