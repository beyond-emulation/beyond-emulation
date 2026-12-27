use std::fmt;
use std::str::FromStr;

#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Place {
    pub part: String,
    pub at: u32,
}

pub fn hex_bytes(text: &str) -> Result<Vec<u8>, String> {
    let digits: String = text.split_whitespace().collect();
    if digits.is_empty() || digits.len() % 2 != 0 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return Err(format!("{text} is no row of hex bytes, two digits each"));
    }
    (0..digits.len()).step_by(2).map(|at| u8::from_str_radix(&digits[at..at + 2], 16).map_err(|e| e.to_string())).collect()
}

impl Place {
    pub fn new(part: &str, at: u32) -> Place {
        Place { part: part.to_ascii_uppercase(), at }
    }

    pub fn after(&self, bytes: u32) -> Place {
        Place { part: self.part.clone(), at: self.at + bytes }
    }
}

impl FromStr for Place {
    type Err = String;

    fn from_str(text: &str) -> Result<Place, String> {
        let bad = || format!("{text} is no place: write PART:SEG:OFF or PART+OFFSET, in hex");
        let hex = |digits: &str| u32::from_str_radix(digits.trim(), 16).map_err(|_| bad());
        let (part, at) = match text.split_once('+') {
            Some((part, at)) => (part, hex(at)?),
            None => {
                let mut pieces = text.split(':');
                let (part, segment, offset) = (pieces.next(), pieces.next().ok_or_else(bad)?, pieces.next().ok_or_else(bad)?);
                if pieces.next().is_some() {
                    return Err(bad());
                }
                (part.unwrap_or_default(), hex(segment)? * 16 + hex(offset)?)
            }
        };
        if part.trim().is_empty() {
            return Err(bad());
        }
        Ok(Place::new(part.trim(), at))
    }
}

impl fmt::Display for Place {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        write!(to, "{}+{:05X}", self.part, self.at)
    }
}
