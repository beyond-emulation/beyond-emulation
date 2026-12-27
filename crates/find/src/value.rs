use super::{duration, num, play, record, string, Result};
use machine::RAM;
use session::{Place, Session};
use toml::{Table, Value};

pub fn read(ram: &[u8], at: usize, width: usize) -> Option<u32> {
    let mut bytes = [0; 4];
    bytes.get_mut(..width)?.copy_from_slice(ram.get(at..at + width)?);
    Some(u32::from_le_bytes(bytes))
}

struct Candidate {
    place: Place,
    initial: u32,
    values: Vec<u32>,
}

fn accepts(act: &Table, prior: u32, value: u32) -> Result<bool> {
    let delta = value as i64 - prior as i64;
    if let Some(expect) = act.get("expect").and_then(Value::as_integer) {
        return Ok(value as i64 == expect);
    }
    if let Some(diff) = act.get("delta").and_then(Value::as_integer) {
        return Ok(delta == diff);
    }
    Ok(match string(act, "trend") {
        "up" => delta > 0,
        "down" => delta < 0,
        "same" => delta == 0,
        "changed" | "" => delta != 0,
        other => return Err(format!("bad trend {other}")),
    })
}

pub fn find(s: &mut Session, q: &Table, name: &str, data: &mut Table, shots: Option<&std::path::Path>) -> Result<()> {
    let width = num(q, "width").ok_or("give the width in bytes")?;
    if !(1..=4).contains(&width) {
        return Err("width must be 1 to 4".into());
    }
    let acts = match q.get("acts") {
        Some(Value::Array(a)) if !a.is_empty() => a
            .iter()
            .map(|v| v.as_table().ok_or("each act must be a table"))
            .collect::<std::result::Result<Vec<_>, _>>()?,
        None => vec![q],
        _ => return Err("give at least one act".into()),
    };
    let moment = s.save()?;
    let start = s.machine.memory(RAM).to_vec();
    let parts = s
        .parts()
        .loaded()
        .iter()
        .filter(|p| string(q, "part").is_empty() || s.parts().name(p).eq_ignore_ascii_case(string(q, "part")))
        .map(|p| (s.parts().name(p).to_owned(), p.base, p.end))
        .collect::<Vec<_>>();
    if parts.is_empty() {
        return Err("no matching part loaded at start".into());
    }
    let mut candidates = Vec::new();
    let mut spans = Vec::new();
    for (i, act) in acts.iter().enumerate() {
        let t = s.clock();
        play(s, string(act, "keys"), Some(duration(act)?))?;
        if let Some(folder) = shots {
            super::screen::shot(&s.dots(), &folder.join(format!("{name}-{}.png", i + 1)))?;
        }
        spans.push(s.clock() - t);
        let ram = s.machine.memory(RAM);
        if i == 0 {
            for (part, base, end) in &parts {
                let Some(current) = s.parts().base(part) else { continue };
                for offset in 0..(end - base).saturating_sub(width as u32 - 1) {
                    let Some(initial) = read(&start, (base + offset) as usize, width) else {
                        continue;
                    };
                    if num(q, "before").is_some_and(|v| v != initial as usize) {
                        continue;
                    }
                    let Some(now) = read(ram, (current + offset) as usize, width) else {
                        continue;
                    };
                    if !accepts(act, initial, now)? {
                        continue;
                    }
                    let place = Place::new(part, offset);
                    if s.parts().place_of(current + offset).as_ref() == Some(&place) {
                        candidates.push(Candidate {
                            place,
                            initial,
                            values: vec![now],
                        });
                    }
                }
            }
        } else {
            let mut next = vec![];
            for mut c in candidates {
                let Some(now) = s.parts().linear(&c.place).and_then(|at| read(ram, at as usize, width)) else {
                    continue;
                };
                if accepts(act, *c.values.last().unwrap(), now)? {
                    c.values.push(now);
                    next.push(c);
                }
            }
            candidates = next;
        }
        println!("act {} at {} ms, {} candidates", i + 1, s.clock(), candidates.len());
    }
    let active = s.save()?;
    s.load(&moment)?;
    for span in spans {
        s.run_for(span)?;
        candidates.retain(|c| {
            s.parts()
                .linear(&c.place)
                .and_then(|at| read(s.machine.memory(RAM), at as usize, width))
                == Some(c.initial)
        });
    }
    s.load(&active)?;
    candidates.retain(|c| c.values.iter().any(|v| *v != c.initial));
    if candidates.is_empty() {
        return Err("no matching change with a stable idle twin".into());
    }
    let mut out = Table::new();
    let count = candidates.len();
    let limit = num(q, "limit").unwrap_or(32);
    let exact = acts.iter().all(|a| a.contains_key("expect") || a.contains_key("delta"));
    let confidence = match count {
        1 if exact && (q.contains_key("before") || acts.len() > 1) => "high",
        1 => "medium",
        _ => "ambiguous",
    };
    println!("{name}: {confidence}, {count} with stable idle twin, {} acts", acts.len());
    out.insert("confidence".into(), confidence.into());
    out.insert("width".into(), (width as i64).into());
    out.insert("matches".into(), (count as i64).into());
    if count == 1 {
        out.insert("place".into(), candidates[0].place.to_string().into());
    }
    let mut observations = vec![];
    for c in candidates.iter().take(limit) {
        let line = format!("{} idle {} active {:?}", c.place, c.initial, c.values);
        println!("{line}");
        observations.push(Value::String(line));
    }
    out.insert("observations".into(), observations.into());
    record(data, "result", name, out)
}
