use crate::clock::Clock;
use crate::input::{self, Controls, Input, Pad};
use crate::view::Window;
use crate::{Config, Timed, CONTINUE, SOUND, SOUND_AGAIN};
use game::Game;
use machine::{key_number, NO_KEYS, RAM};
use session::{Halt, Picture, Script, Session};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;
use windows_sys::Win32::System::Threading::*;

pub fn launch(game: &Game, timed: &Timed) -> Result<(), String> {
    let seconds = timed.seconds;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let script = exe
        .parent()
        .into_iter()
        .chain(game.folder.ancestors())
        .chain(std::env::current_dir().ok().as_deref())
        .flat_map(|p| [p.join("tools/hidden.py"), p.join("kit/tools/hidden.py")])
        .find(|p| p.is_file())
        .ok_or("cannot find tools/hidden.py beside port, above the game folder or in the current directory")?;
    let out = game.out.join("window");
    let status = Command::new("python")
        .creation_flags(CREATE_NO_WINDOW)
        .arg("-B")
        .arg(script)
        .arg("--out")
        .arg(&out)
        .arg("--limit")
        .arg((seconds + 90).to_string())
        .arg("--")
        .arg(exe)
        .arg("window")
        .arg(&game.folder)
        .arg("--seconds")
        .arg(seconds.to_string())
        .arg("--hidden")
        .args([(timed.calm, "--calm"), (timed.again, "--again"), (timed.pointer, "--pointer")].iter().filter(|one| one.0).map(|one| one.1))
        .args(timed.with.iter().flat_map(|name| ["--with", name]))
        .args(timed.from.iter().flat_map(|name| ["--from", name]))
        .args([(timed.full, "--full"), (timed.live, "--live")].iter().filter(|one| one.0).map(|one| one.1))
        .status()
        .map_err(|e| format!("cannot start the hidden desktop: {e}"))?;
    let log = std::fs::read_to_string(out.join("output.txt")).map_err(|e| e.to_string())?;
    print!("{log}");
    if !status.success() {
        return Err(format!("hidden run failed, see {}", out.display()));
    }
    Ok(())
}

pub const LENGTH: usize = 300;

pub fn length(stage: Option<&str>) -> (Option<&str>, usize) {
    let short = stage.and_then(|text| text.rsplit_once('-')).filter(|one| [SOUND, SOUND_AGAIN].contains(&one.0)).and_then(|(name, seconds)| Some((name, seconds.parse().ok()?)));
    short.map_or((stage, LENGTH), |(name, seconds)| (Some(name), seconds))
}

pub fn unloaded(run: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if !crate::view::hidden() {
        return Err("refusing to test outside a hidden desktop".into());
    }
    run()
}

pub fn loaded(run: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if !crate::view::hidden() {
        return Err("refusing to test outside a hidden desktop".into());
    }
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        struct Guard<'a>(&'a AtomicBool);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }
        let _guard = Guard(&stop);
        let count = crate::sound::allowed()?.count_ones();
        println!("loading {count} logical processors");
        for _ in 0..count {
            scope.spawn(|| {
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
                let mut value = 1u64;
                while !stop.load(Ordering::Acquire) {
                    for _ in 0..4096 {
                        value = value.wrapping_mul(6364136223846793005).wrapping_add(1);
                    }
                    std::hint::black_box(value);
                }
            });
        }
        run()
    })
}

pub fn probe(s: &mut Session, pad: &Pad, [control, name]: &[String; 2], intro: &str) -> Result<(), String> {
    let key = key_number(name).ok_or("unknown expected pad key")?;
    let mut expected = NO_KEYS;
    expected[key] = 1;
    let keys = pad.keys(&input::synthetic(control)?);
    if keys != expected {
        return Err(format!("pad {control} did not produce {name}"));
    }
    let original = s.save()?;
    let at = intro.split_whitespace().next().unwrap_or("+0");
    let mut wait = Script::new(&format!("{at} mark input"))?;
    if s.play(&mut wait, None, Some(60_000))? == Halt::Time {
        return Err("gamepad check did not reach the first input".into());
    }
    let from = s.save()?;
    let mut step = |pressed: Option<usize>| -> Result<(Vec<u8>, Vec<u32>), String> {
        s.load(&from)?;
        if let Some(n) = pressed {
            s.key(machine::key_name(n).unwrap(), true, false);
        }
        s.run_for(100)?;
        if let Some(n) = pressed {
            s.key(machine::key_name(n).unwrap(), false, false);
        }
        s.run_for(400)?;
        Ok((s.machine.memory(RAM).to_vec(), s.dots().pixels))
    };
    let baseline = step(None)?;
    let keyboard = step(Some(key))?;
    let result = step(keys.iter().position(|&value| value != 0))?;
    let changed = baseline.0.iter().zip(&result.0).filter(|(x, y)| x != y).count();
    let dots = baseline.1.iter().zip(&result.1).filter(|(x, y)| x != y).count();
    println!("synthetic XInput {control} -> {name}: {changed} RAM bytes and {dots} dots changed versus no key, keyboard RAM and picture identical = {}", keyboard == result);
    if changed == 0 || result != keyboard {
        return Err("pad did not have the keyboard's effect".into());
    }
    s.load(&original)
}

