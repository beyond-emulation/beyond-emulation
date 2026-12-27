use crate::canvas::Canvas;
use crate::fine::{Point, Shapes, Size};
use crate::gl::{Context, RENDERER};
use crate::laid::{colour, full, Laid};
use crate::plain::Tables;
use crate::plan::Plan;
use crate::scene::{Scene, TOP};
use crate::stage::{Maker, Moment, Stage, Top};
use session::Picture;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromWindow, DEVMODEW, ENUM_CURRENT_SETTINGS, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetCurrentThread, GetPriorityClass, NORMAL_PRIORITY_CLASS, SetPriorityClass, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const USUAL: f64 = 60.0;
const LOGGED: usize = 4000;
const REST: Duration = Duration::from_millis(50);
const TOO_SOON: f64 = 0.6;
const PHASE: f64 = 0.1;
const DRIFT: f64 = 0.002;
const STRAY: f64 = 0.02;
const PAST: f64 = 0.3;
const LOOKED: f64 = 2000.0;

#[derive(Clone, Copy, Default, Debug)]
pub struct Shown {
    pub at: f64,
    pub game: f64,
    pub step: u64,
    pub share: f64,
    pub list: f64,
    pub cost: f64,
    pub late: f64,
    pub faces: usize,
}

#[derive(Default)]
struct Hand {
    on: bool,
    ready: bool,
    closed: bool,
    size: (i32, i32),
    why: Option<String>,
    who: String,
    each: f64,
    count: u64,
    late: u64,
    log: VecDeque<Shown>,
    ask: bool,
    picture: Option<Picture>,
    over: Option<Arc<Picture>>,
}

struct Own {
    child: usize,
    parent: isize,
    place: [i32; 4],
    seen: bool,
    thread: Option<JoinHandle<()>>,
}

pub struct View {
    pub stage: Arc<Stage>,
    hand: Arc<Mutex<Hand>>,
    own: Mutex<Option<Own>>,
}

#[cfg(feature = "live")]
impl session::Live for View {
    fn ready(&self) -> bool {
        View::ready(self)
    }

    fn show(&self, window: isize, place: [i32; 4], over: Option<&Arc<Picture>>) -> bool {
        View::show(self, window, place, over)
    }

    fn hide(&self) {
        View::hide(self)
    }

    fn seen(&self) -> Option<Picture> {
        self.picture()
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|broken| broken.into_inner())
}

static REPAINT: AtomicU64 = AtomicU64::new(0);

unsafe extern "system" fn picture_window(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let result = DefWindowProcW(hwnd, message, w, l);
    if matches!(message, WM_PAINT | WM_SHOWWINDOW | WM_SIZE) {
        REPAINT.fetch_add(1, Ordering::Relaxed);
    }
    result
}

fn child_of(parent: isize, [left, top, width, height]: [i32; 4]) -> Result<usize, String> {
    let class: Vec<u16> = "PortKitPicture".encode_utf16().chain([0]).collect();
    unsafe {
        let instance = GetModuleHandleW(null());
        let kind = WNDCLASSW { style: CS_OWNDC, hInstance: instance, lpfnWndProc: Some(picture_window), lpszClassName: class.as_ptr(), ..Default::default() };
        RegisterClassW(&kind);
        let child = CreateWindowExW(WS_EX_NOPARENTNOTIFY, class.as_ptr(), null(), WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS, left, top, width, height, parent as HWND, null_mut(), instance, null());
        if child.is_null() { Err(format!("no window for the picture: {}", std::io::Error::last_os_error())) } else { Ok(child as usize) }
    }
}

impl View {
    pub fn new(stage: Arc<Stage>) -> View {
        View { stage, hand: Arc::default(), own: Mutex::default() }
    }

    pub fn ready(&self) -> bool {
        let hand = lock(&self.hand);
        hand.on && hand.ready
    }

