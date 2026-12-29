use super::{Action, Trial};
use crate::{channel, start, Config, Controls, Driver, Game, Input, ResultCode, Session, CONTINUE};

impl Trial<'_> {
    fn select(&mut self, s: &mut Session, heading: &str, entry: &str, expected: Action) -> ResultCode {
        let (send, recv) = channel();
        self.window.select_entry(heading, entry)?;
        if !self.window.pump(&mut Controls::new(send), true) {
            return Err("window closed during the menu check".into());
        }
        let mut driver = Driver::default();
        driver.pending.extend(recv.try_iter());
        if driver.pending.len() != 1 || !matches!(driver.pending.front(), Some(Input::Game(action)) if *action == expected) {
            return Err(format!("the game did not receive {heading} > {entry}"));
        }
        driver.deliver(self.game, s, &recv, self.cfg, &self.shared)
    }
}

pub(crate) fn menus(game: &Game, cfg: &Config) -> ResultCode {
    let since = std::time::Instant::now();
    let cheat = cfg.cheats.entries.first().ok_or("no cheat to select")?;
    let entry = cfg.explained(&cheat.name, &cheat.sentence);
    let index = cfg.cheats.state.lock().unwrap().saves.iter()
        .position(|(name, _)| name == CONTINUE).ok_or("missing continue save")?;
    let mut trial = Trial::new(game, cfg, 0)?;
    let mut s = start(game, cfg, false, &trial.shared, None, &cfg.intro)?;
    trial.review(&s, false, false)?;
    trial.window.set_choices(&cfg.choices(&s), cfg, &mut crate::choices::Shown::default())?;
    let clock = s.clock();
    s.advance()?;
    if s.clock() == clock { return Err("could not advance beyond the save".into()); }
    trial.select(&mut s, "Saves", CONTINUE, Action::Load(index))?;
    if s.clock() != clock { return Err("Saves did not restore the saved clock".into()); }
    println!("PASS Saves > {CONTINUE} restored the clock to {clock} ms");
    trial.select(&mut s, "Cheats", &entry, Action::Toggle(0))?;
    trial.review(&s, true, true)?;
    trial.select(&mut s, "Cheats", &entry, Action::Toggle(0))?;
    trial.review(&s, false, true)?;
    println!("PASS Cheats > {} toggled on and off, play still marked", cheat.name);
    trial.select(&mut s, "Cheats", "Start over with these choices...", Action::Restart)?;
    trial.review(&s, false, false)?;
    println!("PASS Cheats > Start over began an unmarked game");
    std::thread::sleep(std::time::Duration::from_millis(1100).saturating_sub(since.elapsed()));
    Ok(())
}
