use crate::links::{Needs, Switches};
use crate::view::Window;
use crate::{Config, Game, ResultCode, Session};
use machine::{key_name, key_number, sha256::hex, DISK, RAM, VIDEO};
use serde::Deserialize;
use session::{Picture, Place};
use std::collections::{BTreeMap, VecDeque};
use std::iter::successors;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    #[serde(skip)]
    keyboard_only: bool,
    #[serde(skip)]
    skip_click: bool,
    #[serde(skip)]
    no_click: bool,
    #[serde(skip)]
    skip_pause: bool,
    click: [usize; 2],
    game_click: Option<GameClick>,
    key: String,
    typing: Vec<String>,
    slow_ms: u64,
    fast_ms: u64,
    pause: String,
    walk: String,
    position: Vec<String>,
    min_height: usize,
    letters: Vec<[usize; 4]>,
    #[serde(default)]
    needs: Needs,
    #[serde(default, rename = "help")]
    _help: BTreeMap<String, String>,
    #[serde(default, rename = "names")]
    _names: BTreeMap<String, String>,
    #[serde(skip)]
    places: Vec<Place>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GameClick {
    switches: Vec<String>,
    keys: String,
    point: [i32; 2],
    place: String,
    expect: String,
}

impl Recipe {
    pub fn game_click(&self, game: &Game, s: &mut Session) -> ResultCode {
        let Some(test) = &self.game_click else { return Ok(()) };
        let start = s.save()?;
        for name in &test.switches {
            s.switch(name, true)?;
        }
        let mut keys = session::Script::new(&test.keys)?;
        s.play(&mut keys, None, Some(60_000))?;
        let at = s.world().find(&test.place.parse()?).ok_or("click result not loaded")?;
        let expected = test.expect.as_bytes();
        let matched = |s: &Session| s.machine.memory(RAM).get(at..at + expected.len()) == Some(expected);
        if matched(s) {
            return Err(format!("{} already present before click", test.expect));
        }
        let [x, y] = test.point;
        let (w, h) = s.layout().game;
        s.mouse(x, y, x - w as i32 / 2, y - h as i32 / 2);
        s.click(x, y, 0, true);
        s.run_for(100)?;
        s.click(x, y, 0, false);
        s.run_for(2000)?;
        let mut view = Picture::default();
        s.picture((2, 2), &mut view);
        game::keep_picture(&game.out.join("game-click.png"), &view)?;
        if !matched(s) {
            return Err(format!("click at {x},{y} failed to set {} to {}", test.place, test.expect));
        }
        println!("PASS click at {x},{y} with {} set {} to {}", test.switches.join(", "), test.place, test.expect);
        s.load(&start)
    }

    fn readable(&self, height: usize, count: usize) -> bool {
        count > 0 && height >= self.min_height
    }

    pub fn read(game: &Game) -> Result<Self, String> {
        let mut recipe = game.data("install.toml")?.unwrap_or_default();
        recipe.remove("withhold");
        let without: Vec<String> = match recipe.remove("without") {
            Some(value) => value.try_into().map_err(|e| format!("install.toml without: {e}"))?,
            None => Vec::new(),
        };
        if game.name == "wizardry1" && !recipe.contains_key("click") && !recipe.contains_key("pause") {
            return Ok(Self {
                keyboard_only: true,
                skip_click: true,
                skip_pause: true,
                typing: ["j", "k", "v", "u"].map(String::from).into(),
                slow_ms: 720,
                fast_ms: 80,
                ..Default::default()
            });
        }
        let missing = match (recipe.contains_key("click"), recipe.contains_key("pause")) {
            (false, false) => "a click target and a pause key",
            (false, true) => "a click target",
            (true, false) => "a pause key",
            (true, true) => "",
        };
        if !missing.is_empty() {
            return Err(format!("Cannot run --check because install.toml lacks {missing}."));
        }
        let no_click = recipe.get("click").and_then(|click| click.as_bool()) == Some(false);
        if no_click {
            recipe.insert("click".into(), vec![0, 0].into());
        }
        let mut data: Self = recipe
            .try_into()
            .map_err(|e| format!("install.toml: {e}"))?;
        data.no_click = no_click;
        if !without.is_empty() {
            if let Some(layer) = game.data("layer.toml")? {
                for item in layer.get("change").and_then(|v| v.as_array()).into_iter().flatten() {
                    if item.get("name").and_then(|v| v.as_str()).is_some_and(|n| without.iter().any(|id| id == n)) {
                        let key = item.get("key").and_then(|v| v.as_str());
                        data.skip_click |= key == Some(data.key.as_str());
                        data.skip_pause |= key == Some(data.pause.as_str());
                    }
                }
            }
        }
        data.places = data.position.iter().map(|s| s.parse()).collect::<Result<_, _>>()?;
        if data.typing.len() < 2
            || data.places.is_empty()
            || data.letters.is_empty()
            || data.min_height == 0
            || data.slow_ms <= data.fast_ms
            || data.fast_ms == 0
        {
            return Err("incomplete first-minute list".into());
        }
        Ok(data)
    }
}