const LONGEST_START: u64 = 300_000;

pub struct Start {
    script: Script,
    end: Picture,
    over: Option<u64>,
}

fn told(end: &Picture, now: &Picture) -> Result<(), String> {
    let (wide, high) = (end.width.max(now.width), end.height.max(now.height));
    let at = |picture: &Picture, x: usize, y: usize| picture.pixels.get(y * picture.height / high * picture.width + x * picture.width / wide).copied();
    let unlike = (0..wide * high).filter(|dot| at(end, dot % wide, dot / wide) != at(now, dot % wide, dot / wide)).count();
    if unlike == 0 && wide * high > 0 {
        return Ok(());
    }
    Err(format!("the game is not where its start ends, {unlike} of {} dots are unlike", wide * high))
}

const LAST_KEY: &str = "last-key";

fn at_the_last_key(intro: &str) -> Option<(String, String)> {
    let mut lines: Vec<String> = intro.lines().map(String::from).collect();
    let is_key = |line: &String| matches!(line.split_whitespace().nth(1), Some("press" | "type"));
    let last = lines.iter().rposition(is_key)?;
    let after = lines[last + 1..].join("\n");
    let (wait, key) = lines[last].trim().split_once(' ')?;
    lines[last] = format!("{wait} mark {LAST_KEY}\n+0 {key}");
    Some((lines.join("\n"), after))
}

fn played(s: &mut Session, script: &mut Script, to: &str) -> Result<Picture, String> {
    let end = s.clock() + LONGEST_START;
    while !script.done(s) {
        if s.clock() >= end {
            return Err("the start does not come to its end".into());
        }
        if s.play(script, None, Some(1000))? == Halt::Mark(to.to_string()) {
            break;
        }
    }
    Ok(s.dots())
}

fn rehearsed(s: &mut Session, keys: &str) -> Result<(Picture, u64), String> {
    let (whole, after) = at_the_last_key(keys).unzip();
    let mut script = Script::new(whole.as_deref().unwrap_or(keys))?;
    played(s, &mut script, LAST_KEY)?;
    let there = s.save()?;
    let (end, until) = (played(s, &mut script, "")?, s.clock());
    if let Some(after) = after {
        s.load(&there)?;
        let other = played(s, &mut Script::new(&after)?, "")?;
        match told(&end, &other) {
            Ok(()) => return Err("the picture at the end of the start is the same with its last key left out".into()),
            Err(why) => println!("CAUGHT a start with its last key left out: {why}"),
        }
    }
    Ok((end, until))
}

impl Start {
    pub fn rehearse(game: &Game, s: &mut Session, cfg: &Config, seconds: usize) -> Result<Self, String> {
        if cfg.from.is_some() {
            return Ok(Self { script: Script::default(), end: s.dots(), over: None });
        }
        let (here, from) = (s.save()?, s.clock());
        if cfg.again {
            let kept = game.moment(CONTINUE).map_err(|why| format!("there is no kept game to go on with: {why}"))?;
            s.load(&kept)?;
            let end = s.dots();
            s.load(&here)?;
            return Ok(Self { script: Script::default(), end, over: None });
        }
        let (end, until) = rehearsed(s, &cfg.intro)?;
        let lasts = until - from;
        if lasts + 1000 > seconds as u64 * 1000 {
            return Err(format!("the start alone takes {:.1} s, the check needs more than {seconds} s", lasts as f32 / 1000.0));
        }
        s.load(&here)?;
        if let Some(opening) = cfg.opening() {
            rehearsed(s, &opening.keys)?;
            println!("PASS a copy without a kept place opens at its picture: {}", opening.label);
            s.load(&here)?;
        }
        Ok(Self { script: Script::new(&cfg.intro)?, end, over: None })
    }

    pub fn turn(&mut self, s: &mut Session) -> Result<bool, String> {
        if self.over.is_some() {
            return Ok(true);
        }
        while self.script.step(s)?.is_some() {}
        if self.script.done(s) {
            told(&self.end, &s.dots())?;
            self.over = Some(s.clock());
        }
        Ok(self.over.is_some())
    }

    pub fn tell(&self) {
        if let Some(at) = self.over {
            println!("PASS the start ends at its picture, {:.1} s on the game's clock", at as f32 / 1000.0);
        }
    }
}

