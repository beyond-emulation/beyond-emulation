mod audit;
mod check;
#[path = "view/cheats.rs"]
mod cheats;
mod choices;
mod clock;
mod easel;
mod ending;
mod input;
mod links;
mod manual;
mod places;
mod shrink;
mod sound;
mod view;

use check::{Player, Progress};
use clock::{Busy, Clock, ASLEEP, GAME, GAMES, INPUT, OPENING, SOUNDING, WINDOWS};
use easel::Easel;
use game::{recording_core, Game, With};
use input::{Controls, Input, Pad};
use machine::{key_name, FRAME_MS, NO_KEYS};
use serde::{Deserialize, Serialize};
use session::{Ask, Halt, Moment, Origin, Script, Session};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime};
pub use view::hidden;
use view::{Frame, Screen, Window};

type ResultCode = Result<(), String>;

pub fn pad_keys(game: &Game, control: &str) -> Result<Vec<&'static str>, String> {
    let pad = Pad::new(&Config::read(game)?.pad)?;
    let keys = pad.keys(&input::synthetic(control)?);
    Ok(keys.iter().enumerate().filter(|(_, v)| **v != 0).filter_map(|(i, _)| key_name(i)).collect())
}
const CONTINUE: &str = "continue";
const QUICK: &str = "quick";
const LEFT: &str = "disk.left";
const AFTER_MS: u64 = 100;
const AHEAD_MS: u64 = 800;
const PATIENCE: Duration = Duration::from_millis(1000);
const AGREED: Duration = Duration::from_millis(1000);
const SOUND: &str = "sound";
const SOUND_AGAIN: &str = "sound-again";

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Button {
    rect: [i32; 4],
    key: String,
    change: Option<String>,
}

