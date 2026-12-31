use crate::clock::{Busy, DRAWING, FOLLOWING, LAYING, SHARP, SHRINKING, SIGN};
use crate::easel::{Easel, Plan};
use crate::input::{self, Controls, Input};
use crate::shrink::Shrunk;
use crate::Config;
use session::{Layout, Live, Picture, Session};
use std::collections::BTreeMap;
use std::ops::Range;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::StationsAndDesktops::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(crate) mod again;
mod menu;
mod placement;
mod sign;
mod strip;
pub(crate) use placement::Placement;
pub use sign::Signs;

type Size = (usize, usize);

#[derive(Default)]
pub struct Frame {
    pub picture: Picture,
    layout: Layout,
    pub ms: u64,
    pub offered: Option<Instant>,
    finer: usize,
    rows: Range<usize>,
    live: Option<Arc<dyn Live>>,
    over: Option<Arc<Picture>>,
}

impl Frame {
    pub fn is_whole(&self) -> bool {
        self.rows == (0..self.picture.height)
    }
}

#[derive(Default)]
struct Painted {
    now: Picture,
    seen: Picture,
    scale: Size,
    whole: Option<Arc<Picture>>,
}

impl Painted {
    fn take(&mut self, s: &mut Session, scale: Size) -> Option<Arc<Picture>> {
        if !s.painted((1, 1), &mut self.now) {
            self.whole = None;
        } else if self.whole.is_none() || self.now != self.seen || self.scale != scale {
            let mut whole = Picture::default();
            s.painted(scale, &mut whole);
            self.whole = Some(Arc::new(whole));
            self.scale = scale;
            std::mem::swap(&mut self.now, &mut self.seen);
        }
        self.whole.clone()
    }
}

struct Exchange {
    size: Size,
    frame: Frame,
    fresh: bool,
    ms: u64,
}

pub struct Screen(Mutex<Exchange>, Mutex<Painted>);

impl Screen {
    pub fn new(size: Size) -> Self {
        let exchange = Exchange {
            size,
            frame: Frame::default(),
            fresh: false,
            ms: 0,
        };
        Self(Mutex::new(exchange), Mutex::default())
    }

    pub fn offer(&self, s: &mut Session, cfg: &Config, (frame, easel): (&mut Frame, &mut Easel), ms: u64, busy: &mut Busy) {
        let Ok(shared) = self.0.try_lock() else { return };
        let size = shared.size;
        drop(shared);
        if size.0 == 0 || size.1 == 0 {
            return easel.forget();
        }
        let since = Instant::now();
        let finer = s.finer();
        busy.add(SHARP, since);
        let mut layout = s.layout();
        if layout.game.0 == 0 || layout.game.1 == 0 {
            return;
        }
        let lines = cfg.scanlines(layout);
        layout.game.1 /= lines;
        let (_, scale) = fit(layout, size, cfg);
        let near = |scale: usize| (scale + finer / 2) / finer * finer;
        let scale = (near(scale.0).max(finer), near(scale.1).max(finer));
        let live = s.live();
        let is_live = live.as_ref().is_some_and(|live| live.ready());
        let since = Instant::now();
        let mut rows = 0..layout.dots().1;
        if finer > 1 && !is_live {
            rows = easel.rows(s, Plan { layout, scale, size });
            busy.add(SIGN, since);
        } else {
            easel.forget();
        }
        if rows.is_empty() {
            if let Ok(mut shared) = self.0.try_lock() {
                shared.ms = ms;
            }
            return;
        }
        let since = Instant::now();
        (frame.live, frame.over) = (live, None);
        if is_live {
            frame.picture = Picture::default();
            frame.over = self.1.lock().unwrap().take(s, scale);
        } else {
            let vertical = if lines > 1 && scale.1 % (lines * finer) == 0 { scale.1 / lines } else { scale.1 };
            s.picture((scale.0, vertical), &mut frame.picture);
        }
        frame.rows = if lines > 1 || is_live { 0..frame.picture.height } else { rows.start * scale.1..rows.end * scale.1 };
        (frame.layout, frame.finer, frame.ms, frame.offered) = (layout, finer, ms, Some(since));
        busy.add(LAYING, since);
        let Ok(mut shared) = self.0.try_lock() else { return easel.forget() };
        if shared.fresh {
            let unseen = &shared.frame;
            let is_alike = (unseen.picture.width, unseen.picture.height) == (frame.picture.width, frame.picture.height);
            frame.rows = if is_alike { frame.rows.start.min(unseen.rows.start)..frame.rows.end.max(unseen.rows.end) } else { 0..frame.picture.height };
        }
        std::mem::swap(frame, &mut shared.frame);
        (shared.fresh, shared.ms) = (true, ms);
    }

