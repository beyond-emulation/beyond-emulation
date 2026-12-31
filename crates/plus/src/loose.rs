use crate::needs::{Needs, Room};
use crate::page::{size_of_room, Act, Held, Page, Size, EDGE};
use std::sync::atomic::Ordering;
use std::time::Instant;
use windows_sys::core::PCWSTR;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(crate) const LEFT: u8 = 1;
pub(crate) const TOP: u8 = 2;
pub(crate) const RIGHT: u8 = 4;
pub(crate) const BOTTOM: u8 = 8;
pub(crate) const LEAST: i32 = 300;
const LOWEST: i32 = 320;
const AWAY: i32 = 24;
const PULL: i32 = 12;
const CORNER: i32 = 16;
const UPPER: i32 = 4;

pub(crate) type Own = [i32; 4];

struct Screen {
    which: HMONITOR,
    all: RECT,
    work: RECT,
}

fn screen(which: HMONITOR) -> Option<Screen> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    (unsafe { GetMonitorInfoW(which, &mut info) } != 0).then_some(Screen { which, all: info.rcMonitor, work: info.rcWork })
}

fn screen_under(own: Own) -> Option<Screen> {
    screen(unsafe { MonitorFromRect(&room(own), MONITOR_DEFAULTTONEAREST) })
}

