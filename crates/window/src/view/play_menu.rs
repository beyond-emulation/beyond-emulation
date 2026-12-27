use super::*;
use crate::cheats::Action;
use crate::places::{Place, ARRIVED, BY_KEY};
use windows_sys::Win32::UI::Shell::ShellExecuteW;

const PLACE: usize = 0x2000;
const START: usize = 0x3000;
const PAGE: usize = 0x3800;
const CHAPTER: usize = 0x3900;
const CHAPTERS_END: usize = 0x3a00;
const NEWEST: usize = 10;

impl Window {
    pub(super) unsafe fn add_play(&mut self, menu: HMENU, cfg: &Config, places: &[Place]) -> Result<(), String> {
        if !cfg.start.is_empty() || cfg.keeps.is_some() {
            let play = CreatePopupMenu();
            add(menu, MF_POPUP, play as usize, "Play")?;
            for (i, start) in cfg.start.iter().enumerate() {
                add(play, MF_STRING, START + i, &start.label)?;
            }
            if cfg.keeps.is_some() {
                add(play, MF_SEPARATOR, 0, "")?;
                let head = if places.is_empty() { "Places to go back to: none yet" } else { "Go back to (where you are now is kept too)" };
                add(play, MF_GRAYED, 0, head)?;
                for (i, place) in places.iter().enumerate().take(NEWEST) {
                    add(play, MF_STRING, PLACE + i, &place.label())?;
                }
                for (kind, name) in [(BY_KEY, "Everything saved with F8"), (ARRIVED, "Every arrival")] {
                    let of_kind: Vec<_> = places.iter().enumerate().filter(|(_, place)| place.kind == kind).collect();
                    if of_kind.is_empty() {
                        continue;
                    }
                    let sub = CreatePopupMenu();
                    add(play, MF_POPUP, sub as usize, name)?;
                    for (i, place) in of_kind {
                        add(sub, MF_STRING, PLACE + i, &place.label())?;
                    }
                }
            }
            self.places = places.iter().map(|place| place.file.clone()).collect();
        }
        if cfg.pages.is_some() {
            add(menu, MF_STRING, PAGE, "What now?")?;
        }
        Ok(())
    }

    pub(super) unsafe fn add_help(&mut self, help: HMENU, cfg: &Config) -> Result<(), String> {
        let mut first = 0;
        if cfg.pages.is_some() {
            add(help, MF_STRING, PAGE, "What now?    Where you are, what comes next, what you hold (F11, then D)")?;
            first += 1;
        }
        if let Some(manual) = cfg.manual.as_ref().filter(|manual| manual.path.is_some()) {
            let sub = CreatePopupMenu();
            add(help, MF_POPUP, sub as usize, &manual.label)?;
            for (i, (name, page)) in manual.chapters.iter().enumerate() {
                add(sub, MF_STRING, CHAPTER + i, &format!("{name}\tpage {page}"))?;
            }
            first += 1;
        }
        if first > 0 {
            add(help, MF_SEPARATOR, 0, "")?;
            first += 1;
        }
        self.first = first;
        Ok(())
    }

    pub(super) fn play_action(&self, id: usize) -> Option<Action> {
        match id {
            PLACE..START => self.places.get(id - PLACE).map(|file| Action::Place(file.clone())),
            START..PAGE => Some(Action::Start(id - START)),
            PAGE => Some(Action::Page),
            _ => None,
        }
    }

    pub(super) fn open_chapter(&self, id: usize) -> bool {
        if !(CHAPTER..CHAPTERS_END).contains(&id) {
            return false;
        }
        let Some((path, page)) = self.manual.as_ref().and_then(|manual| {
            let (_, page) = manual.chapters.get(id - CHAPTER)?;
            Some((manual.leaf(*page).map_err(|e| eprintln!("the manual stays closed: {e}")).ok()?, page))
        }) else { return true };
        if self.hidden {
            println!("the manual at page {page}: {}", path.display());
            return true;
        }
        unsafe { ShellExecuteW(self.hwnd, wide("open").as_ptr(), wide(&path.display().to_string()).as_ptr(), null(), null(), SW_SHOWNORMAL) };
        true
    }

    pub fn tell(&self, news: &str) {
        println!("told: {news}");
        if !self.hidden {
            MENU.store(true, Ordering::Release);
            unsafe { MessageBoxW(self.hwnd, wide(news).as_ptr(), wide(&self.title).as_ptr(), MB_OK) };
            MENU.store(false, Ordering::Release);
        }
    }
}
