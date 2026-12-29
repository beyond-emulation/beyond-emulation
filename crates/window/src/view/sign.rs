use super::*;
use layer::Held;

const SHORT: Duration = Duration::from_millis(1500);
pub(super) const LONG: Duration = Duration::from_secs(3);
const PART: i32 = 32;
const LEAST: i32 = 24;
const PAPER: COLORREF = 0x2A1C10;
pub(super) const INK: COLORREF = 0xEEF4F1;
const REASONS: [(&str, &str); 7] = [
    ("os error 112", "the disk is full"),
    ("cannot write", "the file cannot be written"),
    ("saved with", "it is from another version"),
    ("its saved state", "it is from another version"),
    ("belongs to", "it is from another game"),
    ("disk of the moment", "it is from another version"),
    ("cannot read", "the file cannot be read"),
];

struct Short {
    text: String,
    time: Duration,
    since: Option<Instant>,
}

#[derive(Default)]
struct State {
    held: Option<Held>,
    short: Option<Short>,
}

#[derive(Clone, Default)]
pub struct Signs(Arc<Mutex<State>>);

impl Signs {
    fn put(&self, text: &str, time: Duration) {
        self.0.lock().unwrap().short = Some(Short { text: text.to_string(), time, since: None });
    }

    fn refused(&self, what: &str, why: &str, otherwise: &str) {
        eprintln!("{what}: {why}");
        let reason = REASONS.iter().find(|(part, _)| why.contains(part)).map_or(otherwise, |(_, words)| words);
        self.put(&format!("{what}: {reason}"), LONG);
    }

    pub fn saved(&self, done: Result<(), String>) {
        match done {
            Ok(()) => self.put("Game saved", SHORT),
            Err(why) => self.refused("Could not save", &why, "try again in a moment"),
        }
    }

    pub fn loaded(&self, s: &Session, done: Result<(), String>) {
        self.settle(s);
        match done {
            Ok(()) => self.put("Game loaded", SHORT),
            Err(why) => self.refused("Could not load", &why, "the file is damaged"),
        }
    }

    pub fn not_opened(&self, why: &str) {
        self.refused("Could not load your last game", why, "the file is damaged");
    }

    pub fn nothing(&self) {
        self.put("No saved game yet", SHORT);
    }

    pub fn settle(&self, s: &Session) {
        self.0.lock().unwrap().held = Some(layer::held(s));
    }

    pub fn look(&self, s: &Session) {
        let held = layer::held(s);
        let state = &mut *self.0.lock().unwrap();
        if let Some(was) = &state.held {
            if held.pause && !was.pause {
                state.short = None;
            }
            if let Some((Some(step), _)) = held.steps.iter().zip(&was.steps).find(|(now, was)| now != was) {
                state.short = Some(Short { text: step.clone(), time: SHORT, since: None });
            }
        }
        state.held = Some(held);
    }

    fn now(&self) -> Option<String> {
        let state = &mut *self.0.lock().unwrap();
        let held = state.held.as_ref().filter(|held| !held.note || held.words.is_some())?;
        if let Some(short) = &mut state.short {
            if short.since.get_or_insert_with(Instant::now).elapsed() < short.time {
                return Some(short.text.clone());
            }
            state.short = None;
        }
        held.words.clone().or_else(|| held.pause.then(|| "PAUSED".into()))
    }
}

