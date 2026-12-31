use super::sign::{letters, INK, LONG};
use super::*;

const PART: usize = 32;
const LEAST: usize = 24;
const SIDE: i32 = 64;
const NARROW: i32 = 8;
const SMALLEST: i32 = 9;
const LOW: Duration = Duration::from_secs(4);
const FLOW: u32 = DT_CENTER | DT_WORDBREAK | DT_NOPREFIX;

pub fn part_of(high: usize) -> usize {
    (high / PART).max(LEAST).min(high)
}

pub fn added_to(high: i32) -> i32 {
    (high / (PART as i32 - 1)).max(LEAST as i32)
}

fn in_a_row(text: &str) -> String {
    let text = text.replace('\n', "   ");
    let name = text.chars().take_while(|letter| !letter.is_lowercase()).count();
    if name < 4 {
        return text;
    }
    text.chars().enumerate().map(|(n, letter)| if n > 0 && n < name { letter.to_ascii_lowercase() } else { letter }).collect()
}

unsafe extern "system" fn paint(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {}
        _ => return DefWindowProcW(hwnd, message, w, l),
    }
    let (mut paint, mut room, mut text) = (PAINTSTRUCT::default(), RECT::default(), [0u16; 256]);
    let dc = BeginPaint(hwnd, &mut paint);
    GetClientRect(hwnd, &mut room);
    FillRect(dc, &room, GetStockObject(BLACK_BRUSH) as HBRUSH);
    let many = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
    let mut letter = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as i32;
    let (font, old, needs) = loop {
        let mut needs = RECT { right: room.right, ..Default::default() };
        let font = letters(letter);
        let old = SelectObject(dc, font);
        DrawTextW(dc, text.as_ptr(), many, &mut needs, FLOW | DT_CALCRECT);
        if needs.bottom <= room.bottom || letter <= SMALLEST {
            break (font, old, needs);
        }
        SelectObject(dc, old);
        DeleteObject(font);
        letter -= 1;
    };
    room.top = ((room.bottom - needs.bottom) / 2).max(0);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, INK);
    DrawTextW(dc, text.as_ptr(), many, &mut room, FLOW);
    SelectObject(dc, old);
    DeleteObject(font);
    EndPaint(hwnd, &paint);
    0
}

#[derive(Default)]
pub struct Strip {
    window: usize,
    shown: Option<(String, [i32; 4], i32)>,
    low: Option<(String, Instant)>,
}

impl Strip {
    pub fn leave_out(&self, dc: HDC) {
        if let Some((_, [left, top, right, bottom], _)) = self.shown {
            unsafe { ExcludeClipRect(dc, left, top, right, bottom) };
        }
    }

    unsafe fn window(&mut self, parent: HWND) -> HWND {
        if self.window == 0 {
            let (class, instance) = (wide("PortKitStrip"), GetModuleHandleW(null()));
            let kind = WNDCLASSW { hInstance: instance, lpfnWndProc: Some(paint), lpszClassName: class.as_ptr(), ..Default::default() };
            RegisterClassW(&kind);
            let style = WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS;
            self.window = CreateWindowExW(WS_EX_NOPARENTNOTIFY, class.as_ptr(), null(), style, 0, 0, 0, 0, parent, null_mut(), instance, null()) as usize;
        }
        self.window as HWND
    }

    fn put(&mut self, parent: HWND, wanted: Option<(String, [i32; 4], i32)>) {
        if self.shown == wanted {
            return;
        }
        unsafe {
            let strip = self.window(parent);
            if let Some((text, [left, top, right, bottom], high)) = &wanted {
                SetWindowLongPtrW(strip, GWLP_USERDATA, *high as isize);
                SetWindowTextW(strip, wide(text).as_ptr());
                SetWindowPos(strip, HWND_TOP, *left, *top, right - left, bottom - top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                InvalidateRect(strip, null(), 0);
                UpdateWindow(strip);
            } else {
                ShowWindow(strip, SW_HIDE);
            }
        }
        self.shown = wanted;
    }

    fn briefly(&mut self, text: Option<String>) -> Option<String> {
        let text = text?;
        if self.low.as_ref().is_none_or(|low| low.0 != text) {
            self.low = Some((text.clone(), Instant::now()));
        }
        self.low.as_ref().filter(|low| low.1.elapsed() < LOW.max(LONG)).map(|_| text)
    }
}

impl Window {
    pub(super) fn whole(&self) -> Size {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut r) };
        (r.right as usize, r.bottom as usize)
    }

    pub(super) fn strip_high(&self, high: usize) -> usize {
        if self.strip.is_none() || self.fullscreen { 0 } else { part_of(high) }
    }

    pub fn has_strip(&self) -> bool {
        self.strip.is_some()
    }

    pub(super) fn write(&mut self, text: Option<String>) -> Option<String> {
        let ((width, high), at) = (self.whole(), self.size().1 as i32);
        let (width, high, side, parent, is_full) = (width as i32, high as i32, self.dest.left, self.hwnd, self.fullscreen);
        let strip = self.strip.as_mut()?;
        if !is_full {
            strip.put(parent, (high > at).then(|| (in_a_row(&text.unwrap_or_default()), [0, at, width, high], (high - at) * 5 / 8)));
            return None;
        }
        let letter = (high / SIDE).max(LEAST as i32 * 3 / 4);
        if side < letter * NARROW {
            strip.put(parent, None);
            return strip.briefly(text.map(|text| in_a_row(&text)));
        }
        let middle = high / 2;
        strip.put(parent, text.map(|text| (text, [letter / 2, middle - letter * 4, side - letter / 2, middle + letter * 4], letter)));
        None
    }
}
