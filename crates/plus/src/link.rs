use crate::loose::Own;
use crate::page::{size_of_room, Page, Size, Tab, HEAD};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WIDE: i32 = 640;
const GAP: i32 = 4;

#[derive(Default)]
pub(crate) struct Link {
    pub is_out: AtomicBool,
    pub is_placed: AtomicBool,
    pub pulled: Mutex<Option<Own>>,
    pub opens: Mutex<Option<(i32, i32, i32)>>,
    pub shows: Mutex<Option<u32>>,
    pub size: Mutex<Option<Size>>,
    pub windows: [AtomicIsize; 2],
}

fn stand([left, top, right, bottom]: Own, game: &RECT, page: Option<RECT>, wide: i32, gap: i32) -> Own {
    let wide = wide.min(right - left);
    let from = page.map_or(game.right, |page| page.right.max(game.right)) + gap;
    let high = (game.bottom - game.top).min(bottom - top);
    let above = game.top.clamp(top, bottom - high);
    let beside = if from + wide <= right { from } else if game.left - gap - wide >= left { game.left - gap - wide } else { right - wide };
    [beside, above, beside + wide, above + high]
}

impl Page {
    fn other(&self) -> HWND {
        self.link.windows[usize::from(!self.is_map)].load(Ordering::Relaxed) as HWND
    }

    fn other_room(&self) -> Option<RECT> {
        let (window, mut room) = (self.other(), RECT::default());
        (!window.is_null() && unsafe { IsWindowVisible(window) != 0 && GetWindowRect(window, &mut room) != 0 }).then_some(room)
    }

    pub(crate) fn is_out(&self) -> bool {
        self.link.is_out.load(Ordering::Relaxed)
    }

    pub(crate) fn first_stand(&self, game: &RECT, area: &RECT) -> Own {
        stand([area.left, area.top, area.right, area.bottom], game, self.other_room(), self.u(WIDE), self.u(GAP))
    }

    pub(crate) fn takes_map_out(&mut self, is_out: bool) {
        self.link.is_out.store(is_out, Ordering::Relaxed);
        println!("the map stands {}", if is_out { "in its own window" } else { "in the plus page" });
        if !self.is_map && is_out && self.tab() == Tab::Map {
            self.turn_tab(Tab::Party);
        } else if !self.is_map && !is_out {
            self.turn_tab(Tab::Map);
        }
        self.touched();
    }

    pub(crate) fn hears_other(&mut self) {
        if !self.is_map {
            let place = self.link.opens.lock().unwrap().take();
            if let Some((level, x, y)) = place {
                self.kept.open = true;
                self.reads_at(level, x, y);
            }
            return;
        }
        let is_out = self.is_out();
        if is_out != self.kept.open {
            self.kept.open = is_out;
            self.touched();
        }
        let (pulled, number) = (self.link.pulled.lock().unwrap().take(), self.link.shows.lock().unwrap().take());
        if let Some(own) = pulled {
            self.kept.own = Some(own);
            self.touched();
        }
        if let Some(number) = number {
            self.shows_place(number);
        }
        *self.link.size.lock().unwrap() = self.kept.own.map(|[left, top, right, bottom]| (right - left, bottom - top));
    }

    pub(crate) fn pulls_map(&mut self, at: Size) {
        let (wide, high) = size_of_room(&self.room);
        let is_away = at.1 > self.heads() + self.u(HEAD) || at.1 < -self.u(HEAD) || !(0..wide).contains(&at.0);
        if !is_away && !self.is_out() {
            return;
        }
        let (map_wide, map_high) = self.link.size.lock().unwrap().unwrap_or((self.u(WIDE), high));
        let mut to = POINT { x: at.0, y: at.1 };
        unsafe { ClientToScreen(self.window, &mut to) };
        let (left, top) = (to.x - map_wide / 4, to.y - self.u(HEAD) / 2);
        *self.link.pulled.lock().unwrap() = Some([left, top, left + map_wide, top + map_high]);
        if !self.is_out() {
            self.takes_map_out(true);
        }
    }

    pub(crate) fn is_over_other(&self, at: Size) -> bool {
        let mut to = POINT { x: at.0, y: at.1 };
        unsafe { ClientToScreen(self.window, &mut to) };
        self.other_room().is_some_and(|room| (room.left..room.right).contains(&to.x) && (room.top..room.bottom).contains(&to.y))
    }

    pub(crate) fn over_the_game(&self) -> HWND {
        let other = self.other();
        unsafe {
            let over = GetWindow(self.game, GW_HWNDPREV);
            if over == other && !other.is_null() { GetWindow(other, GW_HWNDPREV) } else { over }
        }
    }

    pub(crate) fn rises(&self) {
        let other = self.other();
        if self.other_room().is_none() {
            return;
        }
        unsafe {
            let over = GetWindow(other, GW_HWNDPREV);
            if over != self.window {
                SetWindowPos(self.window, if over.is_null() { null_mut() } else { over }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_window_first_stands_where_there_is_room() {
        let (area, game) = ([0, 0, 5120, 2088], RECT { left: 801, top: 403, right: 2423, bottom: 1726 });
        let page = RECT { left: 2429, top: 403, right: 3509, bottom: 1726 };
        assert_eq!(stand(area, &game, Some(page), 960, 6), [3515, 403, 4475, 1726]);
        assert_eq!(stand([0, 0, 3600, 2088], &RECT { left: 1200, right: 2822, ..game }, Some(page), 960, 6), [234, 403, 1194, 1726]);
        assert_eq!(stand([0, 0, 2560, 1400], &game, None, 960, 6), [1600, 77, 2560, 1400]);
    }
}
