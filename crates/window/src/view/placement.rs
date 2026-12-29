use super::*;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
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

fn first(cfg: &Config, layout: Layout, screen: RECT, work: RECT, border: (i32, i32)) -> Placement {
    let (cols, rows) = layout.dots();
    let (a, b) = (layout.game.1 * cfg.aspect[0], layout.game.0 * cfg.aspect[1]);
    let (wide, high) = if cfg.measured { (1710, 1237) } else { (cols * a, rows * b) };
    let (sw, sh) = (screen.right - screen.left, screen.bottom - screen.top);
    let (aw, ah) = ((work.right - work.left - border.0).max(1), (work.bottom - work.top - border.1).max(1));
    let limit = ah.min(((aw as usize * high) / wide) as i32).max(1);
    let target = ratio(sh, 1237, 2160).clamp(1, limit);
    let multiple = |unit: usize| ((target as usize + unit / 2) / unit * unit) as i32;
    let clean = [
        multiple(rows * (b / gcd(a, b))),
        multiple(rows),
        ratio(((ratio(target, wide, high) as usize + cols / 2) / cols * cols) as i32, high, wide),
    ];
    let h = if cfg.measured {
        target
    } else {
        clean.into_iter().find(|&h| h > 0 && h <= limit && (h - target).abs() * 100 <= target * 3).unwrap_or(target)
    };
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

impl Placement {
    fn rect(r: RECT) -> Self {
        Self { x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top, maximized: false }
    }

    fn visible(&self) -> bool {
        if self.width <= 0 || self.height <= 0 {
            return false;
        }
        let r = RECT {
            left: self.x, top: self.y,
            right: self.x.saturating_add(self.width), bottom: self.y.saturating_add(self.height),
        };
        !unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONULL) }.is_null()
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
        let saved = cfg.settings.placement.filter(Placement::visible);
        if let Some(p) = saved {
            p.apply(self.hwnd)?;
            if self.has_strip() && !cfg.settings.line {
                Placement { height: p.height + strip::added_to(self.whole().1 as i32), ..p }.apply(self.hwnd)?;
            }
        } else {
            let info = primary()?;
            for _ in 0..3 {
                let border = self.border()?;
                let p = first(cfg, frame.layout, info.rcMonitor, info.rcWork, border);
                Placement { width: p.width + border.0, height: p.height + border.1, ..p }.apply(self.hwnd)?;
                if self.client()? == p {
                    break;
                }
            }
        }
        let maximized = saved.is_some_and(|p| p.maximized);
        if cfg.fullscreen && (saved.is_some() || cfg.settings.placement.is_none()) {
            self.toggle_screen();
            if let Some(p) = &mut self.restore {
                p.maximized = maximized;
            }
        }
        let cmd = if maximized && !self.fullscreen { SW_SHOWMAXIMIZED } else { SW_SHOW };
        unsafe { ShowWindow(self.hwnd, cmd) };
        Ok(())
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
