use crate::ask::{listed, Question, Talk};
use crate::atlas::{Atlas, USUAL};
use crate::canvas::{seen, wide, Canvas, LEFT, MIDDLE};
use crate::guide::{Guide, Now};
use crate::link::Link;
use crate::loose::{self, Own};
use crate::manual::Booklet;
use crate::change::Change;
use crate::menu::{self, Item};
use crate::mine::{self, One, State};
use crate::rows::MINE;
use crate::reader::Sheet;
use crate::scale::scaled;
use crate::scenario::{Answer, Scenario};
use crate::screens::{screens, Stand};
use crate::slider::Slider;
use crate::typing::{Typed, TO_GAME, TO_TEXT};
use crate::{Ask, Order, Round, Told};
use serde::{Deserialize, Serialize};
use session::Picture;
use std::collections::{BTreeMap, VecDeque};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(crate) const PAPER: COLORREF = 0x2A1C10;
pub(crate) const DARK: COLORREF = 0x1C120A;
pub(crate) const INK: COLORREF = 0xEEF4F1;
pub(crate) const QUIET: COLORREF = 0xC0AE9C;
pub(crate) const LIT: COLORREF = 0x64482C;
pub(crate) const OVER: COLORREF = 0x443018;
pub(crate) const DIM: COLORREF = 0x6E5F50;
pub(crate) const FOLLOWED: COLORREF = 0x9BD67E;
pub(crate) const OWN: COLORREF = 0x5CC8F2;
pub(crate) const HEAD: i32 = 34;
pub(crate) const LANE: i32 = 12;
pub(crate) const EDGE: i32 = 6;
const LEFT_THE_PAGE: u32 = 0x02A3;
const PRESSED: usize = 1;
const FOLLOWS: u32 = 15;
const RESTS: u32 = 100;
const STEP: i32 = 84;
const SETTLED: Duration = Duration::from_secs(1);
const TURNS: Duration = Duration::from_millis(140);
const ANSWERS: Duration = Duration::from_millis(700);
const READS: Duration = Duration::from_millis(60);
const PRESSES: Duration = Duration::from_millis(250);
const LISTS: Duration = Duration::from_secs(2);
const LARGER: (i32, i32) = (27, 20);
const NOT_DONE: &str = "That did not work. Everything is as it was.";
const SEEN: usize = 1280;
const LEGIBLE: usize = 1000;
const IN_A_MENU: u32 = GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE;

pub(crate) type Size = (i32, i32);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Tab {
    Map,
    Party,
    Journal,
    Spells,
    Manual,
    Now,
    Ask,
    Keys,
    Play,
    Changes,
    Try,
    Options,
}

impl Tab {
    const NAMES: [&str; 12] = ["Map", "Party", "Journal", "Spells", "Manual", "What now?", "Ask", "Controls", "Play", "Changes", "Try out", "Options"];

