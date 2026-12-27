use crate::named::Names;
use game::Game;
use serde::Deserialize;
use session::{Place, World};
use std::collections::BTreeMap;
use std::ops::RangeInclusive;

#[derive(Clone, Deserialize)]
#[serde(try_from = "String")]
pub struct At(pub Place);

impl TryFrom<String> for At {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let at: Place = s.parse()?;
        if at.at > i32::MAX as u32 {
            return Err(format!("offset too large in {s}"));
        }
        Ok(Self(at))
    }
}

#[derive(Clone)]
pub struct Field {
    place: Place,
    width: usize,
    index: Option<String>,
    indirect: Option<usize>,
    string: bool,
}

impl Field {
    fn parse(text: &str) -> Result<Self, String> {
        let (data, index) = text.split_once('@').map_or((text, None), |(f, i)| (f, Some(i.to_owned())));
        let string = data.starts_with("pstr:");
        let (width, place) = if let Some(p) = data.strip_prefix("pstr:") {
            let (size, at) = p.split_once(':').ok_or("missing counted string size")?;
            (size.parse::<u8>().map_err(|e| e.to_string())? as usize + 1, at)
        } else if let Some(p) = data.strip_prefix("byte:") {
            (1, p)
        } else if let Some(p) = data.strip_prefix("long:") {
            (4, p)
        } else {
            (2, data.strip_prefix("word:").unwrap_or(data))
        };
        let (place, indirect) = match place.split_once('>') {
            Some((base, displacement)) => (base, Some(usize::from_str_radix(displacement, 16).map_err(|e| e.to_string())?)),
            None => (place, None),
        };
        Ok(Self { place: At::try_from(place.to_owned())?.0, width, index, indirect, string })
    }
}

#[derive(Default)]
pub struct Fields {
    values: BTreeMap<String, Field>,
    pub names: Names,
}

impl Fields {
    pub fn load(game: &Game, local: &BTreeMap<String, String>) -> Result<Self, String> {
        let mut all = Self::default();
        for (name, s) in local {
            all.values.insert(name.clone(), Field::parse(s)?);
        }
        if let Some(rows) = game.data("values.toml")?.as_ref().and_then(|t| t.get("result")).and_then(toml::Value::as_table) {
            for (name, val) in rows {
                if let Some(row) = val.as_table() {
                    all.external(name, row)?;
                }
            }
        }
        for field in all.values.values() {
            let mut index = &field.index;
            let mut seen = Vec::new();
            while let Some(i) = index {
                if seen.contains(&i) {
                    return Err(format!("circular field index {i}"));
                }
                seen.push(i);
                index = &all.values.get(i).ok_or_else(|| format!("unknown index {i}"))?.index;
            }
        }
        Ok(all)
    }

    fn external(&mut self, name: &str, row: &toml::Table) -> Result<(), String> {
        let Some(place) = row.get("place").and_then(toml::Value::as_str) else { return Ok(()) };
        let Some(width) = row.get("width").and_then(toml::Value::as_integer) else { return Ok(()) };
        if !(1..=4).contains(&width) {
            return Ok(());
        }
        let mut field = Field::parse(place)?;
        field.width = width as usize;
        self.values.entry(name.to_owned()).or_insert(field);
        Ok(())
    }

    pub fn expand(&self, w: &World, mut line: &str) -> String {
        if let Some((guard, body)) = line.strip_prefix('?').and_then(|l| l.split_once(':')) {
            if self.get(w, guard).unwrap_or(0) == 0 { return String::new() }
            line = body;
        }
        let mut out = String::new();
        while let Some((text, rest)) = line.split_once('{') {
            let Some((key, tail)) = rest.split_once('}') else { break };
            out.push_str(text);
            let (key, width) = key.split_once(':').map_or((key, 0), |(k,n)| (k,n.parse::<u8>().unwrap_or(0) as usize));
            if let Some(name) = key.strip_prefix("named.") {
                let value = self.names.read(w, name);
                let value = value.as_deref().unwrap_or("--");
                out.push_str(&format!("{value:<width$}"));
            } else if let Some(f) = self.values.get(key).filter(|f| f.string) {
                if let Some(at) = self.address(w, f) {
                    let bytes = &w.ram[at+1..at+1+usize::from(w.byte(at)).min(f.width-1)];
                    let label = bytes.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '?' }).collect::<String>();
                    out.push_str(&format!("{label:<width$}"));
                }
            } else {
                out.push_str(&self.get(w, key).map_or_else(|| "--".to_string(), |n| format!("{n:>width$}")));
            }
            line = tail;
        }
        out + line
    }

    pub fn require(&self, key: &str) -> Result<(), String> {
        if self.values.contains_key(key) {
            Ok(())
        } else {
            Err(format!("no field or named value {key}"))
        }
    }

    fn address(&self, w: &World, field: &Field) -> Option<usize> {
        let base = w.find(&field.place)?;
        let base = if let Some(offset) = field.indirect {
            if base+4 > w.ram.len() { return None }
            (usize::from(w.word(base+2))*16 + usize::from(w.word(base))).checked_add(offset)?
        } else { base };
        let at = match &field.index {
            None => base,
            Some(index) => base.checked_add(self.get(w, index)? as usize)?,
        };
        (at.checked_add(field.width)? <= w.ram.len()).then_some(at)
    }

    pub fn get(&self, w: &World, key: &str) -> Option<u32> {
        let field = self.values.get(key)?;
        if field.string { return None }
        let at = self.address(w, field)?;
        Some(match field.width {
            1 => w.byte(at) as u32,
            2 => w.word(at) as u32,
            3 => w.word(at) as u32 | (w.byte(at + 2) as u32) << 16,
            _ => w.long(at),
        })
    }

    pub fn set(&self, w: &mut World, key: &str, number: u32) {
        if let Some(field) = self.values.get(key) {
            if field.string { return }
            if let Some(at) = self.address(w, field) {
                w.put(at, &number.to_le_bytes()[..field.width]);
            }
        }
    }

    pub fn matches(&self, w: &World, tests: &[Test]) -> bool {
        tests
            .iter()
            .all(|test| self.get(w, &test.name).is_some_and(|n| test.ranges.iter().any(|r| r.contains(&n)) != test.negate))
    }
}

#[derive(Clone, Deserialize)]
#[serde(try_from = "String")]
pub struct Test {
    pub name: String,
    negate: bool,
    ranges: Vec<RangeInclusive<u32>>,
}

pub fn decimal(s: &str) -> Result<u32, String> {
    match s.trim().strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => s.trim().parse(),
    }
    .map_err(|_| format!("expected a number, got {s}"))
}

impl TryFrom<String> for Test {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let (key, values) = s.split_once('=').ok_or_else(|| format!("expected field=value, got {s}"))?;
        let negate = key.ends_with('!');
        let name = key.trim_end_matches('!').trim().to_string();
        let ranges = values
            .split('|')
            .map(|v| {
                let (lo, hi) = v.split_once("..").unwrap_or((v, v));
                Ok::<_, String>(decimal(lo)?..=decimal(hi)?)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { name, negate, ranges })
    }
}
