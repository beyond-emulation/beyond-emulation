use crate::screen::{Kind, Screen, LAST_ROW, MODE, PAGE};
use crate::sharp::judge::Judge;
use crate::sharp::seek::{There, Told};
use crate::sharp::sheets::Ways;
use crate::sharp::{inked, Seen, Sharp, NAME};
use crate::stage::COLOURS;
use crate::words::{Area, Ground, Word};
use session::{Change, Picture, Put, Take, World};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread::JoinHandle;

const DATA: &str = "voice/sharp.toml";
const LOST: &str = "the redone pictures were not read to the end";

pub struct Clear {
    folder: PathBuf,
    sharp: RefCell<Option<Sharp>>,
    making: RefCell<Option<JoinHandle<Result<Sharp, String>>>>,
    pub waits: Cell<bool>,
    spare: Cell<Option<Picture>>,
    fault: RefCell<String>,
    wanted: Cell<bool>,
    is_live: Cell<bool>,
    unseen: Cell<bool>,
    ways: Ways,
    found: RefCell<Vec<Told>>,
    made: Cell<u64>,
    pub judge: RefCell<Option<Judge>>,
}

pub struct Switch(pub Rc<Clear>);

impl Clear {
    pub fn of(folder: &Path, ways: Ways) -> Option<Rc<Clear>> {
        let is_there = folder.join(DATA).is_file();
        is_there.then(|| Rc::new(Clear { folder: folder.to_path_buf(), sharp: RefCell::new(None), making: RefCell::new(None), waits: Cell::new(false), spare: Cell::new(None), fault: RefCell::default(), wanted: Cell::new(false), is_live: Cell::new(false), unseen: Cell::new(true), ways, found: RefCell::default(), made: Cell::new(0), judge: RefCell::new(None) }))
    }

    pub fn start(&self) {
        let is_begun = self.sharp.borrow().is_some() || self.making.borrow().is_some() || !self.fault.borrow().is_empty();
        if !is_begun {
            let folder = self.folder.clone();
            *self.making.borrow_mut() = Some(std::thread::spawn(move || Sharp::new(&folder)));
        }
        self.receive(self.waits.get());
    }

    fn receive(&self, waits: bool) -> bool {
        let Some(making) = self.making.borrow_mut().take_if(|making| waits || making.is_finished()) else { return false };
        match making.join().unwrap_or_else(|_| Err(LOST.to_string())) {
            Ok(sharp) => *self.sharp.borrow_mut() = Some(sharp),
            Err(why) => *self.fault.borrow_mut() = why,
        }
        true
    }

    pub fn turn(&self, world: &World, on: bool) {
        self.is_live.set(on);
        self.unseen.set(on);
        if let Some(sharp) = &mut *self.sharp.borrow_mut() {
            sharp.clear();
        }
        self.look_over(world);
    }

    pub fn look_over(&self, world: &World) -> bool {
        if self.receive(false) {
            return true;
        }
        let Some(sharp) = &mut *self.sharp.borrow_mut() else { return false };
        if sharp.is_looking() {
            return self.take_over(sharp);
        }
        let is_due = (self.unseen.get() || sharp.is_broken()) && self.wanted.get() && self.is_live.get();
        let screen = Screen::of(world.byte(MODE), world.byte(LAST_ROW));
        if !is_due || !screen.is_picture(world.byte(MODE)) {
            return false;
        }
        let is_first = self.unseen.replace(false);
        let mut colours: Vec<u8> = world.colours().unwrap_or_default().into_iter().flatten().collect();
        colours.resize(COLOURS, 0);
        if let Some(inks) = world.inks().filter(|_| screen.kind != Kind::Bytes) {
            colours = inked(&colours, &inks);
        }
        let there = There { ram: world.ram, picture: world.picture_memory(), screen, page: world.word(PAGE) as usize, colours: &colours, is_first };
        if sharp.look_over(&there, &self.ways) && self.waits.get() {
            self.take_over(sharp);
        }
        true
    }

