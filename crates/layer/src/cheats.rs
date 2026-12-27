use game::{Game, Offered};
use serde::Deserialize;
use session::{Change, Moment, Number, Place, Put, Regs, Session, Take, World, CS, EIP, SS};
use std::collections::BTreeSet;

const FILE: &str = "cheats.toml";
const FENCE: &str = "cheats.toml accepts only a single value at a place. Lists, lendings and rules are not cheats.";
const MARK: &[u8] = b"\0PortKit: Cheats used\x1a";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    cheat: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    sentence: String,
    place: String,
    #[serde(flatten)]
    value: Value,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Value {
    Starting {
        instruction: Vec<u8>,
        old: u16,
        new: u16,
    },
    Payment {
        stack: String,
        signature_at: String,
        signature: Vec<u8>,
        guard: String,
        equals: u8,
        field: String,
        bytes: usize,
        add: u32,
    },
}

struct Payment {
    site: Place,
    ip: u32,
    stack: String,
    code: Place,
    signature: Vec<u8>,
    guard: Place,
    equals: u8,
    field: Place,
    add: u32,
}

enum Effect {
    Starting(Number),
    Payment(Payment),
}

pub struct Cheat {
    pub name: String,
    pub sentence: String,
    effect: Effect,
    used: bool,
}

fn place(text: &str) -> Result<Place, String> {
    if text.split(':').skip(1).any(|n| n.len() > 4) {
        return Err(format!("bad place {text}"));
    }
    let p: Place = text.parse()?;
    if p.at > 0x10ffef {
        return Err(format!("place out of range: {text}"));
    }
    Ok(p)
}

fn starting(site: Place, instruction: Vec<u8>, old: u16, new: u16) -> Result<Effect, String> {
    let op = match instruction.as_slice() {
        [0x26 | 0x2e | 0x36 | 0x3e, rest @ ..] => rest,
        rest => rest,
    };
    let [0xc7, mode, disp @ ..] = op else { return Err(FENCE.into()) };
    let size = match mode >> 6 {
        0 if mode & 7 != 6 => 0,
        1 => 1,
        _ => 2,
    };
    if mode >> 6 == 3 || mode & 0x38 != 0 || disp.len() != size || old == new {
        return Err("expected one word written to memory and a different starting value".into());
    }
    let word = |n: u16| [instruction.as_slice(), &n.to_le_bytes()].concat();
    Ok(Effect::Starting(Number { place: site, old: word(old), new: word(new) }))
}

impl Entry {
    fn build(self) -> Result<Cheat, String> {
        let site = place(&self.place)?;
        let effect = match self.value {
            Value::Starting { instruction, old, new } => starting(site, instruction, old, new)?,
            Value::Payment { stack, signature_at, signature, guard, equals, field, bytes, add } => {
                let code = place(&signature_at)?;
                let ip = self.place.rsplit_once(':').and_then(|(_, s)| u32::from_str_radix(s, 16).ok());
                let field = place(&field)?;
                let guard = place(&guard)?;
                if bytes != 4 || add == 0 || code.part != site.part || code.at > site.at
                    || (site.at - code.at) as usize >= signature.len()
                    || field.part != stack || guard.part != stack
                {
                    return Err("expected a guarded payment to one four-byte balance".into());
                }
                Effect::Payment(Payment {
                    site, ip: ip.ok_or("payment needs a segment and offset")?,
                    stack, code, signature, guard, equals, field, add,
                })
            }
        };
        Ok(Cheat { name: self.name, sentence: self.sentence, effect, used: false })
    }
}

