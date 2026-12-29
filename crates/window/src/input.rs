use machine::{key_name, key_number, Keys, NO_KEYS};
use std::collections::BTreeMap;
use std::sync::mpsc::Sender;
use windows_sys::Win32::UI::Input::XboxController::*;

pub enum Input {
    Key(usize, bool, bool, bool),
    Move(i32, i32, i32, i32),
    Aim(i32, i32),
    Click(i32, i32, usize, bool),
    Wake(i32, i32, usize),
    Here,
    Toggle(String),
    Choose(usize, usize),
    Stick(&'static str, i32),
    Game(crate::cheats::Action),
    Blur,
}

impl Input {
    pub fn shows_him(&self) -> bool {
        match self {
            Input::Click(.., down) => *down,
            Input::Stick(_, value) => value.abs() >= FULL / 2,
            Input::Wake(..) | Input::Here => true,
            _ => false,
        }
    }
}

const SCANS: &str = "- escape 1 2 3 4 5 6 7 8 9 0 minus equals backspace tab
q w e r t y u i o p leftbracket rightbracket enter leftctrl
a s d f g h j k l semicolon quote grave leftshift backslash
z x c v b n m comma period slash rightshift kpmultiply leftalt space capslock
f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 numlock scrolllock kp7 kp8 kp9 kpminus
kp4 kp5 kp6 kpplus kp1 kp2 kp3 kp0 - - - extra_lt_gt f11 f12";

fn scans() -> impl Iterator<Item = (usize, &'static str)> {
    SCANS.split_ascii_whitespace().enumerate().chain([
        (0x11c, "enter"),
        (0x11d, "rightctrl"),
        (0x135, "kpdivide"),
        (0x137, "printscreen"),
        (0x138, "rightalt"),
        (0x145, "numlock"),
        (0x147, "home"),
        (0x148, "up"),
        (0x149, "pageup"),
        (0x14b, "left"),
        (0x14d, "right"),
        (0x14f, "end"),
        (0x150, "down"),
        (0x151, "pagedown"),
        (0x152, "insert"),
        (0x153, "delete"),
    ])
}

pub fn scan(key: usize) -> Option<usize> {
    let name = key_name(key)?;
    scans().find(|&(_, k)| k == name).map(|(n, _)| n)
}

pub fn key(scan: usize) -> Option<usize> {
    key_number(scans().find(|&(n, _)| n == scan)?.1)
}

const BUTTONS: &[(&str, u16)] = &[
    ("a", XINPUT_GAMEPAD_A),
    ("b", XINPUT_GAMEPAD_B),
    ("x", XINPUT_GAMEPAD_X),
    ("y", XINPUT_GAMEPAD_Y),
    ("start", XINPUT_GAMEPAD_START),
    ("back", XINPUT_GAMEPAD_BACK),
    ("lb", XINPUT_GAMEPAD_LEFT_SHOULDER),
    ("rb", XINPUT_GAMEPAD_RIGHT_SHOULDER),
    ("ls", XINPUT_GAMEPAD_LEFT_THUMB),
    ("rs", XINPUT_GAMEPAD_RIGHT_THUMB),
    ("up", XINPUT_GAMEPAD_DPAD_UP),
    ("down", XINPUT_GAMEPAD_DPAD_DOWN),
    ("left", XINPUT_GAMEPAD_DPAD_LEFT),
    ("right", XINPUT_GAMEPAD_DPAD_RIGHT),
];

const POSITIONS: [&str; 6] = ["left_x", "left_y", "right_x", "right_y", "lt", "rt"];
const FULL: i32 = 1000;
const GRAIN: i32 = 25;

#[derive(Clone)]
pub struct Pad(Vec<(u32, usize)>);

fn active(pad: &XINPUT_GAMEPAD) -> u32 {
    let mut bits = pad.wButtons as u32;
    for (index, value) in [pad.sThumbLX, pad.sThumbLY, pad.sThumbRX, pad.sThumbRY].into_iter().enumerate() {
        let threshold = if index < 2 { XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE } else { XINPUT_GAMEPAD_RIGHT_THUMB_DEADZONE };
        if value.unsigned_abs() > threshold {
            bits |= 1 << (16 + index * 2 + usize::from(value > 0));
        }
    }
    bits | (u32::from(pad.bLeftTrigger > 30) << 24) | (u32::from(pad.bRightTrigger > 30) << 25)
}

fn positions(pad: &XINPUT_GAMEPAD) -> [i32; 6] {
    let part = |value: i32, dead: i32, most: i32| {
        let beyond = ((value.abs() - dead).max(0) * FULL / (most - dead)).min(FULL);
        value.signum() * (beyond + GRAIN / 2) / GRAIN * GRAIN
    };
    let stick = |value: i16, dead: u16| part(value as i32, dead as i32, i16::MAX as i32);
    let trigger = |value: u8| part(value as i32, XINPUT_GAMEPAD_TRIGGER_THRESHOLD as i32, u8::MAX as i32);
    let (left, right) = (XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE, XINPUT_GAMEPAD_RIGHT_THUMB_DEADZONE);
    [stick(pad.sThumbLX, left), stick(pad.sThumbLY, left), stick(pad.sThumbRX, right), stick(pad.sThumbRY, right), trigger(pad.bLeftTrigger), trigger(pad.bRightTrigger)]
}

pub fn synthetic(name: &str) -> Result<XINPUT_GAMEPAD, String> {
    let mut pad = XINPUT_GAMEPAD::default();
    match name {
        "stick_left" => pad.sThumbLX = i16::MIN,
        "stick_right" => pad.sThumbLX = i16::MAX,
        "stick_down" => pad.sThumbLY = i16::MIN,
        "stick_up" => pad.sThumbLY = i16::MAX,
        "right_left" => pad.sThumbRX = i16::MIN,
        "right_right" => pad.sThumbRX = i16::MAX,
        "right_down" => pad.sThumbRY = i16::MIN,
        "right_up" => pad.sThumbRY = i16::MAX,
        "lt" => pad.bLeftTrigger = u8::MAX,
        "rt" => pad.bRightTrigger = u8::MAX,
        _ => pad.wButtons = BUTTONS.iter().find(|&&(n, _)| n == name).ok_or(format!("unknown pad control {name}"))?.1,
    }
    Ok(pad)
}

impl Pad {
    pub fn new(map: &BTreeMap<String, String>) -> Result<Self, String> {
        let mut keys = Vec::new();
        for (control, name) in map {
            keys.push((active(&synthetic(control)?), key_number(name).ok_or(format!("unknown pad key {name}"))?));
        }
        Ok(Self(keys))
    }

