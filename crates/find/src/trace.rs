use super::{duration, num, record, section, string, strings, value::read, Result};
use iced_x86::{Decoder, DecoderOptions, InstructionInfoFactory, Mnemonic, OpAccess, Register, UsedMemory};
use machine::{Regs, CS, DS, ES, FS, GS, RAM, SS};
use session::{Place, Script, Session, Step};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use toml::{Table, Value};

pub fn reg(r: &Regs, reg: Register) -> Option<u64> {
    let segment = match reg {
        Register::ES => ES,
        Register::DS => DS,
        Register::CS => CS,
        Register::SS => SS,
        Register::FS => FS,
        Register::GS => GS,
        _ => {
            let id = reg.full_register() as usize;
            let n = id.checked_sub(Register::RAX as usize)?;
            return (n < 8).then(|| r[n] as u64);
        }
    };
    Some((r[segment] as u64) << 4)
}

type Sites = BTreeMap<Place, Vec<UsedMemory>>;
const BATCH: usize = 3800;

fn accesses(s: &Session, q: &Table, printing: bool) -> Result<Sites> {
    let only = string(q, "part");
    let mut sites = BTreeMap::new();
    let mut info = InstructionInfoFactory::new();
    let bits = num(q, "bits").unwrap_or(16);
    if !matches!(bits, 16 | 32) {
        return Err("bits must be 16 or 32".into());
    }
    for p in s.parts().known() {
        if !only.is_empty() && !only.eq_ignore_ascii_case(&p.name) {
            continue;
        }
        let bytes = if let Some(loaded) = s.parts().loaded().iter().find(|l| s.parts().name(l) == p.name) {
            let start = loaded.base as usize + p.lead;
            let end = (loaded.end as usize).min(if loaded.by_dos {
                start + (p.size - p.lead).max(0x10000)
            } else {
                start + p.image
            });
            s.machine.memory(RAM).get(start..end).ok_or("part outside memory")?
        } else if printing {
            continue;
        } else {
            &p.file[p.header..p.header + p.image]
        };
        let begin = num(q, "code_begin").unwrap_or(p.lead).saturating_sub(p.lead);
        let end = num(q, "code_end")
            .map_or(bytes.len(), |x| x.saturating_sub(p.lead))
            .min(bytes.len());
        for i in begin..end {
            let x = Decoder::new(bits as u32, &bytes[i..], DecoderOptions::NONE).decode();
            if x.is_invalid() {
                continue;
            }
            if printing
                && !matches!(
                    x.mnemonic(),
                    Mnemonic::Mov
                        | Mnemonic::Movsx
                        | Mnemonic::Movzx
                        | Mnemonic::Lodsb
                        | Mnemonic::Lodsw
                        | Mnemonic::Lodsd
                        | Mnemonic::Xlatb
                        | Mnemonic::Cmp
                        | Mnemonic::Movsb
                        | Mnemonic::Movsw
                )
            {
                continue;
            }
            for &m in info.info(&x).used_memory() {
                if printing && (!matches!(m.access(), OpAccess::Read | OpAccess::CondRead) || m.memory_size().size() > 4) {
                    continue;
                }
                if matches!(m.base(), Register::SP | Register::ESP) {
                    continue;
                }
                sites
                    .entry(Place::new(&p.name, (i + p.lead) as u32))
                    .or_insert_with(Vec::new)
                    .push(m);
            }
        }
    }
    if sites.is_empty() {
        return Err("no memory operands in selected parts".into());
    }
    Ok(sites)
}

