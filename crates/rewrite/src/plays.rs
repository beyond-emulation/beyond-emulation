use game::{read, store, Game, With};
use machine::{typed_key, FRAME_MS};
use session::{Script, Session};
use std::path::{Path, PathBuf};
use toml::Table;

const VALUED: [&str; 10] = ["play", "how", "from", "file", "keys", "press", "ms", "stretch", "route", "saves"];
const POINT: &str = "mouse:";
const A_MINUTE: u64 = 60_000;
const NOW: &str = "now";
const STORE: &str = "store:";
const OUT: &str = "out:";

#[derive(Clone, Default, Debug)]
pub struct Play {
    pub name: String,
    pub how: Option<String>,
    pub from: Option<String>,
    pub files: Vec<(String, PathBuf)>,
    pub keys: Option<PathBuf>,
    pub press: Option<String>,
    pub ms: Option<u64>,
    pub script: Option<String>,
}

pub struct Told {
    pub words: Vec<String>,
    pub plays: Vec<Play>,
    pub plain: Vec<String>,
}

fn text(path: &Path) -> Result<String, String> {
    String::from_utf8(read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

fn beside(near: &Path, value: &str) -> PathBuf {
    if [STORE, OUT].iter().any(|word| value.starts_with(word)) { PathBuf::from(value) } else { near.join(value) }
}

fn found(game: &Game, path: &Path) -> PathBuf {
    let told = path.to_string_lossy();
    match (told.strip_prefix(STORE), told.strip_prefix(OUT)) {
        (Some(rest), _) => store().join(rest),
        (_, Some(rest)) => game.out.join(rest),
        _ => path.to_path_buf(),
    }
}

fn part(play: &mut Play, key: &str, value: &str, near: &Path) -> Result<(), String> {
    match key {
        "how" => play.how = Some(value.to_string()),
        "from" => play.from = Some(value.to_string()),
        "keys" => play.keys = Some(beside(near, value)),
        "press" => play.press = Some(value.to_string()),
        "ms" => play.ms = Some(value.parse().map_err(|_| format!("{value} is no number of milliseconds"))?),
        "file" => {
            let (name, file) = value.split_once('=').ok_or(format!("--file {value}: write NAME=FILE"))?;
            play.files.push((name.to_string(), beside(near, file)));
        }
        _ => return Err(format!("{key} is not known in a play")),
    }
    Ok(())
}

fn list(path: &Path) -> Result<Vec<Play>, String> {
    let near = path.parent().unwrap_or(Path::new("."));
    let mut plays = Vec::new();
    for line in text(path)?.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let mut words = line.split_whitespace();
        let mut play = Play { name: words.next().unwrap_or_default().to_string(), ..Play::default() };
        for word in words {
            let (key, value) = word.split_once('=').ok_or(format!("{}: {word}: write KEY=VALUE", path.display()))?;
            part(&mut play, key, value, near)?;
        }
        plays.push(play);
    }
    Ok(plays)
}

fn typed(name: &str) -> Result<String, String> {
    let odd = format!("{name} cannot be typed");
    let Some(word) = name.strip_prefix("0x").and_then(|digits| u16::from_str_radix(digits, 16).ok()) else {
        return typed_key(name).map(|_| name.to_string()).ok_or(odd);
    };
    let letter = (word as u8 as char).to_string();
    if typed_key(&letter) == Some(word) { Ok(letter) } else { Err(odd) }
}

fn keys(events: &str, stop: &str, a_second: u64, mouse: &str) -> Result<String, String> {
    let number = |text: &str| text.parse::<u64>().map_err(|_| format!("{text} is no time"));
    let a_frame = (a_second * FRAME_MS).max(1);
    let ms = |ticks: u64| (ticks * 1000 + a_frame / 2) / a_frame * FRAME_MS;
    let (mut out, mut origin, mut last) = (String::new(), None, 0);
    let end = format!("@{stop} end");
    for event in events.split(';').chain([end.as_str()]) {
        let (when, what) = event.split_once(' ').ok_or(format!("{event}: a time and an act"))?;
        let wait = match (when.strip_prefix('@'), when.strip_prefix('+')) {
            (Some(tick), _) => {
                let tick = number(tick)?;
                let now = ms(tick.saturating_sub(*origin.get_or_insert(tick)));
                format!("+{}", now - std::mem::replace(&mut last, now))
            }
            (_, Some(delay)) => format!("+{}", delay.strip_suffix("ms").map_or_else(|| Ok(ms(number(delay)?)), number)?),
            _ => when.to_string(),
        };
        let act = match what.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["key", key] => format!("type {}", typed(key)?),
            ["mouse", x, y, "0"] => format!("mark {POINT}{x}:{y}:{mouse}"),
            ["shot", _] => "mark shot".to_string(),
            ["end"] => "mark done".to_string(),
            _ => return Err(format!("{event} is not understood")),
        };
        out += &format!("{wait} {act}\n");
    }
    Ok(out)
}

