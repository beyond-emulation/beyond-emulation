
use crate::quiet;
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}

#[repr(C)]
struct Return {
    error: [u8; 1024],
    data: usize,
}

#[repr(C)]
pub struct Layout {
    pub sbrk: usize,
    pub sealed: usize,
    pub invisible: usize,
    pub plain: usize,
    pub mmap: usize,
}

#[derive(Clone, Copy)]
pub struct Handle(*mut c_void);

unsafe impl Send for Handle {}

type ReadCallback = extern "C" fn(userdata: usize, data: *mut u8, size: usize) -> isize;
type WriteCallback = extern "C" fn(userdata: usize, data: *const u8, size: usize) -> i32;
type Plain = unsafe extern "C" fn(*mut c_void, *mut Return);

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

extern "C" fn read(userdata: usize, to: *mut u8, size: usize) -> isize {
    let reader = unsafe { &mut *(userdata as *mut Reader) };
    let count = size.min(reader.data.len() - reader.at);
    unsafe { std::ptr::copy_nonoverlapping(reader.data.as_ptr().add(reader.at), to, count) };
    reader.at += count;
    count as isize
}

extern "C" fn write(userdata: usize, from: *const u8, size: usize) -> i32 {
    let kept = unsafe { &mut *(userdata as *mut Vec<u8>) };
    kept.extend_from_slice(unsafe { std::slice::from_raw_parts(from, size) });
    0
}

pub struct Host {
    create_host: unsafe extern "C" fn(*const Layout, *const c_char, ReadCallback, usize, *mut Return),
    mount_file: unsafe extern "C" fn(*mut c_void, *const c_char, ReadCallback, usize, bool, *mut Return),
    get_proc_addr: unsafe extern "C" fn(*mut c_void, *const c_char, *mut Return),
    save_state: unsafe extern "C" fn(*mut c_void, WriteCallback, usize, *mut Return),
    load_state: unsafe extern "C" fn(*mut c_void, ReadCallback, usize, *mut Return),
    activate_host: Plain,
    deactivate_host: Plain,
    destroy_host: Plain,
    seal: Plain,
}

unsafe fn function<T: Copy>(library: *mut c_void, name: &str) -> Result<T, String> {
    let c_name = CString::new(name).unwrap();
    let address = GetProcAddress(library, c_name.as_ptr());
    if address.is_null() {
        return Err(format!("the host library has no function {name}"));
    }
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&address))
}

fn c_string(text: &str) -> Result<CString, String> {
    CString::new(text).map_err(|_| format!("a zero byte in the name {text:?}"))
}

impl Host {
    pub fn at(library: &Path) -> Result<&'static Host, String> {
        static LOADED: OnceLock<Mutex<HashMap<PathBuf, &'static Host>>> = OnceLock::new();
        let mut loaded = LOADED.get_or_init(Default::default).lock().map_err(|e| e.to_string())?;
        if let Some(&host) = loaded.get(library) {
            return Ok(host);
        }
        let host: &'static Host = Box::leak(Box::new(Host::load(library)?));
        loaded.insert(library.to_path_buf(), host);
        Ok(host)
    }

    fn load(library: &Path) -> Result<Host, String> {
        let wide: Vec<u16> = library.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let module = LoadLibraryW(wide.as_ptr());
            if module.is_null() {
                return Err(format!(
                    "the host library {} could not be loaded: {}",
                    library.display(),
                    std::io::Error::last_os_error()
                ));
            }
            quiet::silence(module);
            let evict: unsafe extern "C" fn(bool) = function(module, "wbx_set_always_evict_blocks")?;
            evict(false);
            Ok(Host {
                create_host: function(module, "wbx_create_host")?,
                mount_file: function(module, "wbx_mount_file")?,
                get_proc_addr: function(module, "wbx_get_proc_addr")?,
                save_state: function(module, "wbx_save_state")?,
                load_state: function(module, "wbx_load_state")?,
                activate_host: function(module, "wbx_activate_host")?,
                deactivate_host: function(module, "wbx_deactivate_host")?,
                destroy_host: function(module, "wbx_destroy_host")?,
                seal: function(module, "wbx_seal")?,
            })
        }
    }

    fn call(run: impl FnOnce(*mut Return)) -> Result<usize, String> {
        let mut ret = Return { error: [0; 1024], data: 0 };
        run(&mut ret);
        if ret.error[0] == 0 {
            return Ok(ret.data);
        }
        let end = ret.error.iter().position(|&byte| byte == 0).unwrap_or(ret.error.len());
        Err(String::from_utf8_lossy(&ret.error[..end]).into_owned())
    }

    pub fn create(&self, layout: &Layout, name: &str, program: &[u8]) -> Result<Handle, String> {
        let name = c_string(name)?;
        let mut reader = Reader { data: program, at: 0 };
        let user = &mut reader as *mut Reader as usize;
        Self::call(|ret| unsafe { (self.create_host)(layout, name.as_ptr(), read, user, ret) })
            .map(|address| Handle(address as *mut c_void))
    }

    pub fn activate(&self, handle: Handle) -> Result<(), String> {
        Self::call(|ret| unsafe { (self.activate_host)(handle.0, ret) }).map(drop)
    }

    pub fn deactivate(&self, handle: Handle) -> Result<(), String> {
        Self::call(|ret| unsafe { (self.deactivate_host)(handle.0, ret) }).map(drop)
    }

    pub fn destroy(&self, handle: Handle) -> Result<(), String> {
        Self::call(|ret| unsafe { (self.destroy_host)(handle.0, ret) }).map(drop)
    }

    pub fn mount_file(&self, handle: Handle, name: &str, data: &[u8], writable: bool) -> Result<(), String> {
        let name = c_string(name)?;
        let mut reader = Reader { data, at: 0 };
        let user = &mut reader as *mut Reader as usize;
        Self::call(|ret| unsafe { (self.mount_file)(handle.0, name.as_ptr(), read, user, writable, ret) }).map(drop)
    }

    pub fn function_address(&self, handle: Handle, name: &str) -> Result<usize, String> {
        let c_name = c_string(name)?;
        match Self::call(|ret| unsafe { (self.get_proc_addr)(handle.0, c_name.as_ptr(), ret) })? {
            0 => Err(format!("the sealed program has no function {name}")),
            address => Ok(address),
        }
    }

    pub fn seal(&self, handle: Handle) -> Result<(), String> {
        Self::call(|ret| unsafe { (self.seal)(handle.0, ret) }).map(drop)
    }

    pub fn save_state(&self, handle: Handle) -> Result<Vec<u8>, String> {
        let mut state: Vec<u8> = Vec::new();
        let user = &mut state as *mut Vec<u8> as usize;
        Self::call(|ret| unsafe { (self.save_state)(handle.0, write, user, ret) })?;
        Ok(state)
    }

    pub fn load_state(&self, handle: Handle, state: &[u8]) -> Result<(), String> {
        let mut reader = Reader { data: state, at: 0 };
        let user = &mut reader as *mut Reader as usize;
        Self::call(|ret| unsafe { (self.load_state)(handle.0, read, user, ret) }).map(drop)
    }
}