fn replay(
    s: &mut Session,
    q: &Table,
    sites: &Sites,
    pin: Option<&Place>,
    mut observe: impl FnMut(&Session, &Place, u32, usize, OpAccess),
) -> Result<()> {
    let places = sites.keys().filter(|pc| Some(*pc) != pin).cloned().collect::<Vec<_>>();
    let mut keys = Script::new(string(q, "keys"))?;
    let ms = duration(q)?;
    let moment = s.save()?;
    for (batch, chunk) in places.chunks(BATCH).enumerate() {
        if batch > 0 {
            s.load(&moment)?;
            keys = Script::new(string(q, "keys"))?
        }
        let mut probes = chunk.to_vec();
        probes.extend(pin.cloned());
        s.probe(&probes)?;
        let end = s.clock() + ms;
        while s.clock() < end {
            if !s.mid_frame() {
                keys.step(s)?;
            }
            if let Step::Before(pc) = s.next()? {
                let regs = s.registers();
                for mem in &sites[&pc] {
                    let Some(at) = mem.virtual_address(0, |r, _, _| reg(&regs, r)) else {
                        continue;
                    };
                    let width = mem.memory_size().size();
                    if width != 0 && at <= u32::MAX as u64 {
                        observe(s, &pc, at as u32, width, mem.access())
                    }
                }
            }
        }
        s.probe(&[])?;
    }
    Ok(())
}

pub fn uses(s: &mut Session, q: &Table, name: &str, data: &mut Table) -> Result<()> {
    let value = if q.contains_key("value") { string(q, "value") } else { name };
    let prior = section(data, "result", value);
    let place: Place = q
        .get("place")
        .or_else(|| prior?.get("place"))
        .and_then(Value::as_str)
        .ok_or("give a found value with a unique place or use --place")?
        .parse()?;
    let width = num(q, "width")
        .or_else(|| num(prior?, "width"))
        .filter(|n| *n > 0)
        .ok_or("missing width")?;
    let mut hits = BTreeMap::<Place, [usize; 2]>::new();
    let sites = accesses(s, q, false)?;
    replay(s, q, &sites, None, |s, pc, at, size, access| {
        let Some(a) = s.parts().linear(&place) else { return };
        if at as usize >= a as usize + width || a as usize >= at as usize + size {
            return;
        }
        let counts = hits.entry(pc.clone()).or_default();
        if matches!(
            access,
            OpAccess::Read | OpAccess::CondRead | OpAccess::ReadWrite | OpAccess::ReadCondWrite
        ) {
            counts[0] += 1
        }
        if matches!(
            access,
            OpAccess::Write | OpAccess::CondWrite | OpAccess::ReadWrite | OpAccess::ReadCondWrite
        ) {
            counts[1] += 1
        }
    })?;
    let mut out = Table::new();
    out.insert("place".into(), place.to_string().into());
    out.insert("width".into(), (width as i64).into());
    let mut lines = vec![];
    for (pc, [r, w]) in hits {
        let line = format!("{pc} read {r} write {w}");
        println!("{line}");
        lines.push(Value::String(line));
    }
    println!(
        "{} observed operand sites for {place}, limited to this recording and scanned code",
        lines.len()
    );
    out.insert("sites".into(), lines.into());
    record(data, "uses", name, out)
}

struct Hit {
    pc: Place,
    addr: Place,
    value: u32,
    width: usize,
}

fn ascii(v: u32) -> char {
    if (33..=126).contains(&v) {
        v as u8 as char
    } else {
        ' '
    }
}

fn rank(labels: &Table, text: &str) -> usize {
    labels
        .values()
        .filter_map(Value::as_str)
        .filter(|&a| {
            text.match_indices(a)
                .any(|(i, _)| text[i + a.len()..].trim_start().starts_with(|c: char| c.is_ascii_digit()))
        })
        .count()
}