fn route(path: &Path, saves: &Path) -> Result<Vec<Play>, String> {
    let odd = |what: &str| format!("{}: {what}", path.display());
    let told: Table = text(path)?.parse().map_err(|e| odd(&format!("{e}")))?;
    let save = told.get("save").and_then(|save| save.as_str()).ok_or(odd("save is missing"))?;
    let clock = told.get("clock").and_then(|clock| clock.as_table()).ok_or(odd("clock is missing"))?;
    let a_second = clock.get("ticks_per_second").and_then(|ticks| ticks.as_integer()).ok_or(odd("ticks_per_second is missing"))? as u64;
    let mouse = clock.get("mouse").and_then(|size| size.as_array()).map_or(String::new(), |size| size.iter().map(|one| one.to_string()).collect::<Vec<_>>().join(":"));
    let (mut plays, mut last) = (Vec::new(), None);
    for (number, line) in text(&path.with_extension("ticks"))?.lines().enumerate() {
        let [name, stop, _, events] = line.splitn(4, ' ').collect::<Vec<_>>()[..] else { return Err(odd(&format!("line {} is cut short", number + 1))) };
        let script = keys(events, stop, a_second, &mouse).map_err(|why| odd(&format!("{name}: {why}")))?;
        let files = last.into_iter().map(|last| (save.to_string(), last)).collect();
        plays.push(Play { name: name.to_string(), how: Some(String::new()), files, script: Some(script), ..Play::default() });
        last = Some(saves.join(format!("{:04}-{name}.save", number + 1)));
    }
    Ok(plays)
}

pub fn point(session: &mut Session, mark: &str) {
    let numbers: Vec<i32> = mark.strip_prefix(POINT).map_or(Vec::new(), |told| told.split(':').filter_map(|one| one.parse().ok()).collect());
    if let [x, y, across, down] = numbers[..] {
        let (width, height) = session.layout().game;
        session.mouse(x * width as i32 / across.max(1), y * height as i32 / down.max(1), 0, 0);
    }
}

pub fn told(args: &[String], plain: &[&str]) -> Result<Told, String> {
    let mut told = Told { words: Vec::new(), plays: Vec::new(), plain: Vec::new() };
    let (mut own, mut any, mut only) = (Play { name: "play".to_string(), ..Play::default() }, false, Vec::new());
    let (mut left, mut routes, mut saves) = (args.iter(), Vec::new(), PathBuf::from("."));
    while let Some(word) = left.next() {
        match word.strip_prefix("--") {
            Some(name) if VALUED.contains(&name) => {
                let value = left.next().ok_or(format!("--{name} needs something after it"))?;
                match name {
                    "play" => told.plays.extend(list(Path::new(value))?),
                    "route" => routes.push(PathBuf::from(value)),
                    "saves" => saves = PathBuf::from(value),
                    "stretch" => only = value.split(',').map(str::to_string).collect(),
                    _ => {
                        any = true;
                        part(&mut own, name, value, Path::new(""))?;
                    }
                }
            }
            Some(name) if plain.contains(&name) => told.plain.push(name.to_string()),
            Some(name) => return Err(format!("--{name} is not known here; known are --{} {}", VALUED.join(" --"), plain.iter().map(|one| format!("--{one}")).collect::<Vec<_>>().join(" "))),
            None => told.words.push(word.clone()),
        }
    }
    for path in &routes {
        told.plays.extend(route(path, &saves)?);
    }
    if !only.is_empty() {
        told.plays.retain(|play| only.contains(&play.name));
        if told.plays.is_empty() {
            return Err("none of the plays named is in the list".to_string());
        }
    }
    if any || told.plays.is_empty() {
        told.plays.push(own);
    }
    Ok(told)
}

impl Play {
    pub fn open(&self, game: &Game) -> Result<(Session, Option<Script>, Option<u64>), String> {
        self.open_as(game, false)
    }

    pub fn untouched(&self, game: &Game) -> Result<(Session, Option<Script>, Option<u64>), String> {
        self.open_as(game, true)
    }

    fn open_as(&self, game: &Game, bare: bool) -> Result<(Session, Option<Script>, Option<u64>), String> {
        let changed = self.files.iter().map(|(name, path)| Ok((name.clone(), read(&found(game, path))?))).collect::<Result<Vec<_>, String>>()?;
        let session = match (&self.how, &self.from) {
            (None, from) if from.is_some() || changed.is_empty() => game.load_with(&game.moment(from.as_deref().unwrap_or(NOW))?, &With { bare, ..With::default() })?,
            (how, _) => game.start_with(&With { how: how.as_deref().unwrap_or_default(), changed, bare, ..With::default() })?,
        };
        let keys = match (&self.keys, &self.press) {
            (Some(path), _) => Some(text(&found(game, path))?),
            (None, press) => press.as_ref().map(|press| press.replace(';', "\n")).or(self.script.clone()),
        };
        let script = keys.map(|keys| Script::new(&keys)).transpose()?;
        let ms = if script.is_none() { Some(self.ms.unwrap_or(A_MINUTE)) } else { self.ms };
        Ok((session, script, ms))
    }
}
