use crate::calls::Site;
use crate::cpu::{Border, Code};
use iced_x86::{FlowControl, Formatter, Instruction, Mnemonic, NasmFormatter, OpKind, Register};
use session::{Regs, CS, DS, EIP, ES, SS};
use std::collections::{BTreeMap, BTreeSet};

const BEYOND: u32 = 0x100;
const LONGEST_ROW: u32 = 256;

pub struct Line {
    pub ins: Instruction,
    pub border: Option<Border>,
}

pub struct Body {
    pub lines: BTreeMap<u32, Line>,
    pub tables: Vec<Jumps>,
}

pub struct Jumps {
    pub from: u32,
    pub lies: u32,
    pub row: Vec<u32>,
}

pub fn comes_back(sites: &BTreeMap<u32, Site>, at: u32, ins: &Instruction) -> Option<u32> {
    let next = at + ins.len() as u32;
    match sites.get(&at).filter(|site| site.known) {
        Some(site) => Some(site.after),
        None => {
            let same = text(ins);
            let carries = sites.values().any(|site| site.border == Border::Interrupt && site.text == same && site.carries());
            (!carries).then_some(next)
        }
    }
}

impl Body {
    pub fn read(code: &mut Code, ram: &[u8], entry: &Regs, at: u32, sites: &BTreeMap<u32, Site>, learned: &BTreeSet<u32>) -> Body {
        let mut starts: BTreeSet<u32> = std::iter::once(at).chain(learned.iter().copied()).collect();
        loop {
            let mut body = Body::from(code, ram, entry, at, sites, &starts);
            let more: Vec<u32> = body.rows(ram, entry, at).into_iter().filter(|to| !starts.contains(to) && !body.lines.contains_key(to)).collect();
            if more.is_empty() {
                body.tables = body.found(ram, entry, at);
                return body;
            }
            starts.extend(more);
        }
    }

    fn from(code: &mut Code, ram: &[u8], entry: &Regs, at: u32, sites: &BTreeMap<u32, Site>, starts: &BTreeSet<u32>) -> Body {
        let first = entry[EIP] & 0xFFFF;
        let mut lines = BTreeMap::new();
        let mut left: Vec<u32> = starts.iter().copied().collect();
        while let Some(at_now) = left.pop() {
            if lines.contains_key(&at_now) {
                continue;
            }
            let mut regs = *entry;
            regs[EIP] = first.wrapping_add(at_now).wrapping_sub(at) & 0xFFFF;
            let Ok(which) = code.at(ram, &regs) else { continue };
            let known = code.known(which);
            let (ins, border) = (known.ins, known.border);
            let next = at_now + ins.len() as u32;
            let near = || at.wrapping_sub(first).wrapping_add(ins.near_branch_target() as u32 & 0xFFFF);
            match (border, ins.flow_control()) {
                (Some(Border::Return | Border::Away), _) => {}
                (Some(_), _) => left.extend(comes_back(sites, at_now, &ins)),
                (None, FlowControl::ConditionalBranch) => left.extend([next, near()]),
                (None, FlowControl::UnconditionalBranch) => left.push(near()),
                (None, FlowControl::IndirectBranch) => {}
                _ => left.push(next),
            }
            lines.insert(at_now, Line { ins, border });
        }
        Body { lines, tables: Vec::new() }
    }

    fn found(&self, ram: &[u8], entry: &Regs, at: u32) -> Vec<Jumps> {
        let (Some(low), Some(high)) = (self.lines.keys().next().copied(), self.lines.keys().last().copied()) else { return Vec::new() };
        let first = entry[EIP] & 0xFFFF;
        let to_part = |ip: u32| at.wrapping_sub(first).wrapping_add(ip & 0xFFFF);
        let word = |place: usize| ram.get(place..place + 2).map_or(0, |two| two[0] as u32 | (two[1] as u32) << 8);
        let mut all = Vec::new();
        for (&from, line) in self.lines.iter().filter(|line| line.1.border.is_none() && line.1.ins.flow_control() == FlowControl::IndirectBranch) {
            let holds = |ins: &Instruction| (0..ins.op_count()).any(|which| ins.op_kind(which) == OpKind::Memory) && ins.memory_displacement32() != 0;
            let source = if holds(&line.ins) {
                Some(line.ins)
            } else {
                let register = line.ins.op0_register();
                self.lines.range(..from).rev().take(6).map(|line| line.1.ins).find(|ins| ins.mnemonic() == Mnemonic::Mov && ins.op0_register() == register && holds(ins))
            };
            let Some(source) = source else { continue };
            let segment = match source.memory_segment() {
                Register::CS => CS,
                Register::ES => ES,
                Register::SS => SS,
                _ => DS,
            };
            let table = entry[segment] as usize * 16 + (source.memory_displacement32() as usize & 0xFFFF);
            let mut row: Vec<u32> = Vec::new();
            for one in 0..LONGEST_ROW {
                let place = table + one as usize * 2;
                let target = to_part(word(place));
                let ended = segment == CS && row.iter().any(|&target| place >= entry[CS] as usize * 16 + (target.wrapping_sub(to_part(0)) as usize & 0xFFFF) && table < entry[CS] as usize * 16 + (target.wrapping_sub(to_part(0)) as usize & 0xFFFF));
                if ended || !(low..=high + BEYOND).contains(&target) {
                    break;
                }
                row.push(target);
            }
            all.push(Jumps { from, lies: table as u32, row });
        }
        all
    }

    fn rows(&self, ram: &[u8], entry: &Regs, at: u32) -> Vec<u32> {
        self.found(ram, entry, at).into_iter().flat_map(|table| table.row).collect()
    }

    pub fn listing(&self, entry_ip: u32, entry_at: u32, told: impl Fn(u32) -> String) -> String {
        let to_part = |ip: u32| entry_at.wrapping_sub(entry_ip).wrapping_add(ip & 0xFFFF);
        let jumps: BTreeSet<u32> = self
            .lines
            .values()
            .filter(|line| matches!(line.ins.op_kind(0), OpKind::NearBranch16) && line.ins.op_count() > 0 && line.border.is_none())
            .map(|line| to_part(line.ins.near_branch_target() as u32))
            .collect();
        let mut formatter = NasmFormatter::new();
        formatter.options_mut().set_hex_prefix("");
        formatter.options_mut().set_hex_suffix("h");
        formatter.options_mut().set_space_after_operand_separator(true);
        let mut out = String::new();
        let mut expected = None;
        for (&at, line) in &self.lines {
            if expected.is_some_and(|expected| expected != at) {
                out += "      ...\n";
            }
            if jumps.contains(&at) {
                out += &format!("L{at:04X}:\n");
            }
            let mut text = String::new();
            formatter.format(&line.ins, &mut text);
            if line.border.is_none() && matches!(line.ins.op_kind(0), OpKind::NearBranch16) && line.ins.op_count() > 0 {
                let name = text.split_whitespace().next().unwrap_or_default().to_string();
                text = format!("{name} L{:04X}", to_part(line.ins.near_branch_target() as u32));
            }
            out += format!("{at:04X}  {text:<38}{}", told(at)).trim_end();
            out.push('\n');
            expected = Some(at + line.ins.len() as u32);
        }
        out
    }
}

pub fn text(ins: &Instruction) -> String {
    let mut text = String::new();
    NasmFormatter::new().format(ins, &mut text);
    text
}
