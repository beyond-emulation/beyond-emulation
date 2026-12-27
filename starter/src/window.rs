use std::path::PathBuf;
use std::ptr::null_mut;
use windows_sys::Win32::Storage::FileSystem::GetFileType;
use windows_sys::Win32::System::Console::{GetStdHandle, STD_OUTPUT_HANDLE};
use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW};
use windows_sys::Win32::UI::Controls::{TaskDialogIndirect, TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TDCBF_CLOSE_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_USE_COMMAND_LINKS};

pub const TITLE: &str = "Flames of Freedom";
const CHOOSE: i32 = 100;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn ask(heading: &str, text: &str, button: &str, details: &str) -> bool {
    let (title, heading, text, button, details, more) = (wide(TITLE), wide(heading), wide(text), wide(button), wide(details), wide("Which files"));
    let buttons = [TASKDIALOG_BUTTON { nButtonID: CHOOSE, pszButtonText: button.as_ptr() }];
    let mut wanted: TASKDIALOGCONFIG = unsafe { std::mem::zeroed() };
    wanted.cbSize = size_of::<TASKDIALOGCONFIG>() as u32;
    wanted.dwFlags = TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION;
    wanted.dwCommonButtons = TDCBF_CLOSE_BUTTON;
    wanted.pszWindowTitle = title.as_ptr();
    wanted.pszMainInstruction = heading.as_ptr();
    wanted.pszContent = text.as_ptr();
    wanted.cButtons = 1;
    wanted.pButtons = buttons.as_ptr();
    wanted.nDefaultButton = CHOOSE;
    if details.len() > 1 {
        wanted.pszExpandedInformation = details.as_ptr();
        wanted.pszCollapsedControlText = more.as_ptr();
    }
    let mut pressed = 0;
    unsafe { TaskDialogIndirect(&wanted, &mut pressed, null_mut(), null_mut()) == 0 && pressed == CHOOSE }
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
