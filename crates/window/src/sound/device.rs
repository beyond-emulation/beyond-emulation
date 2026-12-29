use super::{Block, Ear, PAIRS, QUEUE};
use machine::{FRAME_MS, SOUND_RATE};
use std::ffi::c_void;
use std::mem::transmute;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::core::GUID;
use windows_sys::Win32::Media::Audio::*;
use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

#[cfg(test)]
pub mod planted;

const DEVICES: GUID = GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
const CLIENT: GUID = GUID::from_u128(0x1cb9ad4c_dbfa_4c32_b178_c2f568a703b2);
const RENDER: GUID = GUID::from_u128(0xf294acfc_3146_4483_a7bf_addca7c260e2);
const CLOCK: GUID = GUID::from_u128(0xcd63314f_3fba_4a1b_812c_ef96358728e7);
const UNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const LISTENS: GUID = GUID::from_u128(0x7991eec9_7e89_4d85_8390_6c703cec60c0);
const NO_INTERFACE: i32 = 0x80004002_u32 as i32;
const ROOM: i64 = 2 * QUEUE as i64 * FRAME_MS as i64 * 10_000;

pub static CHANGES: AtomicUsize = AtomicUsize::new(0);

macro_rules! call {
    ($on:expr, $at:literal $(, $value:expr => $kind:ty)*) => {{
        let this: *mut c_void = $on.0;
        let act: unsafe extern "system" fn(*mut c_void $(, $kind)*) -> i32 = transmute(*(*this.cast::<*const *const c_void>()).add($at));
        act(this $(, $value)*)
    }};
}

struct Com(*mut c_void);

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { call!(self, 2) };
    }
}

fn sure(code: i32) -> Result<(), i32> {
    if code < 0 { Err(code) } else { Ok(()) }
}

fn com(make: impl FnOnce(*mut *mut c_void) -> i32) -> Result<Com, i32> {
    let mut made = null_mut();
    sure(make(&mut made))?;
    if made.is_null() { Err(NO_INTERFACE) } else { Ok(Com(made)) }
}

#[repr(C)]
struct Table {
    query: extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add: extern "system" fn(*mut c_void) -> u32,
    release: extern "system" fn(*mut c_void) -> u32,
    state: extern "system" fn(*mut c_void, *const u16, u32) -> i32,
    added: extern "system" fn(*mut c_void, *const u16) -> i32,
    removed: extern "system" fn(*mut c_void, *const u16) -> i32,
    default: extern "system" fn(*mut c_void, i32, i32, *const u16) -> i32,
    property: extern "system" fn(*mut c_void, *const u16, *const c_void) -> i32,
}

#[repr(C)]
struct Listener {
    table: &'static Table,
}

static LISTENER: Listener = Listener { table: &Table { query, add: count, release: count, state, added: named, removed: named, default, property } };

extern "system" fn query(this: *mut c_void, wanted: *const GUID, to: *mut *mut c_void) -> i32 {
    let parts = |id: &GUID| (id.data1, id.data2, id.data3, id.data4);
    let is_ours = [UNKNOWN, LISTENS].iter().any(|id| parts(id) == parts(unsafe { &*wanted }));
    unsafe { *to = if is_ours { this } else { null_mut() } };
    if is_ours { 0 } else { NO_INTERFACE }
}

extern "system" fn count(_: *mut c_void) -> u32 {
    1
}

extern "system" fn state(_: *mut c_void, _: *const u16, _: u32) -> i32 {
    0
}

extern "system" fn named(_: *mut c_void, _: *const u16) -> i32 {
    0
}

extern "system" fn default(_: *mut c_void, flow: i32, role: i32, _: *const u16) -> i32 {
    if (flow, role) == (eRender, eConsole) {
        CHANGES.fetch_add(1, Ordering::Release);
    }
    0
}

extern "system" fn property(_: *mut c_void, _: *const u16, _: *const c_void) -> i32 {
    0
}

fn listener() -> *mut c_void {
    (&raw const LISTENER).cast_mut().cast()
}

pub struct Apartment;

impl Apartment {
    pub fn enter() -> Result<Self, i32> {
        sure(unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED as u32) })?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct Devices(Com);