fn pin_letters(s: &mut Session, q: &Table, labels: &Table, sites: &Sites) -> Result<Option<Place>> {
    if sites.len() <= BATCH {
        return Ok(None);
    }
    let before = s.save()?;
    let byte_sites = sites
        .iter()
        .filter(|(_, ops)| ops.iter().any(|m| m.memory_size().size() == 1))
        .map(|(pc, ops)| (pc.clone(), ops.clone()))
        .collect();
    let mut text = BTreeMap::<Place, String>::new();
    replay(s, q, &byte_sites, None, |s, pc, at, width, _| {
        if width != 1 || s.parts().place_of(at).is_none() {
            return;
        }
        if let Some(v) = read(s.machine.memory(RAM), at as usize, 1) {
            let stream = text.entry(pc.clone()).or_default();
            if stream.len() < 65536 {
                stream.push(ascii(v))
            }
        }
    })?;
    s.load(&before)?;
    let pc = text
        .into_iter()
        .filter(|(_, t)| strings(q, "anchors").all(|a| t.contains(a)))
        .max_by_key(|(_, t)| rank(labels, t))
        .ok_or("no matching letter reader")?
        .0;
    Ok(Some(pc))
}

struct Number {
    name: String,
    value: u32,
    readers: BTreeMap<Place, BTreeSet<(Place, usize)>>,
}

pub fn series(s: &Session, addr: &Place, bound: usize) -> Option<(Place, usize, usize)> {
    let ram = s.machine.memory(RAM);
    let origin = s.parts().linear(addr)? as usize;
    let label = |at: usize| {
        let size = *ram.get(at)? as usize;
        if !(1..=bound).contains(&size) {
            return None;
        }
        let row = ram.get(at + 1..at + 1 + bound)?;
        if !row[..size].iter().all(|c| (32..127).contains(c)) || row[size..].iter().any(|c| *c != b'.') {
            return None;
        }
        Some(())
    };
    label(origin)?;
    let mut best = None;
    let mut longest = 2;
    for step in bound + 1..=512 {
        let mut a = origin;
        while a >= step && label(a - step).is_some() {
            a -= step
        }
        let mut n = 1;
        while label(a + n * step).is_some() {
            n += 1
        }
        if n > longest {
            longest = n;
            let count = (1..n).find(|&i| {
                (bound + 1..=step / 2).any(|short| {
                    step % short == 0 && (1..=step / short).all(|j| label(a + i * step + j * short).is_some())
                })
            }).unwrap_or(n);
            best = Some((s.parts().place_of(a as u32)?, step, count));
        }
    }
    best
}

