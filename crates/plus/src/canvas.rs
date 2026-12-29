use session::Picture;
use std::cell::RefCell;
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
    fonts: RefCell<Vec<(Letters, HGDIOBJ)>>,
}

pub type Letters = (i32, u32);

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
        GdiFlush();
        let (width, height) = (room.right as usize, room.bottom as usize);
        (done != 0).then(|| Picture { width, height, pixels: std::slice::from_raw_parts(canvas.bits, width * height).to_vec() })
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
            Some(Self { old: SelectObject(dc, bitmap), dc, bitmap, bits: bits.cast(), size, fonts: RefCell::default() })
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

    pub fn within(&self, room: Option<RECT>) {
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
