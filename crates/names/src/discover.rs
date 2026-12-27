use super::*;

pub struct Walk {
    pub read: Place,
    pub first: Place,
    pub limit: Place,
    pub count: usize,
    pub start: usize,
}

pub fn loops(code: &[u8]) -> Vec<(usize, usize, usize, Register)> {
    let mut out = Vec::new();
    for (i, b) in code.iter().enumerate() {
        if !matches!(b, 0x83 | 0x81 | 0x3d) {
            continue;
        }
        let cmp = decode(code, i);
        if cmp.mnemonic() != Mnemonic::Cmp
            || cmp.op0_kind() != OpKind::Register
            || cmp.next_ip() as usize >= code.len()
        {
            continue;
        }
        let n = cmp.immediate(1) as usize;
        if n <= 1 || n > u16::MAX as usize {
            continue;
        }
        let mut j = decode(code, cmp.next_ip() as usize);
        if matches!(j.mnemonic(), Mnemonic::Jge | Mnemonic::Jae)
            && (j.next_ip() as usize) < code.len()
        {
            let next = decode(code, j.next_ip() as usize);
            if next.mnemonic() != Mnemonic::Jmp || next.next_ip() != j.near_branch_target() {
                continue;
            }
            j = next;
        } else if !matches!(j.mnemonic(), Mnemonic::Jl | Mnemonic::Jb | Mnemonic::Jne) {
            continue;
        }
        let target = j.near_branch_target() as usize;
        if target < i {
            out.push((target, i, n, cmp.op0_register()))
        }
    }
    out
}

fn candidates(s: &Session, people: &Object, mode: &str) -> Result<Vec<Walk>> {
    let mut all = vec![];
    let root = people.at(0)?;
    for loaded in s.parts().loaded() {
        let part = s.parts().name(loaded);
        let code = image(s, part)?;
        for (start, i, n, reg) in loops(code) {
            if n > people.apart {
                continue;
            }
            for pos in start..i {
                if code[pos] != 0x36 {
                    continue;
                }
                let ins = decode(code, pos);
                let base = ins.memory_displacement64() as u32;
                if ins.memory_segment() != Register::SS
                    || ins.memory_size().size() != 2
                    || !(root.at..root.at + people.apart as u32).contains(&base)
                {
                    continue;
                }
                let count = if mode == "rank"
                    && ins.mnemonic() == Mnemonic::Cmp
                    && ins.op1_kind() == OpKind::Immediate8to16
                    && ins.immediate(1) as u16 == u16::MAX
                {
                    n
                } else if mode == "index"
                    && ins.mnemonic() == Mnemonic::Mov
                    && ins.op1_kind() == OpKind::Memory
                    && ins.memory_base() == reg
                {
                    n / ins.memory_size().size()
                } else {
                    continue;
                };
                if (base - root.at) as usize + count * 2 > people.apart {
                    continue;
                }
                all.push(Walk {
                    read: Place::new(part, pos as u32),
                    first: Place::new(&root.part, base),
                    limit: Place::new(part, i as u32),
                    count,
                    start,
                });
            }
        }
    }
    Ok(all)
}

fn walk(s: &mut Session, people: &Object, list: &Interest, ms: u64) -> Result<(Walk, Vec<String>)> {
    let possible = candidates(s, people, &list.mode)?;
    let probes = possible.iter().map(|w| w.read.clone()).collect::<Vec<_>>();
    s.probe(&probes)?;
    type_key(s, &list.show)?;
    let end = s.clock() + ms;
    let mut visits: BTreeMap<Place, Vec<Place>> = BTreeMap::new();
    while s.clock() < end {
        if let Step::Before(pc) = s.next()? {
            let dest = access(s, &pc)?;
            visits.entry(pc).or_default().push(dest);
        }
    }
    s.probe(&[])?;
    let mut matches = Vec::new();
    for w in possible {
        let Some(v) = visits.get(&w.read) else {
            continue;
        };
        let seq = v
            .iter()
            .enumerate()
            .take(w.count)
            .take_while(|(i, p)| **p == w.first.after((i * 2) as u32))
            .count();
        if seq < 2 || (seq < w.count && (list.mode == "rank" || word(s, &v[seq - 1])? != 0)) {
            continue;
        }
        let evidence = v[..seq]
            .iter()
            .map(|p| Ok(format!("{p}={}", word(s, p)?)))
            .collect::<Result<Vec<_>>>()?;
        println!(
            "{} {} sequential visits, bound {} at {}",
            w.read, seq, w.count, w.limit
        );
        matches.push((w, evidence));
    }
    if matches.len() != 1 {
        return Err(format!(
            "{} has {} matching walks, expected one",
            list.mode,
            matches.len()
        ));
    }
    Ok(matches.remove(0))
}

fn object(s: &Session, result: &Table, name: &str, width: usize) -> Result<Object> {
    let value = text(result, name)?.split(',').next().unwrap();
    let (first, apart, count) =
        find::series(s, &value.parse()?, width).ok_or_else(|| format!("no records for {name}"))?;
    Ok(Object {
        first: first.to_string(),
        apart,
        count,
    })
}

