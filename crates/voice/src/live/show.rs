use super::clear::Clear;
use crate::screen::{Inks, Kind, Screen, GRAPHICS};
use crate::sharp::{inked, Seen};
use crate::stage::{COLOURS, VISIBLE};
use crate::words::DOTS;
use session::Picture;
use std::cell::OnceCell;
use std::rc::Rc;

const BLOCK: usize = 4;
const APART: usize = 16;

pub struct Show {
    pub surface: Vec<u8>,
    pub colours: Vec<u8>,
    pub on: bool,
    pub known: bool,
    pub clear: Option<Rc<Clear>>,
    pub frame: u32,
    pub screen: Screen,
    pub inks: [u8; 16],
    pub page: usize,
    store: Vec<u8>,
    stamps: Vec<u32>,
    drawn: Vec<u32>,
    ready: OnceCell<Picture>,
    sharp: OnceCell<Option<Picture>>,
}

fn shade(rgb: &[u8]) -> u32 {
    let wide = |part: u8| (part << 2 | part >> 4) as u32;
    0xFF00_0000 | wide(rgb[0]) << 16 | wide(rgb[1]) << 8 | wide(rgb[2])
}

pub fn painted(screen: &Screen, dots: &[u8], colours: &[u8], inks: &[u8; 16]) -> Picture {
    let table: Vec<u32> = if screen.kind == Kind::Bytes { colours.chunks_exact(3).map(shade).collect() } else { inks.iter().map(|&ink| shade(&colours[ink as usize * 3..][..3])).collect() };
    let last = table.len() - 1;
    Picture { width: screen.wide as usize, height: screen.high as usize, pixels: dots.iter().map(|&dot| table[dot as usize & last]).collect() }
}

impl Show {
    pub fn new(clear: Option<Rc<Clear>>) -> Show {
        Show { surface: vec![0; DOTS], colours: vec![0; COLOURS], on: false, known: false, clear, frame: 0, screen: Screen::of(GRAPHICS, 0), inks: Inks::default().table(), page: 0, store: Vec::new(), stamps: Vec::new(), drawn: vec![0; DOTS], ready: OnceCell::new(), sharp: OnceCell::new() }
    }

    pub fn met(&mut self, at: usize, value: u8) -> bool {
        let Some(own) = self.store.get_mut(at) else { return false };
        let was = std::mem::replace(own, value);
        if was != value {
            self.changed();
        }
        was != value
    }

    pub fn poke(&mut self, at: usize, value: u8) {
        if let Some(stamp) = self.stamps.get_mut(at) {
            *stamp = self.frame;
        }
        self.met(at, value);
    }

    pub fn ink(&mut self, inks: [u8; 16]) {
        if inks != self.inks {
            self.inks = inks;
            self.changed();
        }
    }

    pub fn turn(&mut self, page: usize) {
        if page != self.page {
            self.page = page;
            self.changed();
        }
    }

    pub fn dots(&self) -> Vec<u8> {
        if self.screen.kind == Kind::Bytes || self.store.is_empty() { self.surface.clone() } else { self.screen.page_dots(&self.store, self.page) }
    }

    pub fn put(&mut self, at: usize, color: u8) -> u8 {
        self.changed();
        self.drawn[at] = self.frame;
        std::mem::replace(&mut self.surface[at], color)
    }

    pub fn colour(&mut self, which: u8, rgb: [u8; 3]) {
        self.changed();
        self.colours[which as usize * 3..][..3].copy_from_slice(&rgb);
    }

    pub fn is_fresh(&self, at: usize, frames: u32) -> bool {
        let is_new = |stamp: u32| stamp > 0 && self.frame - stamp < frames;
        if self.screen.kind == Kind::Bytes {
            return is_new(self.drawn[at]);
        }
        let wide = self.screen.wide as usize;
        self.screen.kept_at(self.page, at % wide, at / wide).any(|at| self.stamps.get(at).is_some_and(|&stamp| is_new(stamp)))
    }

    pub fn anew(&mut self) {
        let empty = Show::new(self.clear.take());
        let old = std::mem::replace(self, empty);
        (self.frame, self.drawn, self.stamps) = (old.frame, old.drawn, old.stamps);
    }

    pub fn changed(&mut self) {
        self.ready.take();
        if let (Some(picture), Some(clear)) = (self.sharp.take().flatten(), &self.clear) {
            clear.give_back(picture);
        }
    }

    fn stored(&mut self, theirs: &[u8]) -> u64 {
        if self.store.is_empty() {
            self.store = theirs[..VISIBLE].to_vec();
            self.stamps.resize(VISIBLE, 0);
            self.changed();
            return 0;
        }
        if self.store[..] == theirs[..VISIBLE] {
            return 0;
        }
        let mut many = 0;
        for ((ours, &theirs), stamp) in self.store.iter_mut().zip(theirs).zip(&mut self.stamps) {
            if *ours != theirs {
                (*ours, *stamp) = (theirs, self.frame);
                many += 1;
            }
        }
        self.changed();
        many
    }

    pub fn dots_from(&mut self, theirs: &[u8]) -> u64 {
        if self.screen.kind != Kind::Bytes {
            return self.stored(theirs);
        }
        self.store.clear();
        let mut many = 0;
        for ((ours, theirs), drawn) in self.surface.chunks_exact_mut(BLOCK).zip(theirs.chunks_exact(APART)).zip(self.drawn.chunks_exact_mut(BLOCK)) {
            if ours != &theirs[..BLOCK] {
                for ((ours, &theirs), stamp) in ours.iter_mut().zip(theirs).zip(drawn) {
                    if *ours != theirs {
                        (*ours, *stamp) = (theirs, self.frame);
                        many += 1;
                    }
                }
            }
        }
        if many > 0 {
            self.changed();
        }
        many
    }

    pub fn colours_from(&mut self, theirs: &[[u8; 3]]) -> u64 {
        let many = self.colours.chunks_exact(3).zip(theirs).filter(|(ours, theirs)| *ours != &theirs[..]).count() as u64;
        if many > 0 {
            self.colours = theirs.iter().flatten().copied().collect();
            self.changed();
        }
        many
    }

    pub fn picture(&self) -> Option<&Picture> {
        self.on.then(|| {
            self.ready.get_or_init(|| match self.screen.kind {
                Kind::Bytes => painted(&self.screen, &self.surface, &self.colours, &self.inks),
                _ => painted(&self.screen, &self.dots(), &self.colours, &self.inks),
            })
        })
    }

    pub fn finer(&self) -> Option<&Picture> {
        let clear = self.clear.as_ref().filter(|clear| self.on && clear.is_wanted())?;
        let made = self.sharp.get_or_init(|| {
            let colours = (self.screen.kind != Kind::Bytes).then(|| inked(&self.colours, &self.inks));
            clear.picture(&Seen { dots: &self.dots(), colours: colours.as_deref().unwrap_or(&self.colours), screen: self.screen, page: self.page })
        });
        made.as_ref()
    }
}
