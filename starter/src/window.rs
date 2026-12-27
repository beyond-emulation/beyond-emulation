use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::Storage::FileSystem::GetFileType;
use windows_sys::Win32::System::Console::{GetStdHandle, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW};
use windows_sys::Win32::UI::Controls::{TaskDialogIndirect, TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TDCBF_CLOSE_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_USE_COMMAND_LINKS, TDF_USE_HICON_MAIN};
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible, LoadIconW, SetForegroundWindow, SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE,
};

pub const TITLE: &str = "Flames of Freedom";
const CHOOSE: i32 = 100;
const FLAME: usize = 1;
const GAME_WINDOW: &str = "PortKitWindow";
const MESSAGE: &str = "#32770";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn stay_sharp() {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub fn ask(heading: &str, text: &str, button: &str, details: &str) -> bool {
    let (title, heading, text, button, details, more) = (wide(TITLE), wide(heading), wide(text), wide(button), wide(details), wide("Which files"));
    let buttons = [TASKDIALOG_BUTTON { nButtonID: CHOOSE, pszButtonText: button.as_ptr() }];
    let mut wanted: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
    wanted.cbSize = size_of::<TASKDIALOGCONFIG>() as u32;
    wanted.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION;
    wanted.dwCommonButtons = TDCBF_CLOSE_BUTTON;
    wanted.pszWindowTitle = title.as_ptr();
    wanted.pszMainInstruction = heading.as_ptr();
    wanted.pszContent = text.as_ptr();
    let flame = unsafe { LoadIconW(GetModuleHandleW(null()), FLAME as *const u16) };
    if !flame.is_null() {
        wanted.dwFlags |= TDF_USE_HICON_MAIN;
        wanted.Anonymous1.hMainIcon = flame;
    }
    if button.len() > 1 {
        wanted.dwFlags |= TDF_USE_COMMAND_LINKS;
        wanted.cButtons = 1;
        wanted.pButtons = buttons.as_ptr();
        wanted.nDefaultButton = CHOOSE;
    }
    if details.len() > 1 {
        wanted.pszExpandedInformation = details.as_ptr();
        wanted.pszCollapsedControlText = more.as_ptr();
    }
    let mut pressed = 0;
    unsafe { TaskDialogIndirect(&wanted, &mut pressed, null_mut(), null_mut()) == 0 && pressed == CHOOSE }
}

fn find(class: &str, is_wanted: impl Fn(u32) -> bool) -> Option<HWND> {
    let class = wide(class);
    let mut found = null_mut();
    loop {
        found = unsafe { FindWindowExW(null_mut(), found, class.as_ptr(), null()) };
        if found.is_null() {
            return None;
        }
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(found, &mut owner) };
        if unsafe { IsWindowVisible(found) } != 0 && is_wanted(owner) {
            return Some(found);
        }
    }
}

pub fn of(program: u32) -> Option<HWND> {
    [GAME_WINDOW, MESSAGE].into_iter().find_map(|class| find(class, |owner| owner == program))
}

fn file_of(program: u32) -> Option<PathBuf> {
    let mut path = [0u16; 32_768];
    let mut length = path.len() as u32;
    let named = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, program);
        if process.is_null() {
            return None;
        }
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut length);
        CloseHandle(process);
        named
    };
    if named == 0 {
        return None;
    }
    PathBuf::from(String::from_utf16_lossy(&path[..length as usize])).canonicalize().ok()
}

pub fn bring_back(program: &Path) -> bool {
    let Ok(wanted) = program.canonicalize() else { return false };
    let Some(window) = find(GAME_WINDOW, |owner| file_of(owner).is_some_and(|file| file == wanted)) else { return false };
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
    true
}

pub fn has_the_keyboard(window: HWND) -> bool {
    unsafe { GetForegroundWindow() == window }
}

pub fn give_the_keyboard(window: HWND) {
    unsafe { SetForegroundWindow(window) };
}

pub fn keep_on_top(window: HWND, on: bool) {
    let place = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe { SetWindowPos(window, place, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

pub fn choose() -> Option<PathBuf> {
    let filter = wide("Your copy (FLAMES.EXE or a zip file)\0FLAMES.EXE;*.zip\0All files\0*.*\0");
    let title = wide("Choose FLAMES.EXE in the folder of your copy, or the zip file it came in");
    let mut path = [0u16; 32_768];
    let mut wanted: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    wanted.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    wanted.lpstrFilter = filter.as_ptr();
    wanted.lpstrFile = path.as_mut_ptr();
    wanted.nMaxFile = path.len() as u32;
    wanted.lpstrTitle = title.as_ptr();
    wanted.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
    if unsafe { GetOpenFileNameW(&mut wanted) } == 0 {
        return None;
    }
    let length = path.iter().position(|&letter| letter == 0)?;
    Some(PathBuf::from(String::from_utf16_lossy(&path[..length])))
}

pub fn someone_reads_the_output() -> bool {
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        !handle.is_null() && GetFileType(handle) != 0
    }
}
