use crate::band::Band;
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
    links: Vec<usize>,
    string: bool,
    signed: bool,
    mask: u32,
}

impl Field {
    fn parse(text: &str) -> Result<Self, String> {
        let (text, mask) = text.split_once('&').map_or((text, Ok(u32::MAX)), |(text, mask)| (text, u32::from_str_radix(mask, 16)));
        let mask = mask.map_err(|e| e.to_string())?;
        let (data, index) = text.split_once('@').map_or((text, None), |(f, i)| (f, Some(i.to_owned())));
        let (string, signed) = (data.starts_with("pstr:"), data.starts_with("sbyte:"));
        let (width, place) = if let Some(p) = data.strip_prefix("pstr:") {
            let (size, at) = p.split_once(':').ok_or("missing counted string size")?;
            (size.parse::<u8>().map_err(|e| e.to_string())? as usize + 1, at)
        } else if let Some(p) = data.strip_prefix("byte:").or(data.strip_prefix("sbyte:")) {
            (1, p)
        } else if let Some(p) = data.strip_prefix("long:") {
            (4, p)
        } else {
            (2, data.strip_prefix("word:").unwrap_or(data))
        };
        let (place, links) = place.split_once('>').map_or((place, None), |(place, links)| (place, Some(links)));
        let links = links.into_iter().flat_map(|links| links.split('>')).map(|step| usize::from_str_radix(step, 16).map_err(|e| e.to_string())).collect::<Result<_, _>>()?;
        Ok(Self { place: At::try_from(place.to_owned())?.0, width, index, links, string, signed, mask })
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sum {
    of: BTreeMap<String, i64>,
    #[serde(default)]
    plus: i64,
    #[serde(default = "one")]
    over: i64,
}

fn one() -> i64 {
    1
}

#[derive(Default)]
pub struct Fields {
    values: BTreeMap<String, Field>,
    sums: BTreeMap<String, Sum>,
    pub names: Names,
    pub words: BTreeMap<String, BTreeMap<u32, String>>,
    pub bands: BTreeMap<String, Band>,
}

const MINUTES: u32 = 24 * 60;
pub const MONTHS: [(&str, u32); 12] = [
    ("JANUARY", 31), ("FEBRUARY", 28), ("MARCH", 31), ("APRIL", 30), ("MAY", 31), ("JUNE", 30),
    ("JULY", 31), ("AUGUST", 31), ("SEPTEMBER", 30), ("OCTOBER", 31), ("NOVEMBER", 30), ("DECEMBER", 31),
];

fn day_of(mut day: u32) -> (u32, &'static str) {
    day %= 365;
    for (name, days) in MONTHS {
        if day < days {
            return (day + 1, name);
        }
        day -= days;
    }
    unreachable!()
}

fn date(minutes: u32) -> String {
    let ((day, month), minute) = (day_of(minutes / MINUTES), minutes % MINUTES);
    format!("{day} {month} {:02}:{:02}", minute / 60, minute % 60)
}

fn about(day: u32) -> String {
    let (day, month) = day_of(day);
    let part = match day { 1..=10 => "EARLY", 11..=20 => "THE MIDDLE OF", _ => "LATE" };
    format!("{part} {month}")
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
        all.indexed()?;
        Ok(all)
    }

    pub fn indexed(&self) -> Result<(), String> {
        for field in self.values.values() {
            let mut index = &field.index;
            let mut seen = Vec::new();
            while let Some(i) = index {
                if seen.contains(&i) {
                    return Err(format!("circular field index {i}"));
                }
                seen.push(i);
                index = &self.values.get(i).ok_or_else(|| format!("unknown index {i}"))?.index;
            }
        }
        Ok(())
    }

    pub fn join(&mut self, more: &BTreeMap<String, String>) -> Result<(), String> {
        for (name, s) in more {
            if self.values.contains_key(name) {
                return Err(format!("the field {name} exists already"));
            }
            self.values.insert(name.clone(), Field::parse(s).map_err(|e| format!("{name}: {e}"))?);
        }
        Ok(())
    }

    pub fn add_sum(&mut self, name: &str, sum: &Sum) -> Result<(), String> {
        if self.require(name).is_ok() {
            return Err(format!("the name {name} exists already"));
        }
        if sum.over < 1 {
            return Err(format!("{name}: a sum is divided by at least one"));
        }
        sum.of.keys().try_for_each(|part| self.require(part)).map_err(|e| format!("{name}: {e}"))?;
        self.sums.insert(name.to_string(), sum.clone());
        Ok(())
    }

    pub fn all(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }

    pub fn guard(line: &str) -> Option<(&str, &str)> {
        line.strip_prefix('?')?.split_once(':')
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
        if let Some((guard, body)) = Self::guard(line) {
            let is_shown = if guard.contains('=') {
                Test::try_from(guard.to_owned()).is_ok_and(|test| self.matches(w, &[test]))
            } else {
                self.get(w, guard).unwrap_or(0) != 0
            };
            if !is_shown { return String::new() }
            line = body;
        }
        let mut out = String::new();
        while let Some((text, rest)) = line.split_once('{') {
            let Some((key, tail)) = rest.split_once('}') else { break };
            out.push_str(text);
            let (key, form) = key.split_once(':').unwrap_or((key, ""));
            let width = form.parse::<u8>().unwrap_or(0) as usize;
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
                let text = self.get(w, key).map_or_else(|| "--".to_string(), |n| self.told(key, form, n));
                out.push_str(&format!("{text:>width$}"));
            }
            line = tail;
        }
        out + line
    }

