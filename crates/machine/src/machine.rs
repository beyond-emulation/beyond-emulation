use crate::ear::{Ear, Listen, Raw};
use crate::host::{Handle, Host, Layout};
use crate::keys::{without_shortcuts, Keys, KEY_COUNT, NO_KEYS};
use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const FRAME_MS: u64 = 10;
pub const SOUND_RATE: usize = 44_100;
const FRAMES_PER_SECOND: i32 = 100;
const VIDEO_PIXELS: usize = 2560 * 2048;
const SOUND_SAMPLES: usize = 65536;
const MAX_AREAS: usize = 256;
const SPEED: &str = "CPU_CycleMax";
const LEFT: &str = "CPU_Cycles";
const LISTENS: &str = "AT_TapeState";
const CHIP: &str = "_ZL6module";
const CHIP_REGISTERS: usize = 0x360;
const CARD: &str = "vga";
const CARD_INKS: usize = 0x8_12A8;
const BUFFER_FULL: usize = 2;
const COLOURS: usize = 256;
const SCREEN_STATE: &str = "vga";
const SCREEN_STATE_BYTES: usize = 535_992;
const COLOURS_AT: usize = 0x812B8;
pub const RAM: &str = "Physical RAM";
pub const VIDEO: &str = "Video RAM";
pub const DISK: &str = "Hard Disk Drive";

pub type Regs = [u32; 20];
pub const EAX: usize = 0;
pub const ECX: usize = 1;
pub const EDX: usize = 2;
pub const EBX: usize = 3;
pub const ESP: usize = 4;
pub const EBP: usize = 5;
pub const ESI: usize = 6;
pub const EDI: usize = 7;
pub const EIP: usize = 8;
pub const FLAGS: usize = 9;
pub const ES: usize = 10;
pub const CS: usize = 11;
pub const SS: usize = 12;
pub const DS: usize = 13;
pub const FS: usize = 14;
pub const GS: usize = 15;
pub const CODE_BASE: usize = 16;
pub const LINEAR: usize = 17;
pub const REG_NAMES: [&str; 16] =
    ["eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi", "eip", "flags", "es", "cs", "ss", "ds", "fs", "gs"];

static AWAKE: AtomicBool = AtomicBool::new(false);
static LET_GO: Mutex<Vec<(&'static Host, Handle)>> = Mutex::new(Vec::new());

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Joystick {
    pub up: i32,
    pub down: i32,
    pub left: i32,
    pub right: i32,
    pub button1: i32,
    pub button2: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Mouse {
    pub x: i32,
    pub y: i32,
    pub move_x: i32,
    pub move_y: i32,
    pub left_pressed: i32,
    pub middle_pressed: i32,
    pub right_pressed: i32,
    pub left_released: i32,
    pub middle_released: i32,
    pub right_released: i32,
    pub sensitivity: f32,
}

#[derive(Clone, Copy)]
pub struct Input {
    pub keys: Keys,
    pub joysticks: [Joystick; 2],
    pub mouse: Mouse,
}

impl Default for Input {
    fn default() -> Input {
        Input { keys: NO_KEYS, joysticks: Default::default(), mouse: Default::default() }
    }
}

pub struct Start<'a> {
    pub core: &'a [u8],
    pub disk: &'a [u8],
    pub settings: &'a str,
    pub joysticks: [bool; 2],
}

#[repr(C)]
struct StartSettings {
    joystick1: i32,
    joystick2: i32,
    disk_size: u64,
}

#[repr(C)]
struct Frame {
    video: *mut u32,
    sound: *mut i16,
    cycles: i64,
    width: i32,
    height: i32,
    samples: i32,
    lagged: i32,
    keys: [u8; KEY_COUNT],
    insert_floppy: i32,
    insert_cd: i32,
    joysticks: [Joystick; 2],
    mouse: Mouse,
    fps_numerator: i32,
    fps_denominator: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Area {
    data: *const u8,
    name: *const c_char,
    size: i64,
    flags: i64,
}

#[derive(Clone, Copy)]
pub struct Reach {
    time: usize,
    pass: usize,
    colours: usize,
    set_colour: usize,
    left: Option<usize>,
    chip: Option<usize>,
    card: Option<usize>,
}

#[derive(Clone, Copy)]
pub struct Palette(usize);

#[derive(Clone, Copy)]
struct Stops {
    set: usize,
    clear_all: usize,
    reason: usize,
    go_on: usize,
    registers: usize,
    set_registers: usize,
}

fn named<'a>(areas: &'a [Area], name: &str) -> Result<&'a Area, String> {
    let is_it = |area: &&Area| unsafe { CStr::from_ptr(area.name) }.to_bytes() == name.as_bytes();
    areas.iter().find(is_it).ok_or_else(|| format!("the emulator has no memory named {name}"))
}

