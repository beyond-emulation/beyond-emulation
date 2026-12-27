use crate::alter::Finder;
use crate::body::{text, Jumps};
use crate::calls::{Bank, Bytes, Call};
use crate::cpu::{Border, ADJUST, CARRY, OVERFLOW, PARITY, SIGN, ZERO};
use crate::judge::spoken;
use session::{Regs, CS, DS, EAX, EBP, EBX, ECX, EDI, EDX, EIP, ES, ESI, ESP, FS, GS, SS};
use std::collections::BTreeSet;
use std::fmt::Write;

const LANGUAGE: &str = include_str!("../LANGUAGE.md");
const TOLD: [(&str, usize); 14] = [
    ("ax", EAX),
    ("bx", EBX),
    ("cx", ECX),
    ("dx", EDX),
    ("si", ESI),
    ("di", EDI),
    ("bp", EBP),
    ("sp", ESP),
    ("ds", DS),
    ("es", ES),
    ("ss", SS),
    ("cs", CS),
    ("fs", FS),
    ("gs", GS),
];
const EXAMPLES: usize = 4;
const JUDGED: &str = "## How ours is judged

- At every service and at the return all registers are compared, also those left over that nobody needs, and every byte that changed, except what lies below sp. `read later` speaks of flags only.
- The altered calls change registers, the memory that is read, bytes that are overwritten, bytes beside and beyond what is read, and the answers of services. An answer can become any word: read it as signed or not as the original's jumps do.
- Faults are planted in ours: a wrong constant, a missed branch, a swapped order, off by one. Those that are drawn must be caught. If one can make no difference (`>` where the equal case has already left), write the place so that it does.
";
const MOST_LEGS: usize = 8;
const MOST_BYTES: usize = 12;

pub fn flags(mask: u32) -> String {
    let all = [("carry", CARRY), ("zero", ZERO), ("sign", SIGN), ("overflow", OVERFLOW), ("parity", PARITY), ("adjust", ADJUST)];
    let names: Vec<&str> = all.iter().filter(|flag| mask & flag.1 != 0).map(|flag| flag.0).collect();
    if names.is_empty() { "none".to_string() } else { names.join(" ") }
}

pub fn site_name(bank: &Bank, at: u32, instruction: &str, border: Border) -> String {
    let word = instruction.split_whitespace().next().unwrap_or_default();
    match border {
        Border::Interrupt => format!("int_{at:04X}"),
        Border::Device => format!("port_{at:04X}"),
        Border::Away => format!("away_{at:04X}"),
        _ => {
            let same = bank.place.at == at;
            format!("{}_{at:04X}", if same { "entry" } else { word })
        }
    }
}

fn registers(regs: &Regs, before: Option<&Regs>) -> String {
    TOLD.iter().filter(|(_, which)| before.is_none_or(|before| before[*which] != regs[*which])).map(|(name, which)| format!("{name}={:04X}", regs[*which])).collect::<Vec<_>>().join(" ")
}

fn bytes(all: &Bytes, regs: &Regs) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut last = u32::MAX;
    for &(at, value) in all.iter().take(MOST_BYTES) {
        match out.last_mut().filter(|_| at == last.wrapping_add(1)) {
            Some(row) => write!(row, " {value:02X}").unwrap(),
            None => out.push(format!("{}={value:02X}", spoken(at, regs))),
        }
        last = at;
    }
    if all.len() > MOST_BYTES {
        out.push(format!("and {} bytes more", all.len() - MOST_BYTES));
    }
    out.join(", ")
}

