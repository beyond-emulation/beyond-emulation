use session::{Raw, Regs};

pub const BLOCK: usize = 1 << 18;
pub const SHAPE: u32 = 0x3FF;
const CYCLE_SHIFT: u32 = 10;
const CYCLES: u32 = (1 << 22) - 1;
const CONTEXTS: usize = 1 << 16;
const FINDS: usize = 1 << 17;
const SHADOW: usize = 1 << 21;
const LAST_GENERATION: u16 = 255;
const LEVEL: u8 = 2;
const NEW_KEY: u8 = 1;
const NEW_GAP: u8 = 0x80;
const MISSED: u8 = 7;
const COLUMNS: usize = 7;
const PICTURE: u32 = 1;
const PORT: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Turn {
    Ms(u64),
    Frame(u64),
    Step(u64),
    Script(u32),
    Map(u32),
}

#[derive(Default)]
pub struct Block {
    pub events: Vec<Raw>,
    pub turns: Vec<(u32, Turn)>,
    pub registers: Vec<Regs>,
}

#[derive(Clone, Copy, Default)]
struct Key {
    by: u32,
    shape: u32,
    at: u32,
    stride: u32,
    value: u32,
    step: u32,
    lead: u32,
    reach: u32,
    gap: u32,
}

pub struct Model {
    keys: Vec<Key>,
    find: Vec<u32>,
    context: Vec<[u32; 2]>,
    shadow: Vec<u16>,
    generation: u16,
    before: Raw,
    place: usize,
    last: u32,
}

pub fn put(to: &mut Vec<u8>, mut number: u64) {
    while number >= 0x80 {
        to.push(number as u8 | 0x80);
        number >>= 7;
    }
    to.push(number as u8);
}

pub fn take(from: &[u8], at: &mut usize) -> Result<u64, String> {
    let (mut number, mut shift) = (0u64, 0);
    loop {
        let byte = *from.get(*at).ok_or("a block of the tape is cut short")?;
        *at += 1;
        number |= ((byte & 0x7F) as u64) << shift;
        shift += 7;
        if byte < 0x80 {
            return Ok(number);
        }
        if shift > 63 {
            return Err("a number in the tape does not fit".to_string());
        }
    }
}

fn folded(number: u32) -> u64 {
    let number = number as i32;
    ((number << 1) ^ (number >> 31)) as u32 as u64
}

fn unfolded(number: u64) -> u32 {
    let number = number as u32;
    (number >> 1) ^ (number & 1).wrapping_neg()
}

fn width(shape: u32) -> u32 {
    shape >> 6 & 7
}

fn mask(bytes: u32) -> u32 {
    match bytes {
        1 => 0xFF,
        2 => 0xFFFF,
        _ => u32::MAX,
    }
}

fn shadowed(shape: u32, at: u32) -> Option<usize> {
    match shape >> 4 & 3 {
        _ if width(shape) == 0 => None,
        PORT => None,
        PICTURE => Some(SHADOW + (at as usize & (SHADOW - 1))),
        _ => Some(at as usize & (SHADOW - 1)),
    }
}

impl Default for Model {
    fn default() -> Model {
        Model {
            keys: Vec::new(),
            find: vec![0; FINDS],
            context: vec![[0; 2]; CONTEXTS],
            shadow: vec![0; SHADOW * 2 + 4],
            generation: 0,
            before: Raw::default(),
            place: 0,
            last: 0,
        }
    }
}

impl Model {
    fn begin(&mut self) {
        self.keys.clear();
        self.find.fill(0);
        self.context.fill([0; 2]);
        self.generation += 1;
        if self.generation > LAST_GENERATION {
            self.shadow.fill(0);
            self.generation = 1;
        }
        (self.before, self.place, self.last) = (Raw::default(), 0, 0);
    }