pub struct Machine {
    host: &'static Host,
    handle: Handle,
    awake: bool,
    frame_advance: usize,
    stops: Option<Stops>,
    speed: Option<usize>,
    reach: Option<Reach>,
    palette: Option<Palette>,
    ear: Option<Ear>,
    areas: Vec<Area>,
    main: [Area; 2],
    video: Vec<u32>,
    sound: Vec<i16>,
    frame: Box<Frame>,
    frames: u64,
}

impl Reach {
    pub fn time(self) -> u64 {
        unsafe { call(self.time, 0) as u64 }
    }

    pub fn pass(self, cycles: u32) {
        unsafe { call(self.pass, cycles as usize) };
    }

    pub fn left(self) -> Option<u32> {
        self.left.map(|at| unsafe { std::ptr::read_volatile(at as *const i64) }.clamp(0, u32::MAX as i64) as u32)
    }

    pub fn chip(self) -> Option<[u8; 256]> {
        let module = self.chip.map(|at| unsafe { std::ptr::read_volatile(at as *const usize) }).filter(|&module| module != 0)?;
        Some(unsafe { std::ptr::read_volatile((module + CHIP_REGISTERS) as *const [u8; 256]) })
    }

    pub fn inks(self) -> Option<[u8; 16]> {
        self.card.map(|at| unsafe { std::ptr::read_volatile((at + CARD_INKS) as *const [u8; 16]) })
    }

    pub fn colours(self) -> Vec<[u8; 3]> {
        let mut colours = vec![[0u8; 3]; COLOURS];
        unsafe { call(self.colours, colours.as_mut_ptr() as usize) };
        colours
    }

    pub fn set_colour(self, which: u8, [red, green, blue]: [u8; 3]) {
        let packed = (which as usize) << 24 | (red as usize & 63) << 16 | (green as usize & 63) << 8 | blue as usize & 63;
        unsafe { call(self.set_colour, packed) };
    }
}

impl Palette {
    fn new(core: &[u8]) -> Option<Palette> {
        symbol_of(core, SCREEN_STATE).filter(|state| state.1 == SCREEN_STATE_BYTES).map(|state| Palette(state.0 + COLOURS_AT))
    }

    pub fn colours(self) -> Vec<[u8; 3]> {
        unsafe { std::ptr::read_volatile(self.0 as *const [[u8; 3]; COLOURS]) }.to_vec()
    }
}

unsafe fn call(address: usize, argument: usize) -> usize {
    let function: unsafe extern "sysv64" fn(usize) -> usize = std::mem::transmute(address);
    function(argument)
}

fn claim() -> Result<(), String> {
    if AWAKE.swap(true, Ordering::AcqRel) {
        return Err("another machine is awake in this process: park it first".to_string());
    }
    Ok(())
}

fn release() {
    for (host, handle) in LET_GO.lock().map(|mut gone| std::mem::take(&mut *gone)).unwrap_or_default() {
        host.destroy(handle).ok();
    }
    AWAKE.store(false, Ordering::Release);
}

fn symbol(core: &[u8], name: &str) -> Option<usize> {
    symbol_of(core, name).map(|found| found.0)
}

fn symbol_of(core: &[u8], name: &str) -> Option<(usize, usize)> {
    let number = |at: usize, size: usize| Some(core.get(at..at + size)?.iter().rev().fold(0usize, |sum, &byte| sum << 8 | byte as usize));
    let (sections, count) = (number(40, 8)?, number(60, 2)?);
    let section = |i: usize| {
        let at = sections + i * 64;
        Some((number(at + 4, 4)?, number(at + 24, 8)?, number(at + 32, 8)?, number(at + 40, 4)?))
    };
    let (_, from, size, texts) = (0..count).filter_map(section).find(|section| section.0 == 2)?;
    let text = section(texts)?.1;
    (from..from + size).step_by(24).find_map(|at| {
        let named = text + number(at, 4)?;
        let end = named + name.len();
        (core.get(named..end)? == name.as_bytes() && core.get(end) == Some(&0)).then(|| Some((number(at + 8, 8)?, number(at + 16, 8)?)))?
    })
}