    pub fn keys(&self, pad: &XINPUT_GAMEPAD) -> Keys {
        let mut keys = NO_KEYS;
        let buttons = active(pad);
        for &(mask, number) in &self.0 {
            if buttons & mask != 0 {
                keys[number] = 1;
            }
        }
        keys
    }

    fn read(&self) -> XINPUT_GAMEPAD {
        let mut state = XINPUT_STATE::default();
        let found = (0..4).any(|user| unsafe { XInputGetState(user, &mut state) } == 0);
        if found { state.Gamepad } else { XINPUT_GAMEPAD::default() }
    }
}

pub struct Controls {
    pub send: Sender<Input>,
    keyboard: Keys,
    pad: Keys,
    sticks: [i32; 6],
}

impl Controls {
    pub fn new(send: Sender<Input>) -> Self {
        Self { send, keyboard: NO_KEYS, pad: NO_KEYS, sticks: [0; 6] }
    }

    pub fn keyboard(&mut self, key: usize, down: bool, repeat: bool) {
        let was = self.keyboard[key] != 0;
        self.keyboard[key] = down as u8;
        if self.pad[key] == 0 && (was != down || repeat) {
            let _ = self.send.send(Input::Key(key, down, repeat && was, false));
        }
    }

    pub fn pad(&mut self, keys: Keys) {
        for (key, &pressed) in keys.iter().enumerate() {
            if pressed != self.pad[key] && self.keyboard[key] == 0 {
                let _ = self.send.send(Input::Key(key, pressed != 0, false, true));
            }
        }
        self.pad = keys;
    }

    pub fn poll(&mut self, pad: &Pad, focused: bool) {
        let now = if focused { pad.read() } else { XINPUT_GAMEPAD::default() };
        self.positions(&now);
        self.pad(pad.keys(&now));
    }

    pub fn positions(&mut self, pad: &XINPUT_GAMEPAD) {
        let now = positions(pad);
        for (which, name) in POSITIONS.into_iter().enumerate() {
            if now[which] != self.sticks[which] {
                let _ = self.send.send(Input::Stick(name, now[which]));
            }
        }
        self.sticks = now;
    }

    pub fn blur(&mut self) {
        self.sticks = [0; 6];
        self.pad = NO_KEYS;
        self.keyboard = NO_KEYS;
        let _ = self.send.send(Input::Blur);
    }
}