impl Devices {
    fn of(all: Com) -> Result<Self, i32> {
        sure(unsafe { call!(all, 6, listener() => *mut c_void) })?;
        Ok(Self(all))
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        unsafe { call!(self.0, 7, listener() => *mut c_void) };
    }
}

pub struct Voice {
    client: Com,
    render: Com,
    clock: Com,
    beats: u64,
    pass: usize,
    given: usize,
    _devices: Devices,
    _apartment: Apartment,
}

impl Voice {
    pub fn open() -> Result<Self, i32> {
        let apartment = Apartment::enter()?;
        let all = com(|to| unsafe { CoCreateInstance(&MMDeviceEnumerator, null_mut(), CLSCTX_ALL, &DEVICES, to) })?;
        Self::on(apartment, Devices::of(all)?)
    }

    fn on(apartment: Apartment, devices: Devices) -> Result<Self, i32> {
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 2,
            nSamplesPerSec: SOUND_RATE as u32,
            nAvgBytesPerSec: SOUND_RATE as u32 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let how = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        let mut every = 0;
        unsafe {
            let device = com(|to| call!(devices.0, 4, eRender => i32, eConsole => i32, to => *mut *mut c_void))?;
            let client = com(|to| call!(device, 3, &CLIENT => *const GUID, CLSCTX_ALL => u32, null() => *const c_void, to => *mut *mut c_void))?;
            sure(call!(client, 3, AUDCLNT_SHAREMODE_SHARED => i32, how => u32, ROOM => i64, 0 => i64, &format => *const WAVEFORMATEX, null() => *const GUID))?;
            sure(call!(client, 9, &mut every => *mut i64, null_mut() => *mut i64))?;
            let render = com(|to| call!(client, 14, &RENDER => *const GUID, to => *mut *mut c_void))?;
            let clock = com(|to| call!(client, 14, &CLOCK => *const GUID, to => *mut *mut c_void))?;
            let pass = (every as usize * SOUND_RATE).div_ceil(10_000_000).min(2 * PAIRS);
            let mut voice = Self { client, render, clock, beats: 1, pass, given: 0, _devices: devices, _apartment: apartment };
            sure(call!(voice.clock, 3, &mut voice.beats => *mut u64))?;
            voice.write(QUEUE * PAIRS, None)?;
            sure(call!(voice.client, 10))?;
            Ok(voice)
        }
    }

    fn write(&mut self, pairs: usize, block: Option<&Block>) -> Result<(), i32> {
        let mut to = null_mut::<i16>();
        unsafe {
            sure(call!(self.render, 3, pairs as u32 => u32, &mut to => *mut *mut i16))?;
            if let Some(block) = block {
                to.copy_from_nonoverlapping(block.as_ptr(), block.len());
            }
            let silent = if block.is_none() { AUDCLNT_BUFFERFLAGS_SILENT as u32 } else { 0 };
            sure(call!(self.render, 4, pairs as u32 => u32, silent => u32))?;
        }
        self.given += pairs;
        Ok(())
    }
}

impl Ear for Voice {
    fn pass(&self) -> usize {
        self.pass
    }

    fn queued(&mut self) -> Result<usize, i32> {
        let mut pairs = 0;
        sure(unsafe { call!(self.client, 6, &mut pairs => *mut u32) })?;
        Ok(pairs as usize)
    }

    fn give(&mut self, block: Option<&Block>) -> Result<(), i32> {
        self.write(PAIRS, block)
    }

    fn behind(&mut self) -> Result<f64, i32> {
        let mut heard = 0;
        sure(unsafe { call!(self.clock, 4, &mut heard => *mut u64, null_mut() => *mut u64) })?;
        Ok((self.given as f64 / SOUND_RATE as f64 - heard as f64 / self.beats as f64) * 1000.0)
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        unsafe { call!(self.client, 11) };
    }
}

#[cfg(test)]
pub fn windows_says_the_default_changed(flow: i32, role: i32) {
    let listener = (listener(),);
    unsafe { call!(listener, 6, flow => i32, role => i32, null() => *const u16) };
}
