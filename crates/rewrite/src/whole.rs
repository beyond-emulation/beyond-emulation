use crate::alter::Rolls;
use crate::cpu::{in_planes, VIDEO as VIDEO_AT, WORLD};
use crate::half::{all_proven, kind, Half, HALF_WAY, KINDS};
use crate::live::{accepted, Later, Leak, Live};
use crate::mill::Program;
use crate::plant::{faults, Fault};
use crate::plays::{point, Play};
use crate::read;
use game::Game;
use machine::{FRAME_MS, VIDEO};
use session::{Change, Place, Script, Session, ESP, LINEAR, SS};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::time::Instant;

const PAGE: usize = 4096;
const PIECE: usize = 512;
pub const SILENT: &str = "  never ran in ";
const TRIES: usize = 8;
const AFTER: u64 = 20_000;
const SAVE_EACH: usize = 500;
const SWITCH_EACH: usize = 170;
const WAIT: usize = 3 * SWITCH_EACH;
const GRACE: u64 = 5 * FRAME_MS;

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    Plain,
    Planted,
    Saved,
    Off,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    On,
    Off,
    Jolted,
}

pub enum Planted {
    Fault(Program, Option<Later>),
    Leak(Leak),
}

struct Frame {
    changes: Vec<(u32, u8)>,
    picture: Vec<(usize, u64)>,
    sound: u64,
}

pub struct Journal {
    from: u64,
    start: Vec<u8>,
    frames: Vec<Frame>,
    end: Vec<u8>,
}

#[derive(Default)]
struct Shown {
    last: Vec<u8>,
}

impl Shown {
    fn changed(&mut self, now: &[u8]) -> Vec<(usize, u64)> {
        let all = self.last.len() != now.len();
        self.last.resize(now.len(), 0);
        let mut changed = Vec::new();
        for (which, (old, new)) in self.last.chunks_mut(PIECE).zip(now.chunks(PIECE)).enumerate() {
            if all || old != new {
                changed.push((which, print(new)));
                old.copy_from_slice(new);
            }
        }
        changed
    }
}

pub struct Beside {
    pub wrong: Option<String>,
    half: Vec<Half>,
    pub session: Session,
    ms: u64,
    most: usize,
    cut: usize,
    jolts: (usize, usize, usize),
    off: usize,
    leaked: Option<u64>,
}

fn mix(sum: u64, value: u64) -> u64 {
    (sum.rotate_left(5) ^ value).wrapping_mul(0x517C_C1B7_2722_0A95)
}

fn print(bytes: &[u8]) -> u64 {
    let (whole, rest) = bytes.as_chunks::<8>();
    let sum = whole.iter().fold(bytes.len() as u64, |sum, eight| mix(sum, u64::from_le_bytes(*eight)));
    rest.iter().fold(sum, |sum, &one| mix(sum, one as u64))
}

fn sound(session: &Session) -> u64 {
    session.sound().iter().fold(0, |sum, &one| mix(sum, one as u16 as u64))
}

fn each_frame(session: &mut Session, mut script: Option<Script>, ms: Option<u64>, each: &mut dyn FnMut(&mut Session) -> Result<bool, String>) -> Result<(), String> {
    let end = ms.map(|ms| session.now() + ms);
    loop {
        if end.is_some_and(|end| session.now() >= end) {
            return Ok(());
        }
        if let Some(script) = &mut script {
            if end.is_none() && script.done(session) {
                return Ok(());
            }
            if let Some(mark) = script.step(session)? {
                point(session, &mark);
            }
        }
        session.advance()?;
        if !each(session)? {
            return Ok(());
        }
    }
}

fn journal(game: &Game, play: &Play) -> Result<Journal, String> {
    let (mut session, script, ms) = play.untouched(game)?;
    let mut last = session.machine.ram()[..WORLD].to_vec();
    let mut journal = Journal { from: session.now(), start: last.clone(), frames: Vec::new(), end: Vec::new() };
    let mut shown = Shown::default();
    each_frame(&mut session, script, ms, &mut |session| {
        let ram = &session.machine.ram()[..WORLD];
        let mut changes = Vec::new();
        for (page, (old, new)) in last.chunks_exact_mut(PAGE).zip(ram.chunks_exact(PAGE)).enumerate() {
            if old != new {
                changes.extend(old.iter().zip(new).enumerate().filter(|(_, (old, new))| old != new).map(|(at, (_, new))| ((page * PAGE + at) as u32, *new)));
                old.copy_from_slice(new);
            }
        }
        journal.frames.push(Frame { changes, picture: shown.changed(session.machine.memory(VIDEO)), sound: sound(session) });
        Ok(true)
    })?;
    journal.end = session.machine.ram().to_vec();
    Ok(journal)
}

