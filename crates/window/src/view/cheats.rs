use crate::{go_back, places, start, Config, Game, ResultCode, Session, Shared};
use layer::cheats::{self, Cheat};
use session::Moment;
use std::sync::Mutex;

#[path = "cheat_card.rs"]
mod card;
#[path = "panels.rs"]
mod panels;

#[derive(PartialEq)]
pub enum Action {
    Toggle(usize),
    Load(usize),
    Restart,
    Start(usize),
    Place(String),
    Page,
}

#[derive(Default)]
pub struct State {
    pub on: Vec<bool>,
    pub used: bool,
    pub saves: Vec<(String, bool)>,
    pub dirty: bool,
}

impl State {
    fn record(&mut self, name: &str, used: bool) {
        if let Some(entry) = self.saves.iter_mut().find(|(id, _)| id == name) {
            entry.1 = used;
        } else {
            self.saves.push((name.to_owned(), used));
        }
        self.dirty = true;
    }
}

#[derive(Default)]
pub struct Menu {
    pub entries: Vec<Cheat>,
    pub state: Mutex<State>,
}

impl Menu {
    pub fn open(game: &Game) -> Result<Self, String> {
        if game.path("voice/sharp.toml").is_file() {
            game::offer(panels::changes);
        }
        let entries = cheats::read(game)?;
        let mut state = State::default();
        if !entries.is_empty() {
            game::offer(cheats::changes);
            if game.out.is_dir() {
                for entry in std::fs::read_dir(&game.out).map_err(|e| e.to_string())? {
                    let file = entry.map_err(|e| e.to_string())?.file_name();
                    let Some(name) = file.to_str().and_then(|s| s.strip_suffix(".moment")) else { continue };
                    if let Ok(moment) = game.moment(name) {
                        if moment.origin.game == game.name {
                            state.record(name, cheats::saved(&moment) || cheats::legacy_save(&moment, &entries));
                        }
                    }
                }
                state.saves.sort();
            }
        }
        Ok(Self { entries, state: Mutex::new(state) })
    }
}

impl Config {
    pub fn changes(&self, s: &Session) -> Vec<(String, bool)> {
        let mut list = s.switches();
        list.retain(|(name, _)| !self.without.contains(name));
        panels::sync(s, &mut list, &self.needs);
        if self.cheats.entries.is_empty() {
            return list;
        }
        let mut state = self.cheats.state.lock().unwrap();
        let mut used = false;
        let mut on = Vec::new();
        list.retain(|(name, enabled)| {
            if s.change::<Cheat>(name).is_none() {
                return true;
            }
            on.push(*enabled);
            used |= *enabled || cheats::marked(s, name);
            false
        });
        if state.used != used || state.on != on {
            state.used = used;
            state.on = on;
            state.dirty = true;
        }
        list
    }

    pub fn save(&self, name: &str, s: &Session) -> Result<Moment, String> {
        let moment = s.save()?;
        if !self.cheats.entries.is_empty() {
            self.cheats.state.lock().unwrap().record(name, cheats::saved(&moment));
        }
        Ok(moment)
    }

    pub fn keep(&self, game: &Game, name: &str, s: &Session) -> ResultCode {
        crate::places::write(&game.moment_file(name), &self.save(name, s)?.to_bytes())
    }

    pub fn act(&self, game: &Game, s: &mut Session, shared: &Shared, action: Action) -> ResultCode {
        match action {
            Action::Toggle(i) => {
                let entry = self.cheats.entries.get(i).ok_or("no such cheat")?;
                let (_, on) = s.switches().into_iter().find(|(name, _)| name == &entry.name).ok_or("missing cheat")?;
                s.switch(&entry.name, !on)?;
            }
            Action::Load(i) => {
                let (name, _) = self.cheats.state.lock().unwrap().saves.get(i).cloned().ok_or("no such save")?;
                self.places.settle();
                let went = go_back(self, game, s, &name)?;
                self.signs.loaded(s, went);
            }
            Action::Restart => {
                let previous = s.switches();
                s.machine.park()?;
                *s = start(game, self, false, shared, Some(previous), &self.intro)?;
            }
            Action::Start(i) => {
                let crate::Start { keys, page, .. } = self.start.get(i).ok_or("no such start")?;
                self.places.keep(game, s, places::BY_ITSELF, None)?;
                let previous = s.switches();
                s.machine.park()?;
                *s = start(game, self, false, shared, Some(previous), if keys.is_empty() { &self.intro } else { keys })?;
                if let Some(pages) = self.pages.as_ref().filter(|_| *page) { s.choose(pages, 1)?; }
            }
            Action::Place(file) => {
                self.places.keep(game, s, places::BY_ITSELF, None)?;
                self.places.settle();
                let (kept, before) = (crate::choices::chosen(&self.choices(s)), self.changes(s));
                let went = go_back(self, game, s, &file)?;
                if went.is_ok() {
                    let changed: Vec<_> = self.changes(s).into_iter().zip(before).filter(|(now, before)| now.0 == before.0 && now.1 != before.1).collect();
                    for (_, (name, on)) in changed { s.switch(&name, on)?; }
                    crate::choices::settle(self, s, &kept, &crate::audit::Panel::default())?;
                    self.rest(s)?;
                }
                if went.is_err() || self.away.is_none() { self.signs.loaded(s, went); }
            }
            Action::Page => {
                if let Some(pages) = &self.pages { s.choose(pages, 1)?; }
            }
        }
        shared.panel.lock().unwrap().switches = self.changes(s);
        self.signs.settle(s);
        Ok(())
    }
}

pub fn check(game: &Game, cfg: &Config, stage: Option<&str>) -> Option<ResultCode> {
    let stage = stage?;
    if stage == "menus" {
        return Some(card::menus(game, cfg));
    }
    if stage.starts_with("cheat-") || stage.starts_with("resume-cheat-") {
        return Some(card::run(game, cfg, stage));
    }
    println!("Cheats off for {stage}.");
    None
}