#[derive(Default, Clone)]
pub struct Panel {
    pub switches: Vec<(String, bool)>,
    pub wishes: Vec<(String, bool)>,
    pub choices: Vec<crate::choices::Choice>,
    pub given: Vec<&'static str>,
    pub taken: Vec<&'static str>,
    held: Vec<&'static str>,
    typed: Vec<(&'static str, u64)>,
    position: Vec<u16>,
    stands: bool,
    now: u64,
}

impl Panel {
    pub fn observe(&mut self, s: &mut Session, cfg: &Recipe) -> ResultCode {
        self.now = s.now();
        self.stands = s.stands();
        let held = s.held();
        for key in &held {
            if !self.held.contains(key) {
                self.typed.push((key, self.now));
            }
        }
        self.held = held;
        self.position.clear();
        let world = s.world();
        for p in &cfg.places {
            self.position
                .push(world.word(world.find(p).ok_or_else(|| format!("{p} not loaded"))?));
        }
        Ok(())
    }
}

fn fingerprint(s: &Session) -> Result<String, String> {
    Ok(format!(
        "{} {} {} {} {} {}",
        s.now(),
        s.clock(),
        hex(s.machine.memory(RAM)),
        hex(s.machine.memory(VIDEO)),
        hex(s.machine.memory(DISK)),
        hex(&s.save()?.session)
    ))
}

pub fn closing(game: &Game, s: &Session) -> ResultCode {
    let print = fingerprint(s)?;
    println!("closed at {} ms, clock {}", s.now(), s.clock());
    game::write(&game.out.join("closed.txt"), print.as_bytes())
}

pub fn resume(game: &Game, s: &Session) -> ResultCode {
    let expected = game::read(&game.out.join("closed.txt"))?;
    let actual = fingerprint(s)?;
    let cold = game::read(&game.out.join("cold.txt"))?;
    if cold == expected {
        return Err("a cold restart was accepted as a resume".into());
    }
    println!("CAUGHT restart at the cold moment");
    if expected != actual.as_bytes() {
        return Err(format!(
            "resume differs: expected {}, got {actual}",
            String::from_utf8_lossy(&expected)
        ));
    }
    println!(
        "PASS resume at {} ms, clock {}, RAM, video, disk and session all equal",
        s.now(),
        s.clock()
    );
    Ok(())
}

pub fn initial(game: &Game, s: &Session) -> ResultCode {
    game::write(&game.out.join("cold.txt"), fingerprint(s)?.as_bytes())
}

fn live(p: &Picture) -> bool {
    p.pixels
        .first()
        .is_some_and(|first| p.pixels.iter().any(|x| x & 0xffffff != first & 0xffffff))
}

fn letters(p: &Picture, areas: impl IntoIterator<Item = [(usize, usize); 2]>) -> (usize, usize) {
    let mut count = 0;
    let mut minimum = usize::MAX;
    for [(l, t), (r, b)] in areas {
        if r > p.width || b > p.height || l >= r || t >= b {
            return (0, 0);
        }
        let mut colors = BTreeMap::new();
        let pixel = |x: usize, y: usize| p.pixels[y * p.width + x] & 0xffffff;
        for row in t..b {
            for col in l..r {
                *colors.entry(pixel(col, row)).or_insert(0usize) += 1;
            }
        }
        let paper = colors.into_iter().max_by_key(|pair| pair.1).unwrap().0;
        let ink = |x, y| {
            let dot = pixel(x, y);
            [0u32, 8, 16]
                .iter()
                .map(|n| ((dot >> n) & 255).abs_diff((paper >> n) & 255))
                .sum::<u32>()
                >= 180
        };
        let mut groups = Vec::new();
        let (mut width, mut dots) = (0, 0);
        let (mut top, mut bottom) = (b, t);
        for col in l..=r {
            let mut blank = true;
            if col < r {
                for row in t..b {
                    if ink(col, row) {
                        dots += 1;
                        top = top.min(row);
                        bottom = bottom.max(row + 1);
                        blank = false;
                    }
                }
            }
            if !blank {
                width += 1;
            } else if width > 0 {
                groups.push((bottom - top, width, dots));
                (width, dots) = (0, 0);
                (top, bottom) = (b, t);
            }
        }
        if groups.is_empty() {
            return (0, 0);
        }
        groups.sort_unstable();
        let line_height = groups[groups.len() / 2].0;
        for (height, width, dots) in groups {
            let compact = 2 * height.max(width) <= line_height && height <= 2 * width;
            if compact && 4 * dots >= 3 * width * height {
                continue;
            }
            minimum = minimum.min(height);
            count += 1;
        }
    }
    (minimum, count)
}

fn type_sample(height: usize, letter: usize) -> Picture {
    let stroke = (height / 5).max(1);
    let width = 11 * stroke;
    let mut pixels = vec![0; width * height];
    for (y, row) in pixels.chunks_exact_mut(width).rev().enumerate() {
        if y < letter {
            let pattern = match 5 * y / letter {
                0 | 4 => b" # # ###",
                2 => b" ### # #",
                _ => b" # # # #",
            };
            for (cell, &mark) in row.chunks_exact_mut(stroke).zip(pattern) {
                if mark == b'#' {
                    cell.fill(0xffffff);
                }
            }
        }
        if y < stroke {
            row[9 * stroke..10 * stroke].fill(0xffffff);
        }
    }
    Picture { width, height, pixels }
}

fn clicked(needs: &Needs, before: &Switches, i: usize) -> Vec<(String, bool)> {
    let leans = |one: &String, other: &String| {
        let chain = successors(needs.get(one), |next| needs.get(*next));
        chain.take(needs.len()).any(|next| next == other)
    };
    let (name, was) = &before[i];
    let after = |(other, on): &(String, bool)| {
        let now = if other == name {
            !was
        } else if *was {
            *on && !leans(other, name)
        } else {
            *on || leans(name, other)
        };
        (other.clone(), now)
    };
    before.iter().map(after).collect()
}

fn way(needs: &Needs, mut now: Vec<(String, bool)>, to: &Switches) -> Vec<usize> {
    let mut clicks = Vec::new();
    for i in 0..to.len() {
        if now[i] != to[i] {
            now = clicked(needs, &now, i);
            clicks.push(i);
        }
    }
    clicks
}

fn rounds(needs: &Needs, start: &Switches) -> Vec<usize> {
    let find = |name: &String| start.iter().position(|(known, _)| known == name);
    let alone = (0..start.len()).map(|i| vec![i, i]);
    let linked = needs.iter().filter_map(|(who, what)| {
        let (who, what) = (find(who)?, find(what)?);
        Some([what, who, what][usize::from(!start[what].1)..].to_vec())
    });
    let there_and_back = |mut clicks: Vec<usize>| {
        let after = clicks.iter().fold(start.to_vec(), |now, &i| clicked(needs, &now, i));
        clicks.extend(way(needs, after, start));
        clicks
    };
    alone.chain(linked).flat_map(there_and_back).collect()
}

fn turned(before: &Switches, after: &Switches) -> String {
    let all = before.iter().zip(after).filter(|(was, is)| was != is);
    let told: Vec<_> = all.map(|(_, (name, on))| format!("{name} {on}")).collect();
    if told.is_empty() { "nothing".into() } else { told.join(", ") }
}

pub struct Quick {
    slot: String,
    key: String,
    menu: Option<String>,
    done: AtomicUsize,
}

impl Quick {
    pub fn read(game: &Game, cfg: &Config, stage: &str) -> Result<Self, String> {
        let (action, id) = stage.split_once('-').ok_or("missing card")?;
        if id.contains(['/', '\\', ':']) { return Err("bad card name".into()); }
        let card = game.data(&format!("cards/{id}.toml"))?.ok_or("no quick save card")?;
        let case = card.get("case").and_then(|v| v.get(0)).ok_or("no save example")?;
        let change = card.get("change").and_then(|v| v.as_str()).ok_or("no switch")?;
        let slot = card.get("slot").and_then(|v| v.as_str()).ok_or("no slot")?.to_string();
        let name = if action == "save" { "key" } else { "second" };
        let key = case.get(name).and_then(|v| v.as_str()).ok_or("missing slot key")?.to_string();
        let entry = cfg.commands.iter().find(|[c, _, k]| c == change && k == &key).ok_or("missing menu entry")?;
        let menu = (action == "load").then(|| entry[1].clone());
        Ok(Self { slot, key, menu, done: AtomicUsize::new(0) })
    }

