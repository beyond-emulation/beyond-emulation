use crate::view::Signs;
use crate::{Config, ResultCode};
use game::Game;
use layer::Where;
use serde::{Deserialize, Serialize};
use session::{Moment, Session};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread::JoinHandle;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const FILE: &str = "places.toml";
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const SMALL: [&str; 12] = ["a", "an", "and", "at", "by", "for", "from", "in", "of", "on", "the", "to"];
const LOOK_MS: u64 = 1000;
const SETTLED: u32 = 3;
pub const BY_ITSELF: &str = "by itself";
pub const BY_KEY: &str = "F8";
pub const ARRIVED: &str = "arrived";
const MOST: [(&str, usize); 3] = [(BY_ITSELF, 10), (BY_KEY, 20), (ARRIVED, 45)];

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    minutes: u64,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub file: String,
    pub when: String,
    pub here: String,
    pub kind: String,
}

impl Place {
    pub fn label(&self) -> String {
        format!("{}\t{}", spoken(&self.here), date(&self.file).as_ref().unwrap_or(&self.when))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    place: Vec<Place>,
}

#[derive(Default)]
pub struct State {
    pub list: Vec<Place>,
    pub dirty: bool,
    writer: Option<JoinHandle<ResultCode>>,
}

#[derive(Default)]
pub struct Places {
    whereabouts: Option<Where>,
    pub state: Mutex<State>,
    pub news: Mutex<Option<String>>,
    moved: AtomicBool,
}

#[derive(Default)]
pub struct Watch {
    looked: u64,
    kept: u64,
    mark: Option<String>,
    fresh: Option<(String, u32)>,
}

fn now() -> String {
    let mut t = Default::default();
    unsafe { GetLocalTime(&mut t) };
    format!("place-{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds)
}

fn date(file: &str) -> Option<String> {
    let part = |at: usize| file.get(at..at + 2)?.parse::<usize>().ok();
    let (month, day, hour, minute) = (MONTHS.get(part(10)?.checked_sub(1)?)?, part(12)?, part(15)?, part(17)?);
    Some(format!("{month} {day}, {}:{minute:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" }))
}

fn spoken(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut first = true;
    for ch in text.chars() {
        out.push(if first { ch } else { ch.to_ascii_lowercase() });
        first = !ch.is_alphanumeric() && ch != '\'';
    }
    let mut words: Vec<_> = out.split(' ').map(str::to_string).collect();
    for at in 1..words.len() - 1 {
        let low = words[at].to_lowercase();
        if SMALL.contains(&low.as_str()) && words[at - 1].ends_with(char::is_alphanumeric) {
            words[at] = low;
        }
    }
    words.join(" ")
}

pub fn write(path: &Path, data: &[u8]) -> ResultCode {
    let cannot = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    let half = path.with_extension("half");
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(cannot)?;
    let mut file = std::fs::File::create(&half).map_err(cannot)?;
    file.write_all(data).and_then(|()| file.sync_all()).map_err(cannot)?;
    drop(file);
    std::fs::rename(&half, path).map_err(cannot)
}

impl Places {
    pub fn open(game: &Game, rule: Option<Rule>) -> Result<Self, String> {
        if rule.is_none() {
            return Ok(Self::default());
        }
        let file = game.out.join(FILE);
        let mut list = Vec::new();
        if file.is_file() {
            let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
            list = toml::from_str::<Index>(&text).map(|index| index.place).unwrap_or_default();
            list.retain(|place| game.moment_file(&place.file).is_file());
        }
        let state = Mutex::new(State { list, dirty: true, writer: None });
        Ok(Self { whereabouts: Some(Where::read(game)?), state, ..Self::default() })
    }

    pub fn forget(&self, game: &Game) {
        let mut state = self.state.lock().unwrap();
        state.list.retain(|place| game.moment_file(&place.file).is_file());
        state.dirty = true;
    }

    pub fn moved(&self) {
        self.moved.store(true, Ordering::Relaxed);
    }

    fn here(&self, s: &mut Session) -> Option<(String, String)> {
        self.whereabouts.as_ref()?.here(&s.world())
    }

