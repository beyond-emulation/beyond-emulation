use crate::code::{fixed, Known, Op, Program, Up};
use crate::parse::{One, Two};
use crate::screen::Screen;
use crate::words::{Area, Word};
use session::{Put, Take};
use std::cell::Cell;
use std::rc::Rc;

pub const CF: usize = fixed("cf") as usize;
pub const ZF: usize = fixed("zf") as usize;
pub const BASE: usize = fixed("base") as usize;
const HALVES: usize = fixed("al") as usize;
pub const FLAG_HALVES: usize = 24;
const LENGTH: u32 = fixed("length");
const MESSAGE: u32 = fixed("message");
const PUSH: u32 = fixed("push");
const R8: u32 = fixed("r8");
const R16: u32 = fixed("r16");
const W8: u32 = fixed("w8");
const W16: u32 = fixed("w16");
const S8: u32 = fixed("s8");
const S16: u32 = fixed("s16");
const DEEPEST: usize = 4_000;
const HEAPED: usize = 32 << 20;
const DECLINED: &str = "(declined";
const CARD: u16 = 0x220;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Value {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Ref(u32),
    Known(Known),
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Thing {
    Free,
    Text(Rc<str>),
    List(Vec<Value>),
    Bytes(Vec<u8>),
    View { of: u32, start: u32, len: u32 },
    Dict(Vec<(u32, Value)>),
    Function { body: u32, ups: Vec<u32> },
    Cell(Value),
    Map(Vec<(Value, Value)>),
    Word(u32),
    Machine,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Frame {
    body: u32,
    step: u32,
    base: u32,
    function: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Handler {
    frame: u32,
    height: u32,
    step: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Need {
    Done,
    More,
    Unseen(String),
    Fault(String),
    Call { segment: u16, offset: u16, far: bool },
    Key,
    KeyCode,
    Clicks(u16),
    Mouse,
    PlaceMouse(i32, i32),
    Pointer { x: i16, y: i16, dots: Vec<u8> },
    Wait(f64),
    WaitFrame,
    Clock(u16),
    SystemTick,
    TickDone,
    Mode(u8),
    Page(u8),
    Cursor { page: u8, x: u8, y: u8 },
    CursorRows(u8, u8),
    Dos,
    Write { handle: u16, bytes: Vec<u8> },
    Read { handle: u16, count: u16 },
}

impl Need {
    pub fn is_for_the_mouse(&self) -> bool {
        matches!(self, Need::Clicks(_) | Need::Mouse | Need::PlaceMouse(..) | Need::Pointer { .. })
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Given {
    Nothing,
    Key(Option<(u8, u8)>),
    Number(f64),
    Clicks { count: u16, x: u16, y: u16, buttons: u16 },
    Mouse { x: u16, y: u16, buttons: u16 },
    Bytes(Vec<u8>),
}

pub trait Host {
    fn read(&mut self, segment: u16, offset: u16) -> Result<u8, String>;
    fn write(&mut self, segment: u16, offset: u16, value: u8) -> Result<(), String>;
    fn say(&mut self, word: Word) -> Result<(), String>;
    fn grab(&mut self, area: Area) -> Result<Vec<u8>, String>;
    fn colours(&mut self, first: usize, count: usize) -> Result<Vec<u8>, String>;

    fn screen(&mut self) -> Screen {
        Screen::of(0x13, 0)
    }

    fn has_card(&mut self, port: u16) -> bool {
        port == CARD
    }
}

pub(crate) enum Flow {
    Need(Need),
    Back(Value),
}

pub(crate) type Did<T> = Result<T, Value>;

#[derive(Clone)]
pub struct Mind {
    pub(crate) program: Rc<Program>,
    pub(crate) heap: Vec<Thing>,
    empty: Vec<u32>,
    pub(crate) stack: Vec<Value>,
    frames: Vec<Frame>,
    handlers: Vec<Handler>,
    pub registers: [u16; 12],
    pub flags: [bool; 2],
    pub base: u16,
    pub found: Cell<u32>,
    set: Cell<u32>,
    names: Vec<Rc<str>>,
    left: u64,
    pub(crate) heaped: usize,
}

fn halves_of(name: usize) -> u32 {
    match name {
        0..=11 => 3 << (2 * name),
        12..=15 => 1 << (2 * (name - HALVES)),
        16..=19 => 2 << (2 * (name - HALVES - 4)),
        CF => 1 << FLAG_HALVES,
        ZF => 2 << FLAG_HALVES,
        _ => 0,
    }
}

pub(crate) fn whole_32(number: f64) -> i32 {
    let quick = number as i32;
    if quick as f64 == number {
        return quick;
    }
    if !number.is_finite() {
        return 0;
    }
    number.trunc().rem_euclid(4_294_967_296.0) as u32 as i32
}

pub(crate) fn number_text(number: f64) -> String {
    if number.is_nan() {
        "NaN".to_string()
    } else if number.is_infinite() {
        if number > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else if number == number.trunc() && number.abs() < 1e21 {
        format!("{}", number as i128)
    } else {
        format!("{number}")
    }
}

impl Mind {
    pub fn new(program: Rc<Program>) -> Mind {
        let mut heap: Vec<Thing> = program.texts.iter().map(|text| Thing::Text(text.clone())).collect();
        heap.push(Thing::Machine);
        let machine = heap.len() as u32 - 1;
        let main = program.main();
        heap.push(Thing::Function { body: main, ups: Vec::new() });
        let mut mind = Mind {
            program,
            heap,
            empty: Vec::new(),
            stack: vec![Value::Ref(machine + 1), Value::Ref(machine)],
            frames: Vec::new(),
            handlers: Vec::new(),
            registers: [0; 12],
            flags: [false; 2],
            base: 0,
            found: Cell::new(0),
            set: Cell::new(0),
            names: Vec::new(),
            left: 0,
            heaped: 0,
        };
        mind.enter(machine + 1, 1);
        mind
    }

    pub(crate) fn fixed_things(&self) -> usize {
        self.program.texts.len() + 2
    }

    pub(crate) fn make(&mut self, thing: Thing) -> Value {
        self.heaped += 32
            + match &thing {
                Thing::Bytes(bytes) => bytes.len(),
                Thing::List(items) => items.len() * 16,
                Thing::Dict(fields) => fields.len() * 24,
                _ => 0,
            };
        Value::Ref(match self.empty.pop() {
            Some(at) => {
                self.heap[at as usize] = thing;
                at
            }
            None => {
                self.heap.push(thing);
                self.heap.len() as u32 - 1
            }
        })
    }

    pub(crate) fn text(&mut self, text: &str) -> Value {
        self.make(Thing::Text(text.into()))
    }

    pub(crate) fn dict(&mut self, fields: &[(&str, Value)]) -> Value {
        let fields = fields.iter().map(|&(name, value)| (self.name(name), value)).collect();
        self.make(Thing::Dict(fields))
    }

    pub fn set_ones(&self) -> Vec<usize> {
        (0..12).filter(|which| self.set.get() >> (2 * which) & 3 != 0 && *which != 4).collect()
    }

    pub(crate) fn error<T>(&mut self, text: &str) -> Did<T> {
        let text = self.text(text);
        Err(self.make(Thing::Dict(vec![(MESSAGE, text)])))
    }

    pub(crate) fn decline<T>(&mut self, why: &str) -> Did<T> {
        let text = self.text(why);
        let mark = self.name(DECLINED);
        Err(self.make(Thing::Dict(vec![(MESSAGE, text), (mark, Value::Bool(true))])))
    }

    pub(crate) fn name(&mut self, name: &str) -> u32 {
        if let Some(&at) = self.program.known.get(name) {
            return at;
        }
        let before = self.program.names.len();
        let at = self.names.iter().position(|known| &**known == name).unwrap_or_else(|| {
            self.names.push(name.into());
            self.names.len() - 1
        });
        (before + at) as u32
    }

    pub(crate) fn name_text(&self, name: u32) -> &str {
        let (name, before) = (name as usize, self.program.names.len());
        if name < before { &self.program.names[name] } else { &self.names[name - before] }
    }

    pub(crate) fn thing(&self, value: Value) -> Option<&Thing> {
        match value {
            Value::Ref(at) => self.heap.get(at as usize),
            _ => None,
        }
    }

    pub(crate) fn text_of(&self, value: Value) -> Option<Rc<str>> {
        match self.thing(value) {
            Some(Thing::Text(text)) => Some(text.clone()),
            _ => None,
        }
    }

    pub(crate) fn bytes_of(&self, value: Value) -> Option<&[u8]> {
        match self.thing(value)? {
            Thing::Bytes(bytes) => Some(bytes),
            &Thing::View { of, start, len } => match &self.heap[of as usize] {
                Thing::Bytes(bytes) => Some(&bytes[start as usize..(start + len) as usize]),
                _ => None,
            },
            _ => None,
        }
    }

    pub(crate) fn bytes_in(&mut self, value: Value) -> Option<&mut [u8]> {
        let Value::Ref(at) = value else { return None };
        let (of, range) = match self.heap.get(at as usize)? {
            Thing::Bytes(bytes) => (at, 0..bytes.len()),
            &Thing::View { of, start, len } => (of, start as usize..(start + len) as usize),
            _ => return None,
        };
        match &mut self.heap[of as usize] {
            Thing::Bytes(bytes) => Some(&mut bytes[range]),
            _ => None,
        }
    }

    pub(crate) fn number(&self, value: Value) -> f64 {
        match value {
            Value::Number(number) => number,
            Value::Bool(yes) => yes as u8 as f64,
            Value::Null => 0.0,
            Value::Undefined | Value::Known(_) => f64::NAN,
            Value::Ref(_) => match self.text_of(value) {
                Some(text) if text.trim().is_empty() => 0.0,
                Some(text) => text.trim().parse().unwrap_or(f64::NAN),
                None => f64::NAN,
            },
        }
    }

    pub(crate) fn int(&self, value: Value) -> i32 {
        match value {
            Value::Number(number) => whole_32(number),
            other => whole_32(self.number(other)),
        }
    }

    pub(crate) fn truth(&self, value: Value) -> bool {
        match value {
            Value::Bool(yes) => yes,
            Value::Number(number) => number != 0.0 && !number.is_nan(),
            Value::Undefined | Value::Null => false,
            Value::Known(_) => true,
            Value::Ref(at) => !matches!(&self.heap[at as usize], Thing::Text(text) if text.is_empty()),
        }
    }

    pub(crate) fn told(&self, value: Value) -> String {
        match value {
            Value::Undefined => "undefined".to_string(),
            Value::Null => "null".to_string(),
            Value::Bool(yes) => yes.to_string(),
            Value::Number(number) => number_text(number),
            Value::Known(_) => "function".to_string(),
            Value::Ref(at) => match &self.heap[at as usize] {
                Thing::Text(text) => text.to_string(),
                Thing::List(items) => items.iter().map(|&item| if matches!(item, Value::Undefined | Value::Null) { String::new() } else { self.told(item) }).collect::<Vec<_>>().join(","),
                Thing::Bytes(_) | Thing::View { .. } => self.bytes_of(value).unwrap_or_default().iter().map(u8::to_string).collect::<Vec<_>>().join(","),
                Thing::Dict(fields) => match fields.iter().find(|field| field.0 == MESSAGE) {
                    Some(field) => format!("Error: {}", self.told(field.1)),
                    None => "[object Object]".to_string(),
                },
                _ => "[object Object]".to_string(),
            },
        }
    }

    pub(crate) fn same(&self, one: Value, two: Value) -> bool {
        match (one, two) {
            (Value::Number(one), Value::Number(two)) => one == two,
            (Value::Ref(a), Value::Ref(b)) => a == b || matches!((&self.heap[a as usize], &self.heap[b as usize]), (Thing::Text(a), Thing::Text(b)) if a == b),
            _ => one == two,
        }
    }

    fn alike(&self, one: Value, two: Value) -> bool {
        let empty = |value| matches!(value, Value::Undefined | Value::Null);
        match (one, two) {
            _ if empty(one) || empty(two) => empty(one) && empty(two),
            (Value::Number(_) | Value::Bool(_), _) | (_, Value::Number(_) | Value::Bool(_)) => self.number(one) == self.number(two),
            _ => self.same(one, two),
        }
    }

    fn two(&mut self, two: Two, one: Value, other: Value) -> Value {
        if let (Two::Add, Value::Number(a), Value::Number(b)) = (two, one, other) {
            return Value::Number(a + b);
        }
        let real = |mind: &Mind| (mind.number(one), mind.number(other));
        let ints = |mind: &Mind| (mind.int(one), mind.int(other));
        match two {
            Two::Add => {
                if matches!(one, Value::Ref(_)) || matches!(other, Value::Ref(_)) {
                    let text = self.told(one) + &self.told(other);
                    return self.text(&text);
                }
                let (a, b) = real(self);
                Value::Number(a + b)
            }
            Two::Sub => Value::Number(real(self).0 - real(self).1),
            Two::Mul => Value::Number(real(self).0 * real(self).1),
            Two::Div => Value::Number(real(self).0 / real(self).1),
            Two::Rem => Value::Number(real(self).0 % real(self).1),
            Two::Pow => Value::Number(real(self).0.powf(real(self).1)),
            Two::And => Value::Number((ints(self).0 & ints(self).1) as f64),
            Two::Or => Value::Number((ints(self).0 | ints(self).1) as f64),
            Two::Xor => Value::Number((ints(self).0 ^ ints(self).1) as f64),
            Two::Left => Value::Number(ints(self).0.wrapping_shl(ints(self).1 as u32) as f64),
            Two::Right => Value::Number(ints(self).0.wrapping_shr(ints(self).1 as u32) as f64),
            Two::Wide => Value::Number((ints(self).0 as u32).wrapping_shr(ints(self).1 as u32) as f64),
            Two::Same => Value::Bool(self.same(one, other)),
            Two::Other => Value::Bool(!self.same(one, other)),
            Two::Alike => Value::Bool(self.alike(one, other)),
            Two::Unlike => Value::Bool(!self.alike(one, other)),
            Two::Less | Two::Most | Two::More | Two::Least => {
                let order = match (self.text_of(one), self.text_of(other)) {
                    (Some(a), Some(b)) => Some(a.cmp(&b)),
                    _ => real(self).0.partial_cmp(&real(self).1),
                };
                Value::Bool(order.is_some_and(|order| match two {
                    Two::Less => order.is_lt(),
                    Two::Most => order.is_le(),
                    Two::More => order.is_gt(),
                    _ => order.is_ge(),
                }))
            }
        }
    }

    fn one(&mut self, one: One, of: Value) -> Value {
        match one {
            One::Minus => Value::Number(-self.number(of)),
            One::Plus => Value::Number(self.number(of)),
            One::Not => Value::Bool(!self.truth(of)),
            One::Flip => Value::Number(!self.int(of) as f64),
            One::Kind => {
                let kind = match of {
                    Value::Undefined => "undefined",
                    Value::Null => "object",
                    Value::Bool(_) => "boolean",
                    Value::Number(_) => "number",
                    Value::Known(Known::Math) => "object",
                    Value::Known(_) => "function",
                    Value::Ref(at) => match &self.heap[at as usize] {
                        Thing::Text(_) => "string",
                        Thing::Function { .. } | Thing::Word(_) => "function",
                        _ => "object",
                    },
                };
                self.text(kind)
            }
        }
    }

    pub(crate) fn field(&self, of: Value, name: &str) -> Value {
        match self.thing(of) {
            Some(Thing::Dict(fields)) => match self.program.known.get(name) {
                Some(&at) => fields.iter().find(|field| field.0 == at).map_or(Value::Undefined, |field| field.1),
                None => fields.iter().find(|field| self.name_text(field.0) == name).map_or(Value::Undefined, |field| field.1),
            },
            _ => Value::Undefined,
        }
    }

    pub fn member_of_machine(&self, name: usize) -> Option<u16> {
        self.found.set(self.found.get() | halves_of(name) & !self.set.get());
        Some(match name {
            0..=11 => self.registers[name],
            12..=15 => self.registers[name - HALVES] & 0xFF,
            16..=19 => self.registers[name - HALVES - 4] >> 8,
            CF => self.flags[0] as u16,
            ZF => self.flags[1] as u16,
            BASE => self.base,
            _ => return None,
        })
    }

    fn member(&mut self, of: Value, name: u32) -> Did<Value> {
        let Value::Ref(at) = of else {
            return match of {
                Value::Undefined | Value::Null => {
                    let text = format!("Cannot read properties of {} (reading '{}')", self.told(of), self.name_text(name));
                    self.error(&text)
                }
                Value::Known(Known::Math) => Ok(match self.name_text(name) {
                    "PI" => Value::Number(std::f64::consts::PI),
                    _ => Value::Undefined,
                }),
                _ => Ok(Value::Undefined),
            };
        };
        Ok(match &self.heap[at as usize] {
            Thing::Machine => match self.member_of_machine(name as usize) {
                Some(value) => Value::Number(value as f64),
                None if crate::talk::is_word(self.name_text(name)) => self.make(Thing::Word(name)),
                None => Value::Undefined,
            },
            Thing::Dict(fields) => fields.iter().find(|field| field.0 == name).map_or(Value::Undefined, |field| field.1),
            Thing::List(items) if name == LENGTH => Value::Number(items.len() as f64),
            Thing::Bytes(bytes) if name == LENGTH => Value::Number(bytes.len() as f64),
            Thing::View { len, .. } if name == LENGTH => Value::Number(*len as f64),
            Thing::Text(text) if name == LENGTH => Value::Number(text.chars().count() as f64),
            Thing::Map(pairs) if name == fixed("size") => Value::Number(pairs.len() as f64),
            _ => Value::Undefined,
        })
    }

    fn set_member(&mut self, of: Value, name: u32, value: Value) -> Did<()> {
        let Value::Ref(at) = of else {
            let text = format!("Cannot set properties of {} (setting '{}')", self.told(of), self.name_text(name));
            return self.error(&text);
        };
        let int = self.int(value);
        let truth = self.truth(value);
        if matches!(self.heap[at as usize], Thing::Machine) {
            self.set.set(self.set.get() | halves_of(name as usize));
        }
        match &mut self.heap[at as usize] {
            Thing::Machine => match name as usize {
                name @ 0..=11 => self.registers[name] = int as u16,
                name @ 12..=15 => self.registers[name - HALVES] = self.registers[name - HALVES] & 0xFF00 | int as u16 & 0xFF,
                name @ 16..=19 => self.registers[name - HALVES - 4] = self.registers[name - HALVES - 4] & 0xFF | (int as u16) << 8,
                CF => self.flags[0] = truth,
                ZF => self.flags[1] = truth,
                _ => {
                    let text = format!("m.{} cannot be set", self.name_text(name));
                    return self.error(&text);
                }
            },
            Thing::Dict(fields) => match fields.iter_mut().find(|field| field.0 == name) {
                Some(field) => field.1 = value,
                None => fields.push((name, value)),
            },
            Thing::List(items) if name == LENGTH && (0..1 << 24).contains(&int) => items.resize(int as usize, Value::Undefined),
            _ => {
                let text = format!("{} cannot be set here", self.name_text(name));
                return self.error(&text);
            }
        }
        Ok(())
    }

    fn index(&mut self, of: Value, at: Value) -> Did<Value> {
        if let (Value::Ref(thing), Value::Number(number)) = (of, at) {
            let place = number as usize;
            let fits = place as f64 == number;
            match &self.heap[thing as usize] {
                Thing::List(items) => return Ok(if fits { items.get(place).copied().unwrap_or(Value::Undefined) } else { Value::Undefined }),
                Thing::Bytes(bytes) => return Ok(if fits { bytes.get(place).map_or(Value::Undefined, |&byte| Value::Number(byte as f64)) } else { Value::Undefined }),
                Thing::View { .. } => {
                    let byte = self.bytes_of(of).filter(|_| fits).and_then(|bytes| bytes.get(place));
                    return Ok(byte.map_or(Value::Undefined, |&byte| Value::Number(byte as f64)));
                }
                Thing::Text(text) => {
                    let letter = text.chars().nth(place).filter(|_| fits);
                    return Ok(match letter {
                        Some(letter) => self.text(letter.encode_utf8(&mut [0; 4])),
                        None => Value::Undefined,
                    });
                }
                _ => {}
            }
        }
        let name = self.told(at);
        let name = self.name(&name);
        self.member(of, name)
    }

    fn set_index(&mut self, of: Value, at: Value, value: Value) -> Did<()> {
        if let (Value::Ref(thing), Value::Number(number)) = (of, at) {
            let place = number as usize;
            let fits = place as f64 == number && place < 1 << 24;
            let int = self.int(value);
            match &mut self.heap[thing as usize] {
                Thing::List(items) => {
                    if !fits {
                        return self.error("an entry of a list has a whole number from 0 on");
                    }
                    if place >= items.len() {
                        self.heaped += (place + 1 - items.len()) * 16;
                        items.resize(place + 1, Value::Undefined);
                    }
                    items[place] = value;
                    return Ok(());
                }
                Thing::Bytes(_) | Thing::View { .. } => {
                    if let Some(byte) = self.bytes_in(of).filter(|_| fits).and_then(|bytes| bytes.get_mut(place)) {
                        *byte = int as u8;
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
        let name = self.told(at);
        let name = self.name(&name);
        self.set_member(of, name, value)
    }

    pub(crate) fn items(&mut self, of: Value) -> Option<Vec<Value>> {
        if let Some(bytes) = self.bytes_of(of) {
            return Some(bytes.iter().map(|&byte| Value::Number(byte as f64)).collect());
        }
        match self.thing(of)?.clone() {
            Thing::List(items) => Some(items),
            Thing::Text(text) => Some(text.chars().map(|letter| self.text(letter.encode_utf8(&mut [0; 4]))).collect()),
            Thing::Map(pairs) => Some(pairs.into_iter().map(|(key, value)| self.make(Thing::List(vec![key, value]))).collect()),
            _ => None,
        }
    }

    fn enter(&mut self, function: u32, given: usize) {
        let Thing::Function { body, .. } = self.heap[function as usize] else { return };
        let shape = &self.program.bodies[body as usize];
        let base = self.stack.len() - given;
        self.stack.resize(base + given.min(shape.params as usize), Value::Undefined);
        self.stack.resize(base + shape.slots as usize, Value::Undefined);
        self.frames.push(Frame { body, step: 0, base: base as u32, function });
    }

    pub(crate) fn call(&mut self, host: &mut dyn Host, function: Value, given: &[Value]) -> Did<Value> {
        let Some(Thing::Function { .. }) = self.thing(function) else {
            let known = matches!(function, Value::Known(_));
            if known {
                return self.known_call(host, function, given);
            }
            let text = format!("{} is not a function", self.told(function));
            return self.error(&text);
        };
        let Value::Ref(at) = function else { return Ok(Value::Undefined) };
        if self.frames.len() > DEEPEST {
            return self.error("Maximum call stack size exceeded");
        }
        let height = self.stack.len();
        self.stack.push(function);
        self.stack.extend_from_slice(given);
        self.enter(at, given.len());
        let floor = self.frames.len() - 1;
        let did = self.go(host, floor);
        match did {
            Ok(Flow::Back(value)) => {
                self.stack.truncate(height);
                Ok(value)
            }
            Ok(Flow::Need(Need::More)) => {
                self.unwind(floor, height);
                self.error("a function inside a list's work does not come to an end")
            }
            Ok(Flow::Need(_)) => {
                self.unwind(floor, height);
                self.error("a request to the machine (key, wait, dos, call) cannot stand inside a function handed to a list; write a loop")
            }
            Err(thrown) => {
                self.unwind(floor, height);
                Err(thrown)
            }
        }
    }

    fn unwind(&mut self, floor: usize, height: usize) {
        self.frames.truncate(floor);
        self.handlers.retain(|handler| (handler.frame as usize) < floor);
        self.stack.truncate(height);
    }

    fn go(&mut self, host: &mut dyn Host, floor: usize) -> Did<Flow> {
        loop {
            let thrown = match self.steps(host, floor) {
                Ok(flow) => return Ok(flow),
                Err(thrown) => thrown,
            };
            match self.handlers.last().copied() {
                Some(handler) if handler.frame as usize >= floor => {
                    self.handlers.pop();
                    self.frames.truncate(handler.frame as usize + 1);
                    self.stack.truncate(handler.height as usize);
                    self.stack.push(thrown);
                    self.frames[handler.frame as usize].step = handler.step;
                }
                _ => return Err(thrown),
            }
        }
    }

    fn pop(&mut self) -> Value {
        self.stack.pop().unwrap_or(Value::Undefined)
    }

    fn top(&self) -> Value {
        self.stack.last().copied().unwrap_or(Value::Undefined)
    }

    fn cell(&self, at: Value) -> Value {
        match self.thing(at) {
            Some(Thing::Cell(value)) => *value,
            _ => Value::Undefined,
        }
    }

    fn set_cell(&mut self, at: Value, value: Value) {
        if let Value::Ref(at) = at {
            self.heap[at as usize] = Thing::Cell(value);
        }
    }

    fn up(&self, function: u32, at: u16) -> Value {
        match &self.heap[function as usize] {
            Thing::Function { ups, .. } => Value::Ref(ups[at as usize]),
            _ => Value::Undefined,
        }
    }

    fn stepped(&mut self, old: Value, by: i8, before: bool) -> (Value, Value) {
        let old = self.number(old);
        let new = Value::Number(old + by as f64);
        (new, if before { new } else { Value::Number(old) })
    }

    fn steps(&mut self, host: &mut dyn Host, floor: usize) -> Did<Flow> {
        let program = self.program.clone();
        'frame: loop {
            let top = self.frames.len() - 1;
            let Frame { body, mut step, base, function } = self.frames[top];
            let (body, base) = (&program.bodies[body as usize], base as usize);
            loop {
                if self.left == 0 {
                    self.frames[top].step = step;
                    return Ok(Flow::Need(Need::More));
                }
                self.left -= 1;
                let op = body.ops[step as usize];
                step += 1;
                match op {
                    Op::Number(at) => self.stack.push(Value::Number(program.numbers[at as usize])),
                    Op::Text(at) => self.stack.push(Value::Ref(at)),
                    Op::Undefined => self.stack.push(Value::Undefined),
                    Op::Null => self.stack.push(Value::Null),
                    Op::Bool(yes) => self.stack.push(Value::Bool(yes)),
                    Op::Known(known) => self.stack.push(Value::Known(known)),
                    Op::Get(slot) => self.stack.push(self.stack[base + slot as usize]),
                    Op::Put(slot) => self.stack[base + slot as usize] = self.pop(),
                    Op::Raise(slot, by) => {
                        let old = self.number(self.stack[base + slot as usize]);
                        self.stack[base + slot as usize] = Value::Number(old + by as f64);
                    }
                    Op::Cell(slot) => self.stack[base + slot as usize] = self.make(Thing::Cell(Value::Undefined)),
                    Op::Wrap(slot) => self.stack[base + slot as usize] = self.make(Thing::Cell(self.stack[base + slot as usize])),
                    Op::Again(slot) => {
                        let value = self.cell(self.stack[base + slot as usize]);
                        self.stack[base + slot as usize] = self.make(Thing::Cell(value));
                    }
                    Op::GetCell(slot) => self.stack.push(self.cell(self.stack[base + slot as usize])),
                    Op::PutCell(slot) => {
                        let value = self.pop();
                        self.set_cell(self.stack[base + slot as usize], value);
                    }
                    Op::GetUp(at) => self.stack.push(self.cell(self.up(function, at))),
                    Op::PutUp(at) => {
                        let value = self.pop();
                        self.set_cell(self.up(function, at), value);
                    }
                    Op::Drop => drop(self.stack.pop()),
                    Op::Twice => self.stack.push(self.top()),
                    Op::Both => {
                        let height = self.stack.len();
                        self.stack.extend_from_within(height - 2..);
                    }
                    Op::Two(two) => {
                        let other = self.pop();
                        let one = self.pop();
                        let made = match (two, one, other) {
                            (Two::Sub, Value::Number(a), Value::Number(b)) => Value::Number(a - b),
                            (Two::Less, Value::Number(a), Value::Number(b)) => Value::Bool(a < b),
                            _ => self.two(two, one, other),
                        };
                        self.stack.push(made);
                    }
                    Op::One(one) => {
                        let of = self.pop();
                        let made = self.one(one, of);
                        self.stack.push(made);
                    }
                    Op::Member(name) => {
                        self.frames[top].step = step;
                        let of = self.pop();
                        let value = self.member(of, name)?;
                        self.stack.push(value);
                    }
                    Op::SetMember(name) => {
                        self.frames[top].step = step;
                        let value = self.pop();
                        let of = self.pop();
                        self.set_member(of, name, value)?;
                        self.stack.push(value);
                    }
                    Op::StepMember(name, by, before) => {
                        self.frames[top].step = step;
                        let of = self.pop();
                        let old = self.member(of, name)?;
                        let (new, given) = self.stepped(old, by, before);
                        self.set_member(of, name, new)?;
                        self.stack.push(given);
                    }
                    Op::Index => {
                        self.frames[top].step = step;
                        let at = self.pop();
                        let of = self.pop();
                        let value = self.index(of, at)?;
                        self.stack.push(value);
                    }
                    Op::SetIndex => {
                        self.frames[top].step = step;
                        let value = self.pop();
                        let at = self.pop();
                        let of = self.pop();
                        self.set_index(of, at, value)?;
                        self.stack.push(value);
                    }
                    Op::StepIndex(by, before) => {
                        self.frames[top].step = step;
                        let at = self.pop();
                        let of = self.pop();
                        let old = self.index(of, at)?;
                        let (new, given) = self.stepped(old, by, before);
                        self.set_index(of, at, new)?;
                        self.stack.push(given);
                    }
                    Op::StepUp(at, by, before) => {
                        let cell = self.up(function, at);
                        let (new, given) = self.stepped(self.cell(cell), by, before);
                        self.set_cell(cell, new);
                        self.stack.push(given);
                    }
                    Op::StepCell(slot, by, before) => {
                        let cell = self.stack[base + slot as usize];
                        let (new, given) = self.stepped(self.cell(cell), by, before);
                        self.set_cell(cell, new);
                        self.stack.push(given);
                    }
                    Op::StepLocal(slot, by, before) => {
                        let (new, given) = self.stepped(self.stack[base + slot as usize], by, before);
                        self.stack[base + slot as usize] = new;
                        self.stack.push(given);
                    }
                    Op::List(count) => {
                        let items = self.stack.split_off(self.stack.len() - count as usize);
                        let list = self.make(Thing::List(items));
                        self.stack.push(list);
                    }
                    Op::Push => {
                        let value = self.pop();
                        if let Value::Ref(at) = self.top() {
                            if let Thing::List(items) = &mut self.heap[at as usize] {
                                items.push(value);
                            }
                        }
                    }
                    Op::Spill => {
                        self.frames[top].step = step;
                        let of = self.pop();
                        let Some(more) = self.items(of) else { return self.error("only a list can be spread out") };
                        if let Value::Ref(at) = self.top() {
                            if let Thing::List(items) = &mut self.heap[at as usize] {
                                items.extend(more);
                            }
                        }
                    }
                    Op::Dict => {
                        let dict = self.make(Thing::Dict(Vec::new()));
                        self.stack.push(dict);
                    }
                    Op::Field(name) => {
                        let value = self.pop();
                        if let Value::Ref(at) = self.top() {
                            if let Thing::Dict(fields) = &mut self.heap[at as usize] {
                                match fields.iter_mut().find(|field| field.0 == name) {
                                    Some(field) => field.1 = value,
                                    None => fields.push((name, value)),
                                }
                            }
                        }
                    }
                    Op::Closure(body) => {
                        let mut ups = Vec::new();
                        for up in &program.bodies[body as usize].ups {
                            let cell = match *up {
                                Up::Cell(slot) => self.stack[base + slot as usize],
                                Up::Up(at) => self.up(function, at),
                            };
                            if let Value::Ref(at) = cell {
                                ups.push(at);
                            }
                        }
                        let made = self.make(Thing::Function { body, ups });
                        self.stack.push(made);
                    }
                    Op::Call(_) | Op::CallAll => {
                        self.frames[top].step = step;
                        let given = match op {
                            Op::Call(given) => given as usize,
                            _ => {
                                let list = self.pop();
                                let items = self.items(list).unwrap_or_default();
                                self.stack.extend_from_slice(&items);
                                items.len()
                            }
                        };
                        let of = self.stack[self.stack.len() - 1 - given];
                        match self.thing(of) {
                            Some(Thing::Function { .. }) => {
                                if self.frames.len() > DEEPEST {
                                    return self.error("Maximum call stack size exceeded");
                                }
                                let Value::Ref(at) = of else { continue };
                                self.enter(at, given);
                                continue 'frame;
                            }
                            Some(&Thing::Word(name)) => {
                                if let Some(need) = self.word(host, name, given)? {
                                    return Ok(Flow::Need(need));
                                }
                            }
                            _ => {
                                let list = self.stack.split_off(self.stack.len() - given);
                                self.stack.pop();
                                let value = self.call(host, of, &list)?;
                                self.stack.push(value);
                            }
                        }
                    }
                    Op::Method(name, _) | Op::MethodAll(name) => {
                        self.frames[top].step = step;
                        let given = match op {
                            Op::Method(_, given) => given as usize,
                            _ => {
                                let list = self.pop();
                                let items = self.items(list).unwrap_or_default();
                                self.stack.extend_from_slice(&items);
                                items.len()
                            }
                        };
                        let of = self.stack[self.stack.len() - 1 - given];
                        match self.thing(of) {
                            Some(Thing::Machine) => {
                                if let Some(need) = self.word(host, name, given)? {
                                    return Ok(Flow::Need(need));
                                }
                            }
                            Some(Thing::Dict(fields)) => {
                                let function = fields.iter().find(|field| field.0 == name).map(|field| field.1);
                                match function.and_then(|function| Some((function, self.thing(function)?))) {
                                    Some((Value::Ref(at), Thing::Function { .. })) => {
                                        if self.frames.len() > DEEPEST {
                                            return self.error("Maximum call stack size exceeded");
                                        }
                                        self.enter(at, given);
                                        continue 'frame;
                                    }
                                    _ => {
                                        let text = format!("{} is not a function", self.name_text(name));
                                        return self.error(&text);
                                    }
                                }
                            }
                            Some(Thing::List(_)) if name == PUSH => {
                                let more = self.stack.split_off(self.stack.len() - given);
                                self.stack.pop();
                                self.heaped += more.len() * 16;
                                let mut count = 0;
                                if let Value::Ref(at) = of {
                                    if let Thing::List(items) = &mut self.heap[at as usize] {
                                        items.extend(more);
                                        count = items.len();
                                    }
                                }
                                self.stack.push(Value::Number(count as f64));
                            }
                            _ => {
                                let list = self.stack.split_off(self.stack.len() - given);
                                let value = self.method(host, of, name, &list)?;
                                self.stack.pop();
                                self.stack.push(value);
                            }
                        }
                    }
                    Op::New(known, given) => {
                        self.frames[top].step = step;
                        let list = self.stack.split_off(self.stack.len() - given as usize);
                        let value = self.fresh(known, &list)?;
                        self.stack.push(value);
                    }
                    Op::Go(to) => {
                        if to < step && floor == 0 && self.heaped > HEAPED {
                            self.frames[top].step = to;
                            self.sweep();
                        }
                        step = to;
                    }
                    Op::If(to) => {
                        let value = self.pop();
                        if self.truth(value) {
                            step = to;
                        }
                    }
                    Op::Not(to) => {
                        let value = self.pop();
                        if !self.truth(value) {
                            step = to;
                        }
                    }
                    Op::IfKeep(to) | Op::NotKeep(to) | Op::SomeKeep(to) => {
                        let value = self.top();
                        let keep = match op {
                            Op::IfKeep(_) => self.truth(value),
                            Op::NotKeep(_) => !self.truth(value),
                            _ => !matches!(value, Value::Undefined | Value::Null),
                        };
                        if keep {
                            step = to;
                        } else {
                            self.stack.pop();
                        }
                    }
                    Op::Each => {
                        self.frames[top].step = step;
                        let of = self.pop();
                        let over = match self.thing(of) {
                            Some(Thing::List(_) | Thing::Bytes(_) | Thing::View { .. }) => of,
                            _ => match self.items(of) {
                                Some(items) => self.make(Thing::List(items)),
                                None => {
                                    let text = format!("{} is not iterable", self.told(of));
                                    return self.error(&text);
                                }
                            },
                        };
                        self.stack.push(over);
                        self.stack.push(Value::Number(0.0));
                    }
                    Op::Next(to) => {
                        let height = self.stack.len();
                        let (over, at) = (self.stack[height - 2], self.number(self.stack[height - 1]));
                        let item = match self.thing(over) {
                            Some(Thing::List(items)) => items.get(at as usize).copied(),
                            _ => self.bytes_of(over).and_then(|bytes| bytes.get(at as usize)).map(|&byte| Value::Number(byte as f64)),
                        };
                        match item {
                            Some(item) => {
                                self.stack[height - 1] = Value::Number(at + 1.0);
                                self.stack.push(item);
                            }
                            None => step = to,
                        }
                    }
                    Op::Return => {
                        let value = self.pop();
                        self.frames.pop();
                        self.stack.truncate(base - 1);
                        while self.handlers.last().is_some_and(|handler| handler.frame as usize >= top) {
                            self.handlers.pop();
                        }
                        if self.frames.len() == floor {
                            return Ok(Flow::Back(value));
                        }
                        self.stack.push(value);
                        continue 'frame;
                    }
                    Op::Throw => {
                        self.frames[top].step = step;
                        return Err(self.pop());
                    }
                    Op::Try(to) => self.handlers.push(Handler { frame: top as u32, height: self.stack.len() as u32, step: to }),
                    Op::Tried => drop(self.handlers.pop()),
                }
            }
        }
    }

    fn word(&mut self, host: &mut dyn Host, name: u32, given: usize) -> Did<Option<Need>> {
        let first = self.stack.len() - given;
        let read = |mind: &Mind, n: usize| if n < given { mind.stack[first + n] } else { Value::Undefined };
        let place = |mind: &mut Mind| -> Did<(u16, u16)> { Ok((mind.whole(read(mind, 0), "segment")? as u16, mind.whole(read(mind, 1), "offset")? as u16)) };
        let value = match name {
            R8 => {
                let (segment, offset) = place(self)?;
                let byte = host.read(segment, offset);
                Value::Number(self.did(byte)? as f64)
            }
            R16 => {
                let (segment, offset) = place(self)?;
                let low = host.read(segment, offset);
                let low = self.did(low)? as u16;
                let high = host.read(segment, offset.wrapping_add(1));
                Value::Number((low | (self.did(high)? as u16) << 8) as f64)
            }
            W8 | W16 => {
                let (segment, offset) = place(self)?;
                let value = self.int(read(self, 2));
                let done = host.write(segment, offset, value as u8);
                self.did(done)?;
                if name == W16 {
                    let done = host.write(segment, offset.wrapping_add(1), (value >> 8) as u8);
                    self.did(done)?;
                }
                Value::Undefined
            }
            S8 => Value::Number(self.int(read(self, 0)) as i8 as f64),
            S16 => Value::Number(self.int(read(self, 0)) as i16 as f64),
            _ => {
                let list = self.stack[first..].to_vec();
                match self.talk(host, name, &list)? {
                    Ok(value) => value,
                    Err(need) => {
                        self.stack.truncate(first - 1);
                        return Ok(Some(need));
                    }
                }
            }
        };
        self.stack.truncate(first - 1);
        self.stack.push(value);
        Ok(None)
    }

    pub(crate) fn did<T>(&mut self, done: Result<T, String>) -> Did<T> {
        match done {
            Ok(value) => Ok(value),
            Err(text) => self.error(&text),
        }
    }

    pub(crate) fn whole(&mut self, value: Value, what: &str) -> Did<i64> {
        match value {
            Value::Number(number) if number == number.trunc() && number.is_finite() => Ok(number as i64),
            other => {
                let text = format!("{what} must be a whole number, got {}", self.told(other));
                self.error(&text)
            }
        }
    }

    pub fn run(&mut self, host: &mut dyn Host, steps: u64) -> Need {
        if self.frames.is_empty() {
            return Need::Done;
        }
        self.left = steps;
        match self.go(host, 0) {
            Ok(Flow::Need(need)) => need,
            Ok(Flow::Back(_)) => Need::Done,
            Err(thrown) => {
                let declined = self.field(thrown, DECLINED) == Value::Bool(true);
                let text = match self.field(thrown, "message") {
                    Value::Undefined => self.told(thrown),
                    message => self.told(message),
                };
                if declined {
                    return Need::Unseen(text);
                }
                let line = self.frames.last().map_or(0, |frame| self.program.bodies[frame.body as usize].lines[(frame.step as usize).saturating_sub(1)]);
                Need::Fault(format!("line {line}: {text}"))
            }
        }
    }

    pub fn give(&mut self, given: Given) {
        let number = |value: u16| Value::Number(value as f64);
        let value = match given {
            Given::Nothing => Value::Undefined,
            Given::Key(None) => Value::Null,
            Given::Key(Some((ascii, scan))) => self.dict(&[("ascii", number(ascii as u16)), ("scan", number(scan as u16))]),
            Given::Number(number) => Value::Number(number),
            Given::Clicks { count, x, y, buttons } => self.dict(&[("buttons", number(buttons)), ("count", number(count)), ("x", number(x)), ("y", number(y))]),
            Given::Mouse { x, y, buttons } => self.dict(&[("buttons", number(buttons)), ("x", number(x)), ("y", number(y))]),
            Given::Bytes(bytes) => self.make(Thing::Bytes(bytes)),
        };
        self.stack.push(value);
    }

    pub fn sweep(&mut self) {
        let mut marks = vec![false; self.heap.len()];
        marks[..self.fixed_things()].fill(true);
        let mut open: Vec<u32> = self.frames.iter().map(|frame| frame.function).collect();
        let refs = |values: &mut dyn Iterator<Item = Value>, open: &mut Vec<u32>| {
            for value in values {
                if let Value::Ref(at) = value {
                    open.push(at);
                }
            }
        };
        refs(&mut self.stack.iter().copied(), &mut open);
        while let Some(at) = open.pop() {
            if std::mem::replace(&mut marks[at as usize], true) {
                continue;
            }
            match &self.heap[at as usize] {
                Thing::List(items) => refs(&mut items.iter().copied(), &mut open),
                Thing::View { of, .. } => open.push(*of),
                Thing::Dict(fields) => refs(&mut fields.iter().map(|field| field.1), &mut open),
                Thing::Function { ups, .. } => open.extend(ups),
                Thing::Cell(value) => refs(&mut std::iter::once(*value), &mut open),
                Thing::Map(pairs) => refs(&mut pairs.iter().flat_map(|pair| [pair.0, pair.1]), &mut open),
                _ => {}
            }
        }
        while self.heap.len() > self.fixed_things() && marks.last() == Some(&false) {
            self.heap.pop();
            marks.pop();
        }
        self.empty.clear();
        for (at, live) in marks.iter().enumerate().rev() {
            if !live {
                self.heap[at] = Thing::Free;
                self.empty.push(at as u32);
            }
        }
        self.heaped = 0;
    }

    pub fn keep(&self, to: &mut Put) {
        let mut mind = self.clone();
        mind.sweep();
        let value = |to: &mut Put, value: Value| match value {
            Value::Undefined => to.number(0u8),
            Value::Null => to.number(1u8),
            Value::Bool(yes) => to.number(2 + yes as u8),
            Value::Number(number) => {
                to.number(4u8);
                to.number(number.to_bits());
            }
            Value::Ref(at) => {
                to.number(5u8);
                to.number(at);
            }
            Value::Known(known) => to.number(16 + known as u8),
        };
        let values = |to: &mut Put, all: &[Value]| {
            to.number(all.len() as u64);
            all.iter().for_each(|&one| value(to, one));
        };
        to.number(mind.program.print());
        to.list(mind.registers.iter().map(|&one| one as u64));
        to.list([mind.flags[0] as u64, mind.flags[1] as u64, mind.base as u64]);
        to.number(mind.names.len() as u64);
        mind.names.iter().for_each(|name| to.text(name));
        values(to, &mind.stack);
        to.list(mind.frames.iter().flat_map(|frame| [frame.body, frame.step, frame.base, frame.function]).map(u64::from));
        to.list(mind.handlers.iter().flat_map(|handler| [handler.frame, handler.height, handler.step]).map(u64::from));
        to.list(mind.empty.iter().map(|&at| at as u64));
        let first = mind.fixed_things();
        to.number((mind.heap.len() - first) as u64);
        for thing in &mind.heap[first..] {
            match thing {
                Thing::Free => to.number(0u8),
                Thing::Text(text) => {
                    to.number(1u8);
                    to.text(text);
                }
                Thing::List(items) => {
                    to.number(2u8);
                    values(to, items);
                }
                Thing::Bytes(bytes) => {
                    to.number(3u8);
                    to.bytes(bytes);
                }
                Thing::View { of, start, len } => {
                    to.number(4u8);
                    to.list([*of as u64, *start as u64, *len as u64]);
                }
                Thing::Dict(fields) => {
                    to.number(5u8);
                    to.list(fields.iter().map(|field| field.0 as u64));
                    values(to, &fields.iter().map(|field| field.1).collect::<Vec<_>>());
                }
                Thing::Function { body, ups } => {
                    to.number(6u8);
                    to.number(*body);
                    to.list(ups.iter().map(|&at| at as u64));
                }
                Thing::Cell(one) => {
                    to.number(7u8);
                    value(to, *one);
                }
                Thing::Map(pairs) => {
                    to.number(8u8);
                    values(to, &pairs.iter().flat_map(|pair| [pair.0, pair.1]).collect::<Vec<_>>());
                }
                Thing::Word(name) => {
                    to.number(9u8);
                    to.number(*name);
                }
                Thing::Machine => to.number(10u8),
            }
        }
    }

    pub fn restore(program: Rc<Program>, from: &mut Take) -> Result<Mind, String> {
        const BROKEN: &str = "the saved statement does not fit";
        fn value(from: &mut Take, known: &[Known]) -> Result<Value, String> {
            Ok(match from.number()? {
                0 => Value::Undefined,
                1 => Value::Null,
                2 => Value::Bool(false),
                3 => Value::Bool(true),
                4 => Value::Number(f64::from_bits(from.number()?)),
                5 => Value::Ref(from.small()?),
                other => Value::Known(*known.get((other as usize).wrapping_sub(16)).ok_or(BROKEN)?),
            })
        }
        fn values(from: &mut Take, known: &[Known]) -> Result<Vec<Value>, String> {
            (0..from.number()?).map(|_| value(from, known)).collect()
        }
        fn small(all: Vec<u64>) -> Vec<u32> {
            all.into_iter().map(|one| one as u32).collect()
        }
        let known = [Known::Math, Known::List, Known::Bytes, Known::Map, Known::Error, Known::Number, Known::Text];
        if from.number()? != program.print() {
            return Err("the saved moment stands inside a statement that has changed since".to_string());
        }
        let mut mind = Mind::new(program);
        let registers = from.list()?;
        if registers.len() != 12 {
            return Err(BROKEN.to_string());
        }
        registers.iter().zip(&mut mind.registers).for_each(|(&one, to)| *to = one as u16);
        let more = from.list()?;
        let [carry, zero, base] = more[..] else { return Err(BROKEN.to_string()) };
        (mind.flags, mind.base) = ([carry != 0, zero != 0], base as u16);
        mind.names = (0..from.number()?).map(|_| Ok(from.text()?.into())).collect::<Result<_, String>>()?;
        mind.stack = values(from, &known)?;
        mind.frames = small(from.list()?).chunks_exact(4).map(|part| Frame { body: part[0], step: part[1], base: part[2], function: part[3] }).collect();
        mind.handlers = small(from.list()?).chunks_exact(3).map(|part| Handler { frame: part[0], height: part[1], step: part[2] }).collect();
        mind.empty = small(from.list()?);
        let first = mind.fixed_things();
        mind.heap.truncate(first);
        for _ in 0..from.number()? {
            let thing = match from.number()? {
                0 => Thing::Free,
                1 => Thing::Text(from.text()?.into()),
                2 => Thing::List(values(from, &known)?),
                3 => Thing::Bytes(from.bytes()?.to_vec()),
                4 => match small(from.list()?)[..] {
                    [of, start, len] => Thing::View { of, start, len },
                    _ => return Err(BROKEN.to_string()),
                },
                5 => {
                    let names = small(from.list()?);
                    Thing::Dict(names.into_iter().zip(values(from, &known)?).collect())
                }
                6 => Thing::Function { body: from.small()?, ups: small(from.list()?) },
                7 => Thing::Cell(value(from, &known)?),
                8 => Thing::Map(values(from, &known)?.chunks_exact(2).map(|pair| (pair[0], pair[1])).collect()),
                9 => Thing::Word(from.small()?),
                10 => Thing::Machine,
                _ => return Err(BROKEN.to_string()),
            };
            mind.heap.push(thing);
        }
        Ok(mind)
    }
}
