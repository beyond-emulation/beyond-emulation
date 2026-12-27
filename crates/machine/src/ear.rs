use std::ops::Range;

pub const NOTHING: u32 = 0;
pub const READ: u32 = 1;
pub const WRITE: u32 = 2;
pub const IN: u32 = 3;
pub const OUT: u32 = 4;
pub const CALL: u32 = 5;
pub const BACK: u32 = 6;
pub const ENTERED: u32 = 7;
pub const LEFT: u32 = 8;
pub const RAN: u32 = 9;
pub const TICK: u32 = 10;
pub const SCRIPT: u32 = 11;

pub const MEMORY: u32 = 0;
pub const PICTURE: u32 = 1;
pub const PORT: u32 = 2;
pub const VOID: u32 = 3;

pub const THE_MACHINE: u32 = u32::MAX;
pub const REGISTER_SLOTS: usize = 5;
const WITH_REGISTERS: u32 = 0x200;
const FAR_SPANS: usize = 16;
const PICK_MEMORY: usize = 0x11_0000;
const PICK_PICTURE: usize = 0x40_0000;
const PICK_PORT: usize = 0x1_0000;
const STAMPS: usize = 0x10_0000;
const STAMP_SHIFT: u32 = 12;
const LAST_STAMP: u32 = 0xF_FFFF;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Raw {
    pub by: u32,
    pub at: u32,
    pub value: u32,
    pub meta: u32,
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Picks {
    pub memory: Vec<Range<u32>>,
    pub picture: Vec<Range<u32>>,
    pub port: Vec<Range<u32>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fetch {
    pub at: u32,
    pub segment: u32,
    pub register: u32,
    pub more: u32,
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Listen {
    pub kinds: u32,
    pub only: Option<Picks>,
    pub script: Option<Fetch>,
}

#[repr(C)]
pub(crate) struct State {
    on: u32,
    kinds: u32,
    by: u32,
    inner: u32,
    next: *mut Raw,
    full: *mut Raw,
    end: *mut Raw,
    ram: *mut u8,
    ram_size: u64,
    picking: u32,
    stamp: u32,
    fetch: u32,
    resumed: u32,
    script_segment: u32,
    script_register: u32,
    script_more: u32,
    far_spans: u32,
    stamps: *mut u32,
    pick_memory: *mut u8,
    pick_picture: *mut u8,
    pick_port: *mut u8,
    start: *mut Raw,
    room: u64,
    lost: u64,
    far_span: [[u32; 2]; FAR_SPANS],
}

#[derive(Default)]
pub(crate) struct Ear {
    pub ask: usize,
    pub state: usize,
    pub to: Option<Listen>,
    pub stamp: u32,
    pub more: Vec<Raw>,
}

impl Raw {
    pub fn what(self) -> u32 {
        self.meta & 15
    }

    pub fn area(self) -> u32 {
        self.meta >> 4 & 3
    }

    pub fn bytes(self) -> u32 {
        self.meta >> 6 & 7
    }

    pub fn has_registers(self) -> bool {
        self.meta & WITH_REGISTERS != 0
    }

    pub fn cycle(self) -> u32 {
        self.meta >> 10
    }
}

fn marked(to: *mut u8, room: usize, picks: &[Range<u32>]) {
    let picked = unsafe { std::slice::from_raw_parts_mut(to, room) };
    picked.fill(0);
    for range in picks {
        let (from, end) = ((range.start as usize).min(room), (range.end as usize).min(room));
        picked[from..end].fill(1);
    }
}

impl Ear {
    fn state(&mut self) -> &mut State {
        unsafe { &mut *(self.state as *mut State) }
    }

    pub fn set(&mut self) -> Result<(), String> {
        let (to, stamp) = (self.to.clone(), self.stamp << STAMP_SHIFT);
        self.more.clear();
        let state = self.state();
        (state.lost, state.on, state.stamp, state.next) = (0, 0, stamp, state.start);
        let Some(to) = to else { return Ok(()) };
        (state.kinds, state.picking, state.far_spans) = (to.kinds, to.only.is_some() as u32, 0);
        if let Some(only) = &to.only {
            marked(state.pick_memory, PICK_MEMORY, &only.memory);
            marked(state.pick_picture, PICK_PICTURE, &only.picture);
            marked(state.pick_port, PICK_PORT, &only.port);
            for far in only.memory.iter().filter(|range| range.end as usize > PICK_MEMORY) {
                let room = state.far_span.get_mut(state.far_spans as usize).ok_or("too many spans above the first megabyte")?;
                *room = [far.start.max(PICK_MEMORY as u32), far.end];
                state.far_spans += 1;
            }
        }
        state.fetch = THE_MACHINE;
        if let Some(Fetch { at, segment, register, more }) = to.script {
            (state.fetch, state.script_segment, state.script_register, state.script_more) = (at, segment, register, more);
        }
        state.on = 1;
        Ok(())
    }

    pub fn new_step(&mut self) {
        self.stamp += 1;
        let state = self.state;
        let state = unsafe { &mut *(state as *mut State) };
        if self.stamp > LAST_STAMP {
            unsafe { std::slice::from_raw_parts_mut(state.stamps, STAMPS) }.fill(0);
            self.stamp = 1;
        }
        state.stamp = self.stamp << STAMP_SHIFT;
    }

    fn fresh(&mut self) -> &'static [Raw] {
        let state = self.state();
        unsafe { std::slice::from_raw_parts(state.start, state.next.offset_from(state.start) as usize) }
    }

    pub fn put_aside(&mut self) {
        let fresh = self.fresh();
        self.more.extend_from_slice(fresh);
        let state = self.state();
        state.next = state.start;
    }

    pub fn heard(&mut self) -> Result<&[Raw], String> {
        if self.state().lost > 0 {
            return Err("the core had more events at once than its buffer takes: the recording is not complete".to_string());
        }
        if self.more.is_empty() {
            return Ok(self.fresh());
        }
        self.put_aside();
        Ok(&self.more)
    }

    pub fn forget(&mut self) {
        self.more.clear();
        let state = self.state();
        state.next = state.start;
    }
}