impl Button {
    fn under(&self, x: i32, y: i32) -> bool {
        let [left, top, width, height] = self.rect;
        (left..left + width).contains(&x) && (top..top + height).contains(&y)
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Settings {
    #[serde(default, skip_serializing)]
    placement: Option<view::Placement>,
    #[serde(default)]
    screens: BTreeMap<String, view::Placement>,
    fullscreen: bool,
    changes: BTreeMap<String, bool>,
    #[serde(default)]
    choices: choices::Chosen,
    #[serde(default)]
    line: bool,
}

impl Settings {
    fn stands(&self) -> BTreeMap<String, view::Placement> {
        let mut stands = self.screens.clone();
        if let Some(before) = self.placement.filter(|_| stands.is_empty()) {
            stands.insert(plus::ANY.into(), before);
        }
        stands
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    label: String,
    #[serde(default)]
    keys: String,
    #[serde(default)]
    page: bool,
    #[serde(default)]
    first: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(skip)]
    measured: bool,
    title: String,
    width: usize,
    height: usize,
    #[serde(default)]
    dots: Option<[usize; 2]>,
    aspect: [usize; 2],
    scaling: String,
    #[serde(default)]
    fullscreen: bool,
    #[serde(default)]
    intro: String,
    #[serde(default)]
    show_ms: u64,
    #[serde(default)]
    commands: Vec<[String; 3]>,
    #[serde(default)]
    exercise: String,
    #[serde(default)]
    probe: Option<[String; 2]>,
    #[serde(default)]
    pad: BTreeMap<String, String>,
    #[serde(default)]
    buttons: Vec<Button>,
    #[serde(default)]
    start: Vec<Start>,
    #[serde(default)]
    keeps: Option<places::Rule>,
    #[serde(default)]
    away: Option<String>,
    #[serde(default)]
    line: bool,
    #[serde(default)]
    pages: Option<String>,
    #[serde(default)]
    manual: Option<manual::Manual>,
    #[serde(default)]
    about: Vec<String>,
    #[serde(skip)]
    guide: plus::Guide,
    #[serde(skip)]
    places: places::Places,
    #[serde(skip)]
    signs: view::Signs,
    #[serde(skip)]
    help: BTreeMap<String, String>,
    #[serde(skip)]
    names: BTreeMap<String, String>,
    #[serde(skip)]
    needs: links::Needs,
    #[serde(skip)]
    without: std::collections::BTreeSet<String>,
    #[serde(skip)]
    settings: Settings,
    #[serde(skip)]
    cheats: cheats::Menu,
    #[serde(skip)]
    stage: Option<String>,
    #[serde(skip)]
    recipe: Option<audit::Recipe>,
    #[serde(skip)]
    quick: Option<audit::Quick>,
    #[serde(skip)]
    with: Vec<String>,
    #[serde(skip)]
    again: bool,
    #[serde(skip)]
    pointer: bool,
    #[serde(skip)]
    from: Option<String>,
}

impl Config {
    fn read(game: &Game) -> Result<Self, String> {
        let file = game.path("window.toml");
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut cfg: Self = toml::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
        cfg.measured = game.name == "castlevania";
        if let Some(install) = game.data("install.toml")? {
            if let Some(list) = install.get("without") {
                cfg.without = list.clone().try_into().map_err(|e| format!("install.toml without: {e}"))?;
                cfg.buttons.retain(|b| !b.change.as_ref().is_some_and(|name| cfg.without.contains(name)));
                cfg.commands.retain(|[name, ..]| !cfg.without.contains(name));
            }
            for (name, to) in [("help", &mut cfg.help), ("names", &mut cfg.names), ("needs", &mut cfg.needs)] {
                if let Some(table) = install.get(name) {
                    *to = table.clone().try_into().map_err(|e| format!("install.toml: {e}"))?;
                }
            }
        }
        for start in cfg.start.iter().filter(|start| !start.keys.is_empty()) {
            Script::new(&start.keys).map_err(|e| format!("window.toml, {}: {e}", start.label))?;
        }
        cfg.guide = plus::Guide::of(game, cfg.manual.as_ref());
        for b in &cfg.buttons {
            if machine::key_number(&b.key).is_none() || b.rect[2] <= 0 || b.rect[3] <= 0 {
                return Err(format!("invalid window button {}", b.key));
            }
        }
        if !matches!(cfg.scaling.as_str(), "integer" | "smooth")
            || cfg.title.contains('\0')
            || [cfg.width, cfg.height, cfg.aspect[0], cfg.aspect[1]]
                .iter()
                .any(|n| !(1..=u16::MAX as usize).contains(n))
        {
            return Err("window.toml needs positive dimensions, aspect, title and integer or smooth scaling".into());
        }
        Ok(cfg)
    }

    fn disable_omitted(&self, s: &mut Session) -> ResultCode {
        for name in &self.without {
            s.switch(name, false)?;
        }
        Ok(())
    }

    fn opening(&self) -> Option<&Start> {
        self.start.iter().find(|start| start.first && !start.keys.is_empty())
    }

    fn choices(&self, s: &Session) -> Vec<choices::Choice> {
        let mut list = s.choices();
        list.retain(|(name, ..)| !self.without.contains(name));
        list
    }

    fn rest(&self, s: &mut Session) -> ResultCode {
        self.look_ahead(s)?;
        match &self.away {
            Some(away) if self.stage.is_none() => s.choose(away, 2),
            _ => Ok(()),
        }
    }

    fn look_ahead(&self, s: &mut Session) -> ResultCode {
        if self.away.is_some() && self.stage.is_none() {
            s.look_ahead(AHEAD_MS, PATIENCE)?;
        }
        Ok(())
    }

    fn smooth(&self) -> bool {
        self.scaling == "smooth"
    }

    fn is_stage(&self, name: &str) -> bool {
        self.stage.as_deref() == Some(name)
    }

    fn measures_sound(&self) -> bool {
        self.is_stage(SOUND) || self.is_stage(SOUND_AGAIN)
    }

    fn scanlines(&self, layout: session::Layout) -> usize {
        match self.dots {
            Some([w, h])
                if w == layout.game.0
                    && h > 0
                    && layout.game.1 > h
                    && layout.game.1 % h == 0
                    && layout.top == 0
                    && layout.bottom == 0 =>
            {
                layout.game.1 / h
            }
            _ => 1,
        }
    }
}

struct Shared {
    screen: Screen,
    progress: Mutex<Option<Progress>>,
    quit: AtomicBool,
    aims: AtomicBool,
    panel: Mutex<audit::Panel>,
}

fn core(game: &Game) -> Option<PathBuf> {
    let wanted = std::env::var_os("PORTKIT_CORE").is_none() && game.path("voice").is_dir();
    Some(recording_core()).filter(|core| wanted && core.is_file())
}

fn written(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|data| data.modified()).ok()
}

fn resume(game: &Game, cfg: &Config, refused: &mut Vec<(PathBuf, String)>) -> Option<Session> {
    let when = |file: &str| written(&game.moment_file(file));
    let left = written(&game.out.join(LEFT));
    let mut all: Vec<String> = cfg.places.state.lock().unwrap().list.iter().map(|place| place.file.clone()).collect();
    all.retain(|file| when(file).is_some());
    if let Some(closed) = when(CONTINUE) {
        let is_later = all.first().is_some_and(|file| when(file) > Some(closed));
        all.insert(usize::from(is_later), CONTINUE.to_string());
        all.extend(cfg.keeps.is_none().then(|| QUICK.to_string()));
    }
    let mut foreign: Vec<(Origin, String)> = Vec::new();
    for file in all.iter().filter(|file| *file == CONTINUE || when(file) > left) {
        let opened = game.moment(file).and_then(|moment| {
            if let Some((_, why)) = foreign.iter().find(|(origin, _)| origin.differs(&moment.origin).is_none()) {
                return Err(why.clone());
            }
            let opened = game.load_what_fits(&moment, &With::default());
            foreign.extend(opened.as_ref().err().filter(|why| why.contains("saved with")).map(|why| (moment.origin, why.clone())));
            let (mut s, unread) = opened?;
            unread.iter().for_each(|why| eprintln!("{file}: {why}"));
            choices::His::kept(&cfg.settings).stand(cfg, &mut s)?;
            s.blur();
            cfg.rest(&mut s)?;
            Ok(s)
        });
        match opened {
            Ok(session) => return Some(session),
            Err(why) if file != QUICK => {
                refused.push((game.moment_file(file), why));
                if cfg.again {
                    return None;
                }
            }
            Err(_) => {}
        }
    }
    None
}

fn put_aside(game: &Game, cfg: &Config, refused: &[(PathBuf, String)]) {
    let Some((_, why)) = refused.first() else { return };
    let told: String = refused.iter().map(|(path, why)| format!("{}: {why}\n", path.display())).collect();
    let moved = refused.iter().map(|(path, _)| std::fs::rename(path, path.with_extension("refused")).map_err(|e| format!("{}: {e}", path.display())));
    for why in moved.chain([game::write(&game.out.join("error.txt"), told.as_bytes())]).filter_map(Result::err) {
        eprintln!("{why}");
    }
    cfg.places.forget(game);
    cfg.signs.not_opened(why);
}

fn start(game: &Game, cfg: &Config, test: bool, shared: &Shared, restart: Option<Vec<(String, bool)>>, keys: &str) -> Result<Session, String> {
    let (mut found, mut refused) = (None, Vec::new());
    if (!test || cfg.again) && restart.is_none() {
        found = resume(game, cfg, &mut refused);
        let left = game.out.join(LEFT);
        if found.is_none() && !test && left.is_file() {
            let disk = game::read(&left).and_then(|data| game.left_disk(&Moment::from_bytes(&data)?));
            match disk.and_then(|disk| begin(game, cfg, test, shared, None, keys, Some(disk))) {
                Ok(s) if game.up.is_empty() || s.is_up() => found = Some(s),
                other => refused.push((left, other.err().unwrap_or("the game ended at once".into()))),
            }
        }
    }
    if let Some((_, why)) = refused.first().filter(|_| test || cfg.again || cfg.stage.is_some()) {
        return Err(why.clone());
    }
    let s = found.map_or_else(|| begin(game, cfg, test, shared, restart, keys, None), Ok)?;
    if cfg.line {
        layer::aside(&s);
    }
    put_aside(game, cfg, &refused);
    Ok(s)
}

fn begin(
    game: &Game,
    cfg: &Config,
    test: bool,
    shared: &Shared,
    restart: Option<Vec<(String, bool)>>,
    keys: &str,
    disk: Option<Vec<u8>>,
) -> Result<Session, String> {
    let shows = restart.is_some() && !cfg.start.is_empty();
    let with = With { core: core(game), disk, ..With::default() };
    let mut s = match &cfg.from {
        Some(name) => game.load_with(&game.moment(name)?, &with)?,
        None => game.start_with(&with)?,
    };
    cfg.disable_omitted(&mut s)?;
    for name in &cfg.with {
        if cfg.without.contains(name) { continue; }
        s.switch(name, true)?;
    }
    if let Some(previous) = restart {
        for (name, on) in previous {
            if !cfg.without.contains(&name) { s.switch(&name, on)?; }
        }
    } else if !test {
        for (name, _) in cfg.changes(&s) {
            if let Some(on) = cfg.settings.changes.get(&name) { s.switch(&name, *on)?; }
        }
    }
    if !test {
        let panel = shared.panel.lock().unwrap().clone();
        choices::settle(cfg, &mut s, &cfg.settings.choices, &panel)?;
    }
    if !game.up.is_empty() {
        s.run_up(60_000)?;
    }
    if !test && cfg.from.is_none() && !keys.is_empty() {
        let mut script = Script::new(keys)?;
        let end = s.clock() + 300_000;
        while !script.done(&s) {
            if s.clock() >= end {
                return Err("the playable start timed out".into());
            }
            if let Halt::Mark(mark) = s.play(&mut script, None, Some(1000))? {
                if mark != "show" || cfg.show_ms == 0 { break; }
                shared.screen.offer(&mut s, cfg, (&mut Frame::default(), &mut Easel::default()), 0, &mut Busy::off());
                thread::sleep(Duration::from_millis(cfg.show_ms));
            } else if shows {
                shared.screen.offer(&mut s, cfg, (&mut Frame::default(), &mut Easel::default()), 0, &mut Busy::off());
            }
        }
    }
    Ok(s)
}

fn go_back(cfg: &Config, game: &Game, s: &mut Session, name: &str) -> Result<ResultCode, String> {
    let (here, his) = (s.save()?, choices::His::now(cfg, s));
    let went = game.moment(name).and_then(|moment| {
        if s.origin().differs(&moment.origin).is_none() {
            return s.load_what_fits(&moment);
        }
        s.machine.park()?;
        let (fresh, unread) = game.load_what_fits(&moment, &With::default())?;
        *s = fresh;
        Ok(unread)
    });
    went.iter().flatten().for_each(|why| eprintln!("{name}: {why}"));
    if let Err(why) = &went {
        s.machine.wake()?;
        s.load(&here)?;
        game::write(&game.out.join("error.txt"), format!("{name}: {why}").as_bytes())?;
    }
    his.stand(cfg, s)?;
    s.blur();
    cfg.places.moved();
    Ok(went.map(drop))
}

fn requested(game: &Game, s: &mut Session, speed: &mut f32, cfg: &Config) -> Result<bool, String> {
    let quick = cfg.quick.as_ref();
    for ask in s.asked() {
        match ask {
            Ask::Save(name) => {
                s.find_parts()?;
                match cfg.save(&name, s) {
                    Ok(moment) => cfg.places.keep(game, s, places::BY_KEY, Some((&name, moment, cfg.signs.clone())))?,
                    Err(why) => cfg.signs.saved(Err(why)),
                }
                if let Some(q) = quick { q.observe(game, s, &name, None)?; }
            }
            Ask::Load(name) => {
                cfg.places.settle();
                if !game.moment_file(&name).is_file() {
                    cfg.signs.nothing();
                    continue;
                }
                let before = s.now();
                let went = go_back(cfg, game, s, &name)?;
                if went.is_ok() {
                    *speed = 1.0;
                    if let Some(q) = quick { q.observe(game, s, &name, Some(before))?; }
                }
                cfg.signs.loaded(s, went);
            }
            Ask::Speed(value) if value.is_finite() && value > 0.0 => *speed = value,
            Ask::Speed(_) => return Err("invalid speed".into()),
            Ask::Cycles(cycles) => {
                if !s.machine.set_cycles(cycles) {
                    return Err("cannot set cycles".into());
                }
            }
            Ask::Quit => return Ok(true),
        }
    }
    Ok(false)
}

#[derive(Default)]
struct Driver {
    pending: VecDeque<Input>,
    keyboard: Vec<Instant>,
    pads: usize,
}

impl Driver {
    fn deliver(&mut self, game: &Game, s: &mut Session, input: &Receiver<Input>, cfg: &Config, shared: &Shared) -> ResultCode {
        self.pending.extend(input.try_iter().take(256));
        let mut pressed = NO_KEYS;
        while let Some(event) = self.pending.pop_front() {
            if let Some(away) = cfg.away.as_ref().filter(|_| event.shows_him()) {
                s.choose(away, 3)?;
            }
            match event {
                Input::Key(key, down, repeat, pad) => {
                    if !down && pressed[key] != 0 {
                        self.pending.push_front(event);
                        break;
                    }
                    if down && !repeat {
                        pressed[key] = 1;
                        if pad {
                            self.pads += 1;
                        } else {
                            self.keyboard.push(Instant::now());
                        }
                    }
                    let name = key_name(key).unwrap();
                    let is_taken = s.key(name, down, repeat);
                    if down && cfg.recipe.is_some() {
                        let mut panel = shared.panel.lock().unwrap();
                        panel.given.extend((!repeat).then_some(name));
                        panel.taken.extend(is_taken.then_some(name));
                    }
                }
                Input::Move(x, y, dx, dy) => {
                    let lines = cfg.scanlines(s.layout()) as i32;
                    s.mouse(x, y * lines, dx, dy);
                    s.pointer(x, y);
                }
                Input::Aim(dx, dy) => s.moved(dx, dy),
                Input::Click(x, y, button, down) => {
                    if button == 0 && !(cfg.away.is_some() && s.stands()) {
                        if let Some(b) = cfg.buttons.iter().find(|b| {
                            b.under(x, y)
                                && b.change.as_ref().is_none_or(|id| s.switches().iter().any(|(n, on)| n == id && *on))
                        }) {
                            if down {
                                s.key(&b.key, true, false);
                                s.key(&b.key, false, false);
                            }
                            continue;
                        }
                    }
                    s.click(x, y, button, down);
                }
                Input::Wake(x, y, button) if layer::held(s).menu => [true, false].into_iter().for_each(|down| {
                    s.click(x, y, button, down);
                }),
                Input::Wake(..) | Input::Here => {}
                Input::Toggle(name) => {
                    if cfg.without.contains(&name) { continue; }
                    let ahead = s.has_looked_ahead();
                    links::turn(s, &cfg.needs, &name)?;
                    if ahead && !s.has_looked_ahead() { cfg.look_ahead(s)?; }
                    shared.panel.lock().unwrap().switches = cfg.changes(&s);
                }
                Input::Choose(change, which) => choices::choose(cfg, s, change, which)?,
                Input::Stick(name, value) => s.stick(name, value),
                Input::Game(action) => cfg.act(game, s, shared, action)?,
                Input::Blur => s.blur(),
            }
        }
        Ok(())
    }
}

fn wants_frame(sound: &mut sound::Sound, busy: &mut Busy) -> Result<bool, String> {
    let since = Instant::now();
    let wants = sound.wants_frame()?;
    busy.add(SOUNDING, since);
    busy.written(sound.written());
    Ok(wants)
}

fn machine(
    game: &Game,
    cfg: &Config,
    seconds: Option<usize>,
    shared: &Shared,
    input: Receiver<Input>,
    pad: &Pad,
) -> Result<(Vec<Instant>, usize), String> {
    let first = cfg.opening().filter(|_| seconds.is_none() && cfg.stage.is_none());
    let mut s = start(game, cfg, seconds.is_some(), shared, None, first.map_or(&cfg.intro, |start| &start.keys))?;
    if seconds.is_none() {
        for (name, now) in s.wishes(cfg.changes(&s)) {
            if let Some(on) = cfg.settings.changes.get(&name).filter(|on| **on != now) {
                s.switch(&name, *on)?;
            }
        }
        let mut panel = shared.panel.lock().unwrap();
        (panel.switches, panel.wishes) = (cfg.changes(&s), s.wishes(cfg.changes(&s)));
    }
    let again = cfg.is_stage("again");
    if again {
        audit::resume(game, &s)?;
    } else if let Some(recipe) = &cfg.recipe {
        recipe.game_click(game, &mut s)?;
        for (name, on) in s.switches() {
            if cfg.without.contains(&name) && on {
                return Err(format!("omitted switch {name} is enabled"));
            }
        }
        audit::initial(game, &s)?;
    }
    let measure = cfg.measures_sound();
    let early_draw = measure && std::env::var_os("PORTKIT_DRAW_DURING_REFILL").is_some();
    if let Some(probe) = cfg.probe.as_ref().filter(|_| seconds.is_some() && !measure) {
        check::probe(&mut s, pad, probe, &cfg.intro)?;
    }
    let mut opening = seconds.map(|seconds| check::Start::rehearse(game, &mut s, cfg, seconds)).transpose()?;
    let mut sound = sound::Sound::open(seconds, measure, cfg.stage.is_some() || view::hidden())?;
    let mut busy = Busy::new(seconds.is_some(), &GAMES);
    sound::priority();
    let mut driver = Driver::default();
    let early = |event: &Input| matches!(event, Input::Key(..) | Input::Click(..) | Input::Wake(..) | Input::Here | Input::Move(..) | Input::Aim(..));
    driver.pending.extend(input.try_iter().filter(|event| !early(event)));
    let (mut frame, mut easel) = (Frame::default(), Easel::default());
    let mut last_draw = Instant::now();
    let (mut ms, mut speed) = (0u64, 1.0);
    let mut watch = places::Watch::default();
    let mut unmet = Vec::new();
    let mut gone = false;
    'run: while !shared.quit.load(Ordering::Acquire) && !sound.ended() {
        let mut advanced = false;
        let mut due = None;
        while wants_frame(&mut sound, &mut busy)? {
            if shared.quit.load(Ordering::Acquire) {
                break 'run;
            }
            if advanced && last_draw.elapsed() >= Duration::from_millis(100) {
                if early_draw || !sound.refilling() || due.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(FRAME_MS) {
                    break;
                }
            }
            let since = Instant::now();
            let now = seconds.is_none() && cfg.stage.is_none() && view::is_away();
            if let Some(away) = cfg.away.as_ref().filter(|_| std::mem::replace(&mut gone, now) != now) {
                s.choose(away, usize::from(now))?;
            }
            driver.deliver(game, &mut s, &input, cfg, shared)?;
            if requested(game, &mut s, &mut speed, cfg)? {
                break 'run;
            }
            busy.add(INPUT, since);
            if seconds.is_none() {
                watch.turn(game, cfg, &mut s)?;
                cfg.signs.look(&s);
                cfg.guide.look(&mut s);
                if let Ok(mut panel) = shared.panel.try_lock() {
                    (panel.switches, panel.wishes) = (cfg.changes(&s), s.wishes(cfg.changes(&s)));
                    panel.choices = cfg.choices(&s);
                }
                if unmet != s.unmet() {
                    unmet = s.unmet().to_vec();
                    unmet.iter().for_each(|one| eprintln!("{} stays {} in this place: {}", one.name, if one.wish { "off" } else { "on" }, one.why));
                }
                shared.aims.store(s.wants_mouse(), Ordering::Relaxed);
            }
            let since = Instant::now();
            let started = opening.as_mut().map(|opening| opening.turn(&mut s)).transpose()?.unwrap_or(true);
            busy.add(OPENING, since);
            let since = Instant::now();
            s.advance()?;
            if measure { sound.activity(GAME, since); }
            busy.add(GAME, since);
            if !game.up.is_empty() && !s.is_up() {
                if seconds.is_none() {
                    s.run_for(AFTER_MS)?;
                    cfg.places.settle();
                    places::write(&game.out.join(LEFT), &game.left(&s)?.to_bytes())?;
                    let path = game.moment_file(CONTINUE);
                    if path.exists() {
                        std::fs::rename(path, game.moment_file("last")).map_err(|e| e.to_string())?;
                    }
                    println!("game returned to DOS");
                    return Ok((driver.keyboard, driver.pads));
                }
                return Err("game returned to DOS before the timed check finished".into());
            }
            sound.add(s.sound(), speed);
            ms += FRAME_MS;
            advanced = true;
            if requested(game, &mut s, &mut speed, cfg)? {
                break 'run;
            }
            if let Some(recipe) = &cfg.recipe {
                shared.panel.lock().unwrap().observe(&mut s, recipe)?;
            } else if measure && sound.measured() {
                break 'run;
            }
            if seconds.is_some() {
                *shared.progress.lock().unwrap() = Some(Progress {
                    ms,
                    looks: s.looks(),
                    waiting: s.waits_for_a_key(),
                    started,
                });
            }
        }
        if advanced && last_draw.elapsed() >= Duration::from_millis(15) {
            last_draw = Instant::now();
            shared.screen.offer(&mut s, cfg, (&mut frame, &mut easel), ms, &mut busy);
            if measure { sound.activity(clock::LAYING, last_draw); }
        }
        if !advanced {
            let since = Instant::now();
            thread::sleep(Duration::from_millis(1));
            if measure { sound.activity(ASLEEP, since); }
            busy.add(ASLEEP, since);
        }
    }
    if seconds.is_none() {
        s.blur();
        s.find_parts()?;
        if cfg.recipe.is_some() {
            audit::closing(game, &s)?;
        }
        cfg.places.settle();
        cfg.keep(game, CONTINUE, &s)?;
        let mut panel = shared.panel.lock().unwrap();
        (panel.switches, panel.wishes) = (cfg.changes(&s), s.wishes(cfg.changes(&s)));
        panel.choices = cfg.choices(&s);
    } else {
        println!("{ms} ms of session frames, {} ms of game time", s.now());
        for (told, _) in s.told().iter().zip(s.switches()).filter(|one| one.1.1) {
            println!("{told}");
        }
        opening.iter().for_each(check::Start::tell);
        println!("In the thread that plays the game and feeds the sound:");
        busy.tell("between two sound writes");
    }
    sound.finish(&game.out.join("window"))?;
    Ok((driver.keyboard, driver.pads))
}

