use crate::place::Place;
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[repr(u8)]
pub enum Kind {
    Read,
    Write,
    In,
    Out,
    Call,
    Back,
    Enter,
    Leave,
    Run,
}

const WORDS: [(&str, &[Kind]); 7] = [
    ("read", &[Kind::Read]),
    ("write", &[Kind::Write]),
    ("in", &[Kind::In]),
    ("out", &[Kind::Out]),
    ("call", &[Kind::Call, Kind::Back]),
    ("enter", &[Kind::Enter, Kind::Leave]),
    ("run", &[Kind::Run]),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Kinds(u16);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[repr(u8)]
pub enum Area {
    Memory,
    Picture,
    Port,
    Void,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Event {
    pub number: u64,
    pub kind: Kind,
    pub area: Area,
    pub at: u32,
    pub bytes: u32,
    pub value: u32,
    pub by: u32,
    pub script: u32,
    pub ms: u64,
    pub cycle: u32,
    pub frame: u64,
    pub step: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Service {
    pub number: u8,
    pub function: u8,
    pub hardware: bool,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Doer {
    pub place: Option<Place>,
    pub service: Option<Service>,
    pub change: Option<String>,
    pub address: u32,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Where {
    Place(Place),
    Address(u32),
    Picture(u32),
    Port(u32),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Span {
    pub at: Where,
    pub bytes: u32,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct What {
    pub kinds: Kinds,
    pub only: Vec<Span>,
}

impl Kind {
    pub const ALL: [Kind; 9] =
        [Kind::Read, Kind::Write, Kind::In, Kind::Out, Kind::Call, Kind::Back, Kind::Enter, Kind::Leave, Kind::Run];

    pub fn word(self) -> &'static str {
        match self {
            Kind::Read => "read",
            Kind::Write => "write",
            Kind::In => "in",
            Kind::Out => "out",
            Kind::Call => "call",
            Kind::Back => "back",
            Kind::Enter => "enter",
            Kind::Leave => "leave",
            Kind::Run => "run",
        }
    }
}

impl Area {
    pub const ALL: [Area; 4] = [Area::Memory, Area::Picture, Area::Port, Area::Void];
}

impl Kinds {
    pub const ALL: Kinds = Kinds(0x1FF);
    pub const ACCESSES: Kinds = Kinds(0xF);
    pub const NONE: Kinds = Kinds(0);

    pub fn has(self, kind: Kind) -> bool {
        self.0 & 1 << kind as u16 != 0
    }

    pub fn plus(self, other: impl Into<Kinds>) -> Kinds {
        Kinds(self.0 | other.into().0)
    }

    pub fn without(self, other: impl Into<Kinds>) -> Kinds {
        Kinds(self.0 & !other.into().0)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn any(self, other: Kinds) -> bool {
        self.0 & other.0 != 0
    }
}

impl Default for Kinds {
    fn default() -> Kinds {
        Kinds::ALL
    }
}

impl From<Kind> for Kinds {
    fn from(kind: Kind) -> Kinds {
        Kinds(1 << kind as u16)
    }
}

impl FromIterator<Kind> for Kinds {
    fn from_iter<T: IntoIterator<Item = Kind>>(kinds: T) -> Kinds {
        kinds.into_iter().fold(Kinds::NONE, |sum, kind| sum.plus(kind))
    }
}

impl FromStr for Kinds {
    type Err = String;

    fn from_str(text: &str) -> Result<Kinds, String> {
        text.split(',').map(str::trim).try_fold(Kinds::NONE, |sum, word| {
            let kinds = WORDS.iter().find(|known| known.0 == word).ok_or_else(|| {
                let known: Vec<&str> = WORDS.iter().map(|known| known.0).collect();
                format!("{word} is no kind of event; there are {}", known.join(","))
            })?;
            Ok(sum.plus(kinds.1.iter().copied().collect::<Kinds>()))
        })
    }
}

impl fmt::Display for Kinds {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        let words: Vec<&str> = WORDS.iter().filter(|word| word.1.iter().any(|&kind| self.has(kind))).map(|word| word.0).collect();
        to.write_str(&words.join(","))
    }
}

impl fmt::Display for Service {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self.hardware {
            true if self.number == 0 => write!(to, "the machine"),
            true => write!(to, "interrupt {:02X}", self.number),
            false => write!(to, "service {:02X}:{:02X}", self.number, self.function),
        }
    }
}

impl fmt::Display for Doer {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match (&self.change, &self.place, &self.service) {
            (Some(change), _, _) => write!(to, "change {change}"),
            (_, Some(place), None) => write!(to, "{place}"),
            (_, Some(place), Some(service)) => write!(to, "{place} {service}"),
            (_, None, Some(service)) => write!(to, "{service}"),
            (_, None, None) => write!(to, "@{:05X}", self.address),
        }
    }
}

impl FromStr for Where {
    type Err = String;

    fn from_str(text: &str) -> Result<Where, String> {
        let text = text.trim();
        let hex = |digits: &str| u32::from_str_radix(digits, 16).map_err(|_| format!("{text}: write a hex number behind the @"));
        match text.split_once('@') {
            Some(("", at)) => Ok(Where::Address(hex(at)?)),
            Some(("picture", at)) => Ok(Where::Picture(hex(at)?)),
            Some(("port", at)) => Ok(Where::Port(hex(at)?)),
            Some(_) => Err(format!("{text}: write PLACE, @ADDRESS, picture@OFFSET or port@NUMBER")),
            None => Ok(Where::Place(text.parse()?)),
        }
    }
}

impl fmt::Display for Where {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Where::Place(place) => write!(to, "{place}"),
            Where::Address(at) => write!(to, "@{at:05X}"),
            Where::Picture(at) => write!(to, "picture@{at:05X}"),
            Where::Port(at) => write!(to, "port@{at:03X}"),
        }
    }
}

impl Span {
    pub fn new(at: Where, bytes: u32) -> Span {
        Span { at, bytes }
    }

    pub fn of(place: &Place, bytes: u32) -> Span {
        Span { at: Where::Place(place.clone()), bytes }
    }
}

impl FromStr for Span {
    type Err = String;

    fn from_str(text: &str) -> Result<Span, String> {
        let (at, bytes) = match text.rsplit_once('/') {
            Some((at, bytes)) => (at, bytes.trim().parse().map_err(|_| format!("{text}: the number of bytes behind the / is decimal"))?),
            None => (text, 1),
        };
        if bytes == 0 {
            return Err(format!("{text}: at least one byte"));
        }
        Ok(Span { at: at.parse()?, bytes })
    }
}

impl fmt::Display for Span {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        write!(to, "{}/{}", self.at, self.bytes)
    }
}