pub fn read(game: &Game) -> Result<Vec<Cheat>, String> {
    let Some(data) = game.data(FILE)? else { return Ok(Vec::new()) };
    let file: File = data.try_into().map_err(|e| format!("{FENCE} {e}"))?;
    if file.cheat.is_empty() {
        return Err(format!("{FILE} needs at least one [[cheat]]"));
    }
    let mut seen = BTreeSet::new();
    let mut cheats = Vec::new();
    for entry in file.cheat {
        if [&entry.name, &entry.sentence].iter().any(|s| s.trim().is_empty() || s.chars().any(char::is_control))
            || !entry.sentence.ends_with('.') || !seen.insert(entry.name.to_lowercase())
        {
            return Err(format!("{FILE}: give each cheat a unique name and a sentence ending in a period"));
        }
        cheats.push(entry.build().map_err(|e| format!("{FILE}: {e}"))?);
    }
    Ok(cheats)
}

pub fn changes(game: &Game) -> Result<Offered, String> {
    Ok(read(game)?.into_iter().map(|c| (Box::new(c) as Box<dyn Change>, false)).collect())
}

pub fn panels(game: &Game, font: &str) -> Result<Offered, String> {
    let Some(mut data) = game.data(super::FILE)? else { return Ok(Vec::new()) };
    let Some(theme) = data.get_mut("theme") else { return Ok(Vec::new()) };
    theme["font"] = toml::Value::String(font.to_owned());
    if let (Some(advance), Some(line)) = (theme["advance"].as_integer(), theme["line"].as_integer()) {
        theme["letter"] = toml::Value::Array(vec![advance.into(), (line - 2).max(1).into()]);
    }
    let mut cfg: super::Config = data.try_into().map_err(|e| format!("panel font: {e}"))?;
    cfg.change.retain(|spec| matches!(spec.action, super::Action::Panel { .. }));
    super::build(game, cfg)
}

pub fn marked(s: &Session, name: &str) -> bool {
    s.change::<Cheat>(name).is_some_and(|c| c.used)
}

pub fn saved(moment: &Moment) -> bool {
    moment.session.windows(MARK.len()).any(|row| row == MARK)
}

pub fn legacy_save(moment: &Moment, entries: &[Cheat]) -> bool {
    entries.iter().any(|entry| {
        let mut name = Put::default();
        name.text(&entry.name);
        let name = name.into_bytes();
        moment.session.windows(name.len()).enumerate().any(|(at, bytes)| {
            if bytes != name {
                return false;
            }
            let mut slot = Take::new(&moment.session[at + name.len()..]);
            slot.flag().is_ok() && slot.bytes().is_ok_and(|state| {
                let mut old = Take::new(state);
                old.flag().is_ok() && !old.is_empty()
            })
        })
    })
}

impl Change for Cheat {
    fn name(&self) -> &str {
        &self.name
    }

    fn numbers(&self) -> Vec<Number> {
        match &self.effect {
            Effect::Starting(n) => vec![n.clone()],
            _ => Vec::new(),
        }
    }

    fn places(&self) -> Vec<Place> {
        match &self.effect {
            Effect::Payment(p) => vec![p.site.clone()],
            _ => Vec::new(),
        }
    }

    fn at(&mut self, _: usize, w: &mut World, r: &mut Regs) {
        let Effect::Payment(p) = &self.effect else { return };
        let (Some(code), Some(guard), Some(field)) = (w.find(&p.code), w.find(&p.guard), w.find(&p.field)) else { return };
        if r[EIP] == p.ip && w.find(&p.site) == Some((r[CS] * 16 + p.ip) as usize)
            && w.segment(&p.stack).map(u32::from) == Some(r[SS]) && w.byte(guard) == p.equals
            && w.ram.get(code..code + p.signature.len()) == Some(&p.signature)
        {
            w.set_long(field, w.long(field).wrapping_add(p.add));
        }
    }

    fn switched(&mut self, _: &mut World, on: bool) {
        self.used |= on;
    }

    fn keep(&self, to: &mut Put) {
        if self.used {
            to.bytes(MARK);
        }
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        if from.is_empty() {
            self.used = false;
            return Ok(());
        }
        let mark = from.bytes()?;
        let old_switch = matches!(mark, [] | [0]) && !from.is_empty();
        if !old_switch && (mark != MARK || !from.is_empty()) {
            return Err("damaged cheat mark".into());
        }
        self.used = true;
        Ok(())
    }
}