    pub fn show(&self, window: isize, place: [i32; 4], over: Option<&Arc<Picture>>) -> bool {
        if place[2] <= 0 || place[3] <= 0 {
            return false;
        }
        let mut own = lock(&self.own);
        if own.as_ref().is_some_and(|own| own.parent != window) {
            return false;
        }
        if own.is_none() {
            let child = match child_of(window, place) {
                Ok(child) => child,
                Err(why) => {
                    lock(&self.hand).why = Some(why);
                    return false;
                }
            };
            let (stage, hand) = (self.stage.clone(), self.hand.clone());
            let run = move || {
                let done = catch_unwind(AssertUnwindSafe(|| run(&stage, &hand, child)));
                if let Err(why) = done.unwrap_or_else(|_| Err("a fault in the live view".into())) {
                    let mut hand = lock(&hand);
                    (hand.why, hand.ready) = (Some(why), false);
                }
            };
            let thread = std::thread::Builder::new().name("live picture".into()).spawn(run).ok();
            *own = Some(Own { child, parent: window, place, seen: false, thread });
        }
        let Some(own) = own.as_mut() else { return false };
        if own.place != place {
            own.place = place;
            unsafe { SetWindowPos(own.child as HWND, null_mut(), place[0], place[1], place[2], place[3], SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS) };
        }
        let mut hand = lock(&self.hand);
        if hand.why.is_some() || hand.closed {
            return false;
        }
        hand.size = (place[2], place[3]);
        hand.over = over.cloned();
        let fresh = !std::mem::replace(&mut hand.on, true);
        let ready = hand.ready;
        drop(hand);
        if fresh {
            self.stage.wake();
        }
        if ready && !own.seen {
            own.seen = true;
            unsafe { ShowWindow(own.child as HWND, SW_SHOWNA) };
        }
        ready
    }

    pub fn hide(&self) {
        let mut own = lock(&self.own);
        let mut hand = lock(&self.hand);
        (hand.on, hand.ready) = (false, false);
        let closed = hand.closed;
        drop(hand);
        if let Some(own) = own.as_mut().filter(|own| own.seen) {
            own.seen = false;
            unsafe { ShowWindow(own.child as HWND, SW_HIDE) };
        }
        if let Some(own) = own.take_if(|own| closed && own.thread.is_none()) {
            unsafe { DestroyWindow(own.child as HWND) };
        }
    }