    pub(crate) fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Kept {
    pub open: bool,
    pub book: String,
    pub page: usize,
    pub down: f32,
    pub width: i32,
    pub follows: bool,
    pub tab: Option<Tab>,
    pub detached: bool,
    pub own: Option<Own>,
    #[serde(skip_serializing_if = "is_usual")]
    pub text: i32,
    #[serde(skip_serializing_if = "is_shown")]
    pub dots: bool,
    pub level: Option<i32>,
    pub only: Option<i32>,
    pub places: BTreeMap<String, (usize, f32)>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub screens: BTreeMap<String, Stand>,
}

fn is_shown(dots: &bool) -> bool {
    *dots
}

fn is_usual(size: &i32) -> bool {
    *size == USUAL
}

impl Default for Kept {
    fn default() -> Self {
        Self { open: true, book: String::new(), page: 1, down: 0.0, width: 0, follows: true, tab: None, detached: false, own: None, text: USUAL, dots: true, level: None, only: None, places: BTreeMap::new(), screens: BTreeMap::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Act {
    Tab(Tab),
    Do(u32),
    Try(usize),
    Back,
    Answer(usize),
    PutBack(usize),
    Fold(usize),
    Next,
    Before,
    Book(usize),
    Chapters,
    Chapter(usize),
    Follow,
    Write,
    Size,
    Detach,
    Close,
    Level(i32),
    PartyLevel,
    Only(Option<i32>),
    Square(i32, i32),
    Line(usize),
    Entry(u32),
    Text(i32),
    Usual,
    Options,
    Dots,
    Reset,
    MapOut(bool),
    Picture,
    Press(usize),
    Caster(usize),
    Cast(usize),
    Slide,
    Roll,
    Edge(u8),
    Grip,
}

#[derive(Clone, Copy)]
pub(crate) struct Held {
    pub act: Act,
    pub from: Size,
    pub before: Option<(bool, Option<Own>)>,
}

pub(crate) struct Mine {
    change: Change,
    is_ordered: bool,
    from: Option<String>,
}

struct TabRow {
    tabs: Vec<Tab>,
    letters: i32,
    gap: i32,
    here: i32,
    part: i32,
    free: i32,
}

pub(crate) struct Page {
    pub game: HWND,
    pub window: HWND,
    pub told: Arc<Told>,
    pub guide: Guide,
    pub manual: Booklet,
    pub book: usize,
    pub menu: Vec<Item>,
    seen: Vec<Item>,
    looked: Instant,
    wishes: VecDeque<u32>,
    pub pressed: Option<(u32, Instant)>,
    pub now: Now,
    pub talk: Talk,
    pub atlas: Atlas,
    pub link: Arc<Link>,
    pub is_map: bool,
    pub is_charted: bool,
    pub is_full: bool,
    is_between: bool,
    pub is_leaving: bool,
    pub tries: Vec<Scenario>,
    pub flaws: Vec<String>,
    pub trial: Option<Scenario>,
    pub refused: Option<String>,
    listed_at: Option<Instant>,
    his_page: Option<Kept>,
    pub changes: Vec<One>,
    pub own: Option<Mine>,
    pub note: Option<&'static str>,
    pub typed: Typed,
    asked: Option<String>,
    canvas: Option<Canvas>,
    pub whole: Option<((usize, usize), Result<Picture, String>)>,
    pub sheets: Vec<Sheet>,
    pub shape: (usize, usize),
    pub answered: Option<Instant>,
    pub kept: Kept,
    saved: Kept,
    pub screens: String,
    pub looked_at: Instant,
    pub changed: Instant,
    turned: Instant,
    pub room: RECT,
    pub widens_left: bool,
    pub is_loose: bool,
    pub unit: i32,
    pub shown: bool,
    pub stale: bool,
    is_apart: bool,
    pub picks: bool,
    pub is_turned: bool,
    pub listed: i32,
    pub list: Option<Slider>,
    pub downs: [i32; Tab::NAMES.len()],
    pub tall: i32,
    pub scrolls: Option<RECT>,
    pub crown_rows: i32,
    pub is_near: bool,
    is_optional: bool,
    pub column: i32,
    pub folds: Vec<String>,
    pub unfolded: Vec<String>,
    pub spots: Vec<(RECT, Act)>,
    spots_file: Option<std::ffi::OsString>,
    pub over: Option<Act>,
    pub held: Option<Held>,
    notches: i32,
}

fn smaller(picture: Picture, most: usize) -> Picture {
    let size = (most.min(picture.width), most.min(picture.width) * picture.height / picture.width.max(1));
    Picture { width: size.0, height: size.1, pixels: scaled(&picture, size) }
}

fn inside(room: &RECT, (x, y): Size) -> bool {
    (room.left..room.right).contains(&x) && (room.top..room.bottom).contains(&y)
}

pub(crate) fn size_of_room(room: &RECT) -> Size {
    (room.right - room.left, room.bottom - room.top)
}

unsafe extern "system" fn leaf(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let copy = |to: HDC| {
        let mut room = RECT::default();
        GetClientRect(window, &mut room);
        BitBlt(to, 0, 0, room.right, room.bottom, GetWindowLongPtrW(window, GWLP_USERDATA) as HDC, 0, 0, SRCCOPY);
    };
    match message {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND | WM_SETCURSOR => 1,
        WM_CLOSE | WM_DPICHANGED => 0,
        WM_PRINTCLIENT => {
            copy(w as HDC);
            0
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            copy(BeginPaint(window, &mut paint));
            EndPaint(window, &paint);
            0
        }
        _ => DefWindowProcW(window, message, w, l),
    }
}

fn opened(name: &str) -> HWND {
    unsafe {
        let (class, instance) = (wide("PortKitPlus"), GetModuleHandleW(null()));
        let kind = WNDCLASSW { hInstance: instance, lpfnWndProc: Some(leaf), lpszClassName: class.as_ptr(), ..Default::default() };
        RegisterClassW(&kind);
        let window = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), wide(name).as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
        let round = DWMWCP_ROUND;
        DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const round).cast(), 4);
        window
    }
}

pub fn live(game: HWND, told: Arc<Told>, guide: Guide, asked: &Receiver<Ask>, link: Arc<Link>, is_map: bool) {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let window = opened(if is_map { "Map" } else { crate::bar::NAME });
    if window.is_null() {
        return;
    }
    link.windows[usize::from(is_map)].store(window as isize, Ordering::Relaxed);
    let mut page = Page::new(game, window, told, guide, link, is_map);
    let _ = page.told.needs.set(page.asks_room());
    while unsafe { IsWindow(game) } != 0 && page.hears(asked) {
        page.answers();
        page.charts();
        page.hears_other();
        if !is_map {
            page.passes();
            page.reads();
            page.heeds();
            page.listens();
            page.does();
            page.lists();
        }
        page.follow();
        page.draw();
        if !is_map {
            page.passes_on();
        }
        page.keep(false);
        if !page.looks_ahead() {
            let wait = if page.shown { FOLLOWS } else { RESTS };
            unsafe { MsgWaitForMultipleObjectsEx(0, null(), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        }
    }
    page.keep(true);
    if !is_map {
        page.talk.close();
    }
    unsafe { DestroyWindow(window) };
}

impl Page {
    fn new(game: HWND, window: HWND, told: Arc<Told>, guide: Guide, link: Arc<Link>, is_map: bool) -> Self {
        let text = std::fs::read_to_string(&guide.kept).unwrap_or_default();
        let first = if is_map { Kept { open: false, ..Kept::default() } } else { Kept::default() };
        let mut kept: Kept = if text.is_empty() { first } else { toml::from_str(&text).unwrap_or(first) };
        if is_map {
            link.is_out.store(kept.open, Ordering::Relaxed);
        }
        if !text.is_empty() {
            kept.comes_from_before();
        }
        kept.down = if kept.down.is_finite() { kept.down.clamp(0.0, 1.0) } else { 0.0 };
        let now = Instant::now();
        let mut page = Self {
            game,
            window,
            told,
            manual: Booklet::default(),
            book: 0,
            talk: if is_map { Talk::none() } else { Talk::open(guide.kept.with_file_name("ask")) },
            atlas: Atlas::open(),
            link,
            is_map,
            is_charted: guide.charts(),
            is_full: false,
            is_between: false,
            is_leaving: false,
            tries: Vec::new(),
            flaws: Vec::new(),
            trial: None,
            refused: None,
            listed_at: None,
            his_page: None,
            changes: guide.kept.parent().filter(|_| !is_map).map(mine::list).unwrap_or_default(),
            own: guide.kept.parent().filter(|_| !is_map).and_then(Change::on_trial).map(|change| Mine { change, is_ordered: false, from: None }),
            note: None,
            typed: Typed::default(),
            asked: None,
            guide,
            menu: Vec::new(),
            seen: Vec::new(),
            looked: now,
            wishes: VecDeque::new(),
            pressed: None,
            now: Now::default(),
            canvas: None,
            whole: None,
            sheets: Vec::new(),
            shape: (1200, 1357),
            answered: None,
            saved: kept.clone(),
            kept,
            screens: screens(),
            looked_at: now,
            changed: now,
            turned: now,
            room: RECT::default(),
            widens_left: false,
            is_loose: false,
            unit: 96,
            shown: false,
            stale: true,
            is_apart: false,
            picks: false,
            is_turned: true,
            listed: 0,
            list: None,
            downs: Default::default(),
            tall: 0,
            scrolls: None,
            crown_rows: 2,
            is_near: false,
            is_optional: false,
            column: 0,
            folds: Vec::new(),
            unfolded: Vec::new(),
            spots: Vec::new(),
            spots_file: std::env::var_os("PORTKIT_SPOTS"),
            over: None,
            held: None,
            notches: 0,
        };
        let first = page.guide.manual.there().next().map(|(_, booklet)| booklet);
        let shape = first.and_then(|booklet| booklet.shape().or_else(|| booklet.picture(0, 0).ok().map(|cover| (cover.width.max(1), cover.height.max(1)))));
        page.shape = shape.unwrap_or(page.shape);
        page.comes_here();
        page.takes_booklet();
        page
    }

    pub(crate) fn u(&self, of: i32) -> i32 {
        of * self.unit / 96
    }

    pub(crate) fn tab(&self) -> Tab {
        if self.is_optional {
            return Tab::Options;
        }
        let tabs = self.tabs();
        let first = if self.has_chart() { Tab::Map } else if self.guide.manual.has_pages() || tabs.len() < 2 { Tab::Manual } else { tabs[1] };
        self.kept.tab.filter(|tab| tabs.contains(tab)).unwrap_or(first)
    }

    pub(crate) fn turn_tab(&mut self, tab: Tab) {
        self.kept.open = true;
        self.kept.tab = Some(tab);
        self.is_optional = false;
        self.picks = false;
        self.touched();
    }

    fn hears(&mut self, asked: &Receiver<Ask>) -> bool {
        loop {
            match asked.try_recv() {
                Ok(Ask::Chapter(chapter)) => {
                    let Some((book, chapter)) = self.guide.manual.chapter(chapter) else { continue };
                    self.turn_tab(Tab::Manual);
                    self.opens(book);
                    self.act(Act::Chapter(chapter));
                }
                Ok(Ask::Question(text)) if self.tries_here() => self.tells(|answer| answer.said.push(text)),
                Ok(Ask::Question(text)) => self.asked = Some(text),
                Ok(Ask::Round(round)) if self.is_map => self.guide = round.guide,
                Ok(Ask::Round(round)) => self.begins(*round),
                Ok(Ask::Turn) => self.kept.open = !self.kept.open,
                Ok(Ask::Follow) => {
                    self.turn_tab(Tab::Manual);
                    self.act(Act::Follow);
                }
                Ok(Ask::End) | Err(TryRecvError::Disconnected) => return false,
                Err(TryRecvError::Empty) => return true,
            }
        }
    }

    fn begins(&mut self, Round { guide, trial, why }: Round) {
        let kept = std::mem::take(&mut self.guide.kept);
        self.guide = guide;
        self.guide.kept = kept;
        (self.is_between, self.is_leaving) = (true, false);
        let is_new = trial.as_ref().map(Scenario::title) != self.trial.as_ref().map(Scenario::title);
        if trial.is_some() && self.trial.is_none() {
            self.his_page = Some(self.kept.clone());
        }
        (self.trial, self.refused) = (trial, why);
        if let Some(mine) = self.his_page.take_if(|_| self.trial.is_none()) {
            self.kept = Kept { width: self.kept.width, detached: self.kept.detached, own: self.kept.own, ..mine };
        }
        self.takes_booklet();
        if is_new && self.trial.is_some() || self.refused.is_some() {
            self.turn_tab(Tab::Try);
            self.downs[Tab::Try as usize] = 0;
        }
        self.listed_at = None;
        self.own.iter_mut().for_each(|own| own.is_ordered = false);
        self.talk.renewed();
        self.stale = true;
    }

    fn leaves(&mut self, order: Order) {
        let mut told = self.told.order.lock().unwrap();
        if told.is_none() && !self.is_leaving && self.own.is_none() && !self.talk.is_changing() {
            *told = Some(order);
            self.is_leaving = true;
            self.wishes.clear();
        }
    }

    pub(crate) fn tries_here(&self) -> bool {
        self.trial.is_some() && !self.is_leaving && self.tab() == Tab::Try
    }

    fn tells(&mut self, change: impl FnOnce(&mut Answer)) {
        if let Some(trial) = &mut self.trial {
            let mut answer = trial.answer.clone();
            change(&mut answer);
            println!("the answer to {}: {answer:?}", trial.title());
            trial.told(answer, seen(self.game).map(|picture| smaller(picture, SEEN)));
        }
        self.stale = true;
    }

    fn lists(&mut self) {
        if !self.guide.runs() || self.listed_at.is_some_and(|at| at.elapsed() < LISTS) {
            return;
        }
        self.stale |= self.listed_at.replace(Instant::now()).is_none();
        let Some(player) = self.guide.kept.parent() else { return };
        let shown: Vec<_> = self.bar("Changes").iter().map(|item| item.label.as_str()).collect();
        let (tries, mut flaws) = Scenario::all(player, &shown);
        flaws.extend(self.refused.iter().map(|why| format!("stopped by itself: {why}")));
        if flaws != self.flaws {
            Scenario::complain(player, &flaws);
        }
        if tries != self.tries || flaws != self.flaws {
            flaws.iter().for_each(|flaw| eprintln!("try-out {flaw}"));
            (self.tries, self.flaws, self.stale) = (tries, flaws, true);
        }
    }

    pub(crate) fn here(&self) -> &str {
        match &self.now {
            _ if self.trial.is_some() => "Try-out. Your own game is saved",
            now if now.here.is_empty() && self.has_chart() => &now.spot.name,
            now => &now.here,
        }
    }

    fn reads(&mut self) {
        self.is_between &= !self.guide.runs();
        if self.talk.is_changing() || self.own.is_some() || self.is_leaving || self.is_between || self.looked.elapsed() < READS && self.pressed.is_none() {
            return;
        }
        self.looked = Instant::now();
        let menu = menu::read(self.told.menu.load(Ordering::Relaxed) as HMENU);
        if menu.is_empty() || menu == self.menu {
            self.seen.clear();
        } else if menu == self.seen {
            self.menu = menu;
            self.stale = true;
        } else {
            self.seen = menu;
        }
    }

    fn passes(&mut self) {
        let Some(&id) = self.wishes.front().filter(|_| !self.talk.is_changing() && self.own.is_none() && !self.is_leaving) else { return };
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        unsafe {
            if IsWindowEnabled(self.game) == 0 {
                return self.wishes.clear();
            }
            GetGUIThreadInfo(GetWindowThreadProcessId(self.game, null_mut()), &mut info);
            if info.flags & IN_A_MENU != 0 {
                PostMessageW(self.game, WM_CANCELMODE, 0, 0);
                return;
            }
            PostMessageW(self.game, WM_COMMAND, id as usize, 0);
        }
        println!("the plus page asks for {id}");
        self.wishes.pop_front();
    }

    fn heeds(&mut self) {
        if let Some(now) = self.guide.now(&self.now) {
            let is_elsewhere = now.spot != self.now.spot;
            self.now = now;
            self.stale = true;
            if is_elsewhere && self.kept.follows {
                self.go_there();
            }
        }
        if self.answered.is_some_and(|at| at.elapsed() >= ANSWERS) {
            self.answered = None;
            self.stale = true;
        }
        if self.pressed.is_some_and(|(_, at)| at.elapsed() >= PRESSES) {
            self.pressed = None;
            self.stale = true;
        }
    }

    fn listens(&mut self) {
        let typed = self.told.typed.lock().unwrap();
        if *typed != self.typed {
            self.typed = typed.clone();
            self.stale = true;
        }
        drop(typed);
        self.stale |= self.talk.look();
        if let Some((book, page)) = self.talk.turns(&self.guide.manual) {
            self.opens(book);
            self.turn_by_hand(page + 1);
        }
        let is_here = self.shown && self.tab() == Tab::Ask;
        self.stale |= is_here && std::mem::take(&mut self.talk.is_unread);
        if let Some(asked) = &self.asked {
            println!("the player asks: {asked}");
            self.downs[Tab::Ask as usize] = 0;
            self.stale = true;
        }
    }

    fn settles(&mut self) {
        let Some(own) = self.own.take() else { return };
        match own.change.why() {
            Some(_) => self.note = own.from.and(Some(NOT_DONE)),
            None if own.is_ordered || !self.guide.runs() => return self.own = Some(own),
            None => {
                own.change.taken();
                own.from.iter().for_each(|from| self.talk.put_back(from));
            }
        }
        self.changes = self.guide.kept.parent().map(mine::list).unwrap_or_default();
        self.stale = true;
    }

    fn puts_back(&mut self, which: usize) {
        let (Some(player), Some(one)) = (self.guide.kept.parent(), self.changes.get(which)) else { return };
        if self.own.is_some() || self.is_leaving || self.talk.is_changing() {
            return;
        }
        println!("the player's change goes: {}", one.asked);
        self.note = None;
        let done = if one.state == State::On {
            mine::without(player, which).map(|change| {
                *self.told.order.lock().unwrap() = Some(Order::Change(change.clone()));
                self.own = Some(Mine { change, is_ordered: true, from: Some(one.from.clone()) });
            })
        } else {
            mine::forget(player, which)
        };
        self.note = done.err().map(|why| {
            eprintln!("the player's change does not go: {why}");
            NOT_DONE
        });
        self.changes = mine::list(player);
        self.stale = true;
    }

    fn does(&mut self) {
        self.settles();
        if let Some(change) = if self.own.is_none() { self.talk.order() } else { None } {
            *self.told.order.lock().unwrap() = Some(Order::Change(change));
        }
        if self.guide.runs() && self.talk.runs() {
            self.changes = self.guide.kept.parent().map(mine::list).unwrap_or_default();
            self.stale = true;
        }
        if !self.talk.has_orders() || self.own.is_some() {
            return;
        }
        let (is_new, wish) = self.talk.step(&self.lines());
        self.stale |= is_new;
        if let Some(id) = wish.filter(|&id| id >= MINE) {
            self.puts_back((id - MINE) as usize);
        } else if let Some(id) = wish {
            self.wishes.push_back(id);
            self.pressed = Some((id, Instant::now()));
        }
    }

    fn passes_on(&mut self) {
        let Some(asked) = self.asked.take() else { return };
        let done = self.talk.news();
        let folder = self.talk.begin(&asked);
        self.stale = true;
        let now = &self.now;
        let (there, open) = (now.spot.page.map(|page| (now.spot.book, page)), (self.book, self.at()));
        let called = |(book, page): (usize, usize)| self.guide.manual.called(book, page);
        let mut pages: Vec<_> = there.into_iter().chain([open]).filter(|&page| called(page).is_some()).collect();
        pages.dedup();
        let map = now.map.page.map(|page| (now.map.book, page)).filter(|&page| called(page).is_some());
        let here = if now.here.is_empty() { &now.map.name } else { &now.here };
        let question = Question {
            asked,
            game: self.guide.name.clone(),
            place: self.trial.as_ref().map_or_else(|| here.clone(), |trial| format!("{here}, in a small test called \"{}\", not in the player's own game", trial.title())),
            screen: now.spot.name.clone(),
            stands: now.stands,
            screen_page: there.and_then(called),
            open_page: called(open),
            map_page: map.and_then(called),
            pages: pages.iter().filter_map(|&page| called(page)).collect(),
            keys: now.keys.iter().map(|[key, pad, what]| format!("{key}{}{pad} : {what}", if pad.is_empty() { "" } else { " or pad " })).collect(),
            help: now.cards.iter().map(|card| format!("{}\n{}", card.title, card.lines.join("\n"))).collect(),
            menu: self.lines().iter().map(|line| listed(line, &line.path.strip_prefix("Changes > ").map_or_else(String::new, |name| self.why(name)))).collect(),
            done,
            state: self.guide.state().into_iter().collect(),
        };
        let done = (|| {
            if let Some(picture) = seen(self.game) {
                game::keep_picture(&folder.join("picture.png"), &smaller(picture, SEEN))?;
            }
            let named = pages.iter().enumerate().map(|(at, &page)| (format!("page-{}.png", at + 1), page));
            for (name, (book, page)) in named.chain(map.map(|page| ("map.png".into(), page))) {
                let picture = self.guide.manual.0[book].picture(page, LEGIBLE)?;
                game::keep_picture(&folder.join(name), &smaller(picture, LEGIBLE))?;
            }
            let text = toml::to_string(&question).map_err(|why| why.to_string())?;
            game::write(&folder.join("question.toml"), text.as_bytes())
        })();
        if let Err(why) = done {
            self.talk.failed(&why);
        }
    }

    fn keep(&mut self, now: bool) {
        if self.trial.is_some() || self.kept == self.saved || !now && self.changed.elapsed() < SETTLED {
            return;
        }
        self.kept.stands_here(&self.screens);
        let done = toml::to_string(&self.kept).map_err(|e| e.to_string()).and_then(|text| game::write(&self.guide.kept, text.as_bytes()));
        if let Err(why) = done {
            eprintln!("the plus page does not remember: {why}");
        }
        self.saved = self.kept.clone();
    }

    pub(crate) fn shown_canvas(&self) -> Option<&Canvas> {
        self.canvas.as_ref()
    }

    pub(crate) fn above(&self) -> i32 {
        if self.has_chart() { self.crown_rows } else { 1 + i32::from(self.is_apart) }
    }

    pub(crate) fn heads(&self) -> i32 {
        let own = if self.tab() == Tab::Manual { self.shelf_rows() + if self.manual.pages() == 0 { 0 } else if self.has_list() { 1 } else { 2 } } else { 0 };
        self.u(HEAD) * (self.above() + own) + if self.tab() == Tab::Ask { self.talk.high } else { 0 }
    }

    pub(crate) fn body(&self) -> RECT {
        let (wide, high) = size_of_room(&self.room);
        RECT { left: self.beside_list(), top: self.heads(), right: wide, bottom: high }
    }

    pub(crate) fn view(&self) -> RECT {
        let (body, edge) = (self.body(), self.u(EDGE));
        let shelf = if self.tab() == Tab::Manual { self.shelf() } else { None };
        RECT { left: body.left + self.u(LANE), top: body.top + edge, right: body.right - self.u(LANE), bottom: shelf.unwrap_or(body.bottom) - edge }
    }

    pub(crate) fn wanted(&self, high: i32) -> i32 {
        self.needs().room(high, self.unit).wide
    }

    fn scrolled(&self) -> RECT {
        self.scrolls.unwrap_or_else(|| self.view())
    }

    fn most(&self) -> i32 {
        let more = if self.tab() == Tab::Manual { self.too_high() } else { self.tall - size_of_room(&self.scrolled()).1 };
        more.max(0)
    }

    pub(crate) fn top(&self) -> i32 {
        if self.tab() != Tab::Manual {
            let down = if self.typed.is_on && self.tries_here() { i32::MAX } else { self.downs[self.tab() as usize] };
            return down.clamp(0, self.most());
        }
        let high = self.most() + size_of_room(&self.view()).1;
        ((self.kept.down * high as f32).round() as i32).clamp(0, self.most())
    }

    fn slide(&mut self, to: i32) {
        let most = self.most();
        if self.tab() != Tab::Manual {
            self.downs[self.tab() as usize] = to.clamp(0, most);
            self.stale = true;
            return;
        }
        let high = most + size_of_room(&self.view()).1;
        self.kept.down = to.clamp(0, most) as f32 / high.max(1) as f32;
        self.touched();
    }

    pub(crate) fn touched(&mut self) {
        self.stale = true;
        self.changed = Instant::now();
    }

    pub(crate) fn is_larger(&self) -> bool {
        self.most() > 0
    }

    fn act(&mut self, act: Act) {
        self.told.wants.store(if act == Act::Write { TO_TEXT } else { TO_GAME }, Ordering::Relaxed);
        match act {
            Act::Write => unsafe {
                if GetForegroundWindow() != self.game {
                    SetForegroundWindow(self.game);
                }
            },
            Act::Tab(tab) => self.turn_tab(tab),
            Act::Do(id) => {
                self.wishes.push_back(id);
                self.pressed = Some((id, Instant::now()));
            }
            Act::Try(which) => {
                if let Some(scenario) = self.tries.get(which).cloned() {
                    self.leaves(Order::Try(scenario));
                }
            }
            Act::Back => self.leaves(Order::Back),
            Act::PutBack(which) => self.puts_back(which),
            Act::Answer(which) => {
                let answer = self.trial.as_ref().and_then(|trial| trial.card.answers.get(which)).cloned().unwrap_or_default();
                self.tells(|told| told.answer = answer);
            }
            Act::Fold(which) => {
                let Some(name) = self.folds.get(which).cloned() else { return };
                if self.unfolded.contains(&name) {
                    self.unfolded.retain(|open| *open != name);
                } else {
                    self.unfolded.push(name);
                }
            }
            Act::Next => self.turn_by_hand(self.kept.page + 1),
            Act::Before => self.turn_by_hand(self.kept.page - 1),
            Act::Follow => {
                self.kept.follows = true;
                self.answered = Some(Instant::now());
                self.go_there();
                println!("the manual follows the game");
            }
            Act::Size => {
                let page = size_of_room(&self.view()).0 * LARGER.0 / LARGER.1;
                let wide = if self.is_larger() { 0 } else { page + self.body().left + self.u(LANE * 2) };
                if self.is_loose {
                    self.widen(if wide > 0 { wide } else { self.natural(size_of_room(&self.room).1) });
                } else {
                    self.kept.width = wide * 96 / self.unit;
                }
            }
            Act::Detach => {
                self.kept.detached = !self.kept.detached;
                println!("the plus page stands {}", if self.kept.detached { "on its own" } else { "at the game window" });
            }
            Act::Book(which) => self.opens_by_hand(which),
            Act::Chapter(chapter) => {
                self.turn_by_hand(self.manual.page_of(chapter) + 1);
                self.picks = false;
            }
            Act::Chapters => self.picks = !self.picks,
            Act::Close => {
                self.kept.open = false;
                if self.is_map {
                    self.takes_map_out(false);
                } else {
                    println!("the plus page is closed");
                }
            }
            Act::Level(level) => self.kept.level = Some(level),
            Act::PartyLevel => self.kept.level = None,
            Act::Only(level) => {
                self.kept.only = level;
                self.downs[Tab::Journal as usize] = 0;
            }
            Act::Text(by) => self.kept.text = self.sized(by).unwrap_or(self.kept.text),
            Act::Usual => self.kept.text = USUAL,
            Act::Options => self.is_optional = !self.is_optional,
            Act::Dots => self.kept.dots = !self.kept.dots,
            Act::Reset => (self.kept.width, self.kept.own, self.kept.detached, self.kept.text) = (0, None, self.is_map, USUAL),
            Act::Square(x, y) if self.is_map => {
                if self.is_told(x, y) {
                    *self.link.opens.lock().unwrap() = Some((self.level_shown(), x, y));
                }
            }
            Act::Square(x, y) => self.reads_at(self.level_shown(), x, y),
            Act::Entry(number) if self.is_out() => *self.link.shows.lock().unwrap() = Some(number),
            Act::Entry(number) => self.shows_place(number),
            Act::MapOut(is_out) => self.takes_map_out(is_out),
            Act::Picture => self.saves_picture(),
            Act::Press(key) => {
                self.told.presses.lock().unwrap().push_back((key, None));
                println!("the plus page presses key {key}");
            }
            Act::Caster(who) => {
                self.atlas.caster = Some(who);
                self.downs[Tab::Spells as usize] = 0;
            }
            Act::Cast(which) => self.casts(which),
            Act::Line(_) | Act::Slide | Act::Roll | Act::Edge(_) | Act::Grip => {}
        }
        if matches!(act, Act::Tab(_) | Act::Level(_) | Act::PartyLevel | Act::Only(_)) {
            self.atlas.marked = None;
        }
        self.touched();
    }

    fn wheel(&mut self, by: i32, at: Size) {
        if by.signum() != self.notches.signum() {
            self.notches = 0;
        }
        self.notches += by;
        let notches = self.notches / WHEEL_DELTA as i32;
        self.notches -= notches * WHEEL_DELTA as i32;
        if notches == 0 {
            return;
        }
        if self.tab() != Tab::Manual {
            return self.slide(self.top() - notches * self.u(STEP));
        }
        if self.manual.pages() == 0 {
            return;
        }
        if self.picks || at.0 < self.body().left {
            self.listed -= notches * self.u(HEAD);
            self.stale = true;
            return;
        }
        let (top, most) = (self.top(), self.most());
        let step = size_of_room(&self.view()).1 / 6;
        if (notches < 0 && top < most) || (notches > 0 && top > 0) {
            self.slide(top - notches * step);
            self.turned = Instant::now();
        } else if self.turned.elapsed() >= TURNS {
            self.turned = Instant::now();
            let was = self.kept.page;
            self.turn_by_hand(if notches < 0 { was + 1 } else { was - 1 });
            if notches > 0 && self.kept.page != was {
                let _ = self.open_whole();
                self.slide(self.most());
            }
        }
    }

    fn spot(&self, at: Size) -> Option<Act> {
        let sides = self.sides(at);
        if sides != 0 {
            return Some(Act::Edge(sides));
        }
        self.spots.iter().rev().find(|(room, _)| inside(room, at)).map(|(_, act)| *act)
    }

    fn drag(&mut self, held: Held, at: Size) {
        match held.act {
            Act::Slide => self.slide(self.slider().pulled(at.1, held.from.1)),
            Act::Roll => {
                self.listed = self.list.map_or(0, |list| list.pulled(at.1, held.from.1));
                self.stale = true;
            }
            Act::Edge(_) | Act::Grip => self.pull(held, at),
            Act::Tab(Tab::Map) if self.has_chart() => self.pulls_map(at),
            _ => {}
        }
    }

    fn mouse(&mut self, message: u32, w: WPARAM, at: Size) {
        match message {
            WM_MOUSEMOVE => {
                if w & PRESSED == 0 {
                    self.lets_go();
                }
                if let Some(held) = self.held {
                    self.drag(held, at);
                }
                let over = self.held.map(|held| held.act).or_else(|| self.spot(at));
                let shape = match over {
                    Some(Act::Edge(sides)) => loose::shape(sides),
                    Some(Act::Slide | Act::Roll | Act::Grip | Act::Line(_)) | None => IDC_ARROW,
                    Some(Act::Square(x, y)) if !self.is_told(x, y) => IDC_ARROW,
                    Some(_) => IDC_HAND,
                };
                unsafe {
                    SetCursor(LoadCursorW(null_mut(), shape));
                    if self.spots_file.is_none() {
                        let mut leaves = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
                        TrackMouseEvent(&mut leaves);
                    }
                }
                self.stale |= over != self.over;
                self.over = over;
            }
            WM_LBUTTONDOWN => {
                self.rises();
                let Some(act) = self.spot(at) else { return };
                unsafe { SetCapture(self.window) };
                match act {
                    Act::Slide | Act::Roll => {
                        let slider = if act == Act::Roll { self.list } else { None }.unwrap_or_else(|| self.slider());
                        let held = Held { act, from: (0, slider.grip(at.1)), before: None };
                        self.held = Some(held);
                        self.drag(held, at);
                    }
                    _ => self.holds(act, at),
                }
                if !matches!(act, Act::Slide | Act::Roll | Act::Close | Act::Edge(_) | Act::Grip) {
                    self.act(act);
                }
            }
            WM_LBUTTONUP => {
                let is_closing = self.held.is_some_and(|held| held.act == Act::Close) && self.spot(at) == Some(Act::Close);
                self.lets_go();
                unsafe { ReleaseCapture() };
                if is_closing {
                    self.act(Act::Close);
                }
            }
            _ => {}
        }
    }

    fn answers(&mut self) {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            let at = (msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32);
            match msg.message {
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => self.mouse(msg.message, msg.wParam, at),
                WM_RBUTTONUP if self.has_chart() => self.act(Act::Options),
                WM_MOUSEWHEEL => {
                    let mut at = POINT { x: at.0, y: at.1 };
                    unsafe { ScreenToClient(self.window, &mut at) };
                    self.wheel((msg.wParam >> 16) as i16 as i32, (at.x, at.y));
                }
                LEFT_THE_PAGE => {
                    self.stale |= self.over.is_some();
                    self.over = None;
                }
                _ => {
                    unsafe { DispatchMessageW(&msg) };
                }
            }
        }
    }

    fn follow(&mut self) {
        self.heeds_screens();
        if !self.is_map && (self.shown || !self.kept.open) {
            self.link.is_placed.store(true, Ordering::Relaxed);
        }
        self.tells_room();
        let is_seen = self.kept.open && unsafe { IsWindowVisible(self.game) != 0 && IsIconic(self.game) == 0 };
        let was = (self.unit, self.is_loose, self.is_full);
        let room = is_seen.then(|| self.place()).flatten().filter(|room| room.bottom - room.top > self.u(HEAD) * 3);
        if is_seen || !self.kept.open {
            self.told.open.store(room.is_some(), Ordering::Relaxed);
        }
        let Some(room) = room else {
            if std::mem::take(&mut self.shown) {
                unsafe { ShowWindow(self.window, SW_HIDE) };
                self.lets_go();
                self.over = None;
            }
            return;
        };
        let moved = (room.left, room.top) != (self.room.left, self.room.top);
        let sized = size_of_room(&room) != size_of_room(&self.room);
        self.room = room;
        if sized || was != (self.unit, self.is_loose, self.is_full) {
            self.stale = true;
            self.draw();
        }
        let over = self.over_the_game();
        if self.shown && !moved && !sized && over == self.window {
            return;
        }
        let is_topmost = unsafe { GetWindowLongPtrW(over, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0;
        let after = if over.is_null() || is_topmost { HWND_TOP } else { over };
        let how = SWP_NOACTIVATE | SWP_SHOWWINDOW | if over == self.window { SWP_NOZORDER } else { 0 };
        let (wide, high) = size_of_room(&room);
        unsafe { SetWindowPos(self.window, after, room.left, room.top, wide, high, how) };
        if !std::mem::replace(&mut self.shown, true) {
            println!("the plus page stands at {},{} {wide}x{high}, the manual at picture {} of {}", room.left, room.top, self.kept.page, self.manual.pages());
        }
    }

    pub(crate) fn lane_at(&self, room: &RECT) -> RECT {
        let left = room.right + self.u(2);
        RECT { left, right: left + self.u(LANE - EDGE), ..*room }
    }

    fn slider(&self) -> Slider {
        Slider { lane: self.lane_at(&self.scrolled()), at: self.top(), most: self.most() }
    }

    pub(crate) fn draw_slider(&mut self, canvas: &Canvas, slider: &Slider, act: Act) {
        canvas.fill(slider.thumb(), if self.over == Some(act) { INK } else { QUIET });
        self.spots.push((slider.lane, act));
    }

    pub(crate) fn draw_thumb(&mut self, canvas: &Canvas) {
        if self.most() > 0 {
            self.draw_slider(canvas, &self.slider(), Act::Slide);
        }
    }

    fn draw(&mut self) {
        let size = size_of_room(&self.room);
        if !self.stale || size.0 <= 0 || size.1 <= 0 {
            return;
        }
        self.stale = false;
        let mut canvas = match self.canvas.take() {
            Some(canvas) if canvas.size == size => canvas,
            _ => {
                let Some(canvas) = Canvas::new(size) else { return };
                canvas
            }
        };
        unsafe { SetWindowLongPtrW(self.window, GWLP_USERDATA, canvas.dc as isize) };
        self.spots.clear();
        self.scrolls = None;
        let all = RECT { left: 0, top: 0, right: size.0, bottom: size.1 };
        canvas.fill(all, DARK);
        let crown = self.has_chart().then(|| self.crown(&canvas, size.0));
        let row = self.tab_row(&canvas, size.0);
        self.is_apart = row.here + row.part > row.free;
        self.crown_rows = crown.as_ref().map_or(self.crown_rows, |crown| crown.rows);
        match self.tab() {
            Tab::Manual => self.draw_manual(&mut canvas),
            Tab::Ask => self.draw_ask(&canvas),
            Tab::Map if self.is_out() && !self.is_map => self.draw_gone(&canvas),
            Tab::Map if self.has_chart() => {
                self.draw_map(&canvas);
                self.tips(&canvas);
            }
            Tab::Party if self.has_chart() => self.draw_party(&canvas),
            Tab::Journal if self.has_chart() => self.draw_journal(&canvas),
            _ => self.draw_rows(&canvas),
        }
        match crown {
            Some(crown) => self.draw_crown(&canvas, size.0, &crown),
            None => self.draw_tabs(&canvas, size.0, &row),
        }
        if !self.is_loose {
            let (edge, side) = if self.widens_left { (RECT { right: self.u(EDGE), ..all }, loose::LEFT) } else { (RECT { left: size.0 - self.u(EDGE), ..all }, loose::RIGHT) };
            self.spots.push((RECT { top: self.u(HEAD), ..edge }, Act::Edge(side)));
        }
        self.canvas = Some(canvas);
        unsafe { InvalidateRect(self.window, null(), 0) };
        if let Some(file) = self.spots_file.clone().map(|mut file| {
            file.push(if self.is_map { ".map" } else { "" });
            file
        }) {
            let told: String = self.spots.iter().map(|(room, act)| format!("{} {} {} {} {act:?}\n", room.left, room.top, room.right, room.bottom)).collect();
            let _ = std::fs::write(file, told);
        }
    }

    pub(crate) fn button(&mut self, canvas: &Canvas, room: RECT, text: &str, act: Act, letters: i32) {
        let gap = self.u(4);
        let face = RECT { left: room.left + gap, top: room.top + gap, right: room.right - gap, bottom: room.bottom - gap };
        canvas.fill(face, if self.over == Some(act) { QUIET } else { LIT });
        canvas.write(text, face, (letters, FW_NORMAL), if self.over == Some(act) { PAPER } else { INK }, MIDDLE);
        self.spots.push((room, act));
    }

    pub(crate) fn is_unread(&self, tab: Tab) -> bool {
        tab == Tab::Spells && self.casting().is_some() || tab == Tab::Ask && self.talk.is_unread || tab == Tab::Changes && self.changes.iter().any(|one| one.state == State::Off) || tab == Tab::Try && self.tries.iter().any(|scenario| scenario.answer == Answer::default())
    }

    fn part(&self) -> Option<&'static str> {
        (!self.is_full).then_some(if self.kept.detached { "Attach" } else { "Detach" })
    }

    fn tab_row(&self, canvas: &Canvas, wide: i32) -> TabRow {
        let (tabs, end) = (self.tabs(), wide - self.u(HEAD));
        let (mut letters, mut gap) = (self.u(16), self.u(24));
        let across = |letters: i32, gap: i32| tabs.iter().map(|tab| canvas.width(tab.name(), (letters, FW_SEMIBOLD)) + gap).sum::<i32>();
        while letters > self.u(9) && across(letters, gap) > end {
            (letters, gap) = (letters - 1, (gap - self.u(2)).max(self.u(6)));
        }
        let here = if self.here().is_empty() { 0 } else { canvas.width(self.here(), (self.u(16), FW_NORMAL)) + self.u(24) };
        let part = self.part().map_or(0, |text| canvas.width(text, (self.u(15), FW_NORMAL)) + self.u(24));
        TabRow { free: end - across(letters, gap), tabs, letters, gap, here, part }
    }

    fn draw_tabs(&mut self, canvas: &Canvas, wide: i32, row: &TabRow) {
        let (head, now) = (self.u(HEAD), self.tab());
        let &TabRow { letters, gap, here, part, .. } = row;
        let above = RECT { left: 0, top: 0, right: wide, bottom: head * self.above() };
        canvas.fill(above, PAPER);
        self.spots.push((above, Act::Grip));
        let end = RECT { left: wide - head, top: 0, right: wide, bottom: head };
        self.button(canvas, end, "\u{2715}", Act::Close, self.u(16));
        let line = if self.is_apart { RECT { left: self.u(LANE), top: head, right: wide, bottom: head * 2 } } else { RECT { right: end.left, ..end } };
        let own = RECT { left: line.right - part, ..line };
        if let Some(text) = self.part() {
            self.button(canvas, own, text, Act::Detach, self.u(15));
        }
        let place = RECT { left: if self.is_apart { line.left } else { own.left - here }, right: own.left - if part > 0 { 0 } else { self.u(EDGE) }, ..line };
        canvas.write(self.here(), place, (self.u(16), FW_NORMAL), if self.trial.is_some() { OWN } else { INK }, LEFT);
        let mut left = 0;
        for &tab in &row.tabs {
            let room = RECT { left, top: 0, right: left + canvas.width(tab.name(), (letters, FW_SEMIBOLD)) + gap, bottom: head };
            let act = Act::Tab(tab);
            let is_unread = self.is_unread(tab);
            let (paper, ink) = if tab == now { (DARK, INK) } else if self.over == Some(act) { (LIT, INK) } else { (PAPER, if is_unread { OWN } else { QUIET }) };
            canvas.fill(room, paper);
            if tab == now {
                canvas.fill(RECT { bottom: self.u(3), ..room }, FOLLOWED);
            }
            canvas.write(tab.name(), room, (letters, FW_SEMIBOLD), ink, MIDDLE);
            self.spots.push((room, act));
            left = room.right;
        }
    }
}

#[cfg(test)]
#[path = "proof.rs"]
mod proof;
