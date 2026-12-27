pub const KEY_COUNT: usize = 101;
pub type Keys = [u8; KEY_COUNT];
pub const NO_KEYS: Keys = [0; KEY_COUNT];

const NAMES: [&str; KEY_COUNT - 1] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "0",
    "q", "w", "e", "r", "t", "y", "u", "i", "o", "p",
    "a", "s", "d", "f", "g", "h", "j", "k", "l", "z",
    "x", "c", "v", "b", "n", "m",
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
    "escape", "tab", "backspace", "enter", "space",
    "leftalt", "rightalt", "leftctrl", "rightctrl", "leftshift", "rightshift",
    "capslock", "scrolllock", "numlock",
    "grave", "minus", "equals", "backslash", "leftbracket", "rightbracket",
    "semicolon", "quote", "period", "comma", "slash", "extra_lt_gt",
    "printscreen", "pause",
    "insert", "home", "pageup", "delete", "end", "pagedown",
    "left", "up", "down", "right",
    "kp1", "kp2", "kp3", "kp4", "kp5", "kp6", "kp7", "kp8", "kp9", "kp0",
    "kpdivide", "kpmultiply", "kpminus", "kpplus",
];

const OTHER_NAMES: [(&str, &str); 24] = [
    ("esc", "escape"), ("bksp", "backspace"), ("numpadenter", "enter"), ("altleft", "leftalt"), ("altright", "rightalt"),
    ("controlleft", "leftctrl"), ("controlright", "rightctrl"), ("shiftleft", "leftshift"), ("shiftright", "rightshift"),
    ("backquote", "grave"), ("equal", "equals"), ("bracketleft", "leftbracket"), ("bracketright", "rightbracket"),
    ("pgup", "pageup"), ("pgdn", "pagedown"), ("ins", "insert"), ("del", "delete"),
    ("numpaddivide", "kpdivide"), ("numpadmultiply", "kpmultiply"), ("numpadsubtract", "kpminus"), ("numpadadd", "kpplus"),
    ("intlbackslash", "extra_lt_gt"), ("printscrn", "printscreen"), ("ctrl", "leftctrl"),
];

const TYPED: [(&str, u16); 15] = [
    ("enter", 0x1C0D), ("escape", 0x011B), ("space", 0x3920), ("tab", 0x0F09), ("backspace", 0x0E08),
    ("up", 0x4800), ("down", 0x5000), ("left", 0x4B00), ("right", 0x4D00), ("home", 0x4700),
    ("end", 0x4F00), ("pageup", 0x4900), ("pagedown", 0x5100), ("insert", 0x5200), ("delete", 0x5300),
];

const ROWS: [(&[u8], &[u8], u8); 4] = [
    (b"1234567890-=", b"!@#$%^&*()_+", 0x02),
    (b"qwertyuiop[]", b"QWERTYUIOP{}", 0x10),
    (b"asdfghjkl;'`", b"ASDFGHJKL:\"~", 0x1E),
    (b"\\zxcvbnm,./", b"|ZXCVBNM<>?", 0x2B),
];

const F9: usize = 45;
const F12: usize = 48;
const CTRL: [usize; 2] = [56, 57];
const _: () = assert!(
    matches!(NAMES[F9 - 1].as_bytes(), b"f9")
        && matches!(NAMES[F12 - 1].as_bytes(), b"f12")
        && matches!(NAMES[CTRL[0] - 1].as_bytes(), b"leftctrl")
        && matches!(NAMES[CTRL[1] - 1].as_bytes(), b"rightctrl")
);

pub fn without_shortcuts(mut keys: Keys) -> Keys {
    keys[F12] = 0;
    if CTRL.iter().any(|&key| keys[key] != 0) {
        keys[F9] = 0;
    }
    keys
}

pub fn key_number(name: &str) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    let known = |name: &str| NAMES.iter().position(|&known| known == name).map(|place| place + 1);
    known(&lower)
        .or_else(|| OTHER_NAMES.iter().find(|other| other.0 == lower).and_then(|other| known(other.1)))
        .or_else(|| known(&format!("kp{}", lower.strip_prefix("numpad")?)))
        .or_else(|| ["arrow", "key", "digit"].iter().find_map(|start| lower.strip_prefix(start)).and_then(known))
}

pub fn key_name(number: usize) -> Option<&'static str> {
    NAMES.get(number.checked_sub(1)?).copied()
}

pub fn typed_key(name: &str) -> Option<u16> {
    if let [letter] = name.as_bytes() {
        return ROWS.iter().find_map(|(plain, shifted, scan)| {
            let place = plain.iter().position(|x| x == letter).or_else(|| shifted.iter().position(|x| x == letter))?;
            Some((*scan as u16 + place as u16) << 8 | *letter as u16)
        });
    }
    let own = key_name(key_number(name)?)?;
    if let Some(number) = own.strip_prefix('f').and_then(|number| number.parse::<u16>().ok()) {
        return (1..=10).contains(&number).then_some((0x3A + number) << 8);
    }
    TYPED.iter().find(|typed| typed.0 == own).map(|typed| typed.1)
}