pub fn label(s: &Session, p: &Place) -> Result<String> {
    let n = bytes(s, p, 1)?[0] as usize;
    String::from_utf8(bytes(s, &p.after(1), n)?.to_vec()).map_err(|e| e.to_string())
}

fn shadow(s: &Session, obj: &Object, p: &Place) -> Result<Place> {
    let first = obj.at(0)?;
    let off = p.at.checked_sub(first.at).ok_or("before table")? as usize;
    let old = word(s, p)?;
    let mut same = None;
    for i in 0..obj.count {
        let base = obj.at(i)?;
        let other = base.after((off % obj.apart) as u32);
        if &other != p && word(s, &other)? == old {
            if label(s, &base)? == label(s, &obj.at(off / obj.apart)?)? {
                return Ok(other);
            }
            same.get_or_insert(other);
        }
    }
    same.ok_or_else(|| format!("no matching unused record value for {p}"))
}

fn delta(a: &Picture, b: &Picture, patch: [usize; 4]) -> Result<usize> {
    let [x, y, w, h] = patch;
    if a.width != b.width || a.height != b.height || x + w > a.width || y + h > a.height {
        return Err("patch outside screen".into());
    }
    Ok((y..y + h)
        .flat_map(|j| j * a.width + x..j * a.width + x + w)
        .filter(|&i| a.pixels[i] != b.pixels[i])
        .count())
}

struct Twin<'a> {
    moment: &'a Moment,
    name: &'a str,
    reader: &'a Place,
    key: &'a str,
    ms: u64,
    pic: Picture,
    said: String,
}

impl<'a> Twin<'a> {
    fn new(
        s: &mut Session,
        moment: &'a Moment,
        name: &'a str,
        reader: &'a Place,
        key: &'a str,
        ms: u64,
    ) -> Result<Self> {
        s.load(moment)?;
        let said = scenes::say(s, reader, key, ms)?;
        Ok(Self {
            moment,
            name,
            reader,
            key,
            ms,
            pic: s.dots(),
            said,
        })
    }

    fn prove(
        &self,
        s: &mut Session,
        obj: &Object,
        p: &Place,
        patch: [usize; 4],
        new: u16,
        before: &str,
        after: &str,
    ) -> Result<Proof> {
        let control = shadow(s, obj, p)?;
        let mut trial = |where_: &Place| -> Result<(String, Picture)> {
            s.load(self.moment)?;
            let addr = at(s, where_)?;
            s.machine.ram()[addr..addr + 2].copy_from_slice(&new.to_le_bytes());
            let said = scenes::say(s, self.reader, self.key, self.ms)?;
            Ok((said, s.dots()))
        };
        let (sham, would) = trial(&control)?;
        if sham != self.said || would.pixels != self.pic.pixels {
            return Err(format!("control {control} changed screen"));
        }
        let (said, pic) = trial(p)?;
        let changed = delta(&self.pic, &pic, patch)?;
        if changed == 0
            || !self.said.contains(before)
            || self.said.contains(after)
            || !said.contains(after)
            || (!before.is_empty() && said.contains(before))
        {
            return Err(format!(
                "{p} predicted {before:?} -> {after:?}, {changed} pixels, got {}",
                said.chars().take(315).collect::<String>()
            ));
        }
        println!("{p} {before} -> {after}, {changed} pixels, control {control} unchanged");
        Ok(Proof {
            place: p.to_string(),
            width: 2,
            before: before.into(),
            predicted: after.into(),
            changed,
            patch,
            control: control.to_string(),
            control_pixels: 0,
            moment: self.name.into(),
            key: self.key.into(),
        })
    }

    fn number(
        &self,
        s: &mut Session,
        obj: &Object,
        p: &Place,
        patch: [usize; 4],
        name: &str,
    ) -> Result<Proof> {
        let old = word(s, p)?;
        let new = old.checked_add(1).ok_or("value is full")?;
        let start = self
            .said
            .find(name)
            .ok_or_else(|| format!("{name} was not printed"))?
            + name.len();
        let end = self.said[start..]
            .find(|c: char| c.is_ascii_digit())
            .ok_or("no number")?
            + start;
        let prefix = &self.said[start - name.len()..end];
        self.prove(
            s,
            obj,
            p,
            patch,
            new,
            &format!("{prefix}{old}"),
            &format!("{prefix}{new}"),
        )
    }
}

