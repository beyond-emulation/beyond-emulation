use crate::loose::Own;
use crate::page::{Kept, Page};
use serde::{Deserialize, Serialize};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

pub const ANY: &str = "any other";
const LOOKS: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Stand {
    pub width: i32,
    pub detached: bool,
    pub own: Option<Own>,
}

unsafe extern "system" fn each(which: HMONITOR, _: HDC, room: *mut RECT, to: LPARAM) -> BOOL {
    let (mut across, mut along) = (96, 96);
    GetDpiForMonitor(which, MDT_EFFECTIVE_DPI, &mut across, &mut along);
    let RECT { left, top, right, bottom } = *room;
    (*(to as *mut Vec<(Own, u32)>)).push(([left, top, right, bottom], across));
    1
}

fn named(mut all: Vec<(Own, u32)>) -> String {
    all.sort_unstable();
    let name = |&([left, top, right, bottom], dots): &(Own, u32)| {
        let size = format!("{} x {} at {} percent", right - left, bottom - top, dots * 100 / 96);
        if (left, top) == (0, 0) { size } else { format!("{size} from {left}, {top}") }
    };
    all.iter().map(name).collect::<Vec<_>>().join(" and ")
}

pub fn screens() -> String {
    let mut all: Vec<(Own, u32)> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), &raw mut all as LPARAM) };
    named(all)
}

impl Kept {
    fn stand(&self) -> Stand {
        Stand { width: self.width, detached: self.detached, own: self.own }
    }

    pub(crate) fn stands_here(&mut self, screens: &str) {
        self.screens.insert(screens.into(), self.stand());
    }

    pub(crate) fn comes_from_before(&mut self) {
        if self.screens.is_empty() {
            self.stands_here(ANY);
        }
    }

    pub(crate) fn comes_to(&mut self, screens: &str, is_whole: impl Fn(Own) -> bool) {
        let stand = self.screens.get(screens).copied().unwrap_or_else(|| {
            let before = self.screens.get(ANY).copied().unwrap_or(Stand { own: None, ..self.stand() });
            Stand { own: before.own.filter(|own| is_whole(*own)), ..before }
        });
        (self.width, self.detached, self.own) = (stand.width, stand.detached, stand.own);
        self.stands_here(screens);
    }
}

impl Page {
    pub(crate) fn heeds_screens(&mut self) {
        if self.looked_at.elapsed() < LOOKS {
            return;
        }
        self.looked_at = Instant::now();
        let now = screens();
        if now.is_empty() || now == self.screens {
            return;
        }
        println!("the screen is now {now}");
        self.kept.stands_here(&self.screens);
        self.screens = now;
        self.comes_here();
        self.touched();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LARGE: &str = "5120 x 2160 at 150 percent";
    const SMALL: &str = "2560 x 1440 at 125 percent";
    const FAR: Own = [3000, 100, 4200, 1900];

    fn on(area: Own) -> impl Fn(Own) -> bool {
        move |own| own[0] >= area[0] && own[1] >= area[1] && own[2] <= area[2] && own[3] <= area[3]
    }

    #[test]
    fn a_screen_has_a_name_of_its_own() {
        assert_eq!(named(vec![([0, 0, 2560, 1440], 120)]), SMALL);
        assert_eq!(named(vec![([0, 0, 5120, 2160], 144), ([-1920, 200, 0, 1280], 96)]), "1920 x 1080 at 100 percent from -1920, 200 and 5120 x 2160 at 150 percent");
    }

    #[test]
    fn the_place_on_the_large_screen_returns_with_it() {
        let (large, small) = (on([0, 0, 5120, 2088]), on([0, 0, 2560, 1380]));
        for is_from_before in [true, false] {
            let mut kept = Kept { detached: true, width: 800, own: Some(FAR), ..Kept::default() };
            if is_from_before {
                kept.comes_from_before();
            } else {
                kept.stands_here(LARGE);
            }
            kept.comes_to(SMALL, &small);
            assert_eq!(kept.stand(), Stand { width: 800, detached: true, own: None });
            (kept.own, kept.width, kept.detached) = (Some([1500, 0, 2500, 1300]), 500, false);
            kept.stands_here(SMALL);
            kept.comes_to(LARGE, &large);
            assert_eq!(kept.stand(), Stand { width: 800, detached: true, own: Some(FAR) });
            kept.comes_to(SMALL, &small);
            assert_eq!(kept.stand(), Stand { width: 500, detached: false, own: Some([1500, 0, 2500, 1300]) });
        }
    }

    #[test]
    fn a_new_screen_takes_no_place_of_another() {
        let mut kept = Kept { detached: true, own: Some([1500, 0, 2500, 1300]), ..Kept::default() };
        kept.stands_here(SMALL);
        kept.comes_to(LARGE, on([0, 0, 5120, 2088]));
        assert_eq!(kept.stand(), Stand { width: 0, detached: true, own: None });
    }

    #[test]
    fn the_file_keeps_every_screen() {
        let mut kept = Kept { own: Some(FAR), detached: true, ..Kept::default() };
        kept.stands_here(LARGE);
        let read: Kept = toml::from_str(&toml::to_string(&kept).unwrap()).unwrap();
        assert_eq!(read, kept);
        let old: Kept = toml::from_str("open = true\ndetached = true\nown = [3000, 100, 4200, 1900]\n[places]\n").unwrap();
        assert!(old.screens.is_empty() && old.own == Some(FAR));
    }
}