    pub fn close(&self) {
        lock(&self.hand).closed = true;
        self.stage.wake();
        let thread = lock(&self.own).as_mut().and_then(|own| own.thread.take());
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    pub fn log(&self) -> Vec<Shown> {
        lock(&self.hand).log.iter().copied().collect()
    }

    pub fn picture(&self) -> Option<Picture> {
        lock(&self.hand).ask = true;
        self.stage.wake();
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(2) {
            if let Some(picture) = lock(&self.hand).picture.take() {
                return Some(picture);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    }

    pub fn told(&self) -> String {
        let hand = lock(&self.hand);
        if let Some(why) = &hand.why {
            return format!("drawn at the steps of the game: {why}");
        }
        if hand.count == 0 {
            return "drawn at the steps of the game".into();
        }
        let count = hand.log.len().max(1) as f64;
        let sum = |part: fn(&Shown) -> f64| hand.log.iter().map(part).sum::<f64>() / count;
        let mut gaps: Vec<f64> = hand.log.iter().zip(hand.log.iter().skip(1)).map(|(one, next)| next.at - one.at).collect();
        gaps.sort_by(f64::total_cmp);
        let most = gaps.get(gaps.len() * 99 / 100).copied().unwrap_or(0.0);
        let rate = 1000.0 * gaps.len() as f64 / gaps.iter().sum::<f64>().max(1.0);
        format!("{} pictures at {} x {} on {}, a refresh every {:.2} ms, {rate:.0} a second, 99 of 100 within {most:.1} ms, {:.1} ms each ({:.1} for the list), {} waited for a step", hand.count, hand.size.0, hand.size.1, hand.who, hand.each, sum(|one| one.cost), sum(|one| one.list), hand.late)
    }
}

struct Beat {
    at: f64,
    each: f64,
    usual: f64,
    looked: f64,
}

fn refresh(window: usize) -> f64 {
    let rate = unsafe {
        let mut screen: MONITORINFOEXW = std::mem::zeroed();
        screen.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..std::mem::zeroed() };
        let known = GetMonitorInfoW(MonitorFromWindow(window as HWND, MONITOR_DEFAULTTONEAREST), (&raw mut screen).cast()) != 0
            && EnumDisplaySettingsW(screen.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) != 0;
        if known { mode.dmDisplayFrequency as f64 } else { 0.0 }
    };
    1000.0 / if (24.0..=1000.0).contains(&rate) { rate } else { USUAL }
}

impl Beat {
    fn new(window: usize) -> Beat {
        let usual = refresh(window);
        Beat { at: 0.0, each: usual, usual, looked: 0.0 }
    }

    fn look(&mut self, window: usize, now: f64) {
        if now < self.looked + LOOKED {
            return;
        }
        self.looked = now;
        let usual = refresh(window);
        if usual != self.usual {
            (self.usual, self.each) = (usual, usual);
        }
    }

    fn passed(&mut self, now: f64) {
        let count = ((now - self.at) / self.each).round().max(1.0);
        let off = now - (self.at + count * self.each);
        if off.abs() > self.each || count > 20.0 {
            self.at = now;
            return;
        }
        self.at = now - off * (1.0 - PHASE);
        self.each = (self.each + off / count * DRIFT).clamp(self.usual * (1.0 - STRAY), self.usual * (1.0 + STRAY));
    }

    fn next(&self, now: f64) -> f64 {
        self.at + ((now - self.at) / self.each - PAST).ceil().max(1.0) * self.each
    }
}

#[derive(Default)]
struct Desk {
    maker: Maker,
    scene: Scene,
    shapes: Shapes,
    points: Vec<Point>,
    tables: Tables,
    dots: Vec<u8>,
    laid: Laid,
    tops: Vec<Arc<Top>>,
    colours: Arc<Vec<[u8; 3]>>,
    over: Option<Arc<Picture>>,
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    step: u64,
    share: f64,
    looks: u64,
    repaint: u64,
    size: (i32, i32),
    over: usize,
}

impl Desk {
    fn lay(&mut self, plan: &Plan, tops: Vec<Arc<Top>>, colours: &Arc<Vec<[u8; 3]>>) -> bool {
        let same = self.tops.len() == tops.len() && self.tops.iter().zip(&tops).all(|(a, b)| Arc::ptr_eq(a, b)) && Arc::ptr_eq(&self.colours, colours);
        if !same {
            let full: Vec<[u8; 3]> = colours.iter().map(|one| full(*one)).collect();
            let all: Vec<&Top> = tops.iter().map(|top| &**top).collect();
            self.laid.plain(&all, &full, plan.dots, 1);
            (self.tops, self.colours) = (tops, colours.clone());
        }
        !same
    }

    fn old_look(&mut self, plan: &Plan, tops: Vec<Arc<Top>>, colours: &Arc<Vec<[u8; 3]>>) {
        self.dots.clear();
        self.dots.resize(plan.dots.0 * plan.dots.1, 0);
        self.tables.draw(&self.scene, plan, &mut self.dots);
        let full: Vec<u32> = colours.iter().map(|one| 0xFF00_0000 | colour(full(*one))).collect();
        (self.laid.width, self.laid.height) = plan.dots;
        self.laid.pixels.clear();
        self.laid.pixels.extend(self.dots.iter().map(|dot| full[*dot as usize]));
        for top in &tops {
            for ((to, dot), mark) in self.laid.pixels.iter_mut().zip(&top.dots).zip(&top.marks) {
                if *mark == TOP {
                    *to = full[*dot as usize];
                }
            }
        }
        self.tops.clear();
    }
}

#[derive(Default)]
struct Rank {
    raised: bool,
}

impl Rank {
    fn hold(&mut self, on: bool) {
        if self.raised == on {
            return;
        }
        let (from, to) = if on { (NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS) } else { (ABOVE_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS) };
        let done = unsafe { GetPriorityClass(GetCurrentProcess()) == from && SetPriorityClass(GetCurrentProcess(), to) != 0 };
        self.raised = on && done;
    }
}

impl Drop for Rank {
    fn drop(&mut self) {
        self.hold(false);
    }
}

fn game_time(moment: &Moment) -> f64 {
    match &moment.before {
        Some(before) => before.time + (moment.last.time - before.time) * moment.share,
        None => moment.last.time + moment.late,
    }
}

fn run(stage: &Stage, hand: &Mutex<Hand>, child: usize) -> Result<(), String> {
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut rank = Rank::default();
    rank.hold(true);
    let context = Context::new(child as HWND)?;
    let gl = &context.gl;
    let mut canvas = Canvas::new(gl)?;
    context.every(1);
    lock(hand).who = gl.text(RENDERER);
    let plan = &stage.plan;
    let (mut desk, mut beat, mut drawn) = (Desk::default(), Beat::new(child), None);
    loop {
        let (on, size, ask, painted) = {
            let hand = lock(hand);
            if hand.closed {
                return Ok(());
            }
            (hand.on, hand.size, hand.ask, hand.over.clone())
        };
        rank.hold(on);
        beat.look(child, stage.real(Instant::now()));
        let state = stage.state();
        let when = beat.next(stage.real(Instant::now()));
        let ready = on && size.0 > 0 && size.1 > 0 && state.colours.len() == 256;
        let Some((moment, top)) = stage.moment(&state, when).filter(|_| ready).and_then(|moment| moment.top.clone().map(|top| (moment, top))) else {
            drawn = None;
            drop(stage.wait(state, REST));
            continue;
        };
        let key = Key {
            step: moment.last.number,
            share: moment.share,
            looks: state.looks,
            repaint: REPAINT.load(Ordering::Relaxed),
            size,
            over: painted.as_ref().map_or(0, |over| Arc::as_ptr(over) as usize),
        };
        if drawn == Some(key) && !ask {
            drop(stage.wait(state, Duration::from_secs_f64(beat.each / 1000.0)));
            continue;
        }
        let (colours, over, sharp) = (state.colours.clone(), state.over.clone(), state.sharp);
        drop(state);
        let begun = Instant::now();
        let tops: Vec<Arc<Top>> = [Some(top), over].into_iter().flatten().collect();
        desk.maker.scene(stage, &moment, &mut desk.scene)?;
        let list = begun.elapsed().as_secs_f64() * 1000.0;
        canvas.fit(gl, size)?;
        let all = Size { width: size.0 as usize, height: size.1 as usize, lines: 1 };
        let rows = [plan.ground_rows[0], plan.ground_rows[1] + 1].map(|row| row as f32 * size.1 as f32 / plan.dots.1 as f32);
        if sharp {
            let full: Vec<[u8; 3]> = colours.iter().map(|one| full(*one)).collect();
            if desk.lay(plan, tops, &colours) {
                canvas.lay(gl, &desk.laid.pixels, plan.dots);
                let inner = desk.tops.iter().find_map(|top| top.inner.as_ref());
                canvas.mount(gl, inner.map_or(&[], |inner| &inner.points), &full);
            }
            desk.shapes.take(&desk.scene, plan, all);
            desk.shapes.spread(&full, plan.ground_colour, all, rows, &mut desk.points);
        } else {
            desk.old_look(plan, tops, &colours);
            canvas.lay(gl, &desk.laid.pixels, plan.dots);
            canvas.mount(gl, &[], &[]);
            desk.points.clear();
        }
        if desk.over.as_ref().map(Arc::as_ptr) != painted.as_ref().map(Arc::as_ptr) {
            canvas.cover(gl, painted.as_deref());
            desk.over = painted;
        }
        canvas.draw(gl, &desk.points, [rows[0].floor() as i32, rows[1].ceil() as i32], plan.dots);
        canvas.out(gl);
        let picture = ask.then(|| canvas.read(gl)).map(|(width, height, pixels)| Picture { width, height, pixels });
        gl.Finish();
        let cost = begun.elapsed().as_secs_f64() * 1000.0;
        context.show();
        gl.Finish();
        let mut now = stage.real(Instant::now());
        if now < beat.at + beat.each * TOO_SOON {
            std::thread::sleep(Duration::from_secs_f64((beat.at + beat.each - now) / 1000.0));
            now = stage.real(Instant::now());
        }
        beat.passed(now);
        drawn = Some(key);
        let mut hand = lock(hand);
        hand.ready = hand.on;
        hand.each = beat.each;
        hand.count += 1;
        hand.late += (moment.late > 0.0) as u64;
        if hand.log.len() == LOGGED {
            hand.log.pop_front();
        }
        hand.log.push_back(Shown { at: now, game: game_time(&moment), step: moment.last.number, share: moment.share, list, cost, late: moment.late, faces: desk.scene.faces.len() });
        if let Some(picture) = picture {
            (hand.picture, hand.ask) = (Some(picture), false);
        }
    }
}