    pub fn observe(&self, game: &Game, s: &mut Session, name: &str, before: Option<u64>) -> ResultCode {
        if name != self.slot || before.is_some() != self.menu.is_some() { return Err("wrong slot request".into()); }
        let mut frame = Picture::default();
        s.picture((1, 1), &mut frame);
        let pixels = |dots: &[u32]| hex(&dots.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<_>>());
        let state = format!("{} {:x?} {} {}", fingerprint(s)?, s.registers(), pixels(s.machine.picture().2), pixels(&frame.pixels));
        let witness = game.out.join("saved-state.txt");
        let pid = std::process::id();
        if let Some(from) = before {
            if from <= s.now() { return Err("quick load did not go back".into()); }
            if game::read(&witness)? != state.as_bytes() { return Err(format!("quick load state differs at {} ms: {state}", s.now())); }
            println!("PASS pid={pid} loaded {name} from {from} to {} ms, clocks, RAM, video, disk, session, registers and pictures equal", s.now());
        } else {
            game::write(&witness, state.as_bytes())?;
            println!("PASS pid={pid} saved {name} at {} ms", s.now());
        }
        self.done.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

enum Step {
    Picture,
    Shrink,
    Read(bool),
    Click(bool),
    Held(bool, bool),
    Press(String, bool),
    Begin,
    Typed(u64, bool),
    Position,
    Visit,
    Walked(bool),
    Menu,
    Choose(String),
    Confirm(usize),
    Toggle(usize),
    Changed(usize, bool),
    Screen(bool),
    Size(bool, bool),
    Close,
}

pub struct Trial<'a> {
    cfg: &'a Config,
    data: Option<&'a Recipe>,
    quick: Option<&'a Quick>,
    stage: &'a str,
    out: PathBuf,
    steps: VecDeque<(u64, Step)>,
    last: u64,
    start: usize,
    position: Vec<u16>,
    switches: Vec<(String, bool)>,
    original: (usize, usize),
    closed: bool,
    failed: Vec<String>,
}

fn number(key: &str) -> Result<usize, String> {
    key_number(key).ok_or_else(|| format!("unknown key {key}"))
}

fn tap(window: &Window, name: &str) -> ResultCode {
    let n = number(name)?;
    window.post(n, true)?;
    window.post(n, false)
}

impl<'a> Trial<'a> {
    pub fn new(cfg: &'a Config, game: &Game) -> Result<Option<Self>, String> {
        let Some(stage) = cfg.stage.as_deref() else { return Ok(None) };
        if cfg.measures_sound() {
            return Ok(None);
        }
        let mut trial = Self {
            cfg,
            data: cfg.recipe.as_ref(),
            quick: cfg.quick.as_ref(),
            stage,
            out: game.out.clone(),
            steps: VecDeque::new(),
            last: 0,
            start: 0,
            position: Vec::new(),
            switches: Vec::new(),
            original: (0, 0),
            closed: false,
            failed: Vec::new(),
        };
        trial.steps.push_back((400, Step::Picture));
        if let Some(q) = &cfg.quick {
            trial.steps.extend([(150, Step::Press(q.key.clone(), false)), (500, Step::Confirm(1))]);
            if let Some(menu) = &q.menu {
                trial.steps.extend([(200, Step::Choose(menu.clone())), (500, Step::Confirm(2))]);
            }
            trial.steps.push_back((350, Step::Close));
        } else if stage == "picture" {
            trial.steps.push_back((300, Step::Close));
        } else if stage == "again" {
            trial.steps.push_back((1000, Step::Close));
        }
        Ok(Some(trial))
    }

