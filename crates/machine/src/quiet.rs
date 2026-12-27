use std::ffi::{c_char, c_void, CStr};
use std::fs::{File, OpenOptions};
use std::os::windows::io::AsRawHandle;
use std::sync::OnceLock;

const WRITABLE: u32 = 4;
const DIRECTORIES: usize = 24 + 112;
const IMPORTS: usize = 8;
const ENTRY: usize = 20;
const ASKED: &[u8] = b"GetStdHandle";

#[link(name = "kernel32")]
extern "system" {
    fn VirtualProtect(at: *mut c_void, size: usize, to: u32, before: *mut u32) -> i32;
}

extern "system" fn log(_which: u32) -> isize {
    static LOG: OnceLock<Option<File>> = OnceLock::new();
    let file = LOG.get_or_init(|| {
        let name = std::env::var_os("PORTKIT_CORE_LOG").unwrap_or_else(|| "NUL".into());
        OpenOptions::new().append(true).create(true).open(name).ok()
    });
    file.as_ref().map_or(0, |file| file.as_raw_handle() as isize)
}

pub unsafe fn silence(library: *mut c_void) -> bool {
    let at = |offset: usize| (library as usize + offset) as *const u32;
    let long = |offset: usize| std::ptr::read_unaligned(at(offset)) as usize;
    let mut entry = long(long(0x3C) + DIRECTORIES + IMPORTS);
    while long(entry + 12) != 0 {
        let (names, slots) = (long(entry), long(entry + 16));
        for i in 0.. {
            let name = std::ptr::read_unaligned(at(names + i * 8) as *const u64);
            if name == 0 {
                break;
            }
            if name >> 63 == 0 && CStr::from_ptr(at(name as usize + 2) as *const c_char).to_bytes() == ASKED {
                let slot = at(slots + i * 8) as *mut usize;
                let mut before = 0;
                if VirtualProtect(slot as *mut c_void, 8, WRITABLE, &mut before) == 0 {
                    return false;
                }
                std::ptr::write_unaligned(slot, log as *const () as usize);
                return VirtualProtect(slot as *mut c_void, 8, before, &mut before) != 0;
            }
        }
        entry += ENTRY;
    }
    false
}