pub fn keep(out: &Path, image: &Picture, ms: u64) -> Result<(), String> {
    let mut raw = Vec::with_capacity(image.pixels.len() * 4 + 8);
    raw.extend((image.width as u32).to_le_bytes());
    raw.extend((image.height as u32).to_le_bytes());
    raw.extend(image.pixels.iter().flat_map(|p| p.to_le_bytes()));
    game::write(&out.join(format!("window-{ms:08}.raw")), &raw)
}

enum Button {
    Key(usize),
    Pad(String),
    Wait,
}

struct Step {
    wait: u64,
    polls: bool,
    hold: u64,
    button: Button,
}

fn steps(text: &str) -> Result<Vec<Step>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut words = line.split_whitespace();
            let delay = words.next().unwrap();
            let bad = || format!("bad window key line {line}");
            let wait = delay.strip_prefix(['+', '~']).ok_or_else(bad)?.parse().map_err(|_| bad())?;
            let what = words.next().ok_or_else(bad)?;
            let name = words.next().ok_or_else(bad)?;
            let hold = words.next().unwrap_or("100").parse().map_err(|_| bad())?;
            let button = match what {
                "mark" => Button::Wait,
                "pad" => Button::Pad(name.to_string()),
                "type" | "press" => Button::Key(key_number(name).ok_or_else(bad)?),
                _ => return Err(bad()),
            };
            Ok(Step { wait, polls: delay.starts_with('~'), hold, button })
        })
        .collect()
}

#[derive(Default, Clone, Copy)]
pub struct Progress {
    pub ms: u64,
    pub looks: u64,
    pub waiting: bool,
    pub started: bool,
}

pub struct Player {
    path: Vec<Step>,
    at: usize,
    last: Progress,
    held: Option<u64>,
    pub posted: Vec<Instant>,
    pub pads: usize,
    pointer: Option<(i32, i32)>,
    started: Instant,
}

fn to_and_fro(ms: u64, slow: u64, from: i32, to: i32) -> i32 {
    let way = (to - from) as u64;
    let at = ms / slow % (2 * way);
    from + if at < way { at } else { 2 * way - at } as i32
}

impl Player {
    pub fn new(cfg: &Config) -> Result<Self, String> {
        let path = steps(&cfg.exercise)?;
        if path.is_empty() {
            return Err("window.toml needs exercise keys for the check".into());
        }
        let pointer = cfg.pointer.then_some((160, 100));
        Ok(Self { path, at: 0, last: Progress::default(), held: None, posted: Vec::new(), pads: 0, pointer, started: Instant::now() })
    }

    pub fn turn(&mut self, now: Progress, window: &Window, pad: &Pad, controls: &mut Controls) -> Result<(), String> {
        if !self.last.started {
            self.last = now;
            return Ok(());
        }
        if let Some((x, y)) = self.pointer {
            let to = (to_and_fro(now.ms, 5, 20, 300), to_and_fro(now.ms, 11, 15, 185));
            if to != (x, y) {
                controls.send.send(Input::Move(to.0, to.1, to.0 - x, to.1 - y)).map_err(|e| e.to_string())?;
                self.pointer = Some(to);
            }
        }
        let step = &self.path[self.at];
        let down = self.held.is_none();
        if let Some(until) = self.held {
            if now.ms < until {
                return Ok(());
            }
        } else if step.polls {
            if !now.waiting && now.looks < self.last.looks + step.wait {
                return Ok(());
            }
        } else if now.ms < self.last.ms + step.wait {
            return Ok(());
        }
        match &step.button {
            Button::Key(number) => {
                self.posted.extend(down.then(Instant::now));
                window.post(*number, down)?;
            }
            Button::Pad(control) => {
                let keys = if down { pad.keys(&input::synthetic(control)?) } else { NO_KEYS };
                if down && keys == NO_KEYS {
                    return Err(format!("pad {control} has no mapping"));
                }
                controls.pad(keys);
                self.pads += usize::from(down);
            }
            Button::Wait => {}
        }
        if down && !matches!(step.button, Button::Wait) {
            self.held = Some(now.ms + step.hold);
        } else {
            self.held = None;
            self.last = now;
            self.at = (self.at + 1) % self.path.len();
        }
        Ok(())
    }

    pub fn report(&self, frames: usize, shots: usize, received: (Vec<Instant>, usize)) -> Result<(), String> {
        let mut replies = Clock::new("from a key to the game", true);
        self.posted.iter().zip(&received.0).for_each(|(posted, heard)| replies.add(heard.duration_since(*posted)));
        replies.tell();
        println!("{frames} pictures shown, {shots} kept, {} keyboard presses posted, {} received, {} pad presses sent, {} received, {:.2} s including setup",
            self.posted.len(), received.0.len(), self.pads, received.1, self.started.elapsed().as_secs_f64());
        if shots == 0 || self.posted.is_empty() || (received.0.len(), received.1) != (self.posted.len(), self.pads) {
            return Err("missing pictures or input".into());
        }
        Ok(())
    }
}