    fn plan(&mut self, d: &Recipe) {
        use Step::*;
        let q = &mut self.steps;
        if d.keyboard_only {
            println!("Keyboard-only game, checking the G command and typing.");
            q.extend([(100, Press("g".into(), false)), (1800, Visit), (100, Press("escape".into(), false))]);
        } else {
            q.extend([(50, Shrink), (300, Read(true)), (300, Read(false))]);
        }
        if !d.skip_click {
            for fault in [true, false] {
                let opens = if d.no_click { Press(d.key.clone(), fault) } else { Click(fault) };
                q.extend([(100, opens), (300, Held(true, fault))]);
            }
            for fault in [true, false] {
                q.extend([(100, Press(d.key.clone(), fault)), (300, Held(false, fault))]);
            }
        }
        if !self.switches.is_empty() {
            q.extend([(100, Menu), (170, Changed(0, true))]);
        }
        let start = &self.switches;
        let mut clicks = rounds(&d.needs, start);
        if start.len() > 1 {
            q.extend([(30, Toggle(0)), (140, Toggle(1)), (140, Changed(0, true))]);
            let both = clicked(&d.needs, &clicked(&d.needs, start, 0), 1);
            clicks = [way(&d.needs, both, start), clicks].concat();
        }
        for i in clicks {
            q.extend([(30, Toggle(i)), (140, Changed(i, false))]);
        }
        q.extend([
            (80, Screen(true)),
            (240, Size(true, true)),
            (80, Screen(false)),
            (380, Size(true, false)),
            (80, Screen(false)),
            (380, Size(false, false)),
        ]);
        if !d.skip_pause {
            q.extend([
                (100, Position),
                (80, Press(d.pause.clone(), false)),
                (300, Press(d.walk.clone(), false)),
                (1200, Walked(true)),
                (100, Press(d.pause.clone(), false)),
                (300, Press(d.walk.clone(), false)),
                (1200, Walked(false)),
            ]);
        }
        for period in [d.slow_ms, d.fast_ms] {
            for fault in [true, false] {
                q.push_back((100, Begin));
                for (i, name) in d.typing.iter().enumerate() {
                    q.push_back((if i == 0 { 50 } else { period }, Press(name.clone(), fault && i == 1)));
                }
                q.push_back((250, Typed(period, fault)));
            }
        }
        if !d.skip_pause {
            q.push_back((350, Press(d.walk.clone(), false)));
        }
        q.push_back((180, Close));
    }

