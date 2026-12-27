use crate::{num, pcode, string, Result};
use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};
use session::{Parts, Place};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use toml::{Table, Value};

pub fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize)
}

pub struct Findings {
    file: String,
    pub count: usize,
    pub indexed: usize,
    lists: Vec<String>,
    notes: BTreeMap<String, BTreeSet<usize>>,
    manual: BTreeSet<usize>,
}

impl Findings {
    pub fn bound(&self, n: usize) -> bool {
        n == self.count || n == self.count - 1
    }

    pub fn is_digit(&self, n: usize) -> bool {
        n >= 48 && n <= 57 && self.bound(n - 48)
    }

    pub fn note(&mut self, why: &str, at: usize, n: usize) {
        self.notes.entry(format!("{why} {n}")).or_default().insert(at);
    }

    pub fn list(&mut self, what: String, sites: Vec<(usize, usize)>) {
        let start = self.place(sites[0].0);
        for (addr, index) in &sites {
            self.manual.extend([addr, index]);
        }
        let line = format!("{what}, {} sites, first {start}", sites.len());
        println!("{line}");
        let all = sites
            .iter()
            .map(|&(addr, index)| format!("{} -> {}", self.place(addr), self.place(index)))
            .collect::<Vec<_>>();
        self.lists.push(format!("{line} | {}", all.join(", ")));
    }

    fn place(&self, at: usize) -> String {
        Place::new(&self.file, at as u32).to_string()
    }

    fn menus(&mut self, bytes: &[u8], lead: usize) {
        if self.count > 9 {
            return;
        }
        let digits = (1..=self.count).map(|i| b'0' + i as u8).collect::<Vec<_>>();
        for (i, w) in bytes.windows(digits.len()).enumerate() {
            if w == digits {
                self.note("menu sequence", lead + i, self.count)
            }
        }
        for (i, w) in bytes.windows(3).enumerate() {
            if self.is_digit(w[2] as usize) && w[0].is_ascii_digit() && matches!(w[1], b'-' | b'.' | b'/') {
                self.note("menu range", lead + i + 2, w[2] as usize);
            }
        }
    }

    fn output(self) -> Table {
        let mut table = Table::new();
        let mut totals = vec![];
        for (kind, places) in &self.notes {
            totals.push(format!("{} {kind}", places.len()));
            table.insert(
                kind.clone(),
                places.iter().map(|&i| Value::String(self.place(i))).collect::<Vec<_>>().into(),
            );
        }
        println!(
            "{} lists of exactly {} among {} indexed tables, {} places to be read",
            self.lists.len(),
            self.count,
            self.indexed,
            self.manual.len()
        );
        println!("{}; candidate bounds need a reader", totals.join(", "));
        table.insert(
            "to be read".into(),
            self.manual.iter().map(|&i| Value::String(self.place(i))).collect::<Vec<_>>().into(),
        );
        table.insert("lists".into(), self.lists.into_iter().map(Value::String).collect::<Vec<_>>().into());
        table.insert("indexed".into(), (self.indexed as i64).into());
        table.insert("count".into(), (self.count as i64).into());
        table
    }
}

fn native(out: &mut Findings, bytes: &[u8], lead: usize, bits: u32, target: Option<usize>) {
    let ins: Vec<_> = Decoder::with_ip(bits, bytes, lead as u64, DecoderOptions::NONE)
        .into_iter()
        .collect();
    let mut used = BTreeSet::new();
    let mut indexed = BTreeMap::<(usize, usize), Vec<(usize, usize)>>::new();
    for (j, i) in ins.iter().enumerate() {
        let ip = i.ip() as usize;
        if i.is_invalid() {
            continue;
        }
        let next = &ins[j + 1..];
        for k in 0..i.op_count() {
            match i.op_kind(k) {
                OpKind::Immediate8 | OpKind::Immediate16 | OpKind::Immediate32 | OpKind::Immediate8to16 | OpKind::Immediate8to32 => {
                    let v = i.immediate(k) as usize;
                    if target == Some(v) {
                        out.manual.insert(ip);
                    }
                    if i.mnemonic() == Mnemonic::Cmp && out.is_digit(v) {
                        out.note("menu digit", ip, v)
                    }
                    if !out.bound(v) {
                        continue;
                    }
                    let loop_back = next
                        .iter()
                        .take(32)
                        .any(|b| b.is_jcc_short_or_near() && b.near_branch_target() <= i.ip());
                    if i.mnemonic() == Mnemonic::Cmp {
                        out.note(if loop_back { "loop bound" } else { "compare" }, ip, v)
                    } else if i.mnemonic() == Mnemonic::Mov
                        && matches!(i.op0_register(), Register::CX | Register::ECX)
                        && next.iter().take(32).any(|b| {
                            matches!(b.mnemonic(), Mnemonic::Loop | Mnemonic::Loope | Mnemonic::Loopne) && b.near_branch_target() > i.ip()
                        })
                    {
                        out.note("loop count", ip, v)
                    }
                }
                OpKind::Memory if i.memory_displ_size() > 0 => {
                    let addr = i.memory_displacement64() as usize;
                    if target == Some(addr) {
                        out.manual.insert(ip);
                    }
                    if matches!(i.memory_segment(), Register::SS) {
                        continue;
                    }
                    used.insert(addr);
                    if i.memory_index() != Register::None || i.memory_base() != Register::None {
                        let step = i.memory_size().size().max(i.memory_index_scale() as usize);
                        indexed.entry((addr, step)).or_default().push((ip, ip))
                    }
                }
                _ => {}
            }
        }
    }
    out.indexed = indexed.len();
    for ((addr, step), sites) in indexed {
        if used.range(addr + 1..).next() == Some(&(addr + step * out.count)) {
            out.list(format!("inferred span, stride {step} bytes"), sites)
        }
    }
}

pub fn find(files: &Path, q: &Table) -> Result<Table> {
    let count = num(q, "count")
        .filter(|n| (1..=65535).contains(n))
        .ok_or("give a table count in 1..65535")?;
    let file = string(q, "file");
    if file.is_empty() {
        return Err("give the program or disk with --file".into());
    }
    let bytes = game::read(&files.join(file))?;
    let mut out = Findings {
        file: file.into(),
        count,
        indexed: 0,
        lists: vec![],
        notes: BTreeMap::new(),
        manual: BTreeSet::new(),
    };
    if pcode::search(&bytes, &mut out) {
        out.menus(&bytes, 0);
        println!("UCSD p-code, file offsets from start of {file}, frame spans inferred from references");
    } else {
        let bits = num(q, "bits").unwrap_or(16);
        if !matches!(bits, 16 | 32) {
            return Err("bits must be 16 or 32".into());
        }
        let programs = Parts::new(vec![(file.to_owned(), bytes)]);
        let p = &programs.known()[0];
        out.file = p.name.clone();
        let image = &p.file[p.header..p.header + p.image];
        out.menus(image, p.lead);
        native(&mut out, image, p.lead, bits as u32, num(q, "displacement"));
        println!("x86, low confidence for indexed spans and mixed code/data");
    }
    Ok(out.output())
}