    pub fn take(&self, size: Size, frame: &mut Frame) -> (bool, u64) {
        let mut shared = self.0.lock().unwrap();
        shared.size = size;
        if size.0 == 0 || size.1 == 0 {
            return (false, shared.ms);
        }
        let is_new = std::mem::take(&mut shared.fresh);
        if is_new {
            std::mem::swap(frame, &mut shared.frame);
        }
        (is_new, shared.ms)
    }
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn fit(layout: Layout, (w, h): Size, cfg: &Config) -> (RECT, Size) {
    let (x, y) = layout.dots();
    let (a, b) = (layout.game.1 * cfg.aspect[0], layout.game.0 * cfg.aspect[1]);
    let d = gcd(a, b);
    let (sx, sy) = (a / d, b / d);
    let (wide, high) = (x * sx, y * sy);
    let times = (w / wide).min(h / high);
    let (width, height) = if !cfg.smooth() && times > 0 {
        (wide * times, high * times)
    } else if w * high <= h * wide {
        (w, (w * high + wide / 2) / wide)
    } else {
        ((h * wide + high / 2) / high, h)
    };
    let (left, top) = (((w - width) / 2) as i32, ((h - height) / 2) as i32);
    let rect = RECT {
        left,
        top,
        right: left + width as i32,
        bottom: top + height as i32,
    };
    let scale = if cfg.smooth() && (width % x != 0 || height % y != 0) {
        ((width.saturating_sub(1) / x).max(1), (height.saturating_sub(1) / y).max(1))
    } else {
        ((width / x).max(1), (height / y).max(1))
    };
    (rect, scale)
}

static STALE: AtomicBool = AtomicBool::new(true);
static MENU: AtomicBool = AtomicBool::new(false);
static BEHIND: AtomicBool = AtomicBool::new(false);
static WOKE: AtomicU32 = AtomicU32::new(0);
static WAKES: AtomicBool = AtomicBool::new(false);

const PATIENCE: u32 = 300;

fn is_ours(hwnd: HWND) -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut process) != 0 && process == GetCurrentProcessId() }
}

pub fn is_away() -> bool {
    MENU.load(Ordering::Acquire) || BEHIND.load(Ordering::Acquire) && unsafe {
        let front = GetForegroundWindow();
        if front.is_null() { GetTickCount().wrapping_sub(WOKE.load(Ordering::Acquire)) > PATIENCE } else { !is_ours(front) }
    }
}

const HEAL: Duration = Duration::from_secs(1);
const BLUR: u32 = WM_APP + 1;
const ACTION: u32 = WM_APP + 2;
const WHEEL_UP: usize = 3;
const WHEEL_DOWN: usize = 4;

pub fn hidden() -> bool {
    let mut name = [0u16; 256];
    let mut bytes = 0;
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId());
        if GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            size_of_val(&name) as u32,
            &mut bytes,
        ) == 0
        {
            return false;
        }
    }
    String::from_utf16_lossy(&name).starts_with("hidden_")
}

unsafe fn close_pressed(hwnd: HWND) -> bool {
    GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0
}

