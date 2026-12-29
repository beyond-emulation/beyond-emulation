use super::Action;
use crate::{channel, start, Config, Controls, Driver, Game, Mutex, ResultCode, Screen, Session, Shared, Window, CONTINUE};
use game::{read, With};
use serde::Deserialize;
use session::{Change, Halt, Picture, Place, Script, Step, Take};

#[path = "menu_check.rs"]
mod menu_check;
pub(super) use menu_check::menus;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    name: String,
    route: Option<String>,
    fixture: Option<[String; 2]>,
    boot: Option<String>,
    keys: Option<String>,
    from: u64,
    before: String,
    after: Option<String>,
    operand: Option<String>,
    value: String,
    old: u32,
    new: u32,
    show: u64,
    #[serde(default)]
    check_restart: bool,
}

fn address(s: &mut Session, text: &str) -> Result<usize, String> {
    s.world().find(&text.parse()?).ok_or_else(|| format!("{text} not loaded"))
}

fn caught(fault: &str, result: ResultCode) -> ResultCode {
    let Err(reason) = result else { return Err(format!("missed {fault}")) };
    println!("CAUGHT {fault} ({reason})");
    Ok(())
}

struct Snapshot {
    areas: Vec<(String, Vec<u8>)>,
    registers: session::Regs,
    clock: (u64, u64),
    sound: Vec<i16>,
    pixels: Vec<u32>,
}

impl Snapshot {
    fn take(s: &Session) -> Self {
        let m = &s.machine;
        Self {
            areas: m.areas().into_iter().map(|(k, _)| {
                let bytes = m.memory(&k).to_vec();
                (k, bytes)
            }).collect(),
            registers: m.registers(),
            clock: (s.now(), s.clock()),
            sound: s.sound().to_vec(),
            pixels: m.picture().2.to_vec(),
        }
    }

    fn compare(&self, s: &Session) -> ResultCode {
        let m = &s.machine;
        for (name, expected) in &self.areas {
            let actual = m.memory(name);
            if expected != actual {
                let at = expected.iter().zip(actual).position(|(a, b)| a != b).unwrap_or(actual.len());
                return Err(format!("unexpected change in {name} at {at:X}"));
            }
        }
        if self.registers != m.registers() || self.clock != (s.now(), s.clock())
            || self.sound != s.sound() || self.pixels != m.picture().2
        {
            return Err("registers, clocks, sound or picture differ".into());
        }
        Ok(())
    }
}

impl Card {
    fn prepare(&self, game: &Game) -> Result<(Session, Script, u64), String> {
        let mut setup = With::default();
        if let Some([dest, file]) = &self.fixture {
            setup.changed.push((dest.clone(), read(&game.path(&format!("cards/{file}")))?));
        }
        let mut s = game.start_with(&setup)?;
        if let Some(boot) = &self.boot {
            s.run_up(30_000)?;
            let end = s.clock() + 45_000;
            for action in boot.split_whitespace() {
                let (wait, key) = action.split_once('/').ok_or("expected wait/key")?;
                let count = |s: &Session| if wait.starts_with('~') { s.looks() } else { s.clock() };
                let target = count(&s) + wait.trim_start_matches('~').parse::<u64>().map_err(|_| "bad wait")?;
                while count(&s) < target {
                    if s.clock() >= end { return Err(format!("timeout at {action}")); }
                    s.advance()?;
                }
                if !key.is_empty() && !s.type_key(session::typed_key(key).ok_or("unknown key")?) {
                    return Err(format!("cannot type {key}"));
                }
            }
        }
        let mut script = if let Some(route) = &self.route {
            Script::new(&String::from_utf8_lossy(&read(&game.path(route))?))?
        } else {
            Script::new(self.keys.as_deref().ok_or("missing input")?)?
        };
        let start = s.clock();
        s.play(&mut script, None, Some(self.from))?;
        Ok((s, script, start + self.show))
    }

    fn value(&self, s: &mut Session, expected: u32) -> Result<usize, String> {
        let at = address(s, &self.value)?;
        let found = if self.operand.is_some() { u32::from(s.world().word(at)) } else { s.world().long(at) };
        if found != expected {
            return Err(format!("{} expected {expected}, found {found}", self.value));
        }
        Ok(at)
    }

    fn at(&self, s: &mut Session, script: &mut Script, after: bool) -> ResultCode {
        let site: Place = self.before.parse()?;
        if after && self.after.is_none() {
            if s.next()? != Step::After(site) { return Err("missing payment".into()); }
        } else {
            let p = if after { self.after.as_ref().unwrap().parse()? } else { site };
            if s.play(script, Some(&p), Some(2000))? != Halt::Place {
                return Err(format!("did not reach {p}"));
            }
        }
        Ok(())
    }

    fn project(&self, s: &mut Session, after: bool) -> Result<Snapshot, String> {
        if after {
            let at = self.value(s, self.old)?;
            if self.operand.is_some() {
                s.world().set_word(at, self.new as u16);
            } else {
                s.world().set_long(at, self.new);
            }
        }
        let Some(op) = &self.operand else { return Ok(Snapshot::take(s)) };
        let at = address(s, op)?;
        if u32::from(s.world().word(at)) != self.old { return Err("unexpected original operand".into()); }
        s.world().set_word(at, self.new as u16);
        let expected = Snapshot::take(s);
        s.world().set_word(at, self.old as u16);
        Ok(expected)
    }
}

struct Trial<'a> {
    game: &'a Game,
    cfg: &'a Config,
    window: Window,
    shared: Shared,
    index: usize,
}

