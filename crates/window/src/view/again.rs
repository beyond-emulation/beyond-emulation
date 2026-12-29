use super::{wide, Window};
use crate::{places, run_in, settled, Config, ResultCode};
use game::Game;
use plus::{Change, Order, Scenario};
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowTextW;

impl Window {
    fn renew(&mut self, cfg: &Config, trial: Option<&Scenario>, why: Option<String>) {
        self.title.clone_from(&cfg.title);
        self.buttons.clone_from(&cfg.buttons);
        self.rests = cfg.away.is_some();
        self.switches = vec![(String::new(), false)];
        unsafe { SetWindowTextW(self.hwnd, wide(&cfg.title).as_ptr()) };
        self.beside.iter_mut().for_each(|beside| beside.renew(&cfg.guide, trial, why.clone()));
    }
}

fn afresh(game: &Game, cfg: &mut Config, is_tried: bool) -> ResultCode {
    let mut fresh = settled(game)?;
    fresh.places = places::Places::open(game, fresh.keeps)?;
    fresh.cheats = std::mem::take(&mut cfg.cheats);
    fresh.cheats.state.lock().unwrap().dirty = true;
    fresh.again = is_tried;
    *cfg = fresh;
    Ok(())
}

fn aside(game: &Game, cfg: &Config, scenario: Scenario) -> Result<(Game, Scenario), String> {
    let mut own = Game::open(&game.folder.to_string_lossy())?;
    own.out = scenario.lay(&game.out, &cfg.names)?;
    Ok((own, scenario))
}

fn stopped(trial: Option<(Game, Scenario)>, why: String) -> Result<String, String> {
    trial.map(|(_, scenario)| format!("{}: {why}", scenario.title())).ok_or(why)
}

pub(crate) fn rounds(his: &Game, mut cfg: Config, mut tried: Option<Change>) -> ResultCode {
    cfg.again = tried.is_some();
    let mut window = Window::open(&cfg, true)?;
    super::priority();
    let (mut trial, mut saves): (Option<(Game, Scenario)>, Option<Vec<_>>) = (None, None);
    loop {
        let ended = run_in(&mut window, trial.as_ref().map_or(his, |(own, _)| own), &cfg, None);
        let order = window.beside.as_ref().and_then(|beside| beside.order());
        let mut why = None;
        match (ended, tried.take()) {
            (Err(text), Some(last)) => last.back(&his.folder, &text),
            (Err(text), None) => why = Some(stopped(trial.take(), text)?),
            (Ok(()), last) => {
                last.iter().for_each(Change::taken);
                match order {
                    None => return Ok(()),
                    Some(Order::Back) => trial = None,
                    Some(Order::Try(scenario)) => match aside(his, &cfg, scenario) {
                        Ok(opened) => trial = Some(opened),
                        Err(text) => (trial, why) = (None, Some(text)),
                    },
                    Some(Order::Change(change)) => match change.lay(&his.folder) {
                        Ok(()) => tried = Some(change),
                        Err(text) => change.back(&his.folder, &text),
                    },
                }
            }
        }
        while let Err(text) = afresh(trial.as_ref().map_or(his, |(own, _)| own), &mut cfg, tried.is_some() || trial.is_some()) {
            match tried.take() {
                Some(change) => change.back(&his.folder, &text),
                None => why = Some(stopped(trial.take(), text)?),
            }
        }
        let trial = trial.as_ref().map(|(_, scenario)| scenario);
        if trial.is_some() != saves.is_some() {
            let own = &mut cfg.cheats.state.lock().unwrap().saves;
            saves = if let Some(saves) = saves.take() { *own = saves; None } else { Some(std::mem::take(own)) };
        }
        if let Some(scenario) = trial {
            cfg.title = format!("Try-out: {} (your own game is saved)", scenario.title());
        }
        window.renew(&cfg, trial, why);
    }
}