    fn number(&mut self, by: u32, shape: u32) -> (u32, bool) {
        let mut at = (by.wrapping_mul(0x9E37_79B1) ^ shape.wrapping_mul(0x85EB_CA6B)) as usize >> 7 & (FINDS - 1);
        loop {
            match self.find[at] {
                0 => {
                    let new = self.keys.len() as u32;
                    if self.keys.len() < FINDS / 2 {
                        self.find[at] = new + 1;
                    }
                    self.keys.push(Key { by, shape, ..Key::default() });
                    return (new, true);
                }
                known if (self.keys[known as usize - 1].by, self.keys[known as usize - 1].shape) == (by, shape) => return (known - 1, false),
                _ => at = (at + 1) & (FINDS - 1),
            }
        }
    }

    fn shown(&self, at: Option<usize>, bytes: u32) -> Option<u32> {
        let there = &self.shadow[at?..at? + bytes as usize];
        there.iter().all(|cell| cell >> 8 == self.generation).then(|| there.iter().rev().fold(0, |sum, cell| sum << 8 | (cell & 0xFF) as u32))
    }

    fn places(&self, key: &Key) -> [u32; 6] {
        let (before, bytes) = (self.before, width(key.shape));
        [
            key.at.wrapping_add(key.stride),
            key.at,
            before.at,
            before.at.wrapping_add(width(before.meta)),
            before.at.wrapping_sub(bytes),
            before.value.wrapping_add(key.reach),
        ]
    }

    fn values(&self, key: &Key) -> [u32; 3] {
        let mask = mask(width(key.shape));
        [self.before.value.wrapping_add(key.lead) & mask, key.value.wrapping_add(key.step) & mask, key.value]
    }

    fn learn(&mut self, which: u32, raw: Raw, gap: u32, cell: Option<usize>) {
        let before = self.before;
        let key = &mut self.keys[which as usize];
        key.stride = raw.at.wrapping_sub(key.at);
        key.step = raw.value.wrapping_sub(key.value);
        key.lead = raw.value.wrapping_sub(before.value);
        key.reach = raw.at.wrapping_sub(before.value);
        (key.at, key.value, key.gap) = (raw.at, raw.value, gap);
        if let Some(cell) = cell {
            let bytes = raw.value.to_le_bytes();
            for (cell, byte) in self.shadow[cell..cell + width(raw.meta).min(4) as usize].iter_mut().zip(bytes) {
                *cell = self.generation << 8 | byte as u16;
            }
        }
        self.context[self.place] = [which + 1, gap];
        self.place = (which.wrapping_mul(0x9E37_79B1) ^ self.last.wrapping_mul(0x85EB_CA6B)) as usize >> 8 & (CONTEXTS - 1);
        self.last = which + 1;
        self.before = raw;
    }

