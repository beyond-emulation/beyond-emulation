mod ask;
mod atlas;
mod bar;
mod board;
mod caller;
mod canvas;
mod cards;
mod change;
mod diary;
mod doing;
mod guide;
mod keep;
mod keys;
mod link;
mod loose;
mod manual;
mod marks;
mod menu;
mod mine;
mod needs;
mod page;
mod pdf;
mod reader;
mod rows;
mod scenario;
mod scale;
mod screens;
mod slider;
mod spells;
mod tip;
mod typing;

use link::Link;

pub use change::Change;
pub use guide::Guide;
pub use manual::Manual;
pub use needs::{Needs, Room};
pub use scenario::Scenario;
pub use screens::{screens, ANY};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};
use typing::{Typed, Typing};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::MSG;

const HOLDS: Duration = Duration::from_millis(90);
const OPENS: Duration = Duration::from_secs(2);

enum Ask {
    Chapter(usize),
    Question(String),
    Round(Box<Round>),
    Turn,
    Follow,
    End,
}

pub enum Order {
    Change(Change),
    Try(Scenario),
    Back,
}

struct Round {
    guide: Guide,
    trial: Option<Scenario>,
    why: Option<String>,
}

#[derive(Default)]
struct Told {
    edge: AtomicI32,
    least: AtomicI32,
    open: AtomicBool,
    menu: AtomicIsize,
    wants: AtomicU32,
    typed: Mutex<Typed>,
    order: Mutex<Option<Order>>,
    presses: Mutex<VecDeque<(usize, Option<Instant>)>>,
    needs: OnceLock<Option<Needs>>,
}

pub struct Companion {
    asks: Sender<Ask>,
    told: Arc<Told>,
    typing: Typing,
    key: Option<usize>,
    thread: Option<JoinHandle<()>>,
    map: Option<(Sender<Ask>, JoinHandle<()>)>,
}

fn own_key(guide: &Guide) -> Option<usize> {
    guide.key().and_then(machine::key_number)
}

impl Companion {
    pub fn beside(window: HWND, guide: &Guide) -> Option<Self> {
        let (asks, asked) = channel();
        let key = own_key(guide);
        let told = Arc::new(Told { edge: AtomicI32::new(i32::MAX), ..Told::default() });
        let typing = Typing::new(window);
        let link = Arc::new(Link::default());
        let map = guide.charts().then(|| {
            let (asks, asked) = channel();
            let (window, guide, link) = (window as usize, guide.for_the_map(), link.clone());
            let page = move || page::live(window as HWND, Arc::default(), guide, &asked, link, true);
            Builder::new().name("the map".into()).spawn(page).ok().map(|thread| (asks, thread))
        });
        let (window, guide, known) = (window as usize, guide.clone(), told.clone());
        let page = move || page::live(window as HWND, known, guide, &asked, link, false);
        let thread = Builder::new().name("the plus page".into()).spawn(page).ok()?;
        Some(Self { asks, told, typing, key, thread: Some(thread), map: map.flatten() })
    }

    pub fn moves(&self, (left, right): (i32, i32), full: Option<i32>) -> i32 {
        let (bar, least) = (full.map_or(0, |wide| wide - right), self.told.least.load(Ordering::Relaxed));
        let by = if bar < least && bar + left >= least { left } else { 0 };
        self.told.edge.store(right - by, Ordering::Relaxed);
        by
    }

    pub fn needs(&self) -> Option<Needs> {
        let since = Instant::now();
        while self.told.needs.get().is_none() && since.elapsed() < OPENS {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.told.needs.get().copied().flatten()
    }

    pub fn is_open(&self) -> bool {
        self.told.open.load(Ordering::Relaxed)
    }

    pub fn beat(&self, menu: isize) -> bool {
        self.told.menu.store(menu, Ordering::Relaxed);
        self.typing.turn(&self.told);
        self.told.order.lock().unwrap().is_some()
    }

    pub fn order(&self) -> Option<Order> {
        self.told.order.lock().unwrap().take()
    }

    pub fn stroke(&self) -> Option<(usize, bool)> {
        let mut presses = self.told.presses.lock().unwrap();
        let (key, since) = presses.front_mut()?;
        let key = *key;
        if since.is_none() {
            *since = Some(Instant::now());
            return Some((key, true));
        }
        let is_over = since.is_some_and(|at| at.elapsed() >= HOLDS);
        is_over.then(|| {
            presses.pop_front();
            (key, false)
        })
    }

    pub fn renew(&mut self, guide: &Guide, trial: Option<&Scenario>, why: Option<String>) {
        self.key = own_key(guide);
        if let Some((asks, _)) = &self.map {
            let _ = asks.send(Ask::Round(Box::new(Round { guide: guide.for_the_map(), trial: None, why: None })));
        }
        let _ = self.asks.send(Ask::Round(Box::new(Round { guide: guide.clone(), trial: trial.cloned(), why })));
    }

    pub fn types(&self, msg: &MSG) -> bool {
        self.typing.takes(msg, &self.told, &self.asks)
    }

    pub fn chapter(&self, chapter: usize) {
        let _ = self.asks.send(Ask::Chapter(chapter));
    }

    pub fn follow(&self) {
        let _ = self.asks.send(Ask::Follow);
    }

    pub fn takes(&self, key: usize, is_pressed: bool) -> bool {
        let is_own = self.key == Some(key);
        if is_own && is_pressed {
            self.follow();
        }
        is_own
    }

    pub fn turn(&self) {
        let _ = self.asks.send(Ask::Turn);
    }
}

impl Drop for Companion {
    fn drop(&mut self) {
        let _ = self.asks.send(Ask::End);
        if let Some((asks, thread)) = self.map.take() {
            let _ = asks.send(Ask::End);
            let _ = thread.join();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
