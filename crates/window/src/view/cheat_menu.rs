use super::*;
use crate::cheats::{Action, State};

const CHEAT: usize = 0x4000;
const LOAD: usize = 0x6000;
const RESTART: usize = 0x7fff;
const MARK: &str = "[Cheats used]";

fn title(cfg: &Config, used: bool) -> String {
    if used { format!("{MARK}  {}", cfg.title) } else { cfg.title.clone() }
}

fn saved(name: &str, used: bool) -> String {
    if used { format!("{name}    {MARK}") } else { name.to_owned() }
}

impl Window {
    pub(super) unsafe fn add_cheats(&self, menu: HMENU, cfg: &Config, state: &State) -> Result<(), String> {
        let cheats = CreatePopupMenu();
        let saves = CreatePopupMenu();
        add(menu, MF_POPUP, cheats as usize, "Cheats")?;
        add(menu, MF_POPUP, saves as usize, "Saves")?;
        for (i, entry) in cfg.cheats.entries.iter().enumerate() {
            let flags = match state.on.get(i) {
                Some(true) => MF_CHECKED,
                Some(false) => MF_STRING,
                None => MF_GRAYED,
            };
            add(cheats, flags, CHEAT + i, &cfg.explained(&entry.name, &entry.sentence))?;
        }
        add(cheats, MF_SEPARATOR, 0, "")?;
        add(cheats, MF_GRAYED, 0, "Using a cheat marks this game and its saves.")?;
        add(cheats, MF_STRING, RESTART, "Start over with these choices...")?;
        if state.saves.is_empty() {
            add(saves, MF_GRAYED, 0, "No saved games yet")?;
        }
        for (i, (name, used)) in state.saves.iter().enumerate() {
            add(saves, MF_STRING, LOAD + i, &saved(name, *used))?;
        }
        if SetWindowTextW(self.hwnd, wide(&title(cfg, state.used)).as_ptr()) == 0 {
            return Err("cannot set the window title".into());
        }
        Ok(())
    }

    pub(super) fn game_action(&self, id: usize) -> Option<Action> {
        if (CHEAT..LOAD).contains(&id) {
            return Some(Action::Toggle(id - CHEAT));
        }
        let (action, text) = if (LOAD..RESTART).contains(&id) {
            (Action::Load(id - LOAD), "Load this save and leave the current game? Unsaved progress will be lost.")
        } else if id == RESTART {
            (Action::Restart, "Start over with the selected cheats? Turn them all off for a clean start. Unsaved progress will be lost.")
        } else {
            return None;
        };
        if self.checking_menus {
            return Some(action);
        }
        MENU.store(true, Ordering::Release);
        let answer = unsafe { MessageBoxW(self.hwnd, wide(text).as_ptr(), wide("Confirm").as_ptr(), MB_YESNO | MB_DEFBUTTON2) };
        MENU.store(false, Ordering::Release);
        (answer == IDYES).then_some(action)
    }

    pub fn check_cheats(&self, cfg: &Config, state: &State, selected: Option<usize>, used: bool) -> Result<(), String> {
        unsafe {
            let changes = GetSubMenu(self.menu, 0);
            let help = GetSubMenu(self.menu, 2);
            let menu = GetSubMenu(self.menu, 3);
            let saves = GetSubMenu(self.menu, 4);
            if label(self.menu, 3) != "Cheats" || label(self.menu, 4) != "Saves" || state.on.len() != cfg.cheats.entries.len() {
                return Err("missing Cheats or Saves menu".into());
            }
            for (i, entry) in cfg.cheats.entries.iter().enumerate() {
                for sub in [changes, help] {
                    if (0..GetMenuItemCount(sub)).any(|j| label(sub, j as usize).split("    ").next() == Some(cfg.called(&entry.name))) {
                        return Err(format!("cheat among settings or Help: {}", entry.name));
                    }
                }
                let flags = GetMenuState(menu, i as u32, MF_BYPOSITION);
                let on = Some(i) == selected;
                if (flags & MF_CHECKED != 0) != on || state.on[i] != on {
                    return Err(format!("wrong cheat selection: {}", entry.name));
                }
                if flags & (MF_GRAYED | MF_DISABLED) != 0 || GetMenuItemID(menu, i as i32) != (CHEAT + i) as u32
                    || label(menu, i) != cfg.explained(&entry.name, &entry.sentence)
                {
                    return Err(format!("wrong cheat menu item: {}", entry.name));
                }
            }
            let mut text = [0u16; 1024];
            let n = GetWindowTextW(self.hwnd, text.as_mut_ptr(), text.len() as i32);
            if state.used != used || String::from_utf16_lossy(&text[..n as usize]) != title(cfg, used) {
                return Err("wrong playthrough mark".into());
            }
            for (i, (name, marked)) in state.saves.iter().enumerate() {
                if label(saves, i) != saved(name, *marked) {
                    return Err(format!("wrong save mark for {name}"));
                }
            }
        }
        Ok(())
    }

    pub fn select_entry(&self, heading: &str, entry: &str) -> Result<(), String> {
        unsafe {
            let bar = GetMenu(self.hwnd);
            let at = (0..GetMenuItemCount(bar)).find(|&i| label(bar, i as usize) == heading)
                .ok_or_else(|| format!("missing {heading} menu"))?;
            let menu = GetSubMenu(bar, at);
            for i in 0..GetMenuItemCount(menu) {
                if label(menu, i as usize) != entry { continue; }
                let id = GetMenuItemID(menu, i);
                let flags = GetMenuState(menu, i as u32, MF_BYPOSITION);
                if id == u32::MAX || flags & (MF_GRAYED | MF_DISABLED) != 0 { break; }
                SendMessageW(self.hwnd, WM_COMMAND, id as usize, 0);
                return Ok(());
            }
        }
        Err(format!("no enabled {heading} entry for {entry}"))
    }

    pub fn select_cheat(&self, i: usize) -> Result<(), String> {
        let menu = unsafe { GetSubMenu(GetMenu(self.hwnd), 3) };
        let id = unsafe { GetMenuItemID(menu, i as i32) };
        if id != (CHEAT + i) as u32 {
            return Err("missing cheat menu command".into());
        }
        self.send(WM_COMMAND, id as usize, 0)
    }

    pub fn plant_setting(&mut self, name: &str) -> Result<(), String> {
        let sub = unsafe { GetSubMenu(self.menu, 0) };
        add(sub, MF_STRING, CHANGE + self.switches.len(), name)?;
        self.switches.clear();
        Ok(())
    }
}