    pub fn widest(&self, line: &str) -> String {
        self.words.iter().fold(line.to_string(), |line, (field, names)| {
            let longest = names.values().max_by_key(|name| name.chars().count());
            longest.map_or(line.clone(), |name| line.replace(&format!("{{{field}}}"), name))
        })
    }

    pub fn told(&self, key: &str, form: &str, n: u32) -> String {
        match form {
            "date" => date(n),
            "about" => about(n),
            _ => self.words.get(key).and_then(|words| words.get(&n)).cloned().unwrap_or_else(|| match self.values.get(key) {
                Some(field) if field.signed => (n as u8 as i8).to_string(),
                _ => n.to_string(),
            }),
        }
    }

    pub fn require(&self, key: &str) -> Result<(), String> {
        if self.values.contains_key(key) || self.sums.contains_key(key) || self.bands.contains_key(key) {
            Ok(())
        } else {
            Err(format!("no field or named value {key}"))
        }
    }

    fn address(&self, w: &World, field: &Field) -> Option<usize> {
        let mut base = w.find(&field.place)?;
        for step in &field.links {
            if base + 4 > w.ram.len() { return None }
            let link = (w.word(base), w.word(base + 2));
            if field.links.len() > 1 && link == (0, 0) { return None }
            base = (usize::from(link.1) * 16 + usize::from(link.0)).checked_add(*step)?;
        }
        let at = match &field.index {
            None => base,
            Some(index) => base.checked_add(self.get(w, index)? as usize)?,
        };
        (at.checked_add(field.width)? <= w.ram.len()).then_some(at)
    }

    pub fn at(&self, w: &World, key: &str) -> Option<usize> {
        self.address(w, self.values.get(key)?)
    }

    pub fn get(&self, w: &World, key: &str) -> Option<u32> {
        if let Some(band) = self.bands.get(key) {
            return Some(band.next(self, w).map_or(0, |next| next.number as u32 + 1));
        }
        if let Some(sum) = self.sums.get(key) {
            let parts = sum.of.iter().map(|(part, times)| Some(i64::from(self.get(w, part)?) * times)).sum::<Option<i64>>()?;
            return Some((parts + sum.plus).div_euclid(sum.over).clamp(0, i64::from(u32::MAX)) as u32);
        }
        let field = self.values.get(key)?;
        if field.string { return None }
        let at = self.address(w, field)?;
        let number = match field.width {
            1 => w.byte(at) as u32,
            2 => w.word(at) as u32,
            3 => w.word(at) as u32 | (w.byte(at + 2) as u32) << 16,
            _ => w.long(at),
        };
        Some(number & field.mask)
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