impl<'a> Trial<'a> {
    fn new(game: &'a Game, cfg: &'a Config, index: usize) -> Result<Self, String> {
        let window = Window::open(cfg, true)?;
        let shared = Shared {
            screen: Screen::new(window.size()),
            panel: Mutex::default(),
            progress: Mutex::default(),
            quit: Default::default(),
            aims: Default::default(),
        };
        Ok(Self { game, cfg, window, shared, index })
    }

    fn review(&mut self, s: &Session, on: bool, used: bool) -> ResultCode {
        let settings = self.cfg.changes(s);
        self.window.set_menu(&settings, self.cfg)?;
        let state = self.cfg.cheats.state.lock().unwrap();
        self.window.check_cheats(self.cfg, &state, on.then_some(self.index), used)
    }

    fn toggle(&mut self, s: &mut Session) -> ResultCode {
        let (send, recv) = channel();
        self.window.select_cheat(self.index)?;
        if !self.window.pump(&mut Controls::new(send), true) { return Err("window closed early".into()); }
        Driver::default().deliver(self.game, s, &recv, self.cfg, &self.shared)
    }

    fn marked_save(&self) -> ResultCode {
        let state = self.cfg.cheats.state.lock().unwrap();
        if !state.saves.iter().any(|(name, marked)| name == CONTINUE && *marked)
            || !layer::cheats::saved(&self.game.moment(CONTINUE)?)
        {
            return Err("missing mark on the saved moment".into());
        }
        Ok(())
    }

    fn exercise(&mut self, card: &Card) -> ResultCode {
        let (mut s, mut script, show) = card.prepare(self.game)?;
        self.review(&s, false, false)?;
        let clean = s.save()?;
        self.window.plant_setting(self.cfg.called(&card.name))?;
        {
            let state = self.cfg.cheats.state.lock().unwrap();
            caught("cheat among settings", self.window.check_cheats(self.cfg, &state, None, false))?;
        }
        self.review(&s, false, false)?;
        self.toggle(&mut s)?;
        caught("cheat on at the start", self.review(&s, false, false))?;
        s.load(&clean)?;
        self.review(&s, false, false)?;

        let mut twin = script.clone();
        card.at(&mut s, &mut twin, false)?;
        let before = card.project(&mut s, false)?;
        card.at(&mut s, &mut twin, true)?;
        let after = card.project(&mut s, true)?;
        let left = show.checked_sub(s.clock()).ok_or("picture precedes payment")?;
        s.play(&mut twin, None, Some(left))?;
        let picture = Snapshot::take(&s);

        s.load(&clean)?;
        self.toggle(&mut s)?;
        self.review(&s, true, true)?;
        card.at(&mut s, &mut script, false)?;
        before.compare(&s)?;
        card.at(&mut s, &mut script, true)?;
        let at = card.value(&mut s, card.new)?;
        after.compare(&s)?;
        let other = at + if card.operand.is_some() { 2 } else { 4 };
        let original = s.world().byte(other);
        s.world().set_byte(other, original ^ 1);
        caught("a second value changed", after.compare(&s))?;
        s.world().set_byte(other, original);
        self.toggle(&mut s)?;
        self.review(&s, false, true)?;
        s.play(&mut script, None, Some(left))?;
        picture.compare(&s)?;
        card.value(&mut s, card.new)?;
        let mut shot = Picture::default();
        s.picture((1, 1), &mut shot);
        game::keep_picture(&self.game.out.join("cheat.png"), &shot)?;
        println!("PASS {} {} to {} at {} via Cheats, twin agrees before, after and at {} ms on all memory areas, registers, clocks, picture and sound",
            card.name, card.old, card.new, card.value, card.show);
        s.blur();
        self.cfg.keep(self.game, CONTINUE, &s)?;
        self.review(&s, false, true)?;
        self.marked_save()?;
        println!("PASS switched off, title and saved moment still marked");
        Ok(())
    }

    fn resume(&mut self, card: &Card) -> ResultCode {
        let mut s = start(self.game, self.cfg, false, &self.shared, None, &self.cfg.intro)?;
        self.review(&s, false, true)?;
        self.marked_save()?;
        card.value(&mut s, card.new)?;
        println!("PASS reopened marked game with cheat off and mark beside save");
        let change = s.change_mut::<layer::cheats::Cheat>(&card.name).ok_or("missing cheat")?;
        change.restore(&mut Take::new(&[]))?;
        caught("marked moment loaded unmarked", self.review(&s, false, true))?;
        s.load(&self.game.moment(CONTINUE)?)?;
        if card.check_restart {
            self.toggle(&mut s)?;
            self.cfg.act(self.game, &mut s, &self.shared, Action::Restart)?;
            self.review(&s, true, true)?;
            card.value(&mut s, card.new)?;
            self.toggle(&mut s)?;
        }
        self.cfg.act(self.game, &mut s, &self.shared, Action::Restart)?;
        self.review(&s, false, false)?;
        self.marked_save()?;
        if card.check_restart { card.value(&mut s, card.old)?; }
        println!("PASS fresh start unmarked, saved game still marked");
        Ok(())
    }
}

pub fn run(game: &Game, cfg: &Config, stage: &str) -> ResultCode {
    let id = stage.strip_prefix("resume-").unwrap_or(stage);
    if id.contains(['/', '\\', ':']) { return Err("bad cheat card name".into()); }
    let card: Card = game.data(&format!("cards/{id}.toml"))?.ok_or("missing cheat card")?
        .try_into().map_err(|e| format!("{id}: {e}"))?;
    let index = cfg.cheats.entries.iter().position(|entry| entry.name == card.name).ok_or("unknown cheat")?;
    let mut trial = Trial::new(game, cfg, index)?;
    if stage == id { trial.exercise(&card)?; } else { trial.resume(&card)?; }
    trial.window.close()?;
    trial.window.pump(&mut Controls::new(channel().0), true);
    Ok(())
}