    fn check(&mut self, name: &str, fault: bool, passed: bool, detail: String) {
        let ok = fault != passed;
        let result = if !ok {
            "FAIL"
        } else if fault {
            "CAUGHT"
        } else {
            "PASS"
        };
        println!("{result} {name} {detail}");
        if !ok {
            self.failed.push(name.to_string());
        }
    }

    fn picture(&self, window: &Window, name: &str) -> Result<Picture, String> {
        let p = window.capture()?;
        let path = self.out.join(format!("{name}.png"));
        game::keep_picture(&path, &p)?;
        println!("{}x{} {}", p.width, p.height, path.display());
        Ok(p)
    }

    pub fn turn(&mut self, window: &mut Window, cfg: &Config, ms: u64, panel: &Panel) -> ResultCode {
        if self.closed {
            return Ok(());
        }
        let Some((delay, _)) = self.steps.front() else { return Ok(()) };
        if ms < self.last + delay {
            return Ok(());
        }
        self.last = ms;
        let step = self.steps.pop_front().unwrap().1;
        let d = self.data;
        match step {
            Step::Picture => {
                let p = self.picture(window, self.stage)?;
                self.original = window.size();
                let desktop = Window::desktop_size();
                println!("physical desktop {}x{}, waveOut open and muted", desktop.0, desktop.1);
                if let Some(data) = d {
                    window.check_first(self.cfg)?;
                    window.check_omitted(self.cfg)?;
                    let status = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
                        .creation_flags(0x08000000)
                        .env("PORTKIT_CHECK", "duplicate")
                        .status()
                        .map_err(|e| e.to_string())?;
                    self.check("second start while locked", true, status.success(), format!("exit {status}"));
                    self.check(
                        "single instance",
                        false,
                        status.code() == Some(3),
                        format!("duplicate {status}"),
                    );
                    self.switches = panel.switches.clone();
                    self.plan(data);
                } else if self.stage == "again" {
                    window.check_again(&self.out)?;
                    self.check("second start", false, live(&p), format!("{} client pixels", p.pixels.len()));
                }
                self.check("playable window", false, live(&p), format!("{} ms", ms));
            }
            Step::Shrink => window.shrink(true),
            Step::Read(fault) => {
                let data = d.unwrap();
                let p = self.picture(window, if fault { "small-type" } else { "letters" })?;
                let limit = data.min_height;
                if fault && (3..=self.original.1).contains(&limit) {
                    for expected in [limit, limit - 1] {
                        let sample = type_sample(limit, expected);
                        let (height, n) = letters(&sample, [[(0, 0), (sample.width, sample.height)]]);
                        if (height, n) != (expected, 2) {
                            return Err(format!("H0. expected two glyphs at {expected} px, got {n} at {height} px"));
                        }
                        self.check(
                            "H0. with fixed full stop",
                            expected < limit,
                            data.readable(height, n),
                            format!("{height} px in {n} glyphs, minimum {limit}"),
                        );
                    }
                }
                let areas = data.letters.iter().map(|&[x, y, w, h]| {
                    [window.pixel([x, y]), window.pixel([x + w, y + h])]
                });
                let (height, n) = letters(&p, areas);
                self.check(
                    "smallest letter",
                    fault,
                    data.readable(height, n),
                    format!(
                        "{height} px in {n} glyphs at {:?}, minimum {}",
                        window.size(),
                        data.min_height
                    ),
                );
                if fault {
                    window.shrink(false);
                }
            }
            Step::Click(fault) => {
                window.drop_next = fault;
                window.click(d.unwrap().click)?;
            }
            Step::Held(held, fault) => {
                if held && !fault {
                    self.picture(window, "click")?;
                }
                self.check(
                    if held && !d.unwrap().no_click { "first click" } else { "first key" },
                    fault,
                    panel.stands == held,
                    format!("world held {} at {} ms", panel.stands, panel.now),
                );
            }
            Step::Press(key, fault) => {
                window.drop_next = fault;
                tap(window, &key)?;
            }
            Step::Visit => {
                let reached = panel.typed.iter().any(|&(name, _)| name == "g");
                let shown = self.picture(window, "keyboard")?;
                self.check("first key", false, reached && live(&shown), format!("G reached DOS {reached}"));
            }
            Step::Position => self.position = panel.position.clone(),
            Step::Walked(fault) => {
                let data = d.unwrap();
                let count = |keys: &[&str], wanted: &str| keys.iter().filter(|&&key| key == wanted).count();
                let (pauses, arrows) = (count(&panel.taken, &data.pause), count(&panel.given, &data.walk));
                let wanted = if fault { 1 } else { 2 };
                self.check(
                    "arrow movement",
                    fault,
                    panel.position != self.position,
                    format!("{:?} -> {:?}", self.position, panel.position),
                );
                self.check(
                    "pause and arrows",
                    false,
                    (pauses, arrows) == (wanted, wanted),
                    format!("{pauses} pause edges, {arrows} arrows given to the game"),
                );
            }
            Step::Begin => self.start = panel.typed.len(),
            Step::Typed(period, fault) => {
                let data = d.unwrap();
                let expected = data
                    .typing
                    .iter()
                    .map(|k| Ok(key_name(number(k)?).unwrap()))
                    .collect::<Result<Vec<_>, String>>()?;
                let got = &panel.typed[self.start..];
                let timing = got.windows(2).all(|pair| {
                    let delay = pair[1].1 - pair[0].1;
                    if period == data.fast_ms {
                        delay > 0 && delay < data.slow_ms / 2
                    } else {
                        delay >= data.slow_ms / 2
                    }
                });
                self.check(
                    "typing",
                    fault,
                    timing && expected.iter().copied().eq(got.iter().map(|p| p.0)),
                    format!("requested every {period} ms, DOS frame keys {got:?}"),
                );
            }
            Step::Choose(label) => window.choose_command(&label)?,
            Step::Confirm(count) => {
                let seen = self.quick.unwrap().done.load(Ordering::SeqCst);
                if seen != count { return Err(format!("expected {count} slot events, got {seen}")); }
                println!("PASS {} via {}", self.stage, if count == 1 { &self.quick.unwrap().key } else { "menu" });
            }
            Step::Menu => {
                let n = self.switches.len();
                if n == 0 {
                    return Err("no switches to check".into());
                }
                window.remove_entry(false);
                self.check(
                    "missing switch",
                    true,
                    window.menu_count(&self.switches, cfg).0 == n,
                    format!("of {n}"),
                );
                window.remove_entry(true);
                self.check(
                    "missing help",
                    true,
                    window.menu_count(&self.switches, cfg).1 == n,
                    format!("of {n}"),
                );
                let needs = &d.unwrap().needs;
                let is_on = |name: &String| self.switches.iter().find(|(known, _)| known == name).map(|(_, on)| *on);
                let odd: Vec<_> = needs
                    .iter()
                    .filter(|(who, what)| !is_on(who).zip(is_on(what)).is_some_and(|(who, what)| what || !who))
                    .collect();
                self.check("linked switches", false, odd.is_empty(), format!("{} in the list, wrong {odd:?}", needs.len()));
            }
            Step::Toggle(i) => window.choose(i)?,
            Step::Changed(i, fault) => {
                let expected = clicked(&d.unwrap().needs, &self.switches, i);
                let n = expected.len();
                let counts = window.menu_count(&expected, cfg);
                let mut told = turned(&self.switches, &panel.switches);
                if expected != panel.switches {
                    told = format!("{told} instead of {}", turned(&self.switches, &expected));
                }
                self.check(
                    "Changes and Help",
                    fault,
                    expected == panel.switches && counts == (n, n),
                    format!("{} turns {told}, menu {}/{n}, help {}/{n}", expected[i].0, counts.0, counts.1),
                );
                self.switches = panel.switches.clone();
            }
            Step::Screen(fault) => {
                window.drop_next = fault;
                window.alt_enter()?;
            }
            Step::Size(full, fault) => {
                let expected = if full { Window::desktop_size() } else { self.original };
                let shown = self.picture(window, if full && !fault { "fullscreen" } else { "window" })?;
                self.check(
                    "full screen and back",
                    fault,
                    window.fullscreen == full && window.size() == expected && live(&shown),
                    format!("full {} client {:?}", window.fullscreen, window.size()),
                );
            }
            Step::Close => {
                if self.stage == "first" {
                    self.picture(window, "closing")?;
                    window.move_for_check(&self.out)?;
                }
                self.closed = true;
                window.close()?;
            }
        }
        Ok(())
    }

