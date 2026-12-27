use crate::{data, Result};
use game::Game;
use serde::Deserialize;
use session::{Change, Place, Put, Regs, Take, World, CS, EIP, SS};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    name: String,
    at: String,
    stack: Option<String>,
    signature_at: String,
    signature: Vec<u8>,
    guard: String,
    equals: u8,
    field: String,
    bytes: usize,
    add: u32,
}

struct Rule {
    spec: Add,
    site: Place,
    code: Place,
    guard: Place,
    field: Place,
    ip: Option<u32>,
}

pub fn read_rule(game: &Game, path: &str) -> Result<Box<dyn Change>> {
    let spec: Add = data(&game.path(&format!("cards/{path}")))?;
    if !matches!(spec.bytes, 1 | 2 | 4) || spec.signature.is_empty() {
        return Err("invalid width or missing signature".into());
    }
    let ip = spec.at.rsplit_once(':').map(|(_, v)| u32::from_str_radix(v, 16)).transpose().map_err(|e| e.to_string())?;
    Ok(Box::new(Rule {
        site: spec.at.parse()?,
        code: spec.signature_at.parse()?,
        field: spec.field.parse()?,
        guard: spec.guard.parse()?,
        spec,
        ip,
    }))
}

impl Change for Rule {
    fn name(&self) -> &str {
        &self.spec.name
    }
    fn places(&self) -> Vec<Place> {
        vec![self.site.clone()]
    }
    fn keep(&self, _: &mut Put) {}
    fn restore(&mut self, _: &mut Take) -> Result<()> {
        Ok(())
    }
    fn at(&mut self, _: usize, w: &mut World, r: &mut Regs) {
        let (Some(code), Some(guard), Some(field)) = (w.find(&self.code), w.find(&self.guard), w.find(&self.field)) else { return };
        if self.ip.is_some_and(|ip| r[EIP] != ip || w.find(&self.site) != Some((r[CS] * 16 + ip) as usize))
            || self.spec.stack.as_ref().is_some_and(|part| w.segment(part).map(u32::from) != Some(r[SS]))
            || w.byte(guard) != self.spec.equals
            || self.spec.signature.iter().enumerate().any(|(i, &b)| w.byte(code + i) != b)
        {
            return;
        }
        match self.spec.bytes {
            1 => w.set_byte(field, w.byte(field).wrapping_add(self.spec.add as u8)),
            2 => w.set_word(field, w.word(field).wrapping_add(self.spec.add as u16)),
            _ => w.set_long(field, w.long(field).wrapping_add(self.spec.add)),
        }
    }
}
