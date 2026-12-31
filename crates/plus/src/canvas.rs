use session::Picture;
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;

pub const LEFT: u32 = DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
pub const RIGHT: u32 = DT_VCENTER | DT_SINGLELINE | DT_RIGHT;
pub const MIDDLE: u32 = DT_VCENTER | DT_SINGLELINE | DT_CENTER;
pub const LINES: u32 = DT_WORDBREAK;

pub struct Canvas {
    pub dc: HDC,
    pub size: (i32, i32),
    bitmap: HGDIOBJ,
    old: HGDIOBJ,
    bits: *mut u32,
    clip: Cell<Option<RECT>>,
    fonts: RefCell<Vec<(Letters, HGDIOBJ)>>,
}

pub type Letters = (i32, u32);
pub type Point = (f32, f32);

fn dot_of(colour: COLORREF) -> u32 {
    (colour & 255) << 16 | colour & 0xFF00 | colour >> 16 & 255
}

fn mixed(under: u32, over: u32, part: f32) -> u32 {
    let of = |shift: u32| {
        let (under, over) = ((under >> shift & 255) as f32, (over >> shift & 255) as f32);
        ((under + (over - under) * part).round() as u32) << shift
    };
    of(16) | of(8) | of(0)
}

fn away((x, y): Point, a: Point, b: Point) -> f32 {
    let (along, up) = (b.0 - a.0, b.1 - a.1);
    let long = along * along + up * up;
    let part = if long > 0.0 { (((x - a.0) * along + (y - a.1) * up) / long).clamp(0.0, 1.0) } else { 0.0 };
    (x - a.0 - along * part).hypot(y - a.1 - up * part)
}

fn around(points: &[Point], by: f32) -> RECT {
    let least = |of: fn(&Point) -> f32| points.iter().map(of).fold(f32::MAX, f32::min);
    let most = |of: fn(&Point) -> f32| points.iter().map(of).fold(f32::MIN, f32::max);
    let (left, top) = ((least(|p| p.0) - by).floor() as i32, (least(|p| p.1) - by).floor() as i32);
    RECT { left, top, right: (most(|p| p.0) + by).ceil() as i32, bottom: (most(|p| p.1) + by).ceil() as i32 }
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn seen(window: HWND) -> Option<Picture> {
    let mut room = RECT::default();
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(window, &mut room);
        let canvas = Canvas::new((room.right, room.bottom))?;
        let from = GetDC(window);
        let done = BitBlt(canvas.dc, 0, 0, room.right, room.bottom, from, 0, 0, SRCCOPY);
        ReleaseDC(window, from);
        (done != 0).then(|| canvas.picture())
    }
}