fn told(session: &Session, at: u32) -> String {
    match session.parts().place_of(at) {
        Some(place) => place.to_string(),
        None => format!("@{at:05X}"),
    }
}

fn apart(game: &Game, play: &Play, beside: &mut Session) -> Result<String, String> {
    let (end, ours) = (beside.now(), beside.machine.memory(VIDEO).to_vec());
    beside.park()?;
    let (mut session, script, ms) = play.untouched(game)?;
    each_frame(&mut session, script, ms, &mut |session| Ok(session.now() < end))?;
    let theirs = session.machine.memory(VIDEO);
    let all: Vec<String> = (0..theirs.len()).filter(|&at| ours[at] != theirs[at]).map(|at| format!("{at:05X} is {:02X}, in the original's {:02X}", ours[at], theirs[at])).collect();
    Ok(format!("{} bytes of the picture: {}", all.len(), all.iter().take(12).cloned().collect::<Vec<_>>().join("; ")))
}

pub fn beside(game: &Game, play: &Play, journal: &Journal, names: &[String], planted: Option<(&str, Planted)>, way: Way) -> Result<Beside, String> {
    let (mut session, script, ms) = play.open(game)?;
    for (name, _) in session.switches() {
        session.switch(&name, false)?;
    }
    let mut expected = journal.start.clone();
    if session.machine.ram()[..WORLD] != expected[..] {
        return Err("switched off, the game does not begin as the untouched one".to_string());
    }
    if way != Way::Off {
        names.iter().try_for_each(|name| session.switch(name, true))?;
    }
    let watched = planted.as_ref().map(|(name, _)| name.to_string());
    let (mut leak, mut leaked) = (None, None);
    if let Some((name, planted)) = planted {
        let live = session.change_mut::<Live>(name).ok_or("the routine to plant in is not offered")?;
        match planted {
            Planted::Fault(program, later) => {
                live.plant(program);
                live.later = later;
            }
            Planted::Leak(one) if way == Way::Off => leak = Some(one),
            Planted::Leak(one) => live.leak = Some(one),
        }
    }
    let mut odd: BTreeSet<u32> = BTreeSet::new();
    let (mut which, mut wrong, mut most, mut cut, mut enough) = (0, None, 0, 0, None);
    let mut half: Vec<Half> = Vec::new();
    let (mut jolts, mut off) = ((0, 0, 0), 0);
    let (mut shown, mut mine, mut theirs) = (Shown::default(), BTreeMap::new(), BTreeMap::new());
    let speed = session.machine.cycles().unwrap_or(1).max(1) as u64;
    let from = session.now();
    let mut gone_by = (way == Way::Off).then_some(0);
    let (mut on, mut due) = (way == Way::Jolted, SWITCH_EACH);
    each_frame(&mut session, script, ms, &mut |session| {
        let now = session.now();
        let Some(frame) = journal.frames.get(which) else {
            wrong = Some(format!("at {now} ms: this run is longer than the original's"));
            return Ok(false);
        };
        which += 1;
        if let Some(live) = watched.as_ref().and_then(|name| session.change::<Live>(name)).filter(|live| live.count.unequal > 0) {
            let first = *enough.get_or_insert(now);
            if live.count.calls > 0 && now >= first + AFTER {
                return Ok(false);
            }
        }
        frame.changes.iter().for_each(|&(at, value)| expected[at as usize] = value);
        let regs = session.registers();
        let (bottom, pointer) = (regs[SS] * 16, regs[ESP] & 0xFFFF);
        let dead = bottom + pointer.saturating_sub(PAGE as u32)..bottom + pointer;
        let all_off = gone_by.is_some_and(|by| now > by);
        let mut windows: Vec<Range<u32>> = (!all_off).then_some(dead).into_iter().collect();
        off += all_off as usize;
        let mut in_hand: BTreeSet<u32> = BTreeSet::new();
        let mut on_way: BTreeMap<(u32, u8, u8), (usize, u64)> = BTreeMap::new();
        let mut before: BTreeMap<u32, u8> = BTreeMap::new();
        for (whose, name) in names.iter().enumerate().filter(|_| !all_off) {
            if let Some(live) = session.change_mut::<Live>(name) {
                windows.append(&mut live.windows);
                let (began, steps) = live.hand;
                if began + steps / speed + FRAME_MS as u64 >= now {
                    in_hand.extend(live.in_hand.iter().map(|one| one.0));
                    on_way.extend(live.on_way.iter().map(|&one| (one, (whose, live.count.stretches))));
                    for one in &live.on_way {
                        before.entry(one.0).or_insert(one.1);
                    }
                }
            }
        }
        let rooms = if all_off { Vec::new() } else { session.rooms() };
        let ram = &session.machine.ram()[..WORLD];
        odd.retain(|&at| ram[at as usize] != expected[at as usize]);
        let mut found = None;
        for (page, (here, there)) in ram.chunks_exact(PAGE).zip(expected.chunks_exact(PAGE)).enumerate().filter(|(_, (here, there))| here != there) {
            for at in (0..PAGE).filter(|&at| here[at] != there[at]).map(|at| (page * PAGE + at) as u32) {
                let (mine, his) = (here[at as usize % PAGE], there[at as usize % PAGE]);
                if odd.contains(&at) || rooms.iter().any(|room| room.contains(&(at as usize))) {
                    continue;
                }
                if let Some(&(whose, stretch)) = on_way.get(&(at, his, mine)) {
                    half.push(Half { at, place: String::new(), now, whose, stretch, values: (mine, his), kind: kind(before[&at], his, mine) });
                    continue;
                }
                if windows.iter().any(|window| window.contains(&at)) {
                    odd.insert(at);
                } else {
                    found.get_or_insert((at, mine, his));
                }
            }
        }
        half.iter_mut().rev().take_while(|one| one.place.is_empty()).for_each(|one| one.place = told(session, one.at));
        most = most.max(odd.len());
        mine.extend(shown.changed(session.machine.memory(VIDEO)));
        theirs.extend(frame.picture.iter().copied());
        let drawing: BTreeSet<usize> = in_hand.iter().filter(|&&at| VIDEO_AT.contains(&(at as usize))).map(|&at| in_planes(at as usize) / PIECE).collect();
        let apart: Vec<usize> = mine.iter().filter(|(piece, value)| theirs.get(piece) != Some(value)).map(|(piece, _)| *piece).collect();
        cut += (!apart.is_empty()) as usize;
        let apart = apart.into_iter().find(|piece| !drawing.contains(piece));
        if let Some((at, here, there)) = found {
            wrong = Some(format!("at {now} ms: memory at {} is {here:02X}, in the original's run {there:02X}", told(session, at)));
        } else if let Some(piece) = apart {
            wrong = Some(format!("at {now} ms: the picture differs from byte {:05X} on", piece * PIECE));
        } else if sound(session) != frame.sound {
            wrong = Some(format!("at {now} ms: the sound differs"));
        }
        if way == Way::Jolted && which % SAVE_EACH == 0 {
            let moment = session.save()?;
            session.load(&moment)?;
            jolts.0 += 1;
        }
        let inside = rooms.iter().any(|room| room.contains(&(regs[LINEAR] as usize)));
        if way == Way::Jolted && which >= due && (!on || jolts.1 % 4 == 0 || which >= due + WAIT || inside) {
            (on, due) = (!on, which + SWITCH_EACH);
            let waiting = |session: &Session| watched.as_ref().and_then(|name| session.change::<Live>(name)).is_some_and(|live| live.leak.is_some());
            let before = waiting(session);
            names.iter().try_for_each(|name| session.switch(name, on))?;
            jolts.1 += 1;
            leaked = leaked.or((before && !waiting(session)).then_some(now));
            let hands = names.iter().filter_map(|name| session.change::<Live>(name)).map(|live| live.hand);
            let last = hands.map(|(began, steps)| (began + 2 * steps / speed + GRACE).max(now)).max();
            gone_by = if session.is_untouched() { Some(now) } else { last }.filter(|_| !on);
            if !on && inside {
                let moment = session.save()?;
                session.load(&moment)?;
                jolts.2 += 1;
            }
        }
        if let Some(one) = leak.take_if(|one: &mut Leak| now >= one.from) {
            let mut world = session.world();
            world.set_byte(one.at, !world.byte(one.at));
            leaked = Some(now);
        }
        if gone_by.is_some() && session.is_untouched() {
            gone_by = gone_by.min(Some(now));
        }
        Ok(wrong.is_none())
    })?;
    let stopped = enough.is_some_and(|first| session.now() >= first + AFTER);
    if wrong.is_none() && !stopped && which != journal.frames.len() {
        wrong = Some("this run is shorter than the original's".to_string());
    }
    if wrong.is_none() && !stopped {
        let (ram, end) = (session.machine.ram(), &journal.end);
        wrong = (WORLD..end.len()).find(|&at| ram[at] != end[at]).map(|at| format!("at the end: the memory above one megabyte differs at @{at:06X}"));
    }
    let ms = session.now() - from;
    Ok(Beside { wrong, half, session, ms, most, cut, jolts, off, leaked })
}

