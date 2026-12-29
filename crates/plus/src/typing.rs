use crate::canvas::wide;
use crate::{Ask, Told};
use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_SETLIMITTEXT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(crate) const TO_NONE: u32 = 0;
pub(crate) const TO_TEXT: u32 = 1;
pub(crate) const TO_GAME: u32 = 2;
const LONGEST: usize = 1500;

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Typed {
    pub is_on: bool,
    pub text: String,
    pub caret: usize,
}

pub(crate) struct Typing {
    game: HWND,
    field: HWND,
    left_with: Cell<u16>,
}

impl Typing {
    pub fn new(game: HWND) -> Self {
        let style = WS_CHILD | WS_VISIBLE | (ES_MULTILINE | ES_AUTOHSCROLL) as u32;
        let field = unsafe { CreateWindowExW(0, wide("EDIT").as_ptr(), null(), style, -90, -90, 60, 30, game, null_mut(), GetModuleHandleW(null()), null()) };
        unsafe { SendMessageW(field, EM_SETLIMITTEXT, LONGEST, 0) };
        Self { game, field, left_with: Cell::new(0) }
    }

    fn read(&self) -> Typed {
        let mut text = [0u16; LONGEST + 1];
        let (mut from, mut to) = (0u32, 0u32);
        let many = unsafe {
            SendMessageW(self.field, EM_GETSEL, &raw mut from as usize, &raw mut to as isize);
            SendMessageW(self.field, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize) as usize
        };
        let told = |many: usize| String::from_utf16_lossy(&text[..many.min(LONGEST)]);
        Typed { is_on: true, caret: told((to as usize).min(many)).chars().count(), text: told(many) }
    }

    pub fn turn(&self, told: &Told) {
        match told.wants.swap(TO_NONE, Ordering::Relaxed) {
            TO_TEXT => unsafe { SetFocus(self.field) },
            TO_GAME if self.is_on() => unsafe { SetFocus(self.game) },
            _ => null_mut(),
        };
        let mut typed = told.typed.lock().unwrap();
        if self.is_on() {
            let now = self.read();
            if *typed != now {
                *typed = now;
            }
        } else {
            typed.is_on = false;
        }
    }

    fn is_on(&self) -> bool {
        !self.field.is_null() && unsafe { GetFocus() } == self.field
    }

    fn leave(&self, key: u16) {
        self.left_with.set(key);
        unsafe { SetFocus(self.game) };
    }

    pub fn takes(&self, msg: &MSG, told: &Told, asks: &Sender<Ask>) -> bool {
        let key = msg.wParam as u16;
        if msg.hwnd != self.field || self.field.is_null() {
            if matches!(msg.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN) && self.is_on() {
                unsafe { SetFocus(self.game) };
            }
            let is_rest = msg.message == WM_KEYUP && key != 0 && key == self.left_with.get();
            if is_rest {
                self.left_with.set(0);
            }
            return is_rest;
        }
        let is_ours = (VK_F1..=VK_F24).contains(&key) || key == VK_PAUSE;
        match msg.message {
            WM_SYSKEYDOWN | WM_SYSKEYUP => return false,
            WM_KEYDOWN | WM_KEYUP if is_ours => return false,
            WM_KEYDOWN if key == VK_ESCAPE => self.leave(key),
            WM_KEYDOWN if key == VK_RETURN => {
                let text = self.read().text.trim().to_string();
                if !text.is_empty() {
                    let _ = asks.send(Ask::Question(text));
                    unsafe { SetWindowTextW(self.field, wide("").as_ptr()) };
                    *told.typed.lock().unwrap() = Typed::default();
                }
                self.leave(key);
            }
            _ => unsafe {
                TranslateMessage(msg);
                DispatchMessageW(msg);
            },
        }
        true
    }
}