impl Canvas {
    pub fn new(size: (i32, i32)) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.0,
                biHeight: -size.1,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            Some(Self { old: SelectObject(dc, bitmap), dc, bitmap, bits: bits.cast(), size, clip: Cell::new(None), fonts: RefCell::default() })
        }
    }

    pub fn picture(&self) -> Picture {
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        unsafe {
            GdiFlush();
            Picture { width, height, pixels: std::slice::from_raw_parts(self.bits, width * height).to_vec() }
        }
    }

    pub fn lay(&mut self, dots: &[u32], across: usize, skip: usize, to: RECT) {
        let width = self.size.0 as usize;
        let all = unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, width * self.size.1 as usize)
        };
        let (left, high) = (to.left as usize, (to.bottom - to.top) as usize);
        let rows = all.chunks_exact_mut(width).skip(to.top as usize).take(high);
        for (row, line) in rows.zip(dots.chunks_exact(across).skip(skip)) {
            row[left..left + across].copy_from_slice(line);
        }
    }

    pub fn fill(&self, room: RECT, colour: COLORREF) {
        unsafe {
            SetDCBrushColor(self.dc, colour);
            FillRect(self.dc, &room, GetStockObject(DC_BRUSH) as HBRUSH);
        }
    }

    fn shade(&self, room: RECT, colour: COLORREF, covers: impl Fn(Point) -> f32) {
        let within = self.clip.get().unwrap_or(RECT { left: 0, top: 0, right: self.size.0, bottom: self.size.1 });
        let (left, right) = (room.left.max(within.left).max(0), room.right.min(within.right).min(self.size.0));
        let (top, bottom) = (room.top.max(within.top).max(0), room.bottom.min(within.bottom).min(self.size.1));
        if left >= right || top >= bottom {
            return;
        }
        let ink = dot_of(colour);
        unsafe { GdiFlush() };
        for y in top..bottom {
            let row = unsafe { std::slice::from_raw_parts_mut(self.bits.add((y * self.size.0 + left) as usize), (right - left) as usize) };
            for (x, dot) in (left..right).zip(row) {
                let part = covers((x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0);
                if part > 0.0 {
                    *dot = mixed(*dot, ink, part);
                }
            }
        }
    }

    pub fn line(&self, a: Point, b: Point, width: f32, colour: COLORREF) {
        self.shade(around(&[a, b], width / 2.0 + 1.0), colour, |at| width / 2.0 + 0.5 - away(at, a, b));
    }

    pub fn path(&self, points: &[Point], width: f32, colour: COLORREF) {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1], width, colour);
        }
    }

    pub fn disc(&self, at: Point, radius: f32, colour: COLORREF) {
        self.line(at, at, radius * 2.0, colour);
    }

    pub fn ring(&self, at: Point, radius: f32, width: f32, colour: COLORREF) {
        self.shade(around(&[at], radius + width / 2.0 + 1.0), colour, |(x, y)| width / 2.0 + 0.5 - ((x - at.0).hypot(y - at.1) - radius).abs());
    }

    pub fn wedge(&self, [a, b, c]: [Point; 3], colour: COLORREF) {
        let turn = ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).signum();
        let inner = |(x, y): Point, a: Point, b: Point| ((b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0)) * turn / (b.0 - a.0).hypot(b.1 - a.1).max(0.001);
        self.shade(around(&[a, b, c], 1.0), colour, |at| 0.5 + inner(at, a, b).min(inner(at, b, c)).min(inner(at, c, a)));
    }

    pub fn within(&self, room: Option<RECT>) {
        self.clip.set(room);
        unsafe {
            SelectClipRgn(self.dc, null_mut());
            if let Some(room) = room {
                IntersectClipRect(self.dc, room.left, room.top, room.right, room.bottom);
            }
        }
    }

    fn font(&self, letters: Letters) -> HGDIOBJ {
        let mut fonts = self.fonts.borrow_mut();
        if let Some((_, font)) = fonts.iter().find(|(known, _)| *known == letters) {
            return *font;
        }
        let (high, weight) = letters;
        let font = unsafe { CreateFontW(-high, 0, 0, 0, weight as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Segoe UI").as_ptr()) };
        fonts.push((letters, font as HGDIOBJ));
        font as HGDIOBJ
    }

    fn draw(&self, text: &str, mut room: RECT, letters: Letters, colour: COLORREF, how: u32) -> RECT {
        unsafe {
            let old = SelectObject(self.dc, self.font(letters));
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, colour);
            DrawTextW(self.dc, wide(text).as_ptr(), -1, &mut room, how | DT_NOPREFIX);
            SelectObject(self.dc, old);
        }
        room
    }

    pub fn write(&self, text: &str, room: RECT, letters: Letters, colour: COLORREF, how: u32) {
        self.draw(text, room, letters, colour, how);
    }

    pub fn width(&self, text: &str, letters: Letters) -> i32 {
        self.draw(text, RECT::default(), letters, 0, DT_CALCRECT | DT_SINGLELINE).right
    }

    pub fn high(&self, text: &str, wide: i32, letters: Letters) -> i32 {
        self.draw(text, RECT { right: wide, ..RECT::default() }, letters, 0, DT_CALCRECT | LINES).bottom
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
            self.fonts.borrow().iter().for_each(|(_, font)| {
                DeleteObject(*font);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dots(canvas: &Canvas) -> &[u32] {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(canvas.bits, (canvas.size.0 * canvas.size.1) as usize)
        }
    }

    #[test]
    fn a_line_covers_its_width_and_stays_in_the_clip() {
        let canvas = Canvas::new((20, 10)).unwrap();
        canvas.within(Some(RECT { left: 0, top: 0, right: 10, bottom: 10 }));
        canvas.line((2.0, 5.0), (18.0, 5.0), 2.0, 0x0000FF);
        let dots = dots(&canvas);
        assert_eq!((dots[4 * 20 + 6], dots[5 * 20 + 6]), (0xFF0000, 0xFF0000));
        assert_eq!((dots[2 * 20 + 6], dots[4 * 20 + 12]), (0, 0));
    }

    #[test]
    fn a_wedge_is_filled_whichever_way_its_corners_run() {
        for corners in [[(1.0, 1.0), (15.0, 1.0), (8.0, 9.0)], [(15.0, 1.0), (1.0, 1.0), (8.0, 9.0)]] {
            let canvas = Canvas::new((16, 10)).unwrap();
            canvas.wedge(corners, 0xFFFFFF);
            assert_eq!((dots(&canvas)[3 * 16 + 8], dots(&canvas)[8 * 16 + 1]), (0xFFFFFF, 0));
        }
    }
}