unsafe fn cancel_press(hwnd: HWND) {
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    if GetCapture() == hwnd {
        ReleaseCapture();
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            0
        }
        WM_COMMAND => {
            PostMessageW(hwnd, ACTION, w, l);
            0
        }
        WM_CLOSE => {
            PostQuitMessage(0);
            0
        }
        WM_NCLBUTTONDOWN if w == HTCLOSE as usize => {
            SetCapture(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 1);
            0
        }
        WM_LBUTTONUP | WM_NCLBUTTONUP if close_pressed(hwnd) => {
            let mut at = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
            if message == WM_LBUTTONUP {
                ClientToScreen(hwnd, &mut at);
            }
            let point = (at.x as u16 as isize) | ((at.y as u16 as isize) << 16);
            let inside = DefWindowProcW(hwnd, WM_NCHITTEST, 0, point) == HTCLOSE as isize;
            cancel_press(hwnd);
            if inside {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            0
        }
        WM_CAPTURECHANGED => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DefWindowProcW(hwnd, message, w, l)
        }
        WM_KILLFOCUS | WM_CANCELMODE => {
            cancel_press(hwnd);
            PostMessageW(hwnd, BLUR, 0, 0);
            DefWindowProcW(hwnd, message, w, l)
        }
        WM_SIZE if w == SIZE_MINIMIZED as usize => {
            cancel_press(hwnd);
            PostMessageW(hwnd, BLUR, 0, 0);
            DefWindowProcW(hwnd, message, w, l)
        }
        WM_SETFOCUS | WM_SIZE => {
            RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
            DefWindowProcW(hwnd, message, w, l)
        }
        WM_ACTIVATE => {
            let goes = w & 0xffff == WA_INACTIVE as usize;
            BEHIND.store(goes, Ordering::Release);
            if goes || !is_ours(l as HWND) {
                WAKES.store(true, Ordering::Release);
                WOKE.store(GetTickCount(), Ordering::Release);
            }
            DefWindowProcW(hwnd, message, w, l)
        }
        WM_ENTERMENULOOP | WM_EXITMENULOOP => {
            MENU.store(message == WM_ENTERMENULOOP, Ordering::Release);
            WAKES.store(false, Ordering::Release);
            WOKE.store(GetTickCount(), Ordering::Release);
            DefWindowProcW(hwnd, message, w, l)
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            STALE.store(true, Ordering::Release);
            DefWindowProcW(hwnd, message, w, l)
        }
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}

pub fn priority() {
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
}

fn plain(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn alert(text: &str) {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("Play").as_ptr(), MB_OK) };
}

pub struct Window {
    hwnd: HWND,
    dest: RECT,
    layout: Layout,
    previous: Option<(i32, i32)>,
    menu: HMENU,
    bar: Option<i32>,
    bounds: RECT,
    restore: Option<Placement>,
    opening: bool,
    first_layout: Option<Layout>,
    pub fullscreen: bool,
    switches: Vec<(String, bool)>,
    commands: Vec<usize>,
    shrunk: Shrunk,
    healed: Instant,
    live: Option<Arc<dyn Live>>,
    pub drop_next: bool,
    aims: bool,
    given: bool,
    held: bool,
    hidden: bool,
    checking_menus: bool,
    title: String,
    buttons: Vec<crate::Button>,
    turned: i32,
    places: Vec<String>,
    first: usize,
    beside: Option<plus::Companion>,
    stands: BTreeMap<String, Placement>,
    screens: String,
    rests: bool,
    plate: sign::Plate,
    strip: Option<strip::Strip>,
}