    pub fn pack(&mut self, block: &Block) -> Vec<u8> {
        self.begin();
        let mut columns: [Vec<u8>; COLUMNS] = Default::default();
        let [codes, keys, places, values, gaps, turns, registers] = &mut columns;
        codes.reserve(block.events.len());
        for &raw in &block.events {
            let shape = raw.meta & SHAPE;
            let bytes = width(shape);
            let raw = Raw { value: raw.value & mask(bytes), ..raw };
            let gap = (raw.meta >> CYCLE_SHIFT).wrapping_sub(self.before.meta >> CYCLE_SHIFT) & CYCLES;
            let [told, told_gap] = self.context[self.place];
            let hit = told != 0 && (self.keys[told as usize - 1].by, self.keys[told as usize - 1].shape) == (raw.by, shape);
            let mut code = 0;
            let which = if hit {
                told - 1
            } else {
                code |= NEW_KEY;
                let (which, new) = self.number(raw.by, shape);
                put(keys, if new { 0 } else { which as u64 + 1 });
                if new {
                    put(keys, raw.by as u64);
                    put(keys, shape as u64);
                }
                which
            };
            let key = self.keys[which as usize];
            if gap != if hit { told_gap } else { key.gap } {
                code |= NEW_GAP;
                put(gaps, gap as u64);
            }
            code |= match self.places(&key).iter().position(|&at| at == raw.at) {
                Some(how) => (how as u8) << 1,
                None => {
                    put(places, folded(raw.at.wrapping_sub(key.at)));
                    MISSED << 1
                }
            };
            let cell = shadowed(shape, raw.at);
            let value = if self.shown(cell, bytes) == Some(raw.value) { Some(0) } else { self.values(&key).iter().position(|&value| value == raw.value).map(|how| how + 1) };
            code |= match value {
                Some(how) => (how as u8) << 4,
                None => {
                    values.extend_from_slice(&raw.value.to_le_bytes()[..if bytes == 0 { 4 } else { bytes as usize }]);
                    MISSED << 4
                }
            };
            codes.push(code);
            self.learn(which, raw, gap, cell);
        }
        let (mut before, mut last) = (0, [0u64; 5]);
        for &(at, turn) in &block.turns {
            put(turns, (at - before) as u64);
            before = at;
            let (kind, number) = match turn {
                Turn::Ms(number) => (0, number),
                Turn::Frame(number) => (1, number),
                Turn::Step(number) => (2, number),
                Turn::Script(number) => (3, number as u64),
                Turn::Map(number) => (4, number as u64),
            };
            turns.push(kind);
            put(turns, folded(number.wrapping_sub(last[kind as usize]) as u32));
            last[kind as usize] = number;
        }
        let mut old: Regs = Default::default();
        for regs in &block.registers {
            regs.iter().zip(&old).for_each(|(new, old)| registers.extend_from_slice(&(new ^ old).to_le_bytes()));
            old = *regs;
        }
        let mut to = Vec::new();
        put(&mut to, block.events.len() as u64);
        put(&mut to, block.turns.len() as u64);
        put(&mut to, block.registers.len() as u64);
        for column in &columns {
            let packed = squeezed(column);
            put(&mut to, packed.len() as u64);
            to.extend_from_slice(&packed);
        }
        to
    }