fn leaks(game: &Game, play: &Play, journal: &Journal, names: &[String], way: Way) -> Result<bool, String> {
    let mut rolls = Rolls::new(play.name.bytes().fold(journal.frames.len() as u64, |sum, one| sum * 31 % 0xFFFF_FFFB + one as u64));
    let (how, last) = if way == Way::Off { ("never switched on", 1) } else { ("switched off in mid-play", WAIT + 2 * SWITCH_EACH) };
    let frames = journal.frames.len().saturating_sub(last);
    if frames == 0 {
        println!("{}: {how}: this play is too short to plant in", play.name);
        return Ok(true);
    }
    for before in 0..TRIES {
        let leak = Leak { from: journal.from + rolls.below(frames) as u64 * FRAME_MS, at: rolls.below(WORLD) };
        let (at, Some(name)) = (leak.at, rolls.one(names)) else { break };
        let run = beside(game, play, journal, names, Some((name, Planted::Leak(leak))), way)?;
        let (Some(leaked), Some(wrong)) = (run.leaked, run.wrong) else { continue };
        let good = wrong.starts_with(&format!("at {} ms: ", leaked + FRAME_MS));
        let passed = if before > 0 { format!("; {before} drawn before it made no difference") } else { String::new() };
        println!("{}: planted: {name}, {how}, still writes one byte, @{at:05X} at {leaked} ms: {}{passed}", play.name, if good { "noticed in the very next frame" } else { "NOT noticed there" });
        println!("    {wrong}");
        return Ok(good);
    }
    println!("{}: planted: {how}, still writes one byte: NOT noticed, {TRIES} one after the other", play.name);
    Ok(false)
}