impl Machine {
    pub fn start(host: &'static Host, start: &Start) -> Result<Machine, String> {
        claim()?;
        let made = Machine::make(host, start);
        if made.is_err() {
            AWAKE.store(false, Ordering::Release);
        }
        made
    }

    fn make(host: &'static Host, start: &Start) -> Result<Machine, String> {
        let listens = symbol(start.core, LISTENS).is_some();
        let layout = Layout {
            sbrk: 4 << 20,
            sealed: 1 << 20,
            invisible: if listens { 28 << 20 } else { 1 << 20 },
            plain: 1 << 20,
            mmap: (384 << 20) + start.disk.len(),
        };
        let handle = host.create(&layout, "dosbox.wbx", start.core)?;
        host.activate(handle)?;
        host.mount_file(handle, "HardDiskDrive", start.disk, false)?;
        host.mount_file(handle, "dosbox-x.conf", start.settings.as_bytes(), false)?;
        let [joystick1, joystick2] = start.joysticks.map(i32::from);
        let first = StartSettings { joystick1, joystick2, disk_size: start.disk.len() as u64 };
        let started = unsafe { call(host.function_address(handle, "Init")?, &first as *const StartSettings as usize) };
        if started & 255 != 1 {
            return Err("the emulator refused to start".to_string());
        }
        let mut areas = vec![Area { data: std::ptr::null(), name: std::ptr::null(), size: 0, flags: 0 }; MAX_AREAS];
        unsafe { call(host.function_address(handle, "GetMemoryAreas")?, areas.as_mut_ptr() as usize) };
        areas.retain(|area| !area.name.is_null());
        let main = [*named(&areas, RAM)?, *named(&areas, VIDEO)?];
        host.seal(handle)?;
        let mut video = vec![0u32; VIDEO_PIXELS];
        let mut sound = vec![0i16; SOUND_SAMPLES];
        let frame = Box::new(Frame {
            video: video.as_mut_ptr(),
            sound: sound.as_mut_ptr(),
            cycles: 0,
            width: 0,
            height: 0,
            samples: 0,
            lagged: 0,
            keys: NO_KEYS,
            insert_floppy: -1,
            insert_cd: -1,
            joysticks: Default::default(),
            mouse: Mouse::default(),
            fps_numerator: FRAMES_PER_SECOND,
            fps_denominator: 1,
        });
        let at = |name: &str| host.function_address(handle, name);
        let stops = match at("AT_SetRegisters") {
            Ok(set_registers) => Some(Stops {
                set: at("AT_StopSet")?,
                clear_all: at("AT_StopClearAll")?,
                reason: at("AT_StopReason")?,
                go_on: at("AT_StopContinue")?,
                registers: at("AT_Registers")?,
                set_registers,
            }),
            Err(_) => None,
        };
        let (mut reach, mut ear) = (None, None);
        if listens {
            reach = Some(Reach { time: at("AT_Time")?, pass: at("AT_Pass")?, colours: at("AT_Colours")?, set_colour: at("AT_SetColour")?, left: symbol(start.core, LEFT), chip: symbol(start.core, CHIP), card: symbol(start.core, CARD) });
            let ask = at(LISTENS)?;
            ear = Some(Ear { ask, state: unsafe { call(ask, 0) }, ..Ear::default() });
        }
        let (frame_advance, speed) = (at("FrameAdvance")?, symbol(start.core, SPEED));
        let palette = Palette::new(start.core);
        Ok(Machine { host, handle, awake: true, frame_advance, stops, speed, reach, palette, ear, areas, main, video, sound, frame, frames: 0 })
    }

    fn frame_address(&mut self) -> usize {
        assert!(self.awake, "this machine is parked: wake it first");
        &mut *self.frame as *mut Frame as usize
    }

    pub fn begin(&mut self, input: &Input) -> bool {
        let address = self.frame_address();
        self.frame.keys = without_shortcuts(input.keys);
        self.frame.joysticks = input.joysticks;
        self.frame.mouse = input.mouse;
        unsafe { call(self.frame_advance, address) };
        let Some(stops) = self.stops else { return false };
        let why = unsafe { call(stops.reason, 0) };
        self.past_the_buffer(why, stops, address)
    }

