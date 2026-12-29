use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub label: String,
    pub right: String,
    pub id: u32,
    pub is_on: bool,
    pub is_grey: bool,
    pub sub: Option<Vec<Item>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub path: String,
    pub id: u32,
    pub is_on: bool,
    pub is_grey: bool,
    pub is_switch: bool,
    pub is_choice: bool,
}

impl Line {
    pub fn name(&self) -> String {
        let (top, rest) = self.path.split_once(PART).unwrap_or(("", &self.path));
        let own = rest.rsplit(PART).next().unwrap_or(rest);
        if top == PUT_BACK {
            return "Putting it back".into();
        }
        if self.is_switch && !SWITCHES.contains(&top) && !top.is_empty() { format!("{top}, {own}") } else { own.to_string() }
    }
}

pub const PUT_BACK: &str = "Put back";
const PART: &str = " > ";
const SWITCHES: [&str; 2] = ["Changes", "Cheats"];

pub fn lines(menu: &[Item], before: &str) -> Vec<Line> {
    let one = |item: &Item| {
        let (name, beside) = parted(&item.label);
        if let Some(sub) = &item.sub {
            return lines(sub, &format!("{before}{name}{PART}"));
        }
        let beside = if item.right.is_empty() { beside } else { item.right.trim().to_string() };
        let bare = beside.strip_prefix('(').and_then(|text| text.strip_suffix(')')).unwrap_or(&beside);
        let path = if bare.is_empty() { format!("{before}{name}") } else { format!("{before}{name} ({bare})") };
        let line = Line { path, id: item.id, is_on: item.is_on, is_grey: item.is_grey, ..Line::default() };
        if item.id == 0 { Vec::new() } else { vec![line] }
    };
    menu.iter().flat_map(one).collect()
}

pub fn found<'a>(lines: &'a [Line], path: &str) -> Option<&'a Line> {
    let calm = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let wanted = calm(path);
    let is_near = |line: &&Line| {
        let own = calm(&line.path);
        let bare = own.split_once(" (").map_or(own.as_str(), |(bare, _)| bare);
        [own.as_str(), bare].iter().any(|own| *own == wanted || own.strip_suffix(&wanted).is_some_and(|before| before.ends_with(PART)))
    };
    lines.iter().find(|line| calm(&line.path) == wanted).or_else(|| {
        let mut near = lines.iter().filter(is_near);
        near.next().filter(|_| near.next().is_none())
    })
}

pub fn parted(text: &str) -> (String, String) {
    text.split_once("  ").map_or_else(|| (text.to_string(), String::new()), |(left, right)| (left.trim().to_string(), right.trim().to_string()))
}

unsafe fn one(menu: HMENU, at: u32) -> Item {
    let mut text = [0u16; 1024];
    let mut info = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STRING | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_FTYPE,
        dwTypeData: text.as_mut_ptr(),
        cch: text.len() as u32,
        ..Default::default()
    };
    if GetMenuItemInfoW(menu, at, 1, &mut info) == 0 || info.fType & MFT_SEPARATOR != 0 {
        return Item::default();
    }
    let name = String::from_utf16_lossy(&text[..(info.cch as usize).min(text.len())]).replace("&&", "&");
    let (label, right) = name.split_once('\t').unwrap_or((&name, ""));
    Item {
        label: label.to_string(),
        right: right.to_string(),
        id: if info.hSubMenu.is_null() { info.wID } else { 0 },
        is_on: info.fState & MFS_CHECKED != 0,
        is_grey: info.fState & MFS_GRAYED != 0,
        sub: (!info.hSubMenu.is_null()).then(|| read(info.hSubMenu)),
    }
}

pub fn read(menu: HMENU) -> Vec<Item> {
    unsafe { (0..GetMenuItemCount(menu).max(0) as u32).map(|at| one(menu, at)).collect() }
}