pub fn run(game: &Game, values: &Table, cfg: &Config) -> Result<()> {
    let q = section(section(values, "search")?, &cfg.sheet)?;
    let mut s = find::boot(game, q)?;
    let initial = s.save()?;
    game.keep("names-start", &initial)?;
    let mut out = Table::new();
    find::labels(&mut s, q, &cfg.sheet, &mut out)?;
    let fields = section(&out, "result")?;
    let main = section(fields, &cfg.sheet)?;
    let width = q
        .get("name_width")
        .and_then(Value::as_integer)
        .ok_or("name_width missing")? as usize;
    let people = object(&s, main, &cfg.person, width)?;
    let items = object(&s, main, &cfg.item, width)?;
    let reader = text(main, "reader")?.to_string();
    let letters: Place = text(main, "letters")?.parse()?;
    let mut accepted = BTreeMap::new();
    let twin = Twin::new(
        &mut s,
        &initial,
        "names-start",
        &letters,
        &cfg.profile,
        cfg.ms,
    )?;
    let profile = s.save()?;
    game.keep("names-profile", &profile)?;
    for (name, patch) in &cfg.fields {
        let p: Place = text(section(fields, name)?, "place")?.parse()?;
        let obj = if p.at >= items.at(0)?.at {
            &items
        } else {
            &people
        };
        let label = text(section(q, "labels")?, name)?;
        s.load(&profile)?;
        match twin.number(&mut s, obj, &p, *patch, label) {
            Ok(proof) => {
                accepted.insert(name.clone(), proof);
            }
            Err(e) => println!("rejected {name}: {e}"),
        }
    }
    let mut lists = BTreeMap::new();
    for (name, list) in &cfg.lists {
        s.load(&profile)?;
        let (w, observed) = walk(&mut s, &people, list, cfg.ms)?;
        let twin = Twin::new(
            &mut s,
            &profile,
            "names-profile",
            &letters,
            &list.show,
            cfg.ms,
        )?;
        let p = &w.first;
        let evidence = if list.mode == "rank" {
            twin.number(
                &mut s,
                &people,
                p,
                list.patch,
                list.labels.first().ok_or("provide first row label")?,
            )?
        } else {
            let old = word(&s, p)?;
            let new = word(&s, &p.after(2))?;
            let first = label(&s, &items.at(old as usize)?)?;
            let next = label(&s, &items.at(new as usize)?)?;
            let anchor = format!("({})", list.letters.chars().next().ok_or("letters")?);
            twin.prove(
                &mut s,
                &people,
                p,
                list.patch,
                new,
                &format!("{anchor}{first}"),
                &format!("{anchor}{next}"),
            )?
        };
        if let Some([rows, dx, dy]) = list.rank_grid {
            if rows == 0 || w.count > list.letters.len() || !list.letters.is_ascii() {
                return Err("invalid rank grid".into());
            }
            let sep = list
                .terminator
                .as_bytes()
                .first()
                .copied()
                .ok_or("missing text terminator")?;
            let pattern = list
                .labels
                .iter()
                .flat_map(|v| v.bytes().chain([sep]))
                .collect::<Vec<_>>();
            let code = image(&s, &w.read.part)?;
            let [base] = find_all(code, &pattern)[..] else {
                return Err("ambiguous label sequence".into());
            };
            let labels = code[base..]
                .split(|&c| c == sep)
                .take(w.count)
                .map(|v| String::from_utf8_lossy(v).to_string())
                .collect::<Vec<_>>();
            for (i, label) in labels.into_iter().enumerate().skip(1) {
                s.load(&profile)?;
                let place = w.first.after((i * 2) as u32);
                let mut patch = list.patch;
                patch[0] += i / rows * dx;
                patch[1] += i % rows * dy;
                let field = format!("{name}.{}", label.trim_end_matches(':'));
                let result = if word(&s, &place)? == u16::MAX {
                    let key = list.letters.as_bytes()[i] as char;
                    twin.prove(
                        &mut s,
                        &people,
                        &place,
                        patch,
                        1,
                        "",
                        &format!("({key}){label}1"),
                    )
                } else {
                    twin.number(&mut s, &people, &place, patch, &label)
                };
                match result {
                    Ok(proof) => {
                        accepted.insert(field, proof);
                    }
                    Err(e) => println!("rejected {field}: {e}"),
                }
            }
        }
        if !list.price.is_empty() {
            s.load(&profile)?;
            type_key(&mut s, &list.show)?;
            s.run_for(cfg.ms)?;
            let root = people.at(0)?;
            let old = bytes(&s, &root, people.apart)?.to_vec();
            type_key(&mut s, &list.select)?;
            s.run_for(cfg.ms)?;
            let new = bytes(&s, &root, people.apart)?;
            let cost = (0..old.len() - 1)
                .step_by(2)
                .filter(|&i| {
                    u16::from_le_bytes([new[i], new[i + 1]]).checked_add(1)
                        == Some(u16::from_le_bytes([old[i], old[i + 1]]))
                })
                .collect::<Vec<_>>();
            let [off] = cost[..] else {
                return Err("ambiguous purchase price".into());
            };
            s.load(&profile)?;
            let proof = twin.number(
                &mut s,
                &people,
                &root.after(off as u32),
                list.price_patch,
                &list.price,
            )?;
            accepted.insert(format!("{name}_balance"), proof);
        }
        lists.insert(
            name.clone(),
            List {
                first: p.to_string(),
                bytes: 2,
                count: w.count,
                walk: w.read.to_string(),
                limit: w.limit.to_string(),
                loop_start: Place::new(&w.read.part, w.start as u32).to_string(),
                observed,
                evidence,
            },
        );
    }
    let schema = Schema {
        letters: letters.to_string(),
        reader,
        people,
        items,
        fields: accepted,
        lists,
    };
    put(game, "names.toml", &schema)
}
