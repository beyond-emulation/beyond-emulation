mod ask;
mod caller;
mod canvas;
mod change;
mod doing;
mod guide;
mod keys;
mod loose;
mod manual;
mod menu;
mod mine;
mod page;
mod pdf;
mod reader;
mod rows;
mod scenario;
mod scale;
mod slider;
mod typing;

pub use change::Change;
pub use guide::Guide;
pub use manual::Manual;
pub use scenario::Scenario;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{Builder, JoinHandle};
use typing::{Typed, Typing};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::MSG;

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
}

pub struct Companion {
    asks: Sender<Ask>,
    told: Arc<Told>,
    typing: Typing,
    key: Option<usize>,
    thread: Option<JoinHandle<()>>,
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
        let (window, guide, known) = (window as usize, guide.clone(), told.clone());
        let page = move || page::live(window as HWND, known, guide, &asked);
        let thread = Builder::new().name("the plus page".into()).spawn(page).ok()?;
        Some(Self { asks, told, typing, key, thread: Some(thread) })
    }

    pub fn moves(&self, (left, right): (i32, i32), full: Option<i32>) -> i32 {
        let (bar, least) = (full.map_or(0, |wide| wide - right), self.told.least.load(Ordering::Relaxed));
        let by = if bar < least && bar + left >= least { left } else { 0 };
        self.told.edge.store(right - by, Ordering::Relaxed);
        by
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

    pub fn renew(&mut self, guide: &Guide, trial: Option<&Scenario>, why: Option<String>) {
        self.key = own_key(guide);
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
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