    pub fn go_on(&mut self) -> bool {
        let address = self.frame_address();
        let Some(stops) = self.stops else { return false };
        let why = unsafe { call(stops.go_on, address) };
        self.past_the_buffer(why, stops, address)
    }

    fn past_the_buffer(&mut self, mut why: usize, stops: Stops, address: usize) -> bool {
        while why == BUFFER_FULL {
            self.ear.iter_mut().for_each(Ear::put_aside);
            why = unsafe { call(stops.go_on, address) };
        }
        why == 1
    }

    fn need_the_ear(&mut self) -> Result<&mut Ear, String> {
        assert!(self.awake, "this machine is parked: wake it first");
        self.ear.as_mut().ok_or("this core has no recorder: start the game on the recording core".to_string())
    }

    pub fn can_listen(&self) -> bool {
        self.ear.is_some()
    }

    pub fn listens(&self) -> bool {
        self.ear.as_ref().is_some_and(|ear| ear.to.is_some())
    }

    pub fn listen(&mut self, to: Option<Listen>) -> Result<(), String> {
        if to.is_none() && self.ear.is_none() {
            return Ok(());
        }
        let ear = self.need_the_ear()?;
        ear.to = to;
        ear.set()
    }

    pub fn new_step(&mut self) {
        self.ear.iter_mut().for_each(Ear::new_step);
    }

    pub fn heard(&mut self) -> Result<&[Raw], String> {
        self.need_the_ear()?.heard()
    }

    pub fn forget_heard(&mut self) {
        self.ear.iter_mut().for_each(Ear::forget);
    }

    pub fn reach(&self) -> Option<Reach> {
        assert!(self.awake, "this machine is parked: wake it first");
        self.reach
    }

    pub fn time(&self) -> Option<u64> {
        self.reach().map(Reach::time)
    }

    pub fn pass(&mut self, cycles: u32) -> bool {
        self.reach().map(|reach| reach.pass(cycles)).is_some()
    }

    pub fn left(&self) -> Option<u32> {
        self.reach().and_then(Reach::left)
    }

    pub fn palette(&self) -> Option<Palette> {
        assert!(self.awake, "this machine is parked: wake it first");
        self.palette
    }

    pub fn inks(&self) -> Option<[u8; 16]> {
        self.reach().and_then(Reach::inks)
    }

    pub fn colours(&self) -> Option<Vec<[u8; 3]>> {
        self.reach().map(Reach::colours).or_else(|| self.palette().map(Palette::colours))
    }

    pub fn set_colour(&mut self, which: u8, colour: [u8; 3]) -> bool {
        self.reach().map(|reach| reach.set_colour(which, colour)).is_some()
    }

    pub fn finish(&mut self) {
        self.frames += 1;
    }

    pub fn advance(&mut self, input: &Input) {
        let mut stopped = self.begin(input);
        while stopped {
            stopped = self.go_on();
        }
        self.finish();
    }

    pub fn carries_changes(&self) -> bool {
        self.stops.is_some()
    }

    pub fn registers(&self) -> Regs {
        assert!(self.awake, "this machine is parked: wake it first");
        let mut now: Regs = [0; 20];
        if let Some(stops) = self.stops {
            unsafe { call(stops.registers, now.as_mut_ptr() as usize) };
        }
        now
    }

    pub fn set_registers(&mut self, to: &Regs) -> bool {
        assert!(self.awake, "this machine is parked: wake it first");
        self.stops.is_some_and(|stops| unsafe { call(stops.set_registers, to.as_ptr() as usize) } == 1)
    }

