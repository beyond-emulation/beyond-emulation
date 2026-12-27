use crate::fields::At;
use game::Game;
use serde::Deserialize;
use session::{linear, Session, World};
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Uint,
    Ascii,
    Pascal,
    Chain,
}

#[derive(Deserialize)]
struct Field {
    place: At,
    width: usize,
    #[serde(default)]
    kind: Kind,
    offset: Option<i32>,
    table: Option<At>,
    scale: Option<u32>,
    #[serde(default)]
    labels: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Display {
    description: Option<String>,
}

#[derive(Default, Deserialize)]
pub struct Names {
    #[serde(default)]
    fields: BTreeMap<String, Field>,
    display: Option<Display>,
}

impl Field {
    fn bytes<'a>(&self, w: &'a World) -> Option<&'a [u8]> {
        let mut at = w.find(&self.place.0)?;
        if let Some(offset) = self.offset {
            let ptr = w.ram.get(at..at.checked_add(4)?)?;
            let segment = u16::from_le_bytes([ptr[2], ptr[3]]);
            let position = u16::from_le_bytes([ptr[0], ptr[1]]);
            let base = linear(segment, position);
            if base == 0 {
                return None;
            }
            at = base.checked_add_signed(offset as isize)?;
        }
        w.ram.get(at..at.checked_add(self.width)?)
    }

    fn read(&self, w: &World) -> Option<String> {
        let data = self.bytes(w)?;
        let text = match self.kind {
            Kind::Chain => {
                let mut node = data;
                let mut visited = std::collections::BTreeSet::new();
                loop {
                    let offset = u16::from_le_bytes([node[0], node[1]]);
                    let segment = u16::from_le_bytes([node[2], node[3]]);
                    let at = linear(segment, offset);
                    if at == 0 {
                        return Some(visited.len().to_string());
                    }
                    if !visited.insert(at) {
                        return None;
                    }
                    node = w.ram.get(at..at.checked_add(4)?)?;
                }
            }
            Kind::Uint => {
                let mut bytes = [0; 4];
                bytes[..data.len()].copy_from_slice(data);
                let value = u32::from_le_bytes(bytes);
                let key = value.to_string();
                if let Some(label) = self.labels.get(&key) {
                    return Some(label.clone());
                }
                if let Some(table) = &self.table {
                    let at = w.find(&table.0)?.checked_add(value as usize)?;
                    let len = usize::from(*w.ram.get(at)?);
                    let text = w.ram.get(at + 1..at + 1 + len)?;
                    if text.is_empty() || !text.iter().all(|c| c.is_ascii_graphic() || *c == b' ') {
                        return None;
                    }
                    return Some(std::str::from_utf8(text).ok()?.trim().to_owned());
                }
                if !self.labels.is_empty() {
                    return None;
                }
                let scale = self.scale.unwrap_or(1);
                if scale == 1 {
                    return Some(key);
                }
                let digits = scale.ilog10() as usize;
                return Some(format!("{}.{:0digits$}", value / scale, value % scale));
            }
            Kind::Ascii => data.split(|&byte| byte == 0).next()?,
            Kind::Pascal => {
                let (&length, rest) = data.split_first()?;
                rest.get(..usize::from(length))?
            }
        };
        if !text.iter().all(|b| *b == b' ' || b.is_ascii_graphic()) {
            return None;
        }
        let key = std::str::from_utf8(text).ok()?.trim();
        if key.is_empty() {
            return None;
        }
        Some(
            self.labels
                .get(key)
                .cloned()
                .unwrap_or_else(|| key.to_owned()),
        )
    }
}

impl Names {
    pub fn load(game: &Game) -> Result<Self, String> {
        let Some(data) = game.data("names.toml")? else {
            return Ok(Self::default());
        };
        let names = toml::Value::Table(data)
            .try_into::<Self>()
            .map_err(|e| format!("names.toml: {e}"))?;
        for (name, field) in &names.fields {
            if field.width == 0
                || matches!(field.kind, Kind::Uint) && field.width > 4
                || matches!(field.kind, Kind::Chain) && field.width != 4
            {
                return Err(format!("names.toml: invalid width for {name}"));
            }
            if let Some(scale) = field.scale {
                if scale == 0 || 10u32.pow(scale.ilog10()) != scale {
                    return Err(format!(
                        "names.toml: scale for {name} must be a power of ten"
                    ));
                }
            }
        }
        Ok(names)
    }

    pub(crate) fn read(&self, w: &World, name: &str) -> Option<String> {
        self.fields.get(name)?.read(w)
    }

    pub fn expand(&self, w: &World, mut line: &str, local: impl Fn(&str) -> Option<u32>) -> String {
        let mut out = String::new();
        while let Some((text, rest)) = line.split_once('{') {
            let Some((key, tail)) = rest.split_once('}') else {
                break;
            };
            let value = match key.strip_prefix("named.") {
                Some(name) => self.read(w, name),
                None => local(key).map(|n| n.to_string()),
            };
            out.push_str(text);
            out.push_str(value.as_deref().unwrap_or("--"));
            line = tail;
        }
        out + line
    }
}

pub fn describe(game: &Game, session: &mut Session) -> Result<Option<String>, String> {
    let names = Names::load(game)?;
    let line = names
        .display
        .as_ref()
        .and_then(|d| d.description.as_deref());
    Ok(line.map(|line| names.expand(&session.world(), line, |_| None)))
}

pub fn read_name(game: &Game, session: &mut Session, name: &str) -> Result<Option<String>, String> {
    Ok(Names::load(game)?.read(&session.world(), name))
}