fn keep_settings(game: &Game, window: &Window, panel: &audit::Panel) -> ResultCode {
    let settings = Settings {
        placement: None,
        screens: window.stands()?,
        fullscreen: window.fullscreen,
        changes: panel.wishes.iter().cloned().collect(),
        choices: choices::chosen(&panel.choices),
        line: window.has_strip(),
    };
    let text = toml::to_string(&settings).map_err(|e| e.to_string())?;
    places::write(&game.out.join("settings.toml"), text.as_bytes())
}

fn run(game: &Game, cfg: &Config, seconds: Option<usize>) -> ResultCode {
    let mut window = Window::open(cfg, seconds.is_none())?;
    view::priority();
    run_in(&mut window, game, cfg, seconds)
}

fn run_in(mut window: &mut Window, game: &Game, cfg: &Config, seconds: Option<usize>) -> ResultCode {
    let _timer = sound::Timer::start()?;
    let pad = Pad::new(&cfg.pad)?;
    let mut player = seconds.map(|_| Player::new(cfg)).transpose()?;
    let shared = Shared {
        screen: Screen::new(window.size()),
        progress: Mutex::new(None),
        quit: AtomicBool::new(false),
        aims: AtomicBool::new(false),
        panel: Mutex::new(audit::Panel::default()),
    };
    let mut trial = audit::Trial::new(cfg, game)?;
    let (sender, receiver) = channel();
    let mut controls = Controls::new(sender);
    let mut shown = Frame::default();
    let mut choices_shown = choices::Shown::default();
    let (mut frames, mut shots, mut next_shot) = (0, 0, 500);
    let (mut last, mut unlike) = (0, 0);
    let mut painting = Clock::new("a picture in the window's thread", seconds.is_some());
    let mut busy = Busy::new(seconds.is_some(), &WINDOWS);
    let mut between = Clock::new("between two pictures", seconds.is_some());
    let mut late = Clock::new("from the game to the window", seconds.is_some());
    let mut last_shown: Option<Instant> = None;
    let mut poll = Instant::now();
    let (mut told, mut told_at) = (audit::Panel::default(), None);
    thread::scope(|scope| {
        let worker = scope.spawn(|| machine(game, cfg, seconds, &shared, receiver, &pad));
        let ui = ending::caught(|| {
            while !worker.is_finished() && window.pump(&mut controls, seconds.is_some()) {
                if let Some(player) = &mut player {
                    let now = *shared.progress.lock().unwrap();
                    if let Some(now) = now.filter(|now| now.ms + 250 < seconds.unwrap() as u64 * 1000) {
                        player.turn(now, &window, &pad, &mut controls)?;
                    }
                } else if !cfg.pad.is_empty() && poll.elapsed() >= Duration::from_millis(8) {
                    poll = Instant::now();
                    controls.poll(&pad, window.focused());
                }
                if seconds.is_none() {
                    let panel = shared.panel.lock().unwrap();
                    let (switches, wishes, choices) = (panel.switches.clone(), panel.wishes.clone(), panel.choices.clone());
                    drop(panel);
                    window.set_menu(&switches, cfg)?;
                    window.set_choices(&choices, cfg, &mut choices_shown)?;
                    if told.wishes != wishes || told.choices != choices {
                        (told.wishes, told.choices, told_at) = (wishes, choices, Some(Instant::now()));
                    }
                    if cfg.stage.is_none() && told_at.take_if(|at| at.elapsed() >= AGREED).is_some() {
                        if let Err(why) = keep_settings(game, &window, &told) { eprintln!("{why}"); }
                    }
                    window.hold(shared.aims.load(Ordering::Relaxed));
                    let news = cfg.places.news.lock().unwrap().take();
                    if let Some(news) = news { window.tell(&news); }
                }
                window.sign(&cfg.signs);
                let size = window.size();
                let (is_new, now) = shared.screen.take(size, &mut shown);
                if size.0 == 0 || size.1 == 0 {
                    window.minimized();
                    thread::sleep(Duration::from_millis(2));
                    continue;
                }
                if is_new {
                    let since = Instant::now();
                    busy.begin();
                    window.present(&shown, cfg)?;
                    window.show(&shown, window.size(), cfg, &mut busy)?;
                    busy.close();
                    painting.add(since.elapsed());
                    late.add(shown.offered.map_or(Duration::ZERO, |at| at.elapsed()));
                    between.add(last_shown.replace(Instant::now()).map_or(Duration::ZERO, |at| at.elapsed()));
                    frames += 1;
                    if seconds.is_some() && now >= next_shot && shown.is_whole() {
                        unlike += window.unlike(&shown)?;
                        let seen = window.seen();
                        check::keep(&game.out.join("window"), seen.as_ref().unwrap_or(&shown.picture), now)?;
                        next_shot += 15_000;
                        shots += 1;
                    }
                }
                if let Some(trial) = trial.as_mut().filter(|_| now != last) {
                    let panel = shared.panel.lock().unwrap().clone();
                    window.set_menu(&panel.switches, cfg)?;
                    trial.turn(&mut window, cfg, now, &panel)?;
                }
                last = now;
                if !is_new {
                    thread::sleep(Duration::from_millis(2));
                }
            }
            Ok(())
        });
        shared.quit.store(true, Ordering::Release);
        ending::wait(game, seconds.is_none(), || worker.is_finished(), || window.closing());
        let result = worker.join().unwrap_or_else(|what| Err(ending::fault(what)));
        let received = ending::both(ui, result, seconds.is_none() && last_shown.is_some())?;
        if let Some(player) = player {
            println!("In the window's thread:");
            [&mut painting, &mut between, &mut late].into_iter().for_each(Clock::tell);
            busy.tell("for a picture");
            println!("dots of the window that differ from the picture shrunk anew: {unlike}");
            player.report(frames, shots, received)?;
        } else {
            keep_settings(game, &window, &shared.panel.lock().unwrap())?;
            if let Some(trial) = trial {
                trial.finish()?;
            }
        }
        Ok(())
    })
}