impl Window {
    pub fn open(cfg: &Config, play: bool) -> Result<Self, String> {
        unsafe {
            use windows_sys::Win32::UI::HiDpi::*;
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(null());
            let class = wide("PortKitWindow");
            let wc = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(procedure),
                lpszClassName: class.as_ptr(),
                hIcon: LoadIconW(instance, 1 as *const u16),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(format!("cannot register window: {}", std::io::Error::last_os_error()));
            }
            let (style, x, y, w, h) = {
                let mut bounds = RECT::default();
                SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut bounds as *mut RECT).cast(), 0);
                let mut rect = RECT {
                    right: cfg.width as i32,
                    bottom: cfg.height as i32,
                    ..Default::default()
                };
                AdjustWindowRect(&mut rect, WS_OVERLAPPEDWINDOW, play as i32);
                let (aw, ah) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
                let (w, h) = ((rect.right - rect.left).min(aw), (rect.bottom - rect.top).min(ah));
                (
                    WS_OVERLAPPEDWINDOW,
                    bounds.left + (aw - w) / 2,
                    bounds.top + (ah - h) / 2,
                    w,
                    h,
                )
            };
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                wide(&cfg.title).as_ptr(),
                style,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return Err(format!("cannot open window: {}", std::io::Error::last_os_error()));
            }
            let mut window = Self {
                hwnd,
                dest: RECT::default(),
                layout: Layout::default(),
                previous: None,
                menu: null_mut(),
                bar: None,
                bounds: RECT::default(),
                restore: None,
                first_layout: None,
                opening: play && !cfg.is_stage("menus") && !cfg.stage.as_deref().is_some_and(|stage| stage.contains("cheat-")),
                fullscreen: false,
                switches: Vec::new(),
                commands: Vec::new(),
                shrunk: Shrunk::default(),
                healed: Instant::now(),
                live: None,
                drop_next: false,
                aims: false,
                given: false,
                held: false,
                hidden: hidden(),
                checking_menus: cfg.is_stage("menus") && hidden(),
                title: cfg.title.clone(),
                buttons: cfg.buttons.clone(),
                turned: 0,
                places: Vec::new(),
                first: 0,
                beside: (play && cfg.stage.is_none()).then(|| plus::Companion::beside(hwnd, &cfg.guide)).flatten(),
                stands: cfg.settings.stands(),
                screens: String::new(),
                rests: cfg.away.is_some(),
                plate: Default::default(),
                strip: cfg.line.then(Default::default),
            };
            if play {
                window.set_menu(&[], cfg)?;
            }
            if !window.opening {
                if cfg.fullscreen {
                    window.toggle_screen();
                }
                ShowWindow(hwnd, SW_SHOW);
            }
            Ok(window)
        }
    }

    pub fn size(&self) -> Size {
        let (width, high) = self.whole();
        (width, high - self.strip_high(high))
    }

    pub fn focused(&self) -> bool {
        unsafe { GetForegroundWindow() == self.hwnd && IsIconic(self.hwnd) == 0 }
    }

    pub fn post(&self, key: usize, down: bool) -> Result<(), String> {
        let scan = input::scan(key).ok_or("no Windows scan code")?;
        let code = (scan & 255) | if scan >= 256 { 0xe000 } else { 0 };
        let vk = unsafe { MapVirtualKeyW(code as u32, MAPVK_VSC_TO_VK_EX) };
        let flags = 1 | (scan << 16) | if down { 0 } else { 3 << 30 };
        let message = if down { WM_KEYDOWN } else { WM_KEYUP };
        if unsafe { PostMessageW(self.hwnd, message, vk as usize, flags as isize) } == 0 {
            return Err(format!("posting key failed: {}", std::io::Error::last_os_error()));
        }
        Ok(())
    }

    fn middle(&self) -> POINT {
        let (width, height) = self.size();
        POINT { x: width as i32 / 2, y: height as i32 / 2 }
    }

    fn back_to_the_middle(&mut self) {
        let mut at = self.middle();
        if self.hidden || !self.held {
            return;
        }
        let mut room = RECT::default();
        let reachable = self.focused() && unsafe {
            ClientToScreen(self.hwnd, &mut at) != 0 && GetClipCursor(&mut room) != 0
                && PtInRect(&room, at) != 0 && SetCursorPos(at.x, at.y) != 0
        };
        if !reachable {
            self.given = false;
            self.hold(false);
        }
    }

    pub fn hold(&mut self, aims: bool) {
        self.aims = aims;
        let held = aims && self.given && self.focused();
        if std::mem::replace(&mut self.held, held) == held {
            return;
        }
        self.previous = None;
        let title = format!("{}{}", self.title, if held { "   (Press Alt to release the mouse)" } else { "" });
        unsafe { SetWindowTextW(self.hwnd, wide(&title).as_ptr()) };
        if self.hidden {
            return;
        }
        let (width, height) = self.size();
        let (mut from, mut to) = (POINT::default(), POINT { x: width as i32, y: height as i32 });
        unsafe {
            ShowCursor(!held as i32);
            ClientToScreen(self.hwnd, &mut from);
            ClientToScreen(self.hwnd, &mut to);
            let room = RECT { left: from.x, top: from.y, right: to.x, bottom: to.y };
            ClipCursor(if held { &room } else { null() });
        }
        if held {
            self.back_to_the_middle();
        }
    }

    pub fn minimized(&mut self) {
        if let Some(live) = self.live.take() {
            live.hide();
        }
    }

    pub fn closing(&mut self) {
        self.hold(false);
        unsafe {
            let mut msg = MSG::default();
            PeekMessageW(&mut msg, null_mut(), WM_PAINT, WM_PAINT, PM_REMOVE);
            if msg.message == WM_PAINT {
                DispatchMessageW(&msg);
            }
        }
    }

    fn dot(&self, cx: i32, cy: i32) -> Option<(i32, i32)> {
        let r = &self.dest;
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        if width <= 0 || height <= 0 {
            return None;
        }
        let (cols, rows) = self.layout.dots();
        let x = ((cx - r.left) * cols as i32).div_euclid(width) - self.layout.left as i32;
        let y = ((cy - r.top) * rows as i32).div_euclid(height) - self.layout.top as i32;
        Some((x, y))
    }

    fn wheel(&mut self, ctl: &Controls, msg: MSG) {
        let mut at = POINT { x: msg.lParam as i16 as i32, y: (msg.lParam >> 16) as i16 as i32 };
        unsafe { ScreenToClient(self.hwnd, &mut at) };
        let Some((x, y)) = self.dot(at.x, at.y).filter(|_| !self.held) else { return };
        let turn = (msg.wParam >> 16) as i16 as i32;
        if turn.signum() != self.turned.signum() {
            self.turned = 0;
        }
        self.turned += turn;
        while self.turned.abs() >= WHEEL_DELTA as i32 {
            let button = if self.turned > 0 { WHEEL_UP } else { WHEEL_DOWN };
            self.turned -= self.turned.signum() * WHEEL_DELTA as i32;
            for down in [true, false] {
                let _ = ctl.send.send(Input::Click(x, y, button, down));
            }
        }
    }

    fn mouse(&mut self, ctl: &Controls, msg: MSG) {
        let (cx, cy) = (msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32);
        let Some((x, y)) = self.dot(cx, cy) else { return };
        if self.held && msg.message == WM_MOUSEMOVE {
            let middle = self.middle();
            if (cx, cy) != (middle.x, middle.y) {
                let _ = ctl.send.send(Input::Aim(cx - middle.x, cy - middle.y));
                self.back_to_the_middle();
            }
            return;
        }
        let (px, py) = self.previous.replace((x, y)).unwrap_or((x, y));
        let (x, y) = if self.held { (-1, -1) } else { (x, y) };
        if !self.held {
            let (dx, dy) = if self.aims { (0, 0) } else { (x - px, y - py) };
            let _ = ctl.send.send(Input::Move(x, y, dx, dy));
        }
        if msg.message == WM_MOUSEMOVE {
            return;
        }
        let down = matches!(msg.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
        let button = match msg.message {
            WM_LBUTTONDOWN | WM_LBUTTONUP => 0,
            WM_RBUTTONDOWN | WM_RBUTTONUP => 1,
            _ => 2,
        };
        if down && self.rests && WOKE.load(Ordering::Acquire).wrapping_sub(msg.time) as i32 >= 0 {
            let is_back = WAKES.load(Ordering::Acquire);
            let _ = ctl.send.send(if is_back { Input::Wake(x, y, button) } else { Input::Here });
            self.given = true;
            return;
        }
        if down && self.size().1 as i32 <= cy {
            let _ = ctl.send.send(Input::Here);
            return;
        }
        let own = self.buttons.iter().any(|b| b.under(x, y));
        if down && !own && !std::mem::replace(&mut self.given, true) && self.aims {
            let _ = ctl.send.send(Input::Here);
            return;
        }
        unsafe {
            if down {
                SetCapture(self.hwnd);
            } else {
                ReleaseCapture();
            }
        }
        let _ = ctl.send.send(Input::Click(x, y, button, down));
    }

    pub fn pump(&mut self, ctl: &mut Controls, test: bool) -> bool {
        if let Some((key, down)) = self.beside.as_ref().and_then(|beside| beside.stroke()) {
            if !self.beside.as_ref().is_some_and(|beside| beside.takes(key, down)) {
                ctl.keyboard(key, down, false);
            }
        }
        if self.beside.iter().any(|beside| beside.beat(self.menu as isize)) {
            return false;
        }
        self.bar_follows();
        let mut msg = MSG::default();
        unsafe {
            for _ in 0..128 {
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                if self.drop_next && matches!(msg.message, WM_LBUTTONDOWN | WM_KEYDOWN | WM_SYSKEYDOWN) {
                    self.drop_next = false;
                    continue;
                }
                if self.beside.as_ref().is_some_and(|beside| beside.types(&msg)) {
                    continue;
                }
                match msg.message {
                    WM_QUIT => return false,
                    WM_MOUSEMOVE if close_pressed(self.hwnd) => {}
                    WM_LBUTTONUP if close_pressed(self.hwnd) => {
                        DispatchMessageW(&msg);
                    }
                    ACTION | WM_COMMAND => self.menu_action(msg.wParam, ctl),
                    WM_SYSKEYDOWN | WM_SYSKEYUP if msg.wParam == VK_RETURN as usize && msg.lParam & (1 << 29) != 0 => {
                        if msg.message == WM_SYSKEYDOWN && msg.lParam & (1 << 30) == 0 {
                            self.toggle_screen();
                        }
                    }
                    BLUR if !test => {
                        self.previous = None;
                        self.given = false;
                        self.hold(false);
                        ctl.blur();
                    }
                    WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
                        self.given &= msg.wParam != VK_MENU as usize;
                        if msg.message == WM_SYSKEYDOWN && msg.wParam == VK_F4 as usize && msg.lParam & (1 << 29) != 0 {
                            return false;
                        }
                        let key = if msg.wParam == VK_PAUSE as usize {
                            machine::key_number("pause")
                        } else {
                            input::key((msg.lParam as usize >> 16) & 0x1ff)
                        };
                        if let Some(key) = key {
                            let down = matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN);
                            if self.beside.as_ref().is_some_and(|beside| beside.takes(key, down && msg.lParam & (1 << 30) == 0)) {
                                continue;
                            }
                            ctl.keyboard(key, down, down && msg.lParam & (1 << 30) != 0);
                        }
                    }
                    WM_MOUSEWHEEL if !test => self.wheel(ctl, msg),
                    WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_RBUTTONDOWN
                    | WM_RBUTTONUP
                        if !test =>
                    {
                        self.mouse(ctl, msg)
                    }
                    _ => {
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
        true
    }

    unsafe fn lay(&mut self, dc: HDC, frame: &Frame, r: RECT, busy: &mut Busy) {
        let image = &frame.picture;
        let (wide, high) = ((r.right - r.left) as usize, (r.bottom - r.top) as usize);
        if wide == 0 || high == 0 {
            return;
        }
        let is_new = self.shrunk.fit((image.width, image.height), (wide, high));
        let since = Instant::now();
        let mut bands = self.shrunk.follow(&image.pixels, if is_new { 0..image.height } else { frame.rows.clone() });
        busy.add(FOLLOWING, since);
        let since = Instant::now();
        bands.iter().for_each(|band| self.shrunk.make(band.clone()));
        busy.add(SHRINKING, since);
        let since = Instant::now();
        let moved = (self.dest.left, self.dest.top) != (r.left, r.top);
        if STALE.swap(false, Ordering::AcqRel) || is_new || moved || self.healed.elapsed() >= HEAL {
            bands = std::iter::once(0..high).collect();
            self.healed = Instant::now();
        }
        for band in bands {
            let rows = band.len() as i32;
            let from = self.shrunk.pixels[band.start * wide..].as_ptr().cast();
            let info = plain(wide as i32, rows);
            let done = SetDIBitsToDevice(dc, r.left, r.top + band.start as i32, wide as u32, rows as u32, 0, 0, 0, rows as u32, from, &info, DIB_RGB_COLORS);
            if done == 0 {
                STALE.store(true, Ordering::Release);
            }
        }
        busy.add(DRAWING, since);
    }

    pub fn unlike(&self, frame: &Frame) -> Result<usize, String> {
        if frame.finer <= 1 || frame.picture.pixels.is_empty() {
            return Ok(0);
        }
        let (r, seen, image) = (self.dest, self.capture()?, &frame.picture);
        let size = ((r.right - r.left) as usize, (r.bottom - r.top) as usize);
        let mut anew = Shrunk::default();
        anew.fit((image.width, image.height), size);
        anew.follow(&image.pixels, 0..image.height);
        anew.make(0..size.1);
        let rows = seen.pixels.chunks_exact(seen.width.max(1)).skip(r.top as usize);
        let pairs = rows.zip(anew.pixels.chunks_exact(size.0)).flat_map(|(seen, anew)| seen[r.left as usize..].iter().zip(anew));
        Ok(pairs.filter(|(seen, anew)| (**seen ^ **anew) & 0xFF_FFFF != 0).count())
    }

    pub fn show(&mut self, frame: &Frame, size: Size, cfg: &Config, busy: &mut Busy) -> Result<(), String> {
        let image = &frame.picture;
        let (w, h) = (size.0 as i32, size.1 as i32);
        let (mut r, _) = fit(frame.layout, size, cfg);
        if let Some(beside) = &self.beside {
            let by = beside.moves((r.left, r.right), self.fullscreen.then_some(w));
            (r.left, r.right) = (r.left - by, r.right - by);
        }
        let width = image.width as i32;
        let height = image.height as i32;
        let info = plain(width, height);
        unsafe {
            let dc = GetDC(self.hwnd);
            if dc.is_null() {
                return Err("no drawing surface".into());
            }
            self.plate.leave_out(dc);
            self.strip.iter().for_each(|strip| strip.leave_out(dc));
            let brush = GetStockObject(BLACK_BRUSH) as HBRUSH;
            for (left, top, right, bottom) in [
                (0, 0, w, r.top),
                (0, r.bottom, w, h),
                (0, r.top, r.left, r.bottom),
                (r.right, r.top, w, r.bottom),
            ] {
                if left < right && top < bottom {
                    FillRect(
                        dc,
                        &RECT {
                            left,
                            top,
                            right,
                            bottom,
                        },
                        brush,
                    );
                }
            }
            let place = [r.left, r.top, r.right - r.left, r.bottom - r.top];
            let covers = frame.live.as_ref().filter(|live| live.show(self.hwnd as isize, place, frame.over.as_ref()));
            let covered = self.live.take();
            if covers.is_some() || image.pixels.is_empty() {
                STALE.store(true, Ordering::Release);
                ReleaseDC(self.hwnd, dc);
                self.live = covers.or(covered.as_ref()).cloned();
                if let Some(old) = covered.filter(|old| !self.live.as_ref().is_some_and(|now| Arc::ptr_eq(now, old))) {
                    old.hide();
                }
                (self.dest, self.layout) = (r, frame.layout);
                return Ok(());
            }
            if frame.finer > 1 {
                self.lay(dc, frame, r, busy);
                ReleaseDC(self.hwnd, dc);
                if let Some(old) = covered {
                    GdiFlush();
                    old.hide();
                }
                (self.dest, self.layout) = (r, frame.layout);
                return Ok(());
            }
            let since = Instant::now();
            STALE.store(true, Ordering::Release);
            let exact = (r.right - r.left) % width == 0 && (r.bottom - r.top) % height == 0;
            let smooth = !exact && (cfg.smooth() || width > r.right - r.left);
            SetStretchBltMode(dc, if smooth { HALFTONE } else { COLORONCOLOR });
            SetBrushOrgEx(dc, 0, 0, null_mut());
            let lines = StretchDIBits(
                dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                0,
                0,
                width,
                height,
                image.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            busy.add(DRAWING, since);
            ReleaseDC(self.hwnd, dc);
            if let Some(old) = covered {
                GdiFlush();
                old.hide();
            }
            if lines == GDI_ERROR {
                return Err("drawing failed".into());
            }
        }
        self.dest = r;
        self.layout = frame.layout;
        Ok(())
    }

    pub fn seen(&self) -> Option<Picture> {
        self.live.as_ref().and_then(|live| live.seen())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.hold(false);
        unsafe {
            if (self.fullscreen || self.bar.is_some()) && !self.menu.is_null() {
                DestroyMenu(self.menu);
            }
            DestroyWindow(self.hwnd);
        }
    }
}