fn never_on(game: &Game, play: &Play, journal: &Journal, names: &[String]) -> Result<bool, String> {
    let run = beside(game, play, journal, names, None, Way::Off)?;
    let (all, seconds) = (run.session.switches().len(), run.ms / 1000);
    match &run.wrong {
        None => println!("{}: never switched on, all {all} changes of the game there: EQUAL to the untouched game over {seconds} s, every byte at every one of {} frames, picture and sound", play.name, run.off),
        Some(wrong) => println!("{}: never switched on: DIFFERS from the untouched game {wrong}", play.name),
    }
    Ok(run.wrong.is_none() && run.off == journal.frames.len())
}

fn noticed(game: &Game, play: &Play, journal: &Journal, live: &Live, name: &String, text: &str) -> Result<bool, String> {
    let faults = faults(&read::routine(text)?);
    let mut rolls = Rolls::new(live.place.at as u64);
    let mut lines: Option<BTreeSet<usize>> = None;
    let clock = Instant::now();
    for before in 0..TRIES {
        let these: Vec<&Fault> = faults.iter().filter(|fault| lines.as_ref().is_none_or(|lines| lines.contains(&fault.line))).collect();
        let Some(&fault) = rolls.one(&these) else { break };
        let run = beside(game, play, journal, std::slice::from_ref(name), Some((name, Planted::Fault(Program::new(fault.routine.clone()), None))), Way::On)?;
        let Some(ours) = run.session.change::<Live>(name) else { break };
        let (calls, unlike) = (ours.count.calls, ours.count.unequal);
        let how = match (&run.wrong, unlike, calls) {
            (_, _, 0) => {
                println!("{}: {name} ({}) is never called here, no fault planted", play.name, live.place);
                return Ok(true);
            }
            (Some(_), ..) => "noticed by the play itself",
            (None, 1.., _) => "noticed only by the comparison at each call",
            _ => {
                lines = Some(ours.ran());
                continue;
            }
        };
        let passed = if before > 0 { format!("; {before} drawn before it made no difference in this play") } else { String::new() };
        println!("{}: planted in {name} ({}, line {}: {}): {how}, {} s of play, {calls} calls, {unlike} stretches unlike, {:.0} s{passed}", play.name, live.place, fault.line, fault.what, run.ms / 1000, clock.elapsed().as_secs_f64());
        if let Some(wrong) = run.wrong {
            println!("  {wrong}");
        }
        return Ok(true);
    }
    println!("{}: planted in {name} ({}): NOT noticed, {TRIES} faults one after the other", play.name, live.place);
    Ok(false)
}