fn screen_with(window: HWND) -> Option<Screen> {
    screen(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
}

fn room([left, top, right, bottom]: Own) -> RECT {
    RECT { left, top, right, bottom }
}

fn four(room: &RECT) -> Own {
    [room.left, room.top, room.right, room.bottom]
}

fn whole_on([left, top, right, bottom]: Own, [first, above, last, below]: Own, least: Size) -> Own {
    let wide = (right - left).max(least.0).min(last - first);
    let high = (bottom - top).max(least.1).min(below - above);
    let (left, top) = (left.clamp(first, last - wide), top.clamp(above, below - high));
    [left, top, left + wide, top + high]
}

fn pulled(own: Own, sides: u8, (x, y): Size, (wide, high): Size, area: Own) -> Own {
    let mut new = own;
    if sides & LEFT != 0 {
        new[0] = x.max(area[0]).min(own[2] - wide);
    }
    if sides & TOP != 0 {
        new[1] = y.max(area[1]).min(own[3] - high);
    }
    if sides & RIGHT != 0 {
        new[2] = x.min(area[2]).max(own[0] + wide);
    }
    if sides & BOTTOM != 0 {
        new[3] = y.min(area[3]).max(own[1] + high);
    }
    new
}

fn loosened([left, top, right, bottom]: Own, area: Own, (x, y): Size) -> Own {
    [(left + x).max(area[0]), top + y, (right + x).min(area[2]), (bottom + y).min(area[3])]
}

fn sides_at((x, y): Size, (wide, high): Size, (edge, upper, corner): (i32, i32, i32)) -> u8 {
    if (edge..wide - edge).contains(&x) && (upper..high - edge).contains(&y) {
        return 0;
    }
    let of = |at: i32, whole: i32, near: u8, far: u8| if at < corner { near } else if at >= whole - corner { far } else { 0 };
    of(x, wide, LEFT, RIGHT) | of(y, high, TOP, BOTTOM)
}

fn at_a_side(game: (i32, i32), area: (i32, i32), room: Room) -> (bool, Option<(i32, i32)>) {
    let (right, left) = (area.1 - game.1 - room.gap, game.0 - area.0 - room.gap);
    let is_right = right >= room.wide || right >= left;
    let free = if is_right { right } else { left };
    let wide = room.wide.min(free);
    let from = if is_right { game.1 + room.gap } else { game.0 - room.gap - wide };
    (is_right, (free >= room.floor).then_some((from, from + wide)))
}

fn over_the_edge(is_right: bool, area: (i32, i32), floor: i32) -> (i32, i32) {
    let wide = floor.min(area.1 - area.0);
    if is_right { (area.1 - wide, area.1) } else { (area.0, area.0 + wide) }
}

pub(crate) fn shape(sides: u8) -> PCWSTR {
    match sides {
        LEFT | RIGHT => IDC_SIZEWE,
        TOP | BOTTOM => IDC_SIZENS,
        _ if sides == LEFT | TOP || sides == RIGHT | BOTTOM => IDC_SIZENWSE,
        _ => IDC_SIZENESW,
    }
}

impl Page {
    fn scale(&self) -> i32 {
        unsafe { GetDpiForWindow(self.game) as i32 }.max(96)
    }

    fn least(&self) -> Size {
        (self.u(LEAST), self.u(LOWEST))
    }

    pub(crate) fn comes_here(&mut self) {
        let is_whole = |own: Own| screen_under(own).is_some_and(|there| whole_on(own, four(&there.work), (0, 0)) == own);
        self.kept.comes_to(&self.screens, is_whole);
        self.kept.detached |= self.is_map;
    }

    pub(crate) fn asks_room(&self) -> Option<Needs> {
        let has_place = self.kept.detached && self.kept.own.is_some();
        (self.kept.open && !has_place).then(|| self.needs())
    }

    pub(crate) fn is_free(&self) -> bool {
        let is_elsewhere = || Some(screen_under(self.kept.own?)?.which != screen_with(self.game)?.which);
        self.kept.detached && (!self.is_full || is_elsewhere().unwrap_or(false))
    }

    pub(crate) fn sides(&self, at: Size) -> u8 {
        if !self.is_loose {
            return 0;
        }
        sides_at(at, size_of_room(&self.room), (self.u(EDGE), self.u(UPPER), self.u(CORNER)))
    }

    pub(crate) fn tells_room(&self) {
        let least = if self.kept.open && !self.is_free() { LEAST * self.scale() / 96 } else { 0 };
        self.told.least.store(least, Ordering::Relaxed);
    }

    pub(crate) fn place(&mut self) -> Option<RECT> {
        let (mut game, mut client, mut corner) = (RECT::default(), RECT::default(), POINT::default());
        self.unit = self.scale();
        unsafe {
            if DwmGetWindowAttribute(self.game, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut game).cast(), size_of::<RECT>() as u32) < 0 && GetWindowRect(self.game, &mut game) == 0 {
                return None;
            }
            GetClientRect(self.game, &mut client);
            ClientToScreen(self.game, &mut corner);
        }
        let at = screen_with(self.game)?;
        let screen = at.all;
        self.is_full = game.left <= screen.left && game.right >= screen.right && game.top <= screen.top && game.bottom >= screen.bottom;
        let area = if self.is_full { screen } else { at.work };
        let beside = self.beside(&game, &client, corner, area);
        self.is_loose = false;
        if !self.kept.detached {
            return beside;
        }
        let away = if self.shown { self.u(AWAY) } else { 0 };
        let own = match self.kept.own {
            Some(own) => own,
            None if self.is_map && !self.link.is_placed.load(Ordering::Relaxed) => return None,
            None if self.is_map => self.first_stand(&game, &at.work),
            None => loosened(four(&beside?), four(&at.work), (if self.widens_left { -away } else { away }, away)),
        };
        self.kept.own = Some(own);
        self.is_loose = self.is_free();
        if self.is_map && !self.is_loose {
            return None;
        }
        let is_pulled = self.held.is_some_and(|held| held.act == Act::Grip);
        if !self.is_loose && !is_pulled {
            return beside;
        }
        let there = screen_under(own)?;
        let (mut across, mut along) = (0, 0);
        if unsafe { GetDpiForMonitor(there.which, MDT_EFFECTIVE_DPI, &mut across, &mut along) } == 0 {
            self.unit = (across as i32).max(96);
        }
        Some(room(if is_pulled { own } else { whole_on(own, four(&there.work), self.least()) }))
    }

    fn beside(&mut self, game: &RECT, client: &RECT, corner: POINT, area: RECT) -> Option<RECT> {
        let (top, bottom) = (game.top.max(area.top), game.bottom.min(area.bottom));
        let (across, room) = ((area.left, area.right), self.needs().room(bottom - top, self.unit));
        let (is_right, place) = at_a_side((game.left, game.right), across, room);
        self.widens_left = !is_right;
        if let Some((left, right)) = place {
            return Some(RECT { left, top, right, bottom });
        }
        let bar = client.right - self.told.edge.load(Ordering::Relaxed);
        let has_bar = bar >= if self.is_full { self.u(LEAST) } else { room.floor };
        if self.is_full && !has_bar {
            return None;
        }
        let (top, bottom) = (corner.y, (corner.y + client.bottom).min(area.bottom));
        self.widens_left = has_bar || is_right;
        let (left, right) = if has_bar {
            let right = corner.x + client.right;
            (right - self.wanted(bottom - top).min(bar), right)
        } else {
            over_the_edge(is_right, across, room.floor)
        };
        Some(RECT { left, top, right, bottom })
    }

    fn docks(&mut self) -> bool {
        let (mut game, mut client, mut corner) = (RECT::default(), RECT::default(), POINT::default());
        unsafe {
            GetWindowRect(self.game, &mut game);
            GetClientRect(self.game, &mut client);
            ClientToScreen(self.game, &mut corner);
        }
        let Some(area) = screen_with(self.game) else { return false };
        let (side, own) = (self.widens_left, self.kept.own.unwrap_or_default());
        let place = if self.is_full { None } else { self.beside(&game, &client, corner, area.work) };
        self.widens_left = side;
        place.is_some_and(|room| (room.left - own[0]).abs().max((room.top - own[1]).abs()) <= self.u(AWAY))
    }

    pub(crate) fn widen(&mut self, wide: i32) {
        let [left, top, _, bottom] = four(&self.room);
        if let Some(there) = screen_under(four(&self.room)) {
            self.kept.own = Some(whole_on([left, top, left + wide, bottom], four(&there.work), self.least()));
        }
    }

    pub(crate) fn holds(&mut self, act: Act, at: Size) {
        let (wide, high) = size_of_room(&self.room);
        let from = match act {
            Act::Edge(sides) => (if sides & RIGHT != 0 { at.0 - wide } else { at.0 }, if sides & BOTTOM != 0 { at.1 - high } else { at.1 }),
            _ => at,
        };
        let is_moving = matches!(act, Act::Edge(_) | Act::Grip);
        let before = (is_moving && !self.is_loose).then_some((self.kept.detached, self.kept.own));
        if self.kept.detached && is_moving {
            self.kept.own = Some(four(&self.room));
        }
        self.held = Some(Held { act, from, before });
    }

    pub(crate) fn pull(&mut self, held: Held, at: Size) {
        let mut there = POINT { x: at.0, y: at.1 };
        unsafe { ClientToScreen(self.window, &mut there) };
        let to = (there.x - held.from.0, there.y - held.from.1);
        let own = self.kept.own.unwrap_or(four(&self.room));
        match held.act {
            Act::Edge(sides) if self.is_loose => {
                let Some(there) = screen_under(own) else { return };
                self.kept.own = Some(pulled(own, sides, to, self.least(), four(&there.work)));
            }
            Act::Edge(sides) => {
                let wide = if sides == LEFT { self.room.right - to.0 } else { to.0 - self.room.left };
                self.kept.width = (wide * 96 / self.unit).max(LEAST);
            }
            _ => {
                let is_far = (to.0 - self.room.left).abs().max((to.1 - self.room.top).abs()) > self.u(PULL);
                if self.kept.detached || is_far {
                    let (wide, high) = size_of_room(&self.room);
                    self.kept.own = Some([to.0, to.1, to.0 + wide, to.1 + high]);
                    self.changed = Instant::now();
                    self.stale |= !std::mem::replace(&mut self.kept.detached, true);
                }
                let is_near = if self.is_map { self.is_over_other(at) } else { self.has_chart() && self.docks() };
                self.stale |= std::mem::replace(&mut self.is_near, is_near) != is_near;
                return;
            }
        }
        self.touched();
    }

    pub(crate) fn lets_go(&mut self) {
        let Some(held) = self.held.take() else { return };
        if !matches!(held.act, Act::Edge(_) | Act::Grip) {
            return;
        }
        if let Some((detached, own)) = held.before.filter(|_| !self.is_free()) {
            self.stale |= self.kept.detached != detached;
            (self.kept.detached, self.kept.own) = (detached, own);
        } else if self.is_map && std::mem::take(&mut self.is_near) {
            self.takes_map_out(false);
        } else if std::mem::take(&mut self.is_near) {
            (self.kept.detached, self.kept.own) = (false, None);
            self.stale = true;
        } else if let Some((own, there)) = self.kept.own.and_then(|own| Some((own, screen_under(own)?))) {
            self.kept.own = Some(whole_on(own, four(&there.work), self.least()));
        }
        println!("the plus page is let go: detached {}, own place {:?}", self.kept.detached, self.kept.own);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIS: Own = [0, 0, 5120, 2088];
    const SECOND: Own = [-1920, 200, 0, 1240];
    const SMALL: Size = (300, 320);

    #[test]
    fn it_always_stands_whole_on_a_screen() {
        for (own, area, stands) in [
            ([3000, 100, 4200, 1900], HIS, [3000, 100, 4200, 1900]),
            ([4800, 1900, 6000, 3700], HIS, [3920, 288, 5120, 2088]),
            ([-300, -50, 900, 1750], HIS, [0, 0, 1200, 1800]),
            ([-1500, 300, -300, 2100], SECOND, [-1500, 200, -300, 1240]),
            ([-4000, 300, -1000, 700], SECOND, [-1920, 300, 0, 700]),
            ([900, 900, 100, 100], HIS, [900, 900, 1200, 1220]),
        ] {
            assert_eq!(whole_on(own, area, SMALL), stands);
        }
    }

    #[test]
    fn an_edge_goes_with_the_mouse() {
        let own = [1000, 200, 2000, 1800];
        for (sides, to, stands) in [
            (LEFT, (700, 9), [700, 200, 2000, 1800]),
            (RIGHT, (2500, 9), [1000, 200, 2500, 1800]),
            (TOP, (9, 50), [1000, 50, 2000, 1800]),
            (BOTTOM, (9, 1500), [1000, 200, 2000, 1500]),
            (RIGHT | BOTTOM, (2300, 1900), [1000, 200, 2300, 1900]),
            (LEFT | TOP, (900, 100), [900, 100, 2000, 1800]),
            (LEFT, (1950, 9), [1700, 200, 2000, 1800]),
            (TOP | RIGHT, (1100, 1790), [1000, 1480, 1300, 1800]),
            (BOTTOM, (9, 2159), [1000, 200, 2000, 2088]),
            (RIGHT, (6000, 9), [1000, 200, 5120, 1800]),
        ] {
            assert_eq!(pulled(own, sides, to, SMALL, HIS), stands);
        }
    }

    #[test]
    fn the_page_is_never_narrower_than_its_floor() {
        let (screen, room) = ((0, 2560), Room { gap: 5, floor: 600, wide: 900 });
        for (game, stands) in [
            ((16, 1638), (true, Some((1643, 2543)))),
            ((200, 1822), (true, Some((1827, 2560)))),
            ((938, 2560), (false, Some((33, 933)))),
            ((700, 2322), (false, Some((0, 695)))),
            ((540, 2162), (false, None)),
            ((400, 2022), (true, None)),
        ] {
            assert_eq!(at_a_side(game, screen, room), stands);
        }
        assert_eq!([over_the_edge(true, screen, 600), over_the_edge(false, screen, 600), over_the_edge(true, (0, 500), 600)], [(1960, 2560), (0, 600), (0, 500)]);
    }

    #[test]
    fn detaching_shows_in_any_place() {
        assert_eq!(loosened([3000, 100, 4200, 1900], HIS, (36, 36)), [3036, 136, 4236, 1936]);
        assert_eq!(loosened([3920, 0, 5120, 2088], HIS, (36, 36)), [3956, 36, 5120, 2088]);
        assert_eq!(loosened([0, 0, 1200, 2088], HIS, (-36, 36)), [0, 36, 1164, 2088]);
    }

    #[test]
    fn the_rim_and_its_corners() {
        let at = |x, y| sides_at((x, y), (1000, 800), (9, 6, 24));
        assert_eq!([at(0, 400), at(999, 400), at(500, 0), at(500, 799)], [LEFT, RIGHT, TOP, BOTTOM]);
        assert_eq!([at(0, 0), at(20, 2), at(2, 20)], [LEFT | TOP; 3]);
        assert_eq!([at(999, 0), at(980, 2), at(997, 20)], [RIGHT | TOP; 3]);
        assert_eq!([at(0, 799), at(20, 795), at(2, 780)], [LEFT | BOTTOM; 3]);
        assert_eq!([at(999, 799), at(980, 795), at(997, 780)], [RIGHT | BOTTOM; 3]);
        assert_eq!([at(500, 6), at(9, 400), at(20, 20), at(980, 780), at(990, 400)], [0; 5]);
    }

    #[test]
    fn the_arrow_points_along() {
        for (sides, arrow) in [(LEFT | TOP, IDC_SIZENWSE), (RIGHT | BOTTOM, IDC_SIZENWSE), (LEFT | BOTTOM, IDC_SIZENESW), (RIGHT | TOP, IDC_SIZENESW), (LEFT, IDC_SIZEWE), (BOTTOM, IDC_SIZENS)] {
            assert_eq!(shape(sides), arrow);
        }
    }
}