pub fn labels(s: &mut Session, q: &Table, name: &str, data: &mut Table) -> Result<()> {
    let labels = q
        .get("labels")
        .and_then(Value::as_table)
        .ok_or("provide a table of number labels")?;
    let mut hits = vec![];
    let mut streams = BTreeMap::<Place, (String, Vec<usize>)>::new();
    let limit = num(q, "max_reads").unwrap_or(2_000_000);
    let sites = accesses(s, q, true)?;
    let pin = pin_letters(s, q, labels, &sites)?;
    replay(s, q, &sites, pin.as_ref(), |s, pc, at, width, _| {
        if hits.len() >= limit {
            return;
        }
        if width == 1 && pin.as_ref().is_some_and(|p| p != pc) && num(q, "width").is_some_and(|w| w != 1) {
            return;
        }
        let Some(addr) = s.parts().place_of(at) else { return };
        let Some(value) = read(s.machine.memory(RAM), at as usize, width) else {
            return;
        };
        if width == 1 && pin.as_ref().is_none_or(|p| p == pc) {
            let (bytes, times) = streams.entry(pc.clone()).or_default();
            bytes.push(ascii(value));
            times.push(hits.len());
        }
        hits.push(Hit {
            pc: pc.clone(),
            addr,
            value,
            width,
        });
    })?;
    if hits.len() >= limit {
        return Err("read limit reached, shorten the recording or raise max_reads".into());
    }
    let mut streams = streams
        .into_iter()
        .map(|(pc, (text, times))| (pc, text, times))
        .filter(|(_, text, _)| strings(q, "anchors").all(|a| text.contains(a)))
        .collect::<Vec<_>>();
    streams.sort_by_key(|(_, text, _)| std::cmp::Reverse(rank(labels, text)));
    let (letters, text, times) = streams
        .first()
        .ok_or_else(|| format!("no letter reader matched the anchors among {} reads", hits.len()))?;
    println!("letters {letters}, {} matching streams, {} reads", streams.len(), hits.len());
    let mut fields = vec![];
    let mut score = HashMap::<Place, (usize, usize)>::new();
    let mut first = HashMap::new();
    for (field, label) in labels {
        let label = label.as_str().ok_or("each field needs the label before its digits")?;
        for (i, _) in text.match_indices(label) {
            let tail = &text[i + label.len()..];
            let digits = tail.trim_start();
            let at = text.len() - digits.len();
            let Ok(value) = digits[..digits.bytes().take_while(u8::is_ascii_digit).count()].parse::<u32>() else {
                continue;
            };
            if at == 0 {
                continue;
            }
            let mut row = Number {
                name: field.clone(),
                value,
                readers: BTreeMap::new(),
            };
            for t in times[at - 1] + 1..times[at] {
                let h = &hits[t];
                if h.value == value && num(q, "width").is_none_or(|w| w == h.width) {
                    first.entry(h.pc.clone()).or_insert(t);
                    row.readers.entry(h.pc.clone()).or_default().insert((h.addr.clone(), h.width));
                }
            }
            for (pc, addresses) in &row.readers {
                if addresses.len() == 1 {
                    score.entry(pc.clone()).or_insert((0, usize::MAX - first[pc])).0 += 1
                }
            }
            fields.push(row);
        }
    }
    let (winner, (covered, _)) = score
        .iter()
        .max_by_key(|(_, v)| **v)
        .ok_or_else(|| format!("no number reads in {:?}", text.chars().take(350).collect::<String>()))?;
    let ties = score.values().filter(|v| v.0 == *covered).count();
    let repeats = if pin.is_some() { (sites.len() - 1).div_ceil(BATCH) } else { 1 };
    let observations = fields.len() / repeats;
    println!("number reader {winner}, {covered}/{observations} observations, {ties} tied readers");
    let mut out = Table::new();
    out.insert("letters".into(), letters.to_string().into());
    out.insert("reader".into(), winner.to_string().into());
    out.insert(
        "coverage".into(),
        format!("{covered}/{observations} observations, {ties} tied readers").into(),
    );
    let mut found = BTreeMap::<String, BTreeSet<(Place, usize, u32)>>::new();
    for n in fields {
        if let Some(addrs) = n.readers.get(winner) {
            for (addr, width) in addrs {
                found.entry(n.name.clone()).or_default().insert((addr.clone(), *width, n.value));
            }
        }
    }
    for (field, observations) in found {
        let Some((place, width, v)) = observations.first() else { continue };
        if observations.len() != 1 {
            println!("{field}: ambiguous, {} observations", observations.len());
            continue;
        }
        let mut row = Table::new();
        row.insert("place".into(), place.to_string().into());
        row.insert("width".into(), (*width as i64).into());
        row.insert("number".into(), (*v as i64).into());
        row.insert("source".into(), name.into());
        println!("{field} {place} = {v}");
        record(data, "result", &field, row)?;
    }
    for word in strings(q, "names") {
        let mut sites = BTreeSet::new();
        for (at, _) in text.match_indices(word) {
            if word.is_empty() {
                continue;
            }
            let start = &hits[times[at]].addr;
            if start.at == 0 || !(0..word.len()).all(|i| hits[times[at + i]].addr == start.after(i as u32)) {
                continue;
            }
            let addr = Place::new(&start.part, start.at - 1);
            if s.parts()
                .linear(&addr)
                .and_then(|a| s.machine.memory(RAM).get(a as usize))
                .is_some_and(|n| *n as usize == word.len())
            {
                sites.insert(addr);
            }
        }
        if sites.len() == 1 {
            let addr = sites.first().unwrap();
            let mut note = addr.to_string();
            if let Some((base, stride, n)) = num(q, "name_width").and_then(|w| series(s, addr, w)) {
                note += &format!(", {n} names from {base}, stride {stride}");
            }
            println!("{word} {note}");
            out.insert(word.into(), note.into());
        }
    }
    record(data, "result", name, out)
}
