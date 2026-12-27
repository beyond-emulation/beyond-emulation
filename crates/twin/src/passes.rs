use crate::{data, hidden, Result};
use game::{read, write, Game, With};
use machine::{sha256, FRAME_MS, RAM, VIDEO};
use serde::Deserialize;
use session::{Halt, Moment, Place, Script, Session, Step, ESP, SS};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const SETTLE: usize = 3;
const TOLD: usize = 6;
const UNDER_THE_STACK: usize = 512;
const TOGETHER: usize = 10;
const LEVER_FAULTS: [&str; 6] = ["unchanged", "late", "one", "neighbour", "leaks", "stays"];
const PACE_FAULTS: [&str; 4] = ["unchanged", "other", "short", "touched"];
const FULL_FAULTS: [&str; 2] = ["unchanged", "let go"];
const LET_GO_MS: u64 = 500;

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Effect {
    Levers,
    Pace,
}

#[derive(Deserialize)]
struct Kind {
    effect: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    wish: String,
    change: String,
    effect: Effect,
    route: String,
    #[serde(default)]
    at: String,
    #[serde(default)]
    values: Vec<String>,
    #[serde(default)]
    allow: Vec<String>,
    #[serde(default)]
    within: f64,
    case: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    route: Option<String>,
    from: String,
    #[serde(default)]
    setup: String,
    #[serde(default)]
    keys: String,
    #[serde(default)]
    instead: String,
    #[serde(default)]
    passes: String,
    #[serde(default)]
    ms: u64,
    #[serde(default)]
    count: usize,
    #[serde(default)]
    rate: f64,
    choose: Option<usize>,
    #[serde(default)]
    full: Vec<String>,
    #[serde(default)]
    own: String,
    #[serde(default)]
    with: Vec<String>,
    #[serde(default)]
    lookalike: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Original,
    Model(&'static str),
    Changed { on: bool, fault: &'static str },
}

#[derive(Clone, PartialEq)]
struct Seen([(&'static str, u64); 5]);

struct Pass {
    at: f64,
    memory: u64,
    picture: u64,
}

struct Check<'a> {
    game: &'a Game,
    card: &'a Card,
    at: Option<Place>,
}

pub fn applies(game: &Game, name: &str) -> bool {
    let kind = data::<Kind>(&game.path(&format!("cards/{name}.toml")));
    kind.is_ok_and(|kind| matches!(kind.effect.as_deref(), Some("levers" | "pace")))
}

fn mix(bytes: &[u8], mut sum: u64) -> u64 {
    let eights = bytes.chunks_exact(8);
    for byte in eights.remainder() {
        sum = (sum ^ *byte as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
    }
    eights.fold(sum, |sum, eight| (sum ^ u64::from_le_bytes(eight.try_into().unwrap())).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29))
}

fn frame(s: &Session) -> Seen {
    let (width, height, dots) = s.machine.picture();
    let picture = dots.iter().fold((width * 65_536 + height) as u64, |sum, dot| (sum ^ *dot as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29));
    let sound = s.sound().iter().fold(1, |sum: u64, sample| (sum ^ *sample as u16 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29));
    let registers = s.registers().iter().fold(1, |sum: u64, one| (sum ^ *one as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29));
    Seen([("memory", mix(s.machine.memory(RAM), 1)), ("picture memory", mix(s.machine.memory(VIDEO), 1)), ("picture", picture), ("sound", sound), ("registers", registers)])
}

fn listed(text: &str, values: usize) -> Result<Vec<Vec<Option<u16>>>> {
    let mut all = Vec::new();
    for item in text.split(',').map(str::trim).filter(|item| !item.is_empty()) {
        let (count, row) = item.split_once('*').unwrap_or(("1", item));
        let count: usize = count.trim().parse().map_err(|_| format!("{item} is no count"))?;
        let one = |word: &str| match word {
            "-" => Ok(None),
            number => number.parse::<i16>().map(|n| Some(n as u16)).map_err(|_| format!("{number} is no value")),
        };
        let row: Vec<Option<u16>> = row.split_whitespace().map(one).collect::<Result<_>>()?;
        if row.len() != values {
            return Err(format!("{item} has not {values} values"));
        }
        all.extend(std::iter::repeat_n(row, count));
    }
    Ok(all)
}

fn planted(mut rows: Vec<Vec<Option<u16>>>, fault: &str) -> Vec<Vec<Option<u16>>> {
    let busy: Vec<usize> = (0..rows.len()).filter(|&at| rows[at].iter().any(|v| v.is_some_and(|v| v != 0))).collect();
    let Some(&last) = busy.last() else { return rows };
    match fault {
        "late" => rows.rotate_right(1),
        "one" => rows[busy[busy.len() / 2]].iter_mut().flatten().for_each(|value| *value = value.wrapping_add(1)),
        "stays" => {
            let held = rows[last].clone();
            rows.iter_mut().skip(last + 1).for_each(|row| *row = held.clone());
        }
        _ => {}
    }
    rows
}

fn spots(before: &[u8], after: &[u8], s: &Session) -> String {
    let memory = s.machine.memory(RAM).len();
    let name = |at: usize| match at.checked_sub(memory) {
        Some(at) => format!("picture@{at:X}"),
        None => s.parts().place_of(at as u32).map_or(format!("@{at:X}"), |place| place.to_string()),
    };
    let apart = (0..before.len()).filter(|&at| before[at] != after[at]).take(TOLD);
    apart.map(|at| format!("{} {:02X} {:02X}", name(at), before[at], after[at])).collect::<Vec<_>>().join(", ")
}

fn fine(s: &Session) -> f64 {
    let regs = s.registers();
    regs[18] as f64 + regs[19] as f64 / s.machine.cycles().unwrap_or(1) as f64
}

impl Check<'_> {
    fn moment(&self, case: &Case) -> Result<Moment> {
        let route = case.route.as_ref().unwrap_or(&self.card.route);
        let mut s = self.game.start_with(&With { bare: case.with.is_empty(), ..With::default() })?;
        self.set(&mut s, case, false)?;
        s.run_up(60_000)?;
        let mut script = Script::new(&String::from_utf8_lossy(&read(&self.game.path(route))?))?;
        loop {
            match s.play(&mut script, None, None)? {
                Halt::Mark(mark) if mark == case.from => break,
                Halt::Mark(_) => {}
                _ => return Err(format!("{route} has no mark {}", case.from)),
            }
        }
        if !case.setup.is_empty() {
            s.play(&mut Script::new(&case.setup.replace(';', "\n"))?, None, None)?;
        }
        s.save()
    }

    fn set(&self, s: &mut Session, case: &Case, on: bool) -> Result<()> {
        for (name, _) in s.switches() {
            s.switch(&name, on && name == self.card.change)?;
        }
        case.with.iter().try_for_each(|name| s.switch(name, true))
    }

    fn session(&self, moment: &Moment, case: &Case, side: Side) -> Result<Session> {
        let bare = !matches!(side, Side::Changed { .. }) && case.with.is_empty();
        let mut s = self.game.load_with(moment, &With { bare, ..With::default() })?;
        s.probe(self.at.as_slice())?;
        Ok(s)
    }

    fn begin(&self, moment: &Moment, case: &Case, side: Side, choose: Option<usize>) -> Result<Session> {
        let mut s = self.session(moment, case, side)?;
        self.set(&mut s, case, matches!(side, Side::Changed { on: true, .. }))?;
        if let (Side::Changed { .. }, Some(which)) = (side, choose) {
            s.choose(&self.card.change, which)?;
        }
        Ok(s)
    }

    fn put(&self, s: &mut Session, row: &[Option<u16>], beside: usize) -> Result<()> {
        for (place, value) in self.card.values.iter().zip(row) {
            let place: Place = place.parse()?;
            let at = s.world().find(&place).ok_or(format!("{place} is not loaded"))?;
            if let Some(value) = value {
                s.world().set_word(at + beside, *value);
            }
        }
        Ok(())
    }

    fn frames(&self, moment: &Moment, case: &Case, side: Side, upto: usize) -> Result<(Vec<Seen>, Session)> {
        let mut s = self.begin(moment, case, side, case.choose)?;
        let (rows, given) = match side {
            Side::Model(fault) => {
                let keys = if fault == "leaks" { format!("{};{}", case.instead, case.keys) } else { case.instead.clone() };
                (planted(listed(&case.passes, self.card.values.len())?, fault), keys)
            }
            Side::Original | Side::Changed { .. } => (Vec::new(), case.keys.clone()),
        };
        let beside = if side == Side::Model("neighbour") { 2 } else { 0 };
        let mut script = Script::new(&given.replace(';', "\n"))?;
        let (mut seen, mut rows) = (Vec::new(), rows.into_iter().peekable());
        for number in 0..upto {
            if number == upto / 2 && upto as u64 * FRAME_MS == case.ms {
                let kept = Moment::from_bytes(&s.save()?.to_bytes())?;
                drop(s);
                s = self.session(&kept, case, side)?;
            }
            while script.step(&mut s)?.is_some() {}
            if let Some(row) = rows.next_if(|_| self.at.is_none()) {
                self.put(&mut s, &row, beside)?;
            }
            loop {
                match s.next()? {
                    Step::Frame => break,
                    Step::Before(_) => {
                        if let Some(row) = rows.next() {
                            self.put(&mut s, &row, beside)?;
                        }
                    }
                    Step::After(_) => {}
                }
            }
            seen.push(frame(&s));
        }
        if rows.len() > 0 && side == Side::Model("") && upto as u64 * FRAME_MS == case.ms {
            return Err(format!("{}: {} passes of the card are left over", case.name, rows.len()));
        }
        Ok((seen, s))
    }

    fn differs(&self, moment: &Moment, case: &Case, one: Side, other: Side) -> Result<Option<String>> {
        let count = (case.ms / FRAME_MS) as usize;
        let (a, first) = self.frames(moment, case, one, count)?;
        drop(first);
        let (b, second) = self.frames(moment, case, other, count)?;
        drop(second);
        let Some(at) = (0..count).find(|&at| a[at] != b[at]) else { return Ok(None) };
        let what: Vec<&str> = a[at].0.iter().zip(&b[at].0).filter(|(x, y)| x != y).map(|(x, _)| x.0).collect();
        let (_, s) = self.frames(moment, case, one, at + 1)?;
        let before = s.machine.memory(RAM).to_vec();
        drop(s);
        let (_, s) = self.frames(moment, case, other, at + 1)?;
        let after = s.machine.memory(RAM);
        Ok(Some(format!("at {} ms: {}; {}", at as u64 * FRAME_MS, what.join(", "), spots(&before, after, &s))))
    }

    fn reached(&self, moment: &Moment, case: &Case, side: Side) -> Result<Vec<i16>> {
        let mut s = self.begin(moment, case, side, case.choose)?;
        let keys = if matches!(side, Side::Changed { .. }) { &case.keys } else { &case.own };
        let mut script = Script::new(&keys.replace(';', "\n"))?;
        let (from, fault) = (s.clock(), if let Side::Changed { fault, .. } = side { fault } else { "" });
        while s.clock() < from + case.ms {
            while script.step(&mut s)?.is_some() {}
            if fault == "let go" && s.clock() == from + LET_GO_MS.min(case.ms / 2) {
                s.blur();
            }
            s.advance()?;
        }
        let value = |place: &String| {
            let at = s.world().find(&place.parse()?).ok_or(format!("{place} is not loaded"))?;
            Ok(s.world().word(at) as i16)
        };
        case.full.iter().map(value).collect()
    }

    fn falls_short(&self, moment: &Moment, case: &Case, fault: &'static str) -> Result<Option<String>> {
        let own = self.reached(moment, case, Side::Original)?;
        let ours = self.reached(moment, case, Side::Changed { on: fault != "unchanged", fault })?;
        if fault.is_empty() {
            println!("  the original's own keys held: {own:?}, ours held: {ours:?}");
        }
        Ok((own != ours || own.iter().all(|&value| value == 0)).then(|| format!("{own:?} by the original's own keys, {ours:?} by ours")))
    }

    fn passes(&self, moment: &Moment, case: &Case, side: Side, upto: usize, rooms: &[Range<usize>]) -> Result<(Vec<Pass>, Vec<u8>, Session)> {
        let fault = if let Side::Changed { fault, .. } = side { fault } else { "" };
        let choose = if fault == "other" { Some(case.choose.map_or(0, |which| which.saturating_sub(1))) } else { case.choose };
        let mut s = self.begin(moment, case, side, choose)?;
        let (mut all, mut last, count) = (Vec::new(), Vec::new(), case.count);
        let limit = s.clock() + 200 * count as u64;
        while all.len() < upto {
            if s.clock() > limit {
                return Err(format!("{}: only {} passes in {} s", case.name, all.len(), limit / 1000));
            }
            if all.len() == count / 2 && !s.mid_frame() && matches!(side, Side::Changed { .. }) {
                let kept = Moment::from_bytes(&s.save()?.to_bytes())?;
                drop(s);
                s = self.session(&kept, case, side)?;
            }
            if !matches!(s.next()?, Step::Before(_)) {
                continue;
            }
            if fault == "touched" && all.len() == count / 2 {
                let place: Place = self.card.values.first().ok_or("name one of the game's own numbers in values")?.parse()?;
                let at = s.world().find(&place).ok_or("not loaded")?;
                let value = s.world().word(at) + 1;
                s.world().set_word(at, value);
            }
            if fault == "short" && [count / 2, count / 2 + 2].contains(&all.len()) {
                s.switch(&self.card.change, all.len() != count / 2)?;
            }
            let mut ram = s.machine.memory(RAM).to_vec();
            for spot in &self.card.allow {
                let (place, bytes) = spot.split_once('/').ok_or("write PLACE/BYTES in allow")?;
                let bytes: usize = bytes.parse().map_err(|_| "write PLACE/BYTES in allow")?;
                let at = match place.strip_prefix('@') {
                    Some(at) => usize::from_str_radix(at, 16).map_err(|e| e.to_string())?,
                    None => s.world().find(&place.parse()?).ok_or(format!("{place} is not loaded"))?,
                };
                ram[at..at + bytes].fill(0);
            }
            for room in rooms {
                ram[room.clone()].fill(0);
            }
            let regs = s.registers();
            let stack = regs[SS] as usize * 16 + (regs[ESP] & 0xFFFF) as usize;
            ram[stack.saturating_sub(UNDER_THE_STACK)..stack].fill(0);
            all.push(Pass { at: fine(&s), memory: mix(&ram, 1), picture: mix(s.machine.memory(VIDEO), 1) });
            ram.extend(s.machine.memory(VIDEO));
            last = ram;
        }
        Ok((all, last, s))
    }

    fn off_pace(&self, moment: &Moment, case: &Case, fault: &'static str) -> Result<Option<String>> {
        let (_, _, own) = self.passes(moment, case, Side::Changed { on: true, fault: "" }, SETTLE + 2, &[])?;
        let rooms = own.rooms();
        drop(own);
        let (original, changed) = (Side::Original, Side::Changed { on: fault != "unchanged", fault });
        let (a, _, first) = self.passes(moment, case, original, case.count, &rooms)?;
        drop(first);
        let (b, _, second) = self.passes(moment, case, changed, case.count, &rooms)?;
        drop(second);
        if let Some(at) = (0..case.count).find(|&at| a[at].memory != b[at].memory || a[at].picture != b[at].picture) {
            let (_, before, first) = self.passes(moment, case, original, at + 1, &rooms)?;
            drop(first);
            let (_, after, s) = self.passes(moment, case, changed, at + 1, &rooms)?;
            return Ok(Some(format!("pass {at}: {}", spots(&before, &after, &s))));
        }
        let wanted = 1000. / case.rate;
        let apart: Vec<f64> = b.windows(2).skip(SETTLE).map(|two| two[1].at - two[0].at).collect();
        let (least, most) = apart.iter().fold((f64::MAX, f64::MIN), |(least, most), &one| (least.min(one), most.max(one)));
        println!("  {} passes {least:.2} to {most:.2} ms apart, wanted {wanted:.2} within {:.2}; the original {:.2} on the average", b.len(), self.card.within,
            (a[a.len() - 1].at - a[0].at) / (a.len() - 1) as f64);
        Ok((least < wanted - self.card.within || most > wanted + self.card.within).then(|| format!("passes {least:.2} to {most:.2} ms apart, wanted {wanted:.2}")))
    }

    fn holds(&self, case: &Case) -> Result<()> {
        let equal = |found: Option<String>, how: &str| match found {
            None => {
                println!("PASS {}: {how}", case.name);
                Ok(())
            }
            Some(why) => Err(format!("{}, {how}: {why}", case.name)),
        };
        let (moment, frames) = (self.moment(case)?, case.ms / FRAME_MS);
        if !case.full.is_empty() {
            return equal(self.falls_short(&moment, case, "")?, "held down it comes to what the original's own keys come to");
        }
        if frames > 0 {
            let off = self.differs(&moment, case, Side::Original, Side::Changed { on: false, fault: "" })?;
            equal(off, &format!("switched off, {frames} frames, saved and loaded in the middle, equal the original"))?;
        }
        if case.lookalike {
            let on = self.differs(&moment, case, Side::Original, Side::Changed { on: true, fault: "" })?;
            equal(on, &format!("switched on, {frames} frames equal the original: the wish does not cover it"))
        } else if self.card.effect == Effect::Levers {
            let on = self.differs(&moment, case, Side::Model(""), Side::Changed { on: true, fault: "" })?;
            equal(on, &format!("switched on, {frames} frames equal the original with these numbers put in by hand"))
        } else {
            equal(self.off_pace(&moment, case, "")?, &format!("{} passes, the game the same at each, saved and loaded in the middle", case.count))
        }
    }

    fn catches(&self, case: &Case) -> Result<()> {
        let moment = self.moment(case)?;
        let faults: &[&'static str] = match self.card.effect {
            _ if !case.full.is_empty() => &FULL_FAULTS,
            Effect::Levers => &LEVER_FAULTS,
            Effect::Pace => &PACE_FAULTS,
        };
        for &fault in faults {
            let found = match (self.card.effect, fault) {
                _ if !case.full.is_empty() => self.falls_short(&moment, case, fault)?,
                (Effect::Pace, _) => self.off_pace(&moment, case, fault)?,
                (_, "unchanged") => self.differs(&moment, case, Side::Model(""), Side::Changed { on: false, fault: "" })?,
                _ => self.differs(&moment, case, Side::Model(""), Side::Model(fault))?,
            };
            println!("CAUGHT {fault}: {}", found.ok_or(format!("{} does not notice the fault {fault}", case.name))?);
        }
        Ok(())
    }
}

fn side_by_side(game: &Game, name: &str, jobs: &[(usize, bool)]) -> Result<()> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (next, ended) = (AtomicUsize::new(0), Mutex::new(vec![None; jobs.len()]));
    let work = || {
        while let Some((at, (case, faults))) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|at| Some((at, *jobs.get(at)?))) {
            let part = ["--part", &case.to_string()].map(str::to_string);
            let done = hidden(&exe).arg("twin").arg(&game.folder).arg(name).args(part).args(faults.then_some("--faults")).output();
            let told = done.map_or_else(|e| (false, e.to_string()), |out| (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))));
            let mut ended = ended.lock().unwrap();
            ended[at] = Some(told);
        }
    };
    std::thread::scope(|threads| (0..TOGETHER.min(jobs.len())).for_each(|_| drop(threads.spawn(work))));
    let ended: Vec<(bool, String)> = ended.into_inner().unwrap().into_iter().flatten().collect();
    ended.iter().for_each(|(_, told)| print!("{told}"));
    let failed = jobs.len() - ended.iter().filter(|(good, _)| *good).count();
    if failed > 0 { Err(format!("{name}: {failed} of {} checks failed", jobs.len())) } else { Ok(()) }
}

