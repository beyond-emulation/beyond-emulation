use session::{Index, Interpreter, Place};
use std::ops::Range;
use std::str::FromStr;
use toml::{Table, Value};

const KNOWN: [&str; 8] = ["file", "interpreter", "routines", "within", "fetch", "position", "loaded", "index"];
const INDEX: [&str; 6] = ["at", "entry", "table", "into", "size", "unit"];

fn text<'a>(told: &'a Table, key: &str) -> Result<&'a str, String> {
    told.get(key).and_then(Value::as_str).ok_or(format!("{key} is missing or no text"))
}

fn known(told: &Table, words: &[&str]) -> Result<(), String> {
    let unknown = told.keys().find(|key| !words.contains(&key.as_str()));
    unknown.map_or(Ok(()), |unknown| Err(format!("{unknown} is not known; known are {}", words.join(", "))))
}

fn parsed<T: FromStr<Err = String>>(told: &Table, key: &str) -> Result<T, String> {
    text(told, key)?.parse().map_err(|why| format!("{key}: {why}"))
}

fn hex(digits: &str) -> Result<u32, String> {
    u32::from_str_radix(digits.trim(), 16).map_err(|_| format!("{digits} is no hex number"))
}

fn span(told: &str) -> Result<Range<u32>, String> {
    let (from, bytes) = told.split_once('+').ok_or(format!("{told} is no piece: write START+BYTES in hex"))?;
    let from = hex(from)?;
    Ok(from..from + hex(bytes)?)
}

fn within(told: &str) -> Result<(Place, u32), String> {
    let (from, bytes) = told.rsplit_once('+').ok_or(format!("within: {told} is no room: write PLACE+BYTES in hex"))?;
    Ok((from.parse()?, hex(bytes)?))
}

fn list<T>(told: &Table, key: &str, one: impl Fn(&str) -> Result<T, String>) -> Result<Vec<T>, String> {
    let all = told.get(key).map_or(Some(&[][..]), |value| value.as_array().map(Vec::as_slice)).ok_or(format!("{key} is no list"))?;
    all.iter().map(|value| one(value.as_str().ok_or(format!("{key} holds something that is no text"))?).map_err(|why| format!("{key}: {why}"))).collect()
}

pub fn file(told: &Table) -> Result<&str, String> {
    text(told, "file")
}

pub fn interpreter(told: &Table, data: Vec<u8>) -> Result<Interpreter, String> {
    known(told, &KNOWN)?;
    let file = file(told)?.to_ascii_uppercase();
    let place = |digits: &str| Ok(Place::new(&file, hex(digits)?));
    let index = match told.get("index") {
        Some(index) => {
            let index = index.as_table().ok_or("index is no table")?;
            known(index, &INDEX)?;
            let size = index.get("size").map(|_| parsed(index, "size")).transpose()?;
            let unit = index.get("unit").map_or(Some(1), Value::as_integer).and_then(|unit| usize::try_from(unit).ok()).ok_or("unit is no number")?;
            Some(Index { at: place(text(index, "at")?)?, entry: parsed(index, "entry")?, table: parsed(index, "table")?, segment: parsed(index, "into")?, size, unit })
        }
        None => None,
    };
    Ok(Interpreter {
        code: list(told, "interpreter", span)?,
        routines: list(told, "routines", span)?,
        within: told.get("within").map(|_| within(text(told, "within")?)).transpose()?,
        fetch: place(text(told, "fetch")?)?,
        position: parsed(told, "position")?,
        loaded: list(told, "loaded", place)?,
        index,
        data,
        file,
    })
}