pub fn fail(why: &str) {
    if !hidden() {
        view::alert(&ending::told(why));
    }
}

pub fn check_recipe(game: &Game) -> ResultCode {
    audit::Recipe::read(game).map(drop)
}

fn settled(game: &Game) -> Result<Config, String> {
    let mut cfg = Config::read(game)?;
    let settings = game.out.join("settings.toml");
    if settings.exists() {
        let text = std::fs::read_to_string(settings).map_err(|e| e.to_string())?;
        cfg.settings = toml::from_str(&text).map_err(|e| format!("settings.toml: {e}"))?;
        cfg.fullscreen = cfg.settings.fullscreen && !cfg.guide.charts();
    }
    Ok(cfg)
}

pub fn installed(game: &Game, stage: Option<&str>) -> ResultCode {
    if stage.is_some() && !view::hidden() {
        return Err("refusing to check the player outside a hidden desktop".into());
    }
    let mut laid = plus::Change::at_start(&game.folder, &game.out);
    let mut cfg = settled(game).or_else(|why| {
        laid.take().ok_or(why.clone())?.back(&game.folder, &why);
        settled(game)
    })?;
    let (stage, seconds) = check::length(stage);
    cfg.stage = stage.map(String::from);
    if cfg.is_stage("menus") {
        cfg.fullscreen = false;
    }
    cfg.cheats = cheats::Menu::open(game)?;
    cfg.places = places::Places::open(game, cfg.keeps)?;
    if let Some(result) = cheats::check(game, &cfg, stage) { return result; }
    match stage {
        Some("first") => cfg.recipe = Some(audit::Recipe::read(game)?),
        Some(kind) if kind.starts_with("save-") || kind.starts_with("load-") => {
            cfg.quick = Some(audit::Quick::read(game, &cfg, kind)?);
        }
        Some(SOUND | SOUND_AGAIN) => {
            cfg.again = stage == Some(SOUND_AGAIN);
            cfg.pointer = cfg.again;
            return check::loaded(|| run(game, &cfg, Some(seconds)));
        }
        None => return view::again::rounds(game, cfg, laid),
        Some("picture" | "again") => {}
        Some(_) => return Err("unknown check stage".into()),
    }
    run(game, &cfg, None)
}

