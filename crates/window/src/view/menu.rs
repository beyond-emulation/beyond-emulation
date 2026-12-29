use super::*;
use crate::choices::{Choice, Shown};

#[path = "cheat_menu.rs"]
mod cheat_menu;
#[path = "play_menu.rs"]
mod play_menu;

const SCREEN: usize = 1;
const CHANGE: usize = 100;
const COMMAND: usize = 0x8000;
const CHOICE: usize = 0xc000;
const MENU_END: usize = u16::MAX as usize + 1;
const CHOICES: usize = 64;

fn add(menu: HMENU, flags: u32, id: usize, label: &str) -> Result<(), String> {
    let label = wide(&label.replace('&', "&&"));
    if menu.is_null() || unsafe { AppendMenuW(menu, flags, id, label.as_ptr()) } == 0 {
        return Err(format!("cannot add menu item: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

fn label(menu: HMENU, index: usize) -> String {
    let mut name = [0u16; 1024];
    let n = unsafe { GetMenuStringW(menu, index as u32, name.as_mut_ptr(), name.len() as i32, MF_BYPOSITION) };
    String::from_utf16_lossy(&name[..n as usize]).replace("&&", "&")
}

impl Window {
    pub fn set_menu(&mut self, list: &[(String, bool)], cfg: &Config) -> Result<(), String> {
        let mut state = cfg.cheats.state.lock().unwrap();
        let mut places = cfg.places.state.lock().unwrap();
        if self.switches == list && !self.menu.is_null() && !state.dirty && !places.dirty {
            return Ok(());
        }
        if cfg.commands.len() > CHOICE - COMMAND {
            return Err("too many menu commands".into());
        }
        unsafe {
            let menu = CreateMenu();
            let changes = CreatePopupMenu();
            let help = CreatePopupMenu();
            add(menu, MF_POPUP, changes as usize, "Changes")?;
            add(menu, MF_STRING, SCREEN, "Full screen")?;
            add(menu, MF_POPUP, help as usize, "Help")?;
            if !cfg.cheats.entries.is_empty() {
                self.add_cheats(menu, cfg, &state)?;
            }
            self.add_play(menu, cfg, &places.list)?;
            self.add_help(help, cfg)?;
            self.commands.clear();
            for [change, label, key] in &cfg.commands {
                if list.iter().any(|(name, on)| name == change && *on) {
                    let key = machine::key_number(key).ok_or(format!("unknown menu key {key}"))?;
                    add(menu, MF_STRING, COMMAND + self.commands.len(), label)?;
                    self.commands.push(key);
                }
            }
            add(help, MF_STRING, 0, "Alt+Enter    Toggle full screen")?;
            add(help, MF_STRING, 0, "Close the window to save and continue next time")?;
            for (i, (name, on)) in list.iter().enumerate() {
                add(changes, if *on { MF_CHECKED } else { MF_STRING }, CHANGE + i, cfg.called(name))?;
                let line = cfg.help.get(name).map_or_else(|| cfg.called(name).to_string(), |text| cfg.explained(name, text));
                add(help, MF_STRING, 0, &line)?;
            }
            for line in &cfg.about {
                add(help, MF_STRING, 0, line)?;
            }
            if !self.fullscreen && self.bar.is_none() && SetMenu(self.hwnd, menu) == 0 {
                DestroyMenu(menu);
                return Err("cannot attach the game menu".into());
            }
            if !self.menu.is_null() {
                DestroyMenu(self.menu);
            }
            self.menu = menu;
            self.switches = list.to_vec();
            state.dirty = false;
            places.dirty = false;
            DrawMenuBar(self.hwnd);
            if cfg.stage.is_some() && !cfg.cheats.entries.is_empty() && !state.on.is_empty()
                && !cfg.stage.as_ref().is_some_and(|s| s == "menus" || s.starts_with("cheat-") || s.starts_with("resume-cheat-"))
            {
                self.check_cheats(cfg, &state, None, false)?;
            }
        }
        Ok(())
    }

    pub fn set_choices(&mut self, list: &[Choice], cfg: &Config, shown: &mut Shown) -> Result<(), String> {
        if list.len() > (MENU_END - CHOICE) / CHOICES {
            return Err("too many choice menus".into());
        }
        let bar = self.menu as usize;
        if shown.bar == Some(bar) && shown.list == list {
            return Ok(());
        }
        unsafe {
            if shown.bar == Some(bar) {
                for (name, ..) in &shown.list {
                    let at = (0..GetMenuItemCount(self.menu)).rev().find(|&at| label(self.menu, at as usize) == cfg.called(name));
                    at.map(|at| DeleteMenu(self.menu, at as u32, MF_BYPOSITION));
                }
            }
            for (number, (name, all, now)) in list.iter().enumerate() {
                let sub = CreatePopupMenu();
                for (which, one) in all.iter().take(CHOICES).enumerate() {
                    add(sub, if which == *now { MF_CHECKED } else { MF_STRING }, CHOICE + number * CHOICES + which, one)?;
                }
                add(self.menu, MF_POPUP, sub as usize, cfg.called(name))?;
            }
            DrawMenuBar(self.hwnd);
        }
        *shown = Shown { bar: Some(bar), list: list.to_vec() };
        Ok(())
    }

    pub(super) fn menu_action(&mut self, id: usize, ctl: &Controls) {
        if id == SCREEN {
            self.toggle_screen();
        } else if (CHOICE..MENU_END).contains(&id) {
            let _ = ctl.send.send(Input::Choose((id - CHOICE) / CHOICES, (id - CHOICE) % CHOICES));
        } else if let Some(&key) = self.commands.get(id.wrapping_sub(COMMAND)) {
            let _ = ctl.send.send(Input::Key(key, true, false, false));
            let _ = ctl.send.send(Input::Key(key, false, false, false));
        } else if let Some((name, _)) = self.switches.get(id.wrapping_sub(CHANGE)) {
            let _ = ctl.send.send(Input::Toggle(name.clone()));
        } else if self.open_chapter(id) {
        } else if let Some(action) = self.play_action(id).or_else(|| self.game_action(id)) {
            let _ = ctl.send.send(Input::Game(action));
        }
    }

    pub fn desktop_size() -> Size {
        unsafe { (GetSystemMetrics(SM_CXSCREEN) as usize, GetSystemMetrics(SM_CYSCREEN) as usize) }
    }

    pub fn check_omitted(&self, cfg: &Config) -> Result<(), String> {
        for name in &cfg.without {
            unsafe {
                for menu in [self.menu, GetSubMenu(self.menu, 0), GetSubMenu(self.menu, 2)] {
                    if (0..GetMenuItemCount(menu)).any(|i| label(menu, i as usize).split("    ").next() == Some(cfg.called(name))) {
                        return Err(format!("omitted switch in menu or help: {name}"));
                    }
                }
            }
            println!("PASS omitted {name} off and absent from menus and help");
        }
        Ok(())
    }

    pub fn menu_count(&self, switches: &[(String, bool)], cfg: &Config) -> (usize, usize) {
        let mut counts = (0, 0);
        unsafe {
            let menu = GetMenu(self.hwnd);
            let changes = GetSubMenu(menu, 0);
            let help = GetSubMenu(menu, 2);
            for (i, (name, on)) in switches.iter().enumerate() {
                let flags = GetMenuState(changes, i as u32, MF_BYPOSITION);
                let enabled = flags & (MF_GRAYED | MF_DISABLED) == 0;
                let checked = flags & MF_CHECKED != 0;
                let id = GetMenuItemID(changes, i as i32);
                counts.0 += usize::from(enabled && checked == *on && label(changes, i) == cfg.called(name) && id == (CHANGE + i) as u32);
                counts.1 += usize::from(label(help, i + 2 + self.first).split("    ").next() == Some(cfg.called(name)));
            }
        }
        counts
    }

    pub fn choose_command(&self, text: &str) -> Result<(), String> {
        unsafe {
            let menu = GetMenu(self.hwnd);
            for i in 0..GetMenuItemCount(menu) {
                if label(menu, i as usize) != text { continue; }
                let id = GetMenuItemID(menu, i);
                let flags = GetMenuState(menu, i as u32, MF_BYPOSITION);
                if id == u32::MAX || flags & (MF_GRAYED | MF_DISABLED) != 0 { break; }
                if PostMessageW(self.hwnd, WM_COMMAND, id as usize, 0) != 0 {
                    println!("Selected menu item {text} id={id}");
                    return Ok(());
                }
            }
        }
        Err(format!("no enabled menu command {text}"))
    }

    pub fn remove_entry(&mut self, help: bool) {
        unsafe {
            let sub = GetSubMenu(self.menu, if help { 2 } else { 0 });
            DeleteMenu(sub, if help { 2 + self.first as u32 } else { 0 }, MF_BYPOSITION);
        }
        self.switches.clear();
    }

    pub fn shrink(&mut self, small: bool) {
        unsafe {
            if small {
                GetWindowRect(self.hwnd, &mut self.bounds);
            }
            let r = self.bounds;
            let factor = if small { ((r.bottom - r.top + 329) / 330).max(3) } else { 1 };
            SetWindowPos(
                self.hwnd,
                null_mut(),
                r.left,
                r.top,
                (r.right - r.left) / factor,
                (r.bottom - r.top) / factor,
                SWP_NOZORDER,
            );
        }
    }

    fn send(&self, msg: u32, w: usize, l: isize) -> Result<(), String> {
        if unsafe { PostMessageW(self.hwnd, msg, w, l) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }

    pub fn choose(&self, index: usize) -> Result<(), String> {
        let menu = unsafe { GetSubMenu(GetMenu(self.hwnd), 0) };
        let id = unsafe { GetMenuItemID(menu, index as i32) };
        self.send(WM_COMMAND, id as usize, 0)
    }

    pub fn alt_enter(&self) -> Result<(), String> {
        self.send(WM_SYSKEYDOWN, VK_RETURN as usize, 1 << 29)?;
        self.send(WM_SYSKEYUP, VK_RETURN as usize, 7 << 29)
    }

    pub fn close(&self) -> Result<(), String> {
        self.send(WM_CLOSE, 0, 0)
    }

    pub fn pixel(&self, [x, y]: [usize; 2]) -> (usize, usize) {
        let (w, h) = self.layout.dots();
        let r = self.dest;
        (
            r.left as usize + (x + self.layout.left) * (r.right - r.left) as usize / w,
            r.top as usize + (y + self.layout.top) * (r.bottom - r.top) as usize / h,
        )
    }

    pub fn click(&self, at: [usize; 2]) -> Result<(), String> {
        let (x, y) = self.pixel(at);
        let pos = (x | (y << 16)) as isize;
        self.send(WM_LBUTTONDOWN, 1, pos)?;
        self.send(WM_LBUTTONUP, 0, pos)
    }

    pub fn capture(&self) -> Result<Picture, String> {
        let (width, height) = self.size();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = GetDC(self.hwnd);
            let dst = CreateCompatibleDC(dc);
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old = SelectObject(dst, bitmap);
            let ok = BitBlt(dst, 0, 0, width as i32, height as i32, dc, 0, 0, SRCCOPY);
            GdiFlush();
            let picture = if bits.is_null() || ok == 0 {
                Err("cannot capture the client area".to_string())
            } else {
                let mut pixels = std::slice::from_raw_parts(bits.cast::<u32>(), width * height).to_vec();
                if let Some(seen) = self.seen() {
                    let (left, top) = (self.dest.left as usize, self.dest.top as usize);
                    let wide = seen.width.min(width.saturating_sub(left));
                    for (row, from) in pixels.chunks_exact_mut(width).skip(top).zip(seen.pixels.chunks_exact(seen.width)) {
                        row[left..left + wide].copy_from_slice(&from[..wide]);
                    }
                }
                Ok(Picture { width, height, pixels })
            };
            SelectObject(dst, old);
            DeleteObject(bitmap);
            DeleteDC(dst);
            ReleaseDC(self.hwnd, dc);
            picture
        }
    }
}