pub fn live(game: &Game, places: &[Place], play: &Play, how: How, lines: bool) -> Result<bool, String> {
    let (planted, saved) = (how == How::Planted, how == How::Saved);
    let all: Vec<(Live, String, bool)> = accepted(game)?.into_iter().filter(|one| places.is_empty() || places.contains(&one.0.place)).collect();
    if all.is_empty() {
        return Err("no accepted routine is named".to_string());
    }
    let names: Vec<String> = all.iter().map(|one| one.0.name().to_string()).collect();
    let clock = Instant::now();
    let journal = journal(game, play)?;
    let spent = clock.elapsed().as_secs_f64();
    if planted {
        let mut good = true;
        for (which, (live, text, _)) in all.iter().enumerate() {
            good &= noticed(game, play, &journal, live, &names[which], text)?;
        }
        return Ok(good);
    }
    if how == How::Off {
        return Ok(never_on(game, play, &journal, &names)? & leaks(game, play, &journal, &names, Way::Off)?);
    }
    let clock = Instant::now();
    let Beside { wrong, half, mut session, ms, most, cut, jolts, off, .. } = beside(game, play, &journal, &names, None, if saved { Way::Jolted } else { Way::On })?;
    if wrong.as_ref().is_some_and(|wrong| wrong.contains("picture")) {
        println!("{}: {}", play.name, apart(game, play, &mut session)?);
        for name in &names {
            if let Some(live) = session.change::<Live>(name) {
                println!("  {name}: last stretch began at {} ms, {} steps, {} bytes in hand", live.hand.0, live.hand.1, live.in_hand.len());
            }
        }
    }
    println!("{}: {} s of play, {} frames of the original's run in {spent:.0} s, ours beside it in {:.0} s", play.name, ms / 1000, journal.frames.len(), clock.elapsed().as_secs_f64());
    let mut counts = BTreeMap::new();
    for name in &names {
        if let Some(live) = session.change::<Live>(name) {
            counts.insert(live.place.to_string(), (name, live.count.clone()));
            if lines && live.count.calls > 0 {
                println!("{SILENT}{}:{}", live.place, live.silent().iter().map(|line| format!(" {line}")).collect::<String>());
            }
        }
    }
    if saved {
        println!("  the moment saved and loaded {} times, the routines switched off or on {} times on the way, {} times off while the machine was in our own room, saved and loaded there", jolts.0 + jolts.2, jolts.1, jolts.2);
        println!("  {off} frames with all of them off: nothing excused there, no byte may begin to differ from the untouched game");
    }
    let mut unlike = 0;
    for (place, (name, count)) in &counts {
        unlike += count.unequal;
        let state = if count.calls == 0 { "never called: untested in this play".to_string() } else { format!("{} calls held, {} stretches, {} steps, {} unlike the original, {} left to it", count.calls, count.stretches, count.steps, count.unequal, count.left) };
        println!("  {place} {name}: {state}");
        if !count.first.is_empty() {
            println!("    first: {}", count.first);
        }
    }
    let mut places: BTreeMap<(usize, &str), u64> = BTreeMap::new();
    half.iter().for_each(|one| *places.entry((one.kind, &one.place)).or_default() += 1);
    for ((kind, place), times) in &places {
        println!("{HALF_WAY}{}: {place} {times} times", KINDS[*kind]);
    }
    for one in half.iter().filter(|one| one.kind > 0) {
        println!("    at {} ms {} is {:02X}, in the original's run still {:02X}: {}, its stretch {}", one.now, one.place, one.values.0, one.values.1, names[one.whose], one.stretch);
    }
    drop(session);
    let texts: Vec<&str> = all.iter().map(|one| one.1.as_str()).collect();
    let proven = match saved {
        true => leaks(game, play, &journal, &names, Way::Jolted)?,
        false => all_proven(game, play, &journal, &names, &texts, &half)?,
    };
    match &wrong {
        None => println!("  EQUAL to the end: memory, picture and sound at every frame; at most {most} bytes of dead stack differed, {cut} frames fell into the middle of a drawing"),
        Some(wrong) => println!("  DIFFERS {wrong}"),
    }
    Ok(wrong.is_none() && unlike == 0 && proven)
}