    pub fn set_stops(&mut self, at: &[u32]) -> Result<(), String> {
        assert!(self.awake, "this machine is parked: wake it first");
        let Some(stops) = self.stops else {
            return if at.is_empty() { Ok(()) } else { Err("this core cannot carry a change".to_string()) };
        };
        unsafe { call(stops.clear_all, 0) };
        for &address in at {
            if unsafe { call(stops.set, address as usize) } != 1 {
                return Err("the core takes no more stops".to_string());
            }
        }
        Ok(())
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn ms(&self) -> u64 {
        self.frames * FRAME_MS
    }

    pub fn cycles(&self) -> Option<u32> {
        assert!(self.awake, "this machine is parked: wake it first");
        self.speed.map(|at| unsafe { std::ptr::read_volatile(at as *const i64) } as u32)
    }

    pub fn set_cycles(&mut self, cycles: u32) -> bool {
        assert!(self.awake, "this machine is parked: wake it first");
        let Some(at) = self.speed.filter(|_| cycles > 0) else { return false };
        unsafe { std::ptr::write_volatile(at as *mut i64, cycles as i64) };
        true
    }

    pub fn save(&self) -> Result<Vec<u8>, String> {
        let (width, height, picture) = self.picture();
        let mut state = Vec::with_capacity(picture.len() * 4 + (12 << 20));
        for number in [self.frames, width as u64, height as u64] {
            state.extend_from_slice(&number.to_le_bytes());
        }
        picture.iter().for_each(|dot| state.extend_from_slice(&dot.to_le_bytes()));
        state.extend_from_slice(&self.host.save_state(self.handle)?);
        Ok(state)
    }

    pub fn load(&mut self, state: &[u8]) -> Result<(), String> {
        let short = "the saved machine is cut short";
        let number = |at: usize| Ok::<u64, String>(u64::from_le_bytes(state.get(at..at + 8).ok_or(short)?.try_into().unwrap()));
        let (frames, width, height) = (number(0)?, number(8)? as usize, number(16)? as usize);
        let dots = width.checked_mul(height).filter(|&dots| dots <= VIDEO_PIXELS).ok_or("the saved picture is too large")?;
        let picture = state.get(24..24 + dots * 4).ok_or(short)?;
        self.host.load_state(self.handle, &state[24 + dots * 4..])?;
        for (dot, bytes) in self.video.iter_mut().zip(picture.chunks_exact(4)) {
            *dot = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        (self.frame.width, self.frame.height, self.frame.samples) = (width as i32, height as i32, 0);
        self.frames = frames;
        if let Some(ear) = &mut self.ear {
            ear.state = unsafe { call(ear.ask, 0) };
            ear.new_step();
            ear.set()?;
        }
        Ok(())
    }

    pub fn areas(&self) -> Vec<(String, usize)> {
        assert!(self.awake, "this machine is parked: wake it first");
        self.areas.iter().map(|area| (unsafe { CStr::from_ptr(area.name) }.to_string_lossy().into_owned(), area.size as usize)).collect()
    }

    pub fn memory(&self, name: &str) -> &[u8] {
        assert!(self.awake, "this machine is parked: wake it first");
        let area = named(&self.areas, name).unwrap_or_else(|why| panic!("{why}"));
        unsafe { std::slice::from_raw_parts(area.data, area.size as usize) }
    }

    pub fn ram(&mut self) -> &mut [u8] {
        self.both().0
    }

    pub fn picture_memory(&mut self) -> &mut [u8] {
        self.both().1
    }

    pub fn both(&mut self) -> (&mut [u8], &mut [u8]) {
        assert!(self.awake, "this machine is parked: wake it first");
        let [ram, picture] = self.main.map(|area| unsafe { std::slice::from_raw_parts_mut(area.data as *mut u8, area.size as usize) });
        (ram, picture)
    }

    pub fn picture(&self) -> (usize, usize, &[u32]) {
        let (width, height) = (self.frame.width as usize, self.frame.height as usize);
        (width, height, &self.video[..width * height])
    }

    pub fn sound(&self) -> &[i16] {
        &self.sound[..self.frame.samples as usize * 2]
    }

    pub fn park(&mut self) -> Result<(), String> {
        if self.awake {
            self.host.deactivate(self.handle)?;
            self.awake = false;
            release();
        }
        Ok(())
    }

    pub fn wake(&mut self) -> Result<(), String> {
        if !self.awake {
            claim()?;
            if let Err(why) = self.host.activate(self.handle) {
                AWAKE.store(false, Ordering::Release);
                return Err(why);
            }
            self.awake = true;
        }
        Ok(())
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        if self.awake {
            self.host.deactivate(self.handle).ok();
        }
        if let Ok(mut gone) = LET_GO.lock() {
            gone.push((self.host, self.handle));
        }
        if self.awake || claim().is_ok() {
            release();
        }
    }
}