    fn take_over(&self, sharp: &mut Sharp) -> bool {
        let told = sharp.take_over(self.waits.get());
        let is_done = told.is_some();
        if let Some(told) = told {
            self.found.borrow_mut().push(told);
        }
        is_done
    }

    pub fn is_looking(&self) -> bool {
        let is_due = |sharp: &Sharp| sharp.is_looking() || self.unseen.get();
        self.making.borrow().is_some() || self.sharp.borrow().as_ref().is_some_and(is_due)
    }

    pub fn heed(&self, world: &World) -> bool {
        self.is_live.set(true);
        self.look_over(world)
    }

    pub fn found(&self) -> Vec<Told> {
        self.found.take()
    }

    pub fn is_wanted(&self) -> bool {
        self.wanted.get() && self.sharp.borrow().is_some()
    }

    pub(super) fn observing(&self) -> bool {
        self.is_live.get() && self.is_wanted()
    }

    pub fn said(&self, word: &Word, ground: &mut dyn Ground) {
        if let Some(sharp) = &mut *self.sharp.borrow_mut() {
            sharp.said(word, ground);
        }
    }

    pub fn grabbed(&self, area: &Area, px: &[u8]) {
        if let Some(sharp) = &mut *self.sharp.borrow_mut() {
            sharp.grabbed(area, px);
        }
    }

    pub fn picture(&self, seen: &Seen) -> Option<Picture> {
        let mut sharp = self.sharp.borrow_mut();
        let sharp = sharp.as_mut()?;
        if let Some(picture) = self.spare.take() {
            sharp.give_back(picture);
        }
        if let Some(judge) = &mut *self.judge.borrow_mut() {
            judge.beside(sharp, seen)?;
        } else {
            sharp.picture(seen)?;
        }
        self.made.set(self.made.get() + 1);
        Some(sharp.take())
    }

    pub fn told_dot(&self, at: usize) -> Option<String> {
        let (judge, sharp) = (self.judge.borrow(), self.sharp.borrow());
        Some(judge.as_ref()?.told(sharp.as_ref()?, at))
    }

    pub fn give_back(&self, picture: Picture) {
        self.spare.set(Some(picture));
    }

    pub fn keep(&self, to: &mut Put) {
        let (sharp, is_live, is_unseen) = (self.sharp.borrow(), self.is_live.get(), self.unseen.get());
        let has_nothing = |sharp: &Sharp| sharp.is_looking() || is_unseen && sharp.is_blank();
        let sharp = sharp.as_ref().filter(|sharp| is_live && !has_nothing(sharp));
        to.number(sharp.is_some() as u64 | ((is_unseen || sharp.is_none()) as u64) << 1 | (is_live as u64) << 2);
        if let Some(sharp) = sharp {
            sharp.keep(to);
        }
    }

    pub fn restore(&self, from: &mut Take) -> Result<(), String> {
        let told = from.number()?;
        let (is_kept, was_unseen, was_live) = (told & 1 != 0, told & 2 != 0, told & 4 != 0);
        self.unseen.set(!is_kept || was_unseen || !was_live);
        self.is_live.set(was_live);
        if is_kept {
            self.start();
            self.receive(true);
        }
        match &mut *self.sharp.borrow_mut() {
            Some(sharp) if is_kept => sharp.restore(from),
            Some(sharp) => {
                sharp.clear();
                Ok(())
            }
            None if is_kept => Err(self.fault.borrow().clone()),
            None => Ok(()),
        }
    }
}

impl Change for Switch {
    fn name(&self) -> &str {
        NAME
    }

    fn switched(&mut self, world: &mut World, on: bool) {
        self.0.wanted.set(on);
        self.0.look_over(world);
    }

    fn told(&self) -> String {
        let fault = self.0.fault.borrow();
        if fault.is_empty() { format!("{} sharp pictures made", self.0.made.get()) } else { fault.clone() }
    }

    fn keep(&self, to: &mut Put) {
        to.number(self.0.wanted.get());
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        self.0.wanted.set(from.flag()?);
        Ok(())
    }
}