pub(super) unsafe fn letters(high: i32) -> HGDIOBJ {
    CreateFontW(-high, 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Segoe UI").as_ptr()) as HGDIOBJ
}

unsafe fn width(plate: HWND, text: &str, high: i32) -> i32 {
    let (dc, mut room) = (GetDC(plate), RECT::default());
    let (font, text) = (letters(high), wide(text));
    let old = SelectObject(dc, font);
    DrawTextW(dc, text.as_ptr(), -1, &mut room, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(dc, old);
    DeleteObject(font);
    ReleaseDC(plate, dc);
    room.right + high
}

unsafe extern "system" fn paint(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message != WM_PAINT {
        return DefWindowProcW(hwnd, message, w, l);
    }
    let (mut paint, mut room, mut text) = (PAINTSTRUCT::default(), RECT::default(), [0u16; 128]);
    let dc = BeginPaint(hwnd, &mut paint);
    GetClientRect(hwnd, &mut room);
    let many = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
    let RECT { right, bottom, .. } = room;
    for (edge, colour) in [(0, INK), (bottom / 24 + 1, PAPER)] {
        SetDCBrushColor(dc, colour);
        FillRect(dc, &RECT { left: edge, top: edge, right: right - edge, bottom: bottom - edge }, GetStockObject(DC_BRUSH) as HBRUSH);
    }
    let font = letters(bottom * 2 / 3);
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, INK);
    DrawTextW(dc, text.as_ptr(), many, &mut room, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(dc, old);
    DeleteObject(font);
    EndPaint(hwnd, &paint);
    0
}

#[derive(Default)]
pub struct Plate {
    window: usize,
    shown: Option<(String, [i32; 4])>,
    place: [i32; 4],
}

impl Plate {
    pub fn leave_out(&self, dc: HDC) {
        if self.shown.is_some() {
            let [left, top, right, bottom] = self.place;
            unsafe { ExcludeClipRect(dc, left, top, right, bottom) };
        }
    }

    fn is_covered(&self) -> bool {
        self.shown.is_some() && unsafe { !GetWindow(self.window as HWND, GW_HWNDPREV).is_null() }
    }

    unsafe fn window(&mut self, parent: HWND) -> HWND {
        if self.window == 0 {
            let (class, instance) = (wide("PortKitSign"), GetModuleHandleW(null()));
            let kind = WNDCLASSW { hInstance: instance, lpfnWndProc: Some(paint), lpszClassName: class.as_ptr(), ..Default::default() };
            RegisterClassW(&kind);
            let style = WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS;
            self.window = CreateWindowExW(WS_EX_NOPARENTNOTIFY, class.as_ptr(), null(), style, 0, 0, 0, 0, parent, null_mut(), instance, null()) as usize;
        }
        self.window as HWND
    }

    unsafe fn put(&mut self, parent: HWND, text: &str, [left, top, right, bottom]: [i32; 4], is_low: bool) {
        let plate = self.window(parent);
        let mut high = if is_low { ((bottom - top) / PART / 2).max(LEAST * 3 / 4) } else { ((bottom - top) / PART).max(LEAST) };
        let (mut across, most) = (width(plate, text, high), right - left - high / 2);
        if across > most {
            high = (high * most / across).max(1);
            across = width(plate, text, high).min(most);
        }
        let (gap, down) = (high / 4, high * 3 / 2);
        self.place = if is_low {
            let from = (left + right - across) / 2;
            [from, bottom - down, from + across, bottom]
        } else {
            [right - gap - across, top + gap, right - gap, top + gap + down]
        };
        SetWindowTextW(plate, wide(text).as_ptr());
        SetWindowPos(plate, HWND_TOP, self.place[0], self.place[1], across, down, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(plate, null(), 0);
        UpdateWindow(plate);
    }
}

impl Window {
    pub fn sign(&mut self, signs: &Signs) {
        let (is_low, said) = (self.has_strip(), signs.now());
        let said = if is_low { self.write(said) } else { said };
        let game = self.layout.game;
        let ((left, top), (right, bottom)) = if game.0 > 0 { (self.pixel([0, 0]), self.pixel([game.0, game.1])) } else { Default::default() };
        let room = [left, top, right, bottom].map(|side| side as i32);
        let wanted = said.filter(|_| right > left && bottom > top).map(|text| (text, room));
        if wanted == self.plate.shown && !self.plate.is_covered() {
            return;
        }
        match &wanted {
            Some((text, room)) => unsafe { self.plate.put(self.hwnd, text, *room, is_low) },
            None => unsafe {
                ShowWindow(self.plate.window as HWND, SW_HIDE);
            },
        }
        self.plate.shown = wanted;
    }
}
