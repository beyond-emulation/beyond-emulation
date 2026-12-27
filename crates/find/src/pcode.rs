use crate::sizes::{word, Findings};
use std::collections::{BTreeMap, BTreeSet};

type Key = (usize, usize);
type Procedures = BTreeMap<Key, Procedure>;

#[derive(Clone, Copy)]
struct Insn {
    at: usize,
    op: u8,
    a: usize,
    b: usize,
    target: Option<usize>,
}

struct Procedure {
    level: usize,
    end: usize,
    code: Vec<Insn>,
}

fn byte(code: &[u8], pos: &mut usize) -> Option<usize> {
    let n = *code.get(*pos)?;
    *pos += 1;
    Some(n as usize)
}

fn big(code: &[u8], pos: &mut usize) -> Option<usize> {
    let n = byte(code, pos)?;
    if n < 128 {
        Some(n)
    } else {
        Some((n & 127) * 256 + byte(code, pos)?)
    }
}

fn decode(code: &[u8], pos: &mut usize, jump: usize) -> Option<Insn> {
    let at = *pos;
    let op = byte(code, pos)? as u8;
    let mut a = 0;
    let mut b = 0;
    let mut target = None;
    match op {
        0..=127 => a = op as usize,
        157 | 167 | 178 | 182 | 184 | 209 => {
            a = byte(code, pos)?;
            b = big(code, pos)?
        }
        158 | 160 | 170 | 173 | 174 | 188 | 189 | 193 | 194 | 206 | 207 => a = byte(code, pos)?,
        161 | 185 | 211 | 212 => {
            a = byte(code, pos)?;
            target = if a < 128 {
                Some(*pos + a)
            } else {
                let p = jump.checked_sub(256 - a)?;
                p.checked_sub(word(code, p)?)
            }
        }
        162..=165 | 168 | 169 | 171 | 198 | 202 | 204 | 213 => a = big(code, pos)?,
        166 | 208 => {
            a = byte(code, pos)?;
            *pos += a
        }
        172 => {
            *pos = (*pos + 1) & !1;
            a = word(code, *pos)?;
            b = word(code, *pos + 2)?;
            if code.get(*pos + 4) != Some(&185) {
                return None;
            }
            let count = (b as i16 as i32) - (a as i16 as i32) + 1;
            *pos += 6 + 2 * usize::try_from(count).ok()?;
        }
        175..=177 | 180 | 181 | 183 => {
            a = byte(code, pos)?;
            if matches!(a, 10 | 12) {
                b = big(code, pos)?
            }
        }
        179 => {
            a = byte(code, pos)?;
            *pos = ((*pos + 1) & !1) + 2 * a
        }
        192 | 205 => {
            a = byte(code, pos)?;
            b = byte(code, pos)?
        }
        199 => {
            a = word(code, *pos)?;
            *pos += 2
        }
        216..=231 => a = (op - 215) as usize,
        232..=247 => a = (op - 231) as usize,
        _ => {}
    }
    (*pos <= code.len()).then_some(Insn { op, a, b, at, target })
}

fn procedure(code: &[u8], slot: usize, base: usize) -> Option<Procedure> {
    let jump = slot.checked_sub(word(code, slot)?)?;
    if jump < 8 || *code.get(jump)? == 0 {
        return None;
    }
    let level = *code.get(jump + 1)? as usize;
    let enter = (jump - 2).checked_sub(word(code, jump - 2)?)?;
    let exit = (jump - 4).checked_sub(word(code, jump - 4)?)?;
    let end = word(code, jump - 8)? / 2 + word(code, jump - 6)? / 2 + 1;
    let mut pos = enter.min(exit);
    let mut ins = vec![];
    while pos < jump - 8 {
        let mut i = decode(code, &mut pos, jump)?;
        let done = i.at >= exit && matches!(i.op, 173 | 193);
        i.at += base;
        i.target = i.target.map(|t| t + base);
        ins.push(i);
        if done {
            break;
        }
    }
    Some(Procedure { level, end, code: ins })
}

fn parse(bytes: &[u8], base: usize) -> Procedures {
    let mut procs = Procedures::new();
    if bytes.len() < 512 {
        return procs;
    }
    for slot in 0..16 {
        let at = word(bytes, 4 * slot).unwrap() * 512;
        let len = word(bytes, 4 * slot + 2).unwrap();
        let Some(code) = bytes.get(at..at + len) else { continue };
        if len < 4 || at == 0 {
            continue;
        }
        let seg = bytes[256 + slot * 2] as usize;
        if code[len - 2] as usize != seg {
            continue;
        }
        for idx in 1..=code[len - 1] as usize {
            let Some(entry) = len.checked_sub(2 + idx * 2) else { break };
            if let Some(p) = procedure(code, entry, base + at) {
                procs.insert((seg, idx), p);
            }
        }
    }
    procs
}