pub fn run(game: &Game, name: &str, faults: bool, part: Option<usize>) -> Result<()> {
    let path = game.path(&format!("cards/{name}.toml"));
    let card: Card = data(&path)?;
    let of = |alike: bool| card.case.iter().filter(|case| case.lookalike == alike && case.full.is_empty()).count();
    if of(false) < 2 || of(true) == 0 || card.case[0].lookalike || card.wish.trim().is_empty() {
        return Err("a wish, two examples (one of them first) and a look-alike are required".into());
    }
    if card.case.iter().any(|case| case.ms % (2 * FRAME_MS) != 0 || (case.lookalike || card.effect == Effect::Levers) && case.ms < 100) {
        return Err("every case needs its ms, a whole number of frames in both halves".into());
    }
    if card.case[0].full.len() > 0 || card.case.iter().any(|case| case.full.is_empty() != case.own.is_empty()) {
        return Err("a case with full needs the original's own keys in own, and it is not the first".into());
    }
    if card.effect == Effect::Pace && card.case.iter().any(|case| !case.lookalike && (case.count < 20 || case.rate <= 0.)) {
        return Err("a pace needs its rate and at least 20 passes to count".into());
    }
    if let Some(part) = part {
        let check = Check { game, card: &card, at: (!card.at.is_empty()).then(|| card.at.parse()).transpose()? };
        let case = card.case.get(part).ok_or(format!("{name} has no case {part}"))?;
        return if faults { check.catches(case) } else { check.holds(case) };
    }
    let mut prints = include_str!("passes.rs").replace("\r\n", "\n");
    for file in std::iter::once(path).chain(std::iter::once(&card.route).chain(card.case.iter().flat_map(|case| &case.route)).map(|route| game.path(route))) {
        prints.push_str(&String::from_utf8_lossy(&read(&file)?).replace("\r\n", "\n"));
    }
    let (pin, held) = (sha256::hex(prints.as_bytes()), game.out.join(format!("twin/{name}.sha256")));
    let known = [held.clone(), game.path(&format!("cards/{name}.sha256"))].iter().any(|file| read(file).is_ok_and(|was| String::from_utf8_lossy(&was).trim() == pin));
    println!("{}\n{pin}{}", card.wish, if known { "" } else { ", a new card or check: its faults first" });
    let caught = |at: usize, case: &Case| (faults || !known) && (at == 0 || !case.full.is_empty());
    let mut jobs: Vec<(usize, bool)> = card.case.iter().enumerate().filter(|(at, case)| caught(*at, case)).map(|(at, _)| (at, true)).collect();
    jobs.extend((0..card.case.len()).map(|at| (at, false)));
    side_by_side(game, name, &jobs)?;
    write(&held, format!("{pin}\n").as_bytes())?;
    println!("PASS {name}");
    Ok(())
}
