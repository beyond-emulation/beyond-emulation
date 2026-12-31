use super::*;
use plus::{Needs, Room};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
pub(crate) struct Placement {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    maximized: bool,
}

fn monitor(handle: HMONITOR) -> Result<MONITORINFO, String> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(handle, &mut info) } == 0 {
        return Err(format!("cannot measure monitor: {}", std::io::Error::last_os_error()));
    }
    Ok(info)
}

fn primary() -> Result<MONITORINFO, String> {
    monitor(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

fn ratio(value: i32, num: usize, den: usize) -> i32 {
    ((value as usize * num + den / 2) / den) as i32
}

fn proportion(cfg: &Config, layout: Layout) -> Size {
    let (cols, rows) = layout.dots();
    if cfg.measured { (1710, 1237) } else { (cols * layout.game.1 * cfg.aspect[0], rows * layout.game.0 * cfg.aspect[1]) }
}

fn clean(cfg: &Config, layout: Layout, target: i32, limit: i32) -> i32 {
    if cfg.measured {
        return target;
    }
    let ((cols, rows), (wide, high)) = (layout.dots(), proportion(cfg, layout));
    let (a, b) = (layout.game.1 * cfg.aspect[0], layout.game.0 * cfg.aspect[1]);
    let multiple = |unit: usize| ((target as usize + unit / 2) / unit * unit) as i32;
    let clean = [
        multiple(rows * (b / gcd(a, b))),
        multiple(rows),
        ratio(((ratio(target, wide, high) as usize + cols / 2) / cols * cols) as i32, high, wide),
    ];
    clean.into_iter().find(|&h| h > 0 && h <= limit && (h - target).abs() * 100 <= target * 3).unwrap_or(target)
}

fn first(cfg: &Config, layout: Layout, screen: RECT, work: RECT, border: (i32, i32)) -> Placement {
    let (wide, high) = proportion(cfg, layout);
    let (sw, sh) = (screen.right - screen.left, screen.bottom - screen.top);
    let (aw, ah) = ((work.right - work.left - border.0).max(1), (work.bottom - work.top - border.1).max(1));
    let limit = ah.min(((aw as usize * high) / wide) as i32).max(1);
    let target = ratio(sh, 1237, 2160).clamp(1, limit);
    let h = clean(cfg, layout, target, limit);
    let width = ratio(h, wide, high).clamp(1, aw);
    let x = screen.left + ratio(sw, 540, 5120);
    let y = screen.top + ratio(sh, 451, 2160);
    Placement {
        x: x.clamp(work.left, work.left + aw - width),
        y: y.clamp(work.top, work.top + ah - h),
        width,
        height: h,
        maximized: false,
    }
}

struct Fit<'a> {
    work: RECT,
    border: (i32, i32),
    shape: Size,
    least: i32,
    clean: &'a dyn Fn(i32) -> i32,
    page: &'a dyn Fn(i32) -> Option<Room>,
}

impl Fit<'_> {
    fn smaller(&self, (wide, high): (i32, i32), most: (i32, i32)) -> (i32, i32) {
        if wide <= most.0 && high <= most.1 {
            return (wide, high);
        }
        let ((bw, bh), (sw, sh)) = (self.border, self.shape);
        let across = (most.0.min(wide) - bw).max(1) as usize;
        let limit = (most.1.min(high) - bh).min((across * sh / sw) as i32).max(1);
        let high = (self.clean)(limit).min(limit);
        (ratio(high, sw, sh) + bw, high + bh)
    }

    fn whole(&self, p: Placement, is_own: bool) -> Placement {
        let RECT { left, top, right, bottom } = self.work;
        let (across, along) = (right - left, bottom - top);
        let is_whole = p.x >= left && p.y >= top && p.x + p.width <= right && p.y + p.height <= bottom;
        let beside = (p.x - left).max(right - p.x - p.width);
        if is_own && is_whole && (self.page)(p.height).is_none_or(|page| beside >= page.gap + page.floor) {
            return p;
        }
        let (mut wide, mut high) = self.smaller((p.width, p.height), (across, along));
        let most = (self.page)(high).map(|page| across - page.gap - page.floor).filter(|&most| most >= self.least);
        if let Some(most) = most {
            (wide, high) = self.smaller((wide, high), (most, along));
        }
        let taken = (self.page)(high).map_or(0, |page| (page.gap + page.wide).min(across - wide));
        let put = |at: i32, from: i32, free: i32| if (from..=from + free).contains(&at) { at } else { from + free / 2 };
        Placement { x: put(p.x, left, across - wide - taken), y: put(p.y, top, along - high), width: wide, height: high, ..p }
    }
}