fn volumes(disk: &[u8]) -> Vec<Procedures> {
    let mut all = vec![];
    if let Some(dir) = disk.get(1024..3072) {
        let count = word(dir, 16).unwrap();
        if count < dir.len() / 26 && word(dir, 0) == Some(0) {
            for i in 1..=count {
                let row = &dir[i * 26..];
                if row[4] & 15 != 2 {
                    continue;
                }
                let start = word(row, 0).unwrap() * 512;
                let end = word(row, 2).unwrap() * 512;
                if let Some(bytes) = disk.get(start..end) {
                    let p = parse(bytes, start);
                    if !p.is_empty() {
                        all.push(p)
                    }
                }
            }
        }
    }
    if all.is_empty() {
        let p = parse(disk, 0);
        if !p.is_empty() {
            all.push(p)
        }
    }
    all
}

pub fn detected(bytes: &[u8]) -> bool {
    !volumes(bytes).is_empty()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Global,
    Local(Key),
    Unknown,
}

fn reference(key: Key, ins: Insn, parents: &BTreeMap<Key, Key>) -> Option<(Owner, usize)> {
    match ins.op {
        198 | 202 | 204 | 216..=231 => Some((Owner::Local(key), ins.a)),
        178 | 182 | 184 => {
            let mut k = Some(key);
            for _ in 0..ins.a {
                k = k.and_then(|k| parents.get(&k).copied())
            }
            Some((k.map_or(Owner::Unknown, Owner::Local), ins.b))
        }
        165 | 169 | 171 | 232..=247 => Some((Owner::Global, ins.a)),
        _ => None,
    }
}

fn indexed(code: &[Insn]) -> Option<Insn> {
    let mut depth = 0;
    for &op in code {
        match op.op {
            0..=127 | 165 | 169 | 178 | 182 | 198 | 199 | 202 | 216..=247 => depth += 1,
            130 | 134 | 142 | 143 | 149 => depth -= 1,
            164 if depth == 1 => return Some(op),
            164 if depth > 1 => depth -= 1,
            162 | 163 | 248..=255 => {}
            _ => break,
        }
    }
    None
}

fn analyze(p: &Procedures, out: &mut Findings) {
    let mut parents = BTreeMap::new();
    for (&key, proc) in p {
        for ins in &proc.code {
            let child = match ins.op {
                206 => (key.0, ins.a),
                205 if ins.b == 1 && ins.a != 1 => (ins.a, ins.b),
                _ => continue,
            };
            if p.get(&child).is_some_and(|c| c.level == proc.level + 1) {
                parents.entry(child).or_insert(key);
            }
        }
    }
    let mut used = BTreeMap::<Owner, BTreeSet<usize>>::new();
    let mut arrays = BTreeMap::<(Owner, usize, usize), Vec<(usize, usize)>>::new();
    for (&key, proc) in p {
        for (j, &i) in proc.code.iter().enumerate() {
            let after = &proc.code[j + 1..];
            if let Some((owner, word)) = reference(key, i, &parents) {
                used.entry(owner).or_default().insert(word);
                if matches!(i.op, 165 | 178 | 198) {
                    if let Some(index) = indexed(after) {
                        arrays.entry((owner, word, index.a)).or_default().push((i.at, index.at));
                    }
                }
            }
            if i.op == 172 && i.b.checked_add(1) == i.a.checked_add(out.count) {
                out.note("case list", i.at, i.b);
            }
            if !matches!(i.op, 0..=127 | 199) {
                continue;
            }
            if out.is_digit(i.a) {
                out.note("menu digit", i.at, i.a)
            }
            if !out.bound(i.a) {
                continue;
            }
            let comparison = after
                .first()
                .is_some_and(|x| matches!(x.op,136|175..=177|180|181|183|195..=197|200|201|203|211|212));
            if comparison {
                let cycle = after.iter().take(32).any(|b| b.target.is_some_and(|target| target <= i.at));
                out.note(if cycle { "loop bound" } else { "compare" }, i.at, i.a);
            } else if after.first().is_some_and(|x| matches!(x.op, 171 | 184 | 204))
                && after.iter().take(32).any(|b| b.target.is_some_and(|target| target <= i.at))
            {
                out.note("loop count", i.at, i.a);
            }
        }
    }
    out.indexed += arrays.len();
    for ((owner, word, stride), sites) in arrays {
        let next = used[&owner].range(word + 1..).next().copied().or_else(|| match owner {
            Owner::Local(k) => p.get(&k).map(|x| x.end),
            _ => None,
        });
        if stride == 0 || next != Some(word + stride * out.count) {
            continue;
        }
        let owner = match owner {
            Owner::Global => "global".into(),
            Owner::Local((seg, proc)) => format!("frame {seg}.{proc}"),
            Owner::Unknown => "unresolved frame".into(),
        };
        out.list(format!("{owner} word {word} stride {stride} words"), sites);
    }
}

pub fn search(bytes: &[u8], out: &mut Findings) -> bool {
    let files = volumes(bytes);
    for p in &files {
        analyze(p, out)
    }
    !files.is_empty()
}
