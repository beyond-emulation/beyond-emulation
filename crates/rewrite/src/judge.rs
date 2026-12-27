use crate::calls::{Bank, Bytes, Call};
use crate::cpu::{Border, Field, DIRECTION, INTERRUPTS, KEPT, WORLD};
use crate::mill::{Need, Program};
use session::{Regs, DS, EIP, ES, ESP, FLAGS, REG_NAMES, SS};
use std::ops::Range;

pub const LIMIT: u64 = 400_000_000;

#[derive(Clone, Debug)]
pub struct Difference {
    pub call: String,
    pub leg: usize,
    pub line: u32,
    pub what: String,
}

pub struct Bench {
    ram: Vec<u8>,
    image: Option<usize>,
    pub limit: u64,
    pub spent: u64,
}

pub fn spoken(at: u32, regs: &Regs) -> String {
    let near = [("ds", DS), ("ss", SS), ("es", ES)].into_iter().find_map(|(name, which)| {
        let offset = at.checked_sub(regs[which] * 16).filter(|&offset| offset < 0x1_0000)?;
        Some(format!("{name}:{offset:04X}"))
    });
    near.unwrap_or(format!("@{at:05X}"))
}

pub fn dead(regs: &Regs, lowest: u32) -> Range<u32> {
    let bottom = regs[SS] * 16;
    bottom + lowest.min(regs[ESP] & 0xFFFF)..bottom + (regs[ESP] & 0xFFFF)
}

pub fn unlike(ours: (&Regs, &Bytes), theirs: (&Regs, &Bytes), lowest: u32, flags: u32) -> Option<String> {
    let mut wrong = Vec::new();
    for which in KEPT.into_iter().filter(|&which| ours.0[which] != theirs.0[which]) {
        let name = REG_NAMES[which].trim_start_matches(if which < EIP { "e" } else { "" });
        wrong.push(format!("{name} is {:04X}, the original leaves {:04X}", ours.0[which], theirs.0[which]));
    }
    let flags = (ours.0[FLAGS] ^ theirs.0[FLAGS]) & (flags | DIRECTION | INTERRUPTS);
    for (name, flag) in [("carry", 1), ("parity", 4), ("adjust", 16), ("zero", 64), ("sign", 128), ("interrupts", 512), ("direction", 1024), ("overflow", 2048)] {
        if flags & flag != 0 {
            wrong.push(format!("the flag {name} is {}, the original leaves it {}, and it is read later", (ours.0[FLAGS] & flag != 0) as u8, (theirs.0[FLAGS] & flag != 0) as u8));
        }
    }
    let skip = dead(theirs.0, lowest);
    let (mut a, mut b) = (ours.1.iter().filter(|one| !skip.contains(&one.0)).peekable(), theirs.1.iter().filter(|one| !skip.contains(&one.0)).peekable());
    let mut bytes = Vec::new();
    loop {
        match (a.peek().copied().copied(), b.peek().copied().copied()) {
            (None, None) => break,
            (Some(mine), Some(his)) if mine == his => {
                a.next();
                b.next();
            }
            (Some(mine), Some(his)) if mine.0 == his.0 => {
                bytes.push(format!("{} becomes {:02X}, in the original {:02X}", spoken(mine.0, theirs.0), mine.1, his.1));
                a.next();
                b.next();
            }
            (Some(mine), his) if his.is_none_or(|his| mine.0 < his.0) => {
                bytes.push(format!("{} becomes {:02X}, the original leaves it alone", spoken(mine.0, theirs.0), mine.1));
                a.next();
            }
            (_, Some(his)) => {
                bytes.push(format!("{} should become {:02X} and does not", spoken(his.0, theirs.0), his.1));
                b.next();
            }
            _ => break,
        }
    }
    let more = bytes.len().saturating_sub(4);
    wrong.extend(bytes.into_iter().take(4));
    if more > 0 {
        wrong.push(format!("and {more} more bytes"));
    }
    (!wrong.is_empty()).then(|| wrong.join("; "))
}

impl Bench {
    pub fn new() -> Bench {
        Bench { ram: vec![0; WORLD], image: None, limit: LIMIT, spent: 0 }
    }

    pub fn field(&mut self, bank: &Bank, call: &Call) -> Field<'_> {
        if self.image != Some(call.image) {
            bank.pages.give(&bank.images[call.image], &mut self.ram);
            self.image = Some(call.image);
        }
        let mut field = Field::new(&mut self.ram);
        call.patches.iter().for_each(|&(at, value)| field.put(at as usize, 1, value as u32));
        field
    }

    pub fn judge(&mut self, bank: &Bank, program: &Program, call: &Call, mut seen: Option<&mut Vec<bool>>) -> Result<(), Difference> {
        let limit = self.limit;
        let mut field = self.field(bank, call);
        let mut regs = call.regs;
        let mut act = program.begin();
        let mut result = Ok(());
        for (number, leg) in call.legs.iter().enumerate() {
            let from = field.log.len();
            let need = act.go(program, &mut regs, &mut field, limit, seen.as_deref_mut());
            let wrong = |what: String| Err(Difference { call: call.from.clone(), leg: number, line: act.line(program), what });
            let need = match need {
                Ok(need) => need,
                Err(why) => {
                    result = wrong(why);
                    break;
                }
            };
            let service = |site: u32| program.routine.services.iter().find(|service| service.site == site).map_or(format!("the place {site:04X}, which has no name here"), |service| service.name.clone());
            let ours = match need {
                Need::Service(which) => (Some(program.routine.services[which].site), format!("asks for {}", program.routine.services[which].name)),
                Need::Leave(which) => (Some(program.routine.exits[which].1), format!("leaves by {}", program.routine.exits[which].0)),
                Need::Return => (None, "returns".to_string()),
            };
            let same = match leg.border {
                Border::Return => ours.0.is_none() || ours.0 == Some(leg.site),
                _ => ours.0 == Some(leg.site),
            };
            if !same {
                let theirs = if leg.border == Border::Return { format!("returns at {:04X}", leg.site) } else { format!("asks for {}", service(leg.site)) };
                result = wrong(format!("ours {}, the original {theirs}", ours.1));
                break;
            }
            let changes = field.changes(from);
            let mask = bank.flags.get(&leg.site).copied().unwrap_or(0);
            if let Some(what) = unlike((&regs, &changes), (&leg.regs, &leg.changes), leg.lowest, mask) {
                let at = if leg.border == Border::Return { "at its return".to_string() } else { format!("when it asks for {}", service(leg.site)) };
                result = wrong(format!("{at}: {what}"));
                break;
            }
            leg.changes.iter().for_each(|&(at, value)| field.put(at as usize, 1, value as u32));
            regs = leg.regs;
            if let Some(reply) = call.replies.get(number) {
                reply.give(leg.site, &mut regs, &mut field);
            }
        }
        field.undo(0);
        self.spent = self.spent.max(act.spent);
        result
    }
}