    pub fn settle(&self) {
        let writer = self.state.lock().unwrap().writer.take();
        if let Some(Err(why)) = writer.and_then(|writer| writer.join().ok()) {
            self.tell(format!("Your game could not be saved: {why}"));
        }
    }

    pub fn tell(&self, news: String) {
        eprintln!("{news}");
        *self.news.lock().unwrap() = Some(news);
    }

    pub fn keep(&self, game: &Game, s: &mut Session, kind: &str, quick: Option<(&str, Moment, Signs)>) -> ResultCode {
        if self.whereabouts.is_none() {
            if let Some((name, moment, signs)) = quick { signs.saved(game.keep(name, &moment)); }
            return Ok(());
        }
        let here = self.here(s).map_or_else(|| "Saved game".to_string(), |(here, _)| here);
        let file = now();
        let when = date(&file).unwrap_or_default();
        let mut paths = vec![game.moment_file(&file)];
        paths.extend(quick.as_ref().map(|(name, ..)| game.moment_file(name)));
        let signs = quick.as_ref().map(|(.., signs)| signs.clone());
        let moment = quick.map_or_else(|| s.save(), |(_, moment, _)| Ok(moment))?;
        self.settle();
        let mut state = self.state.lock().unwrap();
        state.list.insert(0, Place { file, when, here, kind: kind.to_string() });
        let mut gone = Vec::new();
        for (kind, most) in MOST {
            let old: Vec<_> = state.list.iter().filter(|place| place.kind == kind).skip(most).map(|place| place.file.clone()).collect();
            gone.extend(old);
        }
        state.list.retain(|place| !gone.contains(&place.file));
        state.dirty = true;
        let text = toml::to_string(&Index { place: state.list.clone() }).map_err(|e| e.to_string())?;
        let (index, gone) = (game.out.join(FILE), gone.iter().map(|file| game.moment_file(file)).collect::<Vec<_>>());
        state.writer = Some(std::thread::spawn(move || {
            let data = moment.to_bytes();
            let done = paths.iter().try_for_each(|path| write(path, &data)).and_then(|()| write(&index, text.as_bytes()));
            for path in gone.iter().filter(|_| done.is_ok()) {
                let _ = std::fs::remove_file(path);
            }
            signs.map_or(done.clone(), |signs| {
                signs.saved(done);
                Ok(())
            })
        }));
        Ok(())
    }
}

impl Watch {
    fn begin(&mut self, cfg: &Config, s: &mut Session) {
        (self.looked, self.kept, self.fresh) = (s.now(), s.now(), None);
        self.mark = cfg.places.here(s).map(|(_, mark)| mark);
    }

    pub fn turn(&mut self, game: &Game, cfg: &Config, s: &mut Session) -> ResultCode {
        let now = s.now();
        let Some(rule) = cfg.keeps else { return Ok(()) };
        if now < self.looked || self.looked == 0 || cfg.places.moved.swap(false, Ordering::Relaxed) {
            self.begin(cfg, s);
        }
        if now < self.looked + LOOK_MS {
            return Ok(());
        }
        self.looked = now;
        if cfg.places.state.lock().unwrap().writer.as_ref().is_some_and(JoinHandle::is_finished) {
            cfg.places.settle();
        }
        let Some((_, mark)) = cfg.places.here(s) else { return Ok(()) };
        let mut kind = (now >= self.kept + rule.minutes * 60_000).then_some(BY_ITSELF);
        if self.mark.as_ref() == Some(&mark) {
            self.fresh = None;
        } else {
            let seen = self.fresh.take().filter(|(fresh, _)| *fresh == mark).map_or(1, |(_, seen)| seen + 1);
            if seen >= SETTLED {
                kind = self.mark.replace(mark).map(|_| ARRIVED).or(kind);
            } else {
                self.fresh = Some((mark, seen));
            }
        }
        if let Some(kind) = kind {
            cfg.places.keep(game, s, kind, None)?;
            self.kept = now;
        }
        Ok(())
    }
}