    pub fn unpack(&mut self, from: &[u8]) -> Result<Block, String> {
        self.begin();
        let mut at = 0;
        let [events, turns, registers] = [take(from, &mut at)?, take(from, &mut at)?, take(from, &mut at)?].map(|number| number as usize);
        let mut columns: [Vec<u8>; COLUMNS] = Default::default();
        for column in &mut columns {
            let bytes = take(from, &mut at)? as usize;
            *column = widened(from.get(at..at + bytes).ok_or("a block of the tape is cut short")?)?;
            at += bytes;
        }
        let [codes, keys, places, values, gaps, told, saved] = &columns;
        if codes.len() != events || saved.len() != registers * 80 {
            return Err("a block of the tape does not fit together".to_string());
        }
        let mut block = Block { events: Vec::with_capacity(events), turns: Vec::with_capacity(turns), registers: Vec::with_capacity(registers) };
        let (mut key_at, mut place_at, mut value_at, mut gap_at) = (0, 0, 0, 0);
        for &code in codes {
            let [expected, expected_gap] = self.context[self.place];
            let which = if code & NEW_KEY == 0 {
                expected.wrapping_sub(1)
            } else {
                match take(keys, &mut key_at)? {
                    0 => {
                        let (by, shape) = (take(keys, &mut key_at)? as u32, take(keys, &mut key_at)? as u32);
                        self.keys.push(Key { by, shape, ..Key::default() });
                        self.keys.len() as u32 - 1
                    }
                    known => known as u32 - 1,
                }
            };
            let key = *self.keys.get(which as usize).ok_or("a block of the tape names an instruction it does not know")?;
            let bytes = width(key.shape);
            let gap = match code & NEW_GAP {
                0 if code & NEW_KEY == 0 => expected_gap,
                0 => key.gap,
                _ => take(gaps, &mut gap_at)? as u32,
            };
            let place = match code >> 1 & 7 {
                MISSED => key.at.wrapping_add(unfolded(take(places, &mut place_at)?)),
                how => *self.places(&key).get(how as usize).ok_or("a block of the tape has an unknown word")?,
            };
            let cell = shadowed(key.shape, place);
            let value = match code >> 4 & 7 {
                MISSED => {
                    let wide = if bytes == 0 { 4 } else { bytes as usize };
                    let there = values.get(value_at..value_at + wide).ok_or("a block of the tape is cut short")?;
                    value_at += wide;
                    there.iter().rev().fold(0, |sum, &byte| sum << 8 | byte as u32)
                }
                0 => self.shown(cell, bytes).ok_or("a block of the tape leans on a value it does not have")?,
                how => *self.values(&key).get(how as usize - 1).ok_or("a block of the tape has an unknown word")?,
            };
            let cycle = (self.before.meta >> CYCLE_SHIFT).wrapping_add(gap) & CYCLES;
            let raw = Raw { by: key.by, at: place, value, meta: key.shape | cycle << CYCLE_SHIFT };
            block.events.push(raw);
            self.learn(which, raw, gap, cell);
        }
        let (mut at, mut before, mut last) = (0, 0, [0u64; 5]);
        for _ in 0..turns {
            before += take(told, &mut at)? as u32;
            let kind = *told.get(at).filter(|&&kind| kind < 5).ok_or("a block of the tape has an unknown sign")? as usize;
            at += 1;
            last[kind] = last[kind].wrapping_add(unfolded(take(told, &mut at)?) as i32 as i64 as u64);
            let number = last[kind];
            let turn = match kind {
                0 => Turn::Ms(number),
                1 => Turn::Frame(number),
                2 => Turn::Step(number),
                3 => Turn::Script(number as u32),
                _ => Turn::Map(number as u32),
            };
            block.turns.push((before, turn));
        }
        let mut old: Regs = Default::default();
        for told in saved.chunks_exact(80) {
            old.iter_mut().zip(told.chunks_exact(4)).for_each(|(old, four)| *old ^= u32::from_le_bytes([four[0], four[1], four[2], four[3]]));
            block.registers.push(old);
        }
        Ok(block)
    }
}

pub fn squeezed(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(data, LEVEL)
}

pub fn widened(data: &[u8]) -> Result<Vec<u8>, String> {
    miniz_oxide::inflate::decompress_to_vec(data).map_err(|why| format!("a piece of the tape cannot be unpacked: {why}"))
}

#[test]
fn a_block_comes_back_as_it_was() {
    let mut chance = 7u32;
    let mut next = |most: u32| {
        chance = chance.wrapping_mul(0x5BD1_E995).rotate_left(13) ^ 0x1234_5677;
        chance % most
    };
    let mut block = Block::default();
    let mut cycle = 0;
    for at in 0..50_000u32 {
        if next(900) == 0 {
            block.turns.push((at, [Turn::Ms(at as u64 / 3), Turn::Frame(at as u64), Turn::Step(5), Turn::Script(next(9)), Turn::Map(next(3))][next(5) as usize]));
        }
        cycle = if next(3000) == 0 { 0 } else { cycle + next(4) };
        let (kind, area, bytes) = (next(9), next(4), [0, 1, 2, 4][next(4) as usize]);
        let value = if next(3) == 0 { 0x41 } else { next(u32::MAX) } & mask(bytes);
        let registers = if kind == 4 { 0x200 } else { 0 };
        if registers != 0 {
            block.registers.push(std::array::from_fn(|_| next(u32::MAX)));
        }
        block.events.push(Raw { by: next(300), at: next(3) * next(1 << 20), value, meta: kind | area << 4 | bytes << 6 | registers | cycle << 10 });
    }
    let mut model = Model::default();
    for _ in 0..2 {
        let packed = model.pack(&block);
        let back = model.unpack(&packed).unwrap();
        assert!(back.events == block.events && back.turns == block.turns && back.registers == block.registers);
    }
}