    pub fn finish(self) -> ResultCode {
        if !self.closed || !self.steps.is_empty() {
            return Err("player closed before completing the list".into());
        }
        if !self.failed.is_empty() {
            return Err(format!("failed checks: {}", self.failed.join(", ")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{clicked, rounds};
    use crate::links::{carried, Needs};

    const NAMES: [&str; 5] = ["a", "b", "c", "d", "e"];
    const LINKS: [(&str, &str); 3] = [("a", "b"), ("b", "c"), ("d", "c")];

    #[test]
    fn check_and_window_read_the_links_alike() {
        let needs: Needs = LINKS.map(|(who, what)| (who.into(), what.into())).into();
        for state in 0..1 << NAMES.len() {
            let start: Vec<(String, bool)> = NAMES.iter().enumerate().map(|(i, name)| (name.to_string(), state >> i & 1 != 0)).collect();
            for (i, (name, was)) in start.iter().enumerate() {
                let along = carried(&needs, name, !was);
                let turn = |(other, on): &(String, bool)| (other.clone(), if along.contains(&other.as_str()) { !was } else { *on });
                assert_eq!(clicked(&needs, &start, i), start.iter().map(turn).collect::<Vec<_>>());
            }
            let is_on = |list: &[(String, bool)], name: &str| list.iter().any(|(known, on)| *on && known == name);
            if LINKS.iter().any(|(who, what)| is_on(&start, who) && !is_on(&start, what)) {
                continue;
            }
            let (mut now, mut seen) = (start.clone(), Vec::new());
            for i in rounds(&needs, &start) {
                let after = clicked(&needs, &now, i);
                for (who, what) in LINKS {
                    let moved = |name: &str| is_on(&now, name) != is_on(&after, name);
                    seen.extend((now[i].0 == what && moved(who)).then_some((who, false)));
                    seen.extend((now[i].0 == who && moved(what)).then_some((who, true)));
                }
                now = after;
            }
            assert_eq!(now, start);
            assert!(LINKS.iter().all(|(who, _)| seen.contains(&(who, false)) && seen.contains(&(who, true))), "{start:?} {seen:?}");
        }
    }
}