impl Placement {
    fn rect(r: RECT) -> Self {
        Self { x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top, maximized: false }
    }

    fn room(&self) -> RECT {
        RECT { left: self.x, top: self.y, right: self.x.saturating_add(self.width), bottom: self.y.saturating_add(self.height) }
    }

    fn is_whole(&self) -> bool {
        let r = self.room();
        let work = monitor(unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) }).map(|info| info.rcWork).unwrap_or_default();
        r.left >= work.left && r.top >= work.top && r.right <= work.right && r.bottom <= work.bottom
    }

    fn apply(&self, hwnd: HWND) -> Result<(), String> {
        if unsafe { SetWindowPos(hwnd, null_mut(), self.x, self.y, self.width, self.height,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED) } == 0 {
            return Err(format!("cannot place window: {}", std::io::Error::last_os_error()));
        }
        Ok(())
    }
}

impl Window {
    fn outer(&self) -> Result<Placement, String> {
        let mut r = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut r) } == 0 {
            return Err("cannot measure window".into());
        }
        Ok(Placement::rect(r))
    }

    fn client(&self) -> Result<Placement, String> {
        let (w, h) = self.size();
        Ok(Placement { width: w as i32, height: h as i32, ..self.outer()? })
    }

    fn border(&self) -> Result<(i32, i32), String> {
        let p = self.outer()?;
        let (w, h) = self.size();
        Ok((p.width - w as i32, p.height - h as i32))
    }

    pub fn placement(&self) -> Result<Placement, String> {
        if let Some(p) = self.restore {
            return Ok(p);
        }
        unsafe {
            let bar = self.bar.unwrap_or(0);
            if IsZoomed(self.hwnd) == 0 && IsIconic(self.hwnd) == 0 {
                return self.outer().map(|p| Placement { height: p.height + bar, ..p });
            }
            let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(self.hwnd, &mut wp) == 0 {
                return Err("cannot read normal window placement".into());
            }
            let mut p = Placement::rect(wp.rcNormalPosition);
            let info = monitor(MonitorFromRect(&wp.rcNormalPosition, MONITOR_DEFAULTTONEAREST))?;
            p.x += info.rcWork.left - info.rcMonitor.left;
            p.y += info.rcWork.top - info.rcMonitor.top;
            p.height += bar;
            p.maximized = wp.showCmd == SW_SHOWMAXIMIZED as u32 || wp.flags & WPF_RESTORETOMAXIMIZED != 0;
            Ok(p)
        }
    }

    pub fn present(&mut self, frame: &Frame, cfg: &Config) -> Result<(), String> {
        if !self.opening {
            return Ok(());
        }
        self.opening = false;
        self.first_layout = Some(frame.layout);
        self.screens = plus::screens();
        if self.has_strip() && !cfg.settings.line {
            let bars = self.outer()?.height - self.whole().1 as i32;
            self.stands.values_mut().for_each(|p| p.height += strip::added_to(p.height - bars));
        }
        let needs = self.beside.as_ref().and_then(|beside| beside.needs());
        let (mut was, mut now) = (Placement::default(), Placement::default());
        for _ in 0..3 {
            let border = self.border()?;
            let is_own;
            (was, is_own) = self.remembered(cfg, frame.layout)?;
            now = self.fitted(was, is_own, needs, cfg, frame.layout)?;
            now.apply(self.hwnd)?;
            if self.border()? == border && self.outer()? == (Placement { maximized: false, ..now }) {
                break;
            }
        }
        println!("the game's window stands at {},{} {}x{}, remembered or first {},{} {}x{}", now.x, now.y, now.width, now.height, was.x, was.y, was.width, was.height);
        let maximized = now.maximized && !cfg.guide.charts();
        if cfg.fullscreen {
            self.toggle_screen();
            if let Some(p) = &mut self.restore {
                p.maximized = maximized;
            }
        }
        let cmd = if maximized && !self.fullscreen { SW_SHOWMAXIMIZED } else { SW_SHOW };
        unsafe { ShowWindow(self.hwnd, cmd) };
        Ok(())
    }

    fn remembered(&self, cfg: &Config, layout: Layout) -> Result<(Placement, bool), String> {
        let (info, border) = (primary()?, self.border()?);
        let p = first(cfg, layout, info.rcMonitor, info.rcWork, border);
        let first = Placement { width: p.width + border.0, height: p.height + border.1, ..p };
        let of = |screens: &str| self.stands.get(screens).copied().filter(|p| p.width > 0 && p.height > 0);
        let own = of(&self.screens).or_else(|| of(plus::ANY).filter(Placement::is_whole));
        let largest = self.stands.values().copied().filter(|p| p.width > first.width && p.height > 0).max_by_key(|p| p.width);
        Ok(own.map_or((largest.unwrap_or(first), false), |p| (p, true)))
    }

    fn fitted(&self, p: Placement, is_own: bool, needs: Option<Needs>, cfg: &Config, layout: Layout) -> Result<Placement, String> {
        let work = monitor(unsafe { MonitorFromRect(&p.room(), MONITOR_DEFAULTTONEAREST) })?.rcWork;
        let (unit, border) = (unsafe { GetDpiForWindow(self.hwnd) as i32 }.max(96), self.border()?);
        let fit = Fit {
            work,
            border,
            shape: proportion(cfg, layout),
            least: layout.dots().0 as i32 * unit / 96 + border.0,
            clean: &|high| clean(cfg, layout, high, high),
            page: &|high| needs.map(|needs| needs.room(high, unit)),
        };
        Ok(fit.whole(p, is_own))
    }

    pub fn stands(&self) -> Result<BTreeMap<String, Placement>, String> {
        let (mut stands, now) = (self.stands.clone(), plus::screens());
        if !self.opening && !now.is_empty() && (now == self.screens || !stands.contains_key(&now)) {
            stands.insert(now, self.placement()?);
        }
        Ok(stands)
    }

    fn taller(&self, by: i32) {
        unsafe {
            if IsZoomed(self.hwnd) == 0 {
                let _ = self.outer().and_then(|p| Placement { height: p.height + by, ..p }.apply(self.hwnd));
                return;
            }
            let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(self.hwnd, &mut wp) != 0 {
                wp.rcNormalPosition.bottom += by;
                SetWindowPlacement(self.hwnd, &wp);
            }
        }
    }

    pub(super) fn bar_follows(&mut self) {
        let goes = self.beside.as_ref().is_some_and(|beside| beside.is_open());
        if self.opening || self.fullscreen || self.menu.is_null() || goes == self.bar.is_some() || unsafe { IsIconic(self.hwnd) } != 0 {
            return;
        }
        let high = self.whole().1 as i32;
        unsafe { SetMenu(self.hwnd, if goes { null_mut() } else { self.menu }) };
        let by = match self.bar.take() {
            Some(bar) => bar,
            None => high - self.whole().1 as i32,
        };
        self.bar = goes.then_some(-by);
        self.taller(by);
    }

    pub(super) fn toggle_screen(&mut self) {
        unsafe {
            if let Some(p) = self.restore.take() {
                SetWindowLongW(self.hwnd, GWL_STYLE, (WS_VISIBLE | WS_OVERLAPPEDWINDOW) as i32);
                SetMenu(self.hwnd, self.menu);
                let _ = p.apply(self.hwnd);
                if p.maximized {
                    ShowWindow(self.hwnd, SW_MAXIMIZE);
                }
                self.fullscreen = false;
            } else {
                let Ok(p) = self.placement() else { return };
                let Ok(info) = monitor(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST)) else { return };
                self.restore = Some(p);
                self.bar = None;
                if p.maximized {
                    ShowWindow(self.hwnd, SW_RESTORE);
                }
                SetMenu(self.hwnd, null_mut());
                SetWindowLongW(self.hwnd, GWL_STYLE, (WS_VISIBLE | WS_POPUP) as i32);
                let _ = Placement::rect(info.rcMonitor).apply(self.hwnd);
                self.fullscreen = true;
            }
        }
    }

    pub fn check_first(&self, cfg: &Config) -> Result<(), String> {
        let info = primary()?;
        let s = info.rcMonitor;
        let layout = self.first_layout.ok_or("missing first picture")?;
        let expected = first(cfg, layout, s, info.rcWork, self.border()?);
        let actual = self.client()?;
        let outer = self.outer()?;
        if actual != expected || self.fullscreen || outer.x < s.left || outer.y < s.top
            || outer.x + outer.width > s.right || outer.y + outer.height > s.bottom {
            return Err(format!("first window {actual:?}, expected {expected:?}"));
        }
        let (x, y) = self.layout.dots();
        let (w, h) = (self.dest.right - self.dest.left, self.dest.bottom - self.dest.top);
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        println!("PASS first window {}x{} at {},{} on {}x{} {} dpi, {}x{} dots to {}x{}, scale {:.4} x {:.4}",
            actual.width, actual.height, actual.x, actual.y, s.right - s.left, s.bottom - s.top, dpi,
            x, y, w, h, w as f64 / x as f64, h as f64 / y as f64);
        if (s.right - s.left, s.bottom - s.top, dpi) != (5120, 2160, 144) {
            let owner = RECT { right: 5120, bottom: 2160, ..Default::default() };
            let p = first(cfg, layout, owner, owner, (22, 86));
            let (r, _) = fit(self.layout, (p.width as usize, p.height as usize), cfg);
            println!("Owner monitor {p:?}, picture {}x{}", r.right - r.left, r.bottom - r.top);
        }
        Ok(())
    }

    pub fn move_for_check(&self, out: &std::path::Path) -> Result<(), String> {
        let before = self.outer()?;
        let work = primary()?.rcWork;
        let moved = Placement {
            x: work.left + (before.x - work.left) / 2 + 1,
            y: work.top + (before.y - work.top) / 2 + 1,
            width: before.width * 4 / 5,
            height: before.height * 4 / 5,
            maximized: false,
        };
        moved.apply(self.hwnd)?;
        if self.outer()? != moved || moved.x == before.x || moved.y == before.y {
            return Err("window did not move and resize".into());
        }
        let witness = toml::to_string(&self.client()?).map_err(|e| e.to_string())?;
        game::write(&out.join("moved.toml"), witness.as_bytes())
    }

    pub fn check_again(&self, out: &std::path::Path) -> Result<(), String> {
        let text = std::fs::read_to_string(out.join("moved.toml")).map_err(|e| e.to_string())?;
        let expected: Placement = toml::from_str(&text).map_err(|e| e.to_string())?;
        let actual = self.client()?;
        if actual != expected || self.fullscreen {
            return Err(format!("reopened window {actual:?}, expected {expected:?}"));
        }
        println!("PASS reopened window {}x{} at {},{}", actual.width, actual.height, actual.x, actual.y);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIS: Placement = Placement { x: 540, y: 451, width: 1622, height: 1286, maximized: false };
    const LARGE: RECT = RECT { left: 0, top: 0, right: 5120, bottom: 2088 };
    const TODAY: RECT = RECT { left: 0, top: 0, right: 2560, bottom: 1380 };

    fn fits(work: RECT, unit: i32, page: Option<(i32, i32)>, p: Placement, is_own: bool) -> Placement {
        let u = |of: i32| of * unit / 96;
        let room = |_| page.map(|(floor, wide)| Room { gap: u(4), floor: u(floor), wide: u(wide) });
        Fit { work, border: (22, 86), shape: (4, 3), least: u(320) + 22, clean: &|high| high, page: &room }.whole(p, is_own)
    }

    fn at(p: Placement) -> [i32; 4] {
        [p.x, p.y, p.width, p.height]
    }

    #[test]
    fn a_place_of_the_large_screen_stands_whole_on_a_small_one() {
        let page = Some((480, 720));
        assert_eq!(fits(LARGE, 144, page, HIS, true), HIS);
        assert_eq!(fits(LARGE, 144, page, HIS, false), HIS);
        assert_eq!(at(fits(TODAY, 120, page, HIS, false)), [16, 47, 1622, 1286]);
        assert_eq!(at(fits(TODAY, 120, None, HIS, false)), [540, 47, 1622, 1286]);
        assert_eq!(at(fits(TODAY, 120, page, Placement { width: 2422, height: 1886, ..HIS }, false)), [0, 0, 1747, 1380]);
        assert_eq!(at(fits(RECT { right: 1920, bottom: 1032, ..TODAY }, 96, page, HIS, false)), [0, 0, 1283, 1032]);
        assert_eq!(at(fits(RECT { right: 1366, bottom: 720, ..TODAY }, 96, page, HIS, false)), [0, 0, 867, 720]);
    }

    #[test]
    fn his_own_place_stays_unless_the_page_would_be_squeezed() {
        let page = Some((480, 720));
        let near = Placement { x: 300, y: 80, ..HIS };
        assert_eq!(fits(TODAY, 120, page, near, true), near);
        assert_eq!(at(fits(TODAY, 120, page, near, false)), [16, 80, 1622, 1286]);
        assert_eq!(at(fits(TODAY, 120, page, Placement { x: 540, ..near }, true)), [16, 80, 1622, 1286]);
        assert_eq!(fits(TODAY, 120, None, Placement { x: 540, ..near }, true), Placement { x: 540, ..near });
        let right = Placement { x: 938, ..near };
        assert_eq!(fits(TODAY, 120, page, right, true), right);
    }

    #[test]
    fn everything_is_whole_on_every_screen() {
        for (right, bottom, unit) in [(5120, 2088, 144), (3840, 2088, 192), (2880, 1704, 192), (2560, 1380, 120), (2560, 1392, 96), (1920, 1128, 144), (1920, 1032, 96), (1680, 1002, 96), (1366, 720, 96), (1280, 740, 120)] {
            for from in [0, -1920] {
                let work = RECT { left: from, top: 0, right: from + right, bottom };
                for (x, y, width, height) in [(540, 451, 1622, 1286), (801, 403, 1622, 1323), (3400, 900, 1622, 1286), (-700, -300, 1622, 1286), (100, 50, 2600, 2000), (4000, 1500, 900, 700), (0, 0, 3000, 1100), (20, 20, 900, 1700)] {
                    for page in [None, Some((480, 720)), Some((720, 720)), Some((480, 1200)), Some((400, 400))] {
                        let p = Placement { x, y, width, height, maximized: false };
                        let now = fits(work, unit, page, p, false);
                        assert!(now.x >= work.left && now.y >= 0 && now.x + now.width <= work.right && now.y + now.height <= bottom, "{now:?} on {right}x{bottom}");
                        assert!(now.width <= width && now.height <= height);
                        assert!((now.width, now.height) == (width, height) || ((now.width - 22) * 3 - (now.height - 86) * 4).abs() <= 4, "{now:?} of {p:?}");
                        if let Some((floor, _)) = page.filter(|(floor, _)| right - (4 + floor) * unit / 96 >= 320 * unit / 96 + 22) {
                            assert!(work.right - now.x - now.width >= (4 + floor) * unit / 96 - 1, "{now:?} leaves too little on {right}x{bottom} at {unit}");
                        }
                        assert_eq!(fits(work, unit, page, now, true), now);
                    }
                }
            }
        }
    }

    #[test]
    fn a_file_from_before_keeps_its_place_and_a_new_one_every_screen() {
        let read = |text: &str| toml::from_str::<crate::Settings>(text).unwrap().stands();
        let place = "x = 540\ny = 451\nwidth = 1622\nheight = 1286\nmaximized = false\n";
        let before = BTreeMap::from([(plus::ANY.to_string(), HIS)]);
        assert_eq!(read(&format!("fullscreen = false\n[placement]\n{place}[changes]\n")), before);
        let small = Placement { x: 16, y: 47, ..HIS };
        let screens = BTreeMap::from([(plus::ANY.to_string(), HIS), ("2560 x 1440 at 125 percent".to_string(), small)]);
        let text = toml::to_string(&crate::Settings { screens: screens.clone(), ..Default::default() }).unwrap();
        assert!(!text.contains("placement"));
        assert_eq!(read(&text), screens);
    }

    #[test]
    fn where_nothing_fits_the_game_stands_at_the_left() {
        assert_eq!(at(fits(RECT { right: 800, bottom: 552, ..TODAY }, 96, Some((480, 720)), HIS, false)), [0, 0, 643, 552]);
    }
}