fn example(call: &Call) -> String {
    let mut out = format!("{}\n  on entry   {}\n", call.from, registers(&call.regs, None));
    let mut before = call.regs;
    for (number, leg) in call.legs.iter().enumerate().take(MOST_LEGS) {
        let what = if leg.border == Border::Return { "returns".to_string() } else { "asks".to_string() };
        writeln!(out, "  {what} at {:04X}, changed {}; {}", leg.site, registers(&leg.regs, Some(&before)), bytes(&leg.changes, &leg.regs)).unwrap();
        before = leg.regs;
        if let Some(reply) = call.replies.get(number) {
            let given: Vec<String> = reply.regs.iter().map(|&(which, value)| format!("{}={:04X}", TOLD.iter().find(|told| told.1 == which).map_or("?", |told| told.0), value & 0xFFFF)).collect();
            writeln!(out, "    given back at {:04X}: {}; {} bytes of memory", reply.after, given.join(" "), reply.memory.len()).unwrap();
            reply.regs.iter().for_each(|&(which, value)| before[which] = value);
            before[ESP] = before[ESP] & 0xFFFF_0000 | before[ESP].wrapping_add(reply.moved) & 0xFFFF;
        }
    }
    if call.legs.len() > MOST_LEGS {
        writeln!(out, "  and {} services more", call.legs.len() - MOST_LEGS).unwrap();
    }
    out
}

pub fn sheet(bank: &Bank, finder: &Finder) -> String {
    let mut out = String::new();
    let entry = bank.captured.first().map_or([0; 20], |call| call.regs);
    writeln!(out, "# {}: what the original does\n", bank.place).unwrap();
    writeln!(out, "Seen {} times in {} s of play ({}), {} calls kept, {} altered calls beside them.\n", bank.seen, bank.seconds, bank.plays.join(", "), bank.captured.len(), bank.altered.len()).unwrap();
    writeln!(out, "## The original, addresses counted from the start of {}\n", bank.place.part).unwrap();
    let Some(body) = &finder.body else { return out };
    let ran: BTreeSet<u32> = finder.passed.iter().map(|ip| ip.wrapping_sub(entry[EIP] & 0xFFFF).wrapping_add(bank.place.at)).collect();
    out += &body.listing(entry[EIP] & 0xFFFF, bank.place.at, |at| {
        let line = &body.lines[&at];
        let mut told = Vec::new();
        match (line.border, bank.sites.get(&at)) {
            (Some(Border::Return), site) => told.push(format!("; returns, asked {} times, read later: {}", site.map_or(0, |site| site.asked), flags(bank.flags.get(&at).copied().unwrap_or(0)))),
            (Some(border), site) => {
                let unknown = if border == Border::Away { String::new() } else { ", where it comes back is not known".to_string() };
                let back = site.filter(|site| site.known).map_or(unknown, |site| format!(", comes back at {:04X}", site.after));
                told.push(format!("; service {}, asked {} times{back}", site_name(bank, at, &text(&line.ins), border), site.map_or(0, |site| site.asked)));
            }
            _ => {}
        }
        if !ran.contains(&at) {
            told.push("; never reached".to_string());
        }
        told.join(" ")
    });
    for Jumps { from, row, .. } in &body.tables {
        writeln!(out, "\nThe jump at {from:04X} goes by a table: {}", row.iter().enumerate().map(|(which, to)| format!("{which} to {to:04X}")).collect::<Vec<_>>().join(", ")).unwrap();
    }
    writeln!(out, "\nIn the listing cs is {:04X} on entry; an address cs:XXXX lies at {} + XXXX - {:04X}.", entry[CS], bank.place, entry[EIP] & 0xFFFF).unwrap();
    writeln!(out, "\n## Examples from the play\n").unwrap();
    let step = bank.captured.len().div_ceil(EXAMPLES).max(1);
    bank.captured.iter().step_by(step).for_each(|call| writeln!(out, "{}", example(call)).unwrap());
    writeln!(out, "{JUDGED}\n{LANGUAGE}").unwrap();
    out
}

pub fn skeleton(bank: &Bank, finder: &Finder, name: &str) -> String {
    let mut out = format!("routine {name} at {};\n\n", bank.place);
    let Some(body) = &finder.body else { return out };
    for (&at, line) in &body.lines {
        let Some(border) = line.border.filter(|border| *border != Border::Return) else { continue };
        let name = site_name(bank, at, &text(&line.ins), border);
        match (border, bank.sites.get(&at).filter(|site| site.carries())) {
            (Border::Away, _) => writeln!(out, "exit {name} = {at:#06X};").unwrap(),
            (_, Some(site)) => writeln!(out, "service {name} = {at:#06X} -> {:#06X};", site.after).unwrap(),
            _ => writeln!(out, "service {name} = {at:#06X};").unwrap(),
        }
    }
    out + "\n{\n    return;\n}\n"
}
