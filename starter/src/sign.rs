use std::ptr::{null, null_mut};
use std::thread::{scope, sleep};
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{CreateFontIndirectW, UpdateWindow};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetClassNameW, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, PeekMessageW, SendMessageW, SetForegroundWindow, ShowWindow,
    SystemParametersInfoW, NONCLIENTMETRICSW, PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SPI_GETNONCLIENTMETRICS, SW_SHOWNOACTIVATE, WM_SETFONT, WS_BORDER, WS_EX_TOPMOST, WS_POPUP,
};

const TEXT: &str = "Flames of Freedom is starting ...";
const TEXT_IN_THE_MIDDLE: u32 = 0x201;
const OF_THE_DESKTOP: [&str; 4] = ["Progman", "WorkerW", "CabinetWClass", "Shell_TrayWnd"];

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn kind(window: HWND) -> String {
    let mut name = [0; 64];
    let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..length as usize])
}

fn come_before_the_desktop(sign: HWND) {
    let front = unsafe { GetForegroundWindow() };
    if !OF_THE_DESKTOP.contains(&kind(front).as_str()) {
        return;
    }
    unsafe {
        let (own, thread) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, null_mut()));
        if AttachThreadInput(own, thread, 1) != 0 {
            SetForegroundWindow(sign);
            AttachThreadInput(own, thread, 0);
        }
    }
}

/// Stands in front until the game is there: whoever presses a key meanwhile presses it here,
/// and Windows lets us hand the keyboard to the game.
pub fn show() -> HWND {
    unsafe {
        let scaled = |size: i32| size * GetDpiForSystem() as i32 / 96;
        let (width, height) = (scaled(320), scaled(90));
        let (left, top) = ((GetSystemMetrics(SM_CXSCREEN) - width) / 2, (GetSystemMetrics(SM_CYSCREEN) - height) / 2);
        let mut metrics: NONCLIENTMETRICSW = std::mem::zeroed();
        metrics.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
        SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, metrics.cbSize, (&raw mut metrics).cast(), 0);
        let style = WS_POPUP | WS_BORDER | TEXT_IN_THE_MIDDLE;
        let sign = CreateWindowExW(WS_EX_TOPMOST, wide("STATIC").as_ptr(), wide(TEXT).as_ptr(), style, left, top, width, height, null_mut(), null_mut(), null_mut(), null());
        SendMessageW(sign, WM_SETFONT, CreateFontIndirectW(&metrics.lfMessageFont) as usize, 0);
        ShowWindow(sign, SW_SHOWNOACTIVATE);
        UpdateWindow(sign);
        SetForegroundWindow(sign);
        come_before_the_desktop(sign);
        sign
    }
}

pub fn take_down(sign: HWND) {
    unsafe { DestroyWindow(sign) };
}

pub fn wait_a_little() {
    let mut message = unsafe { std::mem::zeroed() };
    while unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
        unsafe { DispatchMessageW(&message) };
    }
    sleep(Duration::from_millis(50));
}

/// Windows checks a new program before it starts it, which takes seconds; the sign answers meanwhile.
pub fn while_it_stands<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    scope(|both| {
        let work = both.spawn(work);
        while !work.is_finished() {
            wait_a_little();
        }
        work.join().unwrap()
    })
}