struct Timed {
    seconds: usize,
    hidden: bool,
    calm: bool,
    again: bool,
    pointer: bool,
    with: Vec<String>,
    from: Option<String>,
    full: bool,
    live: bool,
}

fn timed(words: &[&str]) -> Option<Timed> {
    let mut found = Timed { seconds: 300, hidden: false, calm: false, again: false, pointer: false, with: Vec::new(), from: None, full: false, live: false };
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match *word {
            "--seconds" => found.seconds = words.next()?.parse().ok().filter(|n| (1..=3600).contains(n))?,
            "--with" => found.with.push(words.next()?.to_string()),
            "--hidden" => found.hidden = true,
            "--calm" => found.calm = true,
            "--again" => found.again = true,
            "--pointer" => found.pointer = true,
            "--from" => found.from = Some(words.next()?.to_string()),
            "--full" => found.full = true,
            "--live" => found.live = true,
            _ => return None,
        }
    }
    Some(found)
}

fn execute(name: &str, timed: Option<Timed>) -> ResultCode {
    let game = Game::open(name)?;
    let Some(timed) = timed else { return installed(&game, None) };
    if !timed.hidden {
        return check::launch(&game, &timed);
    }
    let mut cfg = Config::read(&game)?;
    (cfg.with, cfg.again, cfg.pointer, cfg.from) = (timed.with, timed.again, timed.pointer, timed.from);
    cfg.fullscreen |= timed.full;
    cfg.stage = timed.live.then(|| SOUND.to_string());
    let run = || run(&game, &cfg, Some(timed.seconds));
    if timed.calm { check::unloaded(run) } else { check::loaded(run) }
}

pub fn command(args: &[String]) -> i32 {
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    let usage = || {
        eprintln!("usage: port play <game> | port window <game> [--seconds N] [--with CHANGE] [--from MOMENT] [--full] [--live] [--calm] [--again] [--pointer]");
        2
    };
    let (name, timed) = match words.as_slice() {
        ["play", name] => (*name, None),
        ["window", name, rest @ ..] => match timed(rest) {
            Some(timed) => (*name, Some(timed)),
            None => return usage(),
        },
        _ => return usage(),
    };
    match execute(name, timed) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("window: {e}");
            1
        }
    }
}
