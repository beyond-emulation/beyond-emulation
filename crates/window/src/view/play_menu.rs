use super::*;
use crate::cheats::Action;
use crate::places::{Place, ARRIVED, BY_KEY};

const PLACE: usize = 0x2000;
const START: usize = 0x3000;
const PAGE: usize = 0x3800;
const BESIDE: usize = 0x3801;
const FOLLOW: usize = 0x3802;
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
                let head = if places.is_empty() { "No saved games yet" } else { "Load a saved game (your current game is saved first)" };
                add(play, MF_GRAYED, 0, head)?;
                for (i, place) in places.iter().enumerate().take(NEWEST) {
                    add(play, MF_STRING, PLACE + i, &place.label(&cfg.guide))?;
                }
                for (kind, name) in [(BY_KEY, "All games saved with F8"), (ARRIVED, "Automatic saves on arrival")] {
                    let of_kind: Vec<_> = places.iter().enumerate().filter(|(_, place)| place.kind == kind).collect();
                    if of_kind.is_empty() {
                        continue;
                    }
                    let sub = CreatePopupMenu();
                    add(play, MF_POPUP, sub as usize, name)?;
                    for (i, place) in of_kind {
                        add(sub, MF_STRING, PLACE + i, &place.label(&cfg.guide))?;
                    }
                }
            }
            self.places = places.iter().map(|place| place.file.clone()).collect();
        }
        if cfg.pages.is_some() {
            add(menu, MF_STRING, PAGE, "What now?")?;
        }
        if self.beside.is_some() {
            add(menu, MF_STRING, BESIDE, "Plus Page")?;
        }
        Ok(())
    }

    pub(super) unsafe fn add_help(&mut self, help: HMENU, cfg: &Config) -> Result<(), String> {
        let mut first = 0;
        if cfg.pages.is_some() {
            add(help, MF_STRING, PAGE, "What now?    Where you are, what to do next and what you are carrying (F11, then D)")?;
            first += 1;
        }
        if cfg.manual.is_some() {
            let (manual, mut chapter) = (&cfg.guide.manual, CHAPTER);
            if !manual.has_pages() {
                add(help, MF_GRAYED, 0, &manual.missing(0))?;
                first += 1;
            } else if let Some(key) = cfg.guide.key() {
                let what = if cfg.guide.charts() { "Turn the manual to what the game shows" } else { "Show the manual page for this screen" };
                add(help, MF_STRING, FOLLOW, &format!("{what}\t{}", key.to_uppercase()))?;
                first += 1;
            }
            for booklet in &manual.0 {
                if booklet.pages() > 0 {
                    let sub = CreatePopupMenu();
                    add(help, MF_POPUP, sub as usize, &booklet.label)?;
                    for (i, (name, page)) in booklet.chapters.iter().enumerate() {
                        add(sub, MF_STRING, chapter + i, &format!("{name}\tpage {page}"))?;
                    }
                    first += 1;
                }
                chapter += booklet.chapters.len();
            }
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
        match (&self.beside, id) {
            (Some(beside), BESIDE) => beside.turn(),
            (Some(beside), FOLLOW) => beside.follow(),
            (Some(beside), CHAPTER..CHAPTERS_END) => beside.chapter(id - CHAPTER),
            _ => return false,
        }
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
