use crate::listen::{play_on, Listener};
use crate::plant::Plant;
use crate::plays::{Driver, Play};
use crate::shadow::{differing, of_the_pointer, told_at, watched, Frame, Port, Told, Trace};
use crate::sound::{Player, Write, SAMPLE, TO_CARD};
use crate::screen::{Inks, Screen, LAST_ROW, MODE};
use crate::stage::{Latches, CHIP, CONTROL, GATE, INK, PLANES, VISIBLE, WORLD};
use crate::stated::Statement;
use crate::voice::{Stray, Voice, NAME, RUBBISH};
use game::Game;
use machine::{FRAME_MS, RAM, VIDEO};
use session::{Area, Event, Kind, Place, Session, Span, Step, What, CS, EIP};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::ops::RangeInclusive;
use std::rc::Rc;

const TOP: usize = WORLD - 16;
const GUARDED: [&str; 2] = ["picture@0/262144", "port@0/1024"];
const FLAG_BITS: [u8; 2] = [0xD5, 0x08];
const EXAMPLES: usize = 6;
const APART: usize = 45;
const ADDRESSES: [u16; 5] = [0x220, 0x222, 0x228, 0x388, 0x38A];
const SPOKEN: [u16; 9] = [0x42, CONTROL, GATE, 0x389, 0x38B, 0x221, 0x223, 0x229, 0x22C];
const MOST_UNLIKE: u64 = 40;
const CARD: RangeInclusive<u16> = 0x224..=TO_CARD;
const START: &str = "at the machine's start";
const WALL: [RangeInclusive<u32>; 6] = [0x40..=0x43, 0x61..=0x61, 0x220..=0x22F, 0x378..=0x37A, 0x388..=0x38B, 0x3B0..=0x3DF];

#[derive(Clone, Default)]
pub struct How {
    pub rubbish: bool,
    pub saves: Option<u64>,
    pub watch: Option<Span>,
    pub plant: Option<(usize, Plant)>,
}

#[derive(Default)]
pub struct Seen {
    pub frames: u64,
    pub calls: u64,
    pub stops: u64,
    pub saved: u64,
    pub saved_inside: u64,
    pub faults: BTreeMap<String, (u64, String)>,
    pub late: BTreeMap<String, u64>,
    pub handed: BTreeMap<String, u64>,
    pub touches: BTreeMap<String, u64>,
    pub others: BTreeMap<String, u64>,
    pub excused: BTreeMap<String, u64>,
    pub player_alone: (u64, String),
    pub quiet: u64,
    pub parted: Option<String>,
    pub reached: Option<bool>,
    pub watched: Vec<(u64, String)>,
    pub unlike_at: Option<u64>,
    pub origins: Vec<String>,
    pub edges: Vec<String>,
    pub strays: BTreeMap<String, Stray>,
    pub planted: Option<Plant>,
    pub pointer: BTreeMap<String, u64>,
    pub ticks: u64,
    pub begun: u64,
    pub searched: u64,
    pub unsettled: u64,
    pub looks: u64,
    pub named: u64,
    pub silent: u64,
}

struct State {
    memory: Vec<u8>,
    picture: Vec<u8>,
    colours: Vec<u8>,
}

struct Judge {
    expected: State,
    shown: Vec<u8>,
    latches: Latches,
    said: Latches,
    inks: Inks,
    heard: Vec<Port>,
    player: Player,
    alone: Listener,
    ours: VecDeque<i16>,
    theirs: VecDeque<i16>,
    samples: u64,
    apart: String,
    loud: (usize, usize),
    offset: i64,
    speed: u64,
    counts: HashMap<(u32, u8, u32, &'static str), (Event, u64)>,
    known: HashSet<(usize, u8)>,
    watch: Option<Span>,
    stacks: BTreeMap<u32, u32>,
    seen: Seen,
}

fn writes_of(port: &Port, to: &mut Vec<Write>) {
    let write = |port_to: u16, value: u8| Write { ms: port.ms, cycle: port.cycle, port: port_to, value };
    match port.mark {
        Some((said, value)) if said & 0xFF00 == CHIP => to.extend([write(port.port & !1, said as u8), write(port.port, value)]),
        Some((SAMPLE, value)) if port.port == TO_CARD => to.push(write(SAMPLE, value)),
        _ if [0x42, CONTROL, GATE].contains(&port.port) || CARD.contains(&port.port) => to.push(write(port.port, port.value)),
        _ => {}
    }
}

fn silent(until: &[Port]) -> Option<Port> {
    let (last, before) = until.split_last()?;
    let of_chip = last.port & 1 != 0 && (0x220..=0x229).chain(0x388..=0x38B).any(|port| port == last.port);
    if last.mark.is_some() || !of_chip {
        return None;
    }
    let register = before.iter().rev().find(|port| port.port == last.port & !1)?.value;
    Some(Port { mark: Some((CHIP | register as u16, last.value)), ..*last })
}

impl Judge {
    fn new(trace: &Trace, calls: &[Told], speed: u64) -> Judge {
        let mut stacks: BTreeMap<u32, u32> = BTreeMap::new();
        for told in calls {
            let top = stacks.entry(told.stack.0).or_default();
            *top = (*top).max(told.stack.1 + 16);
        }
        Judge {
            expected: State { memory: trace.start.clone(), picture: trace.picture.clone(), colours: trace.colours.clone() },
            shown: trace.colours.clone(),
            latches: Latches::default(),
            said: Latches::default(),
            inks: trace.inks,
            heard: Vec::new(),
            player: Player::new(speed as u32),
            alone: Listener::new(Player::new(speed as u32), speed, Some(1)),
            ours: VecDeque::new(),
            theirs: VecDeque::new(),
            samples: 0,
            apart: String::new(),
            loud: (0, 0),
            offset: 0,
            speed,
            counts: HashMap::new(),
            known: HashSet::new(),
            watch: None,
            stacks,
            seen: Seen::default(),
        }
    }

    fn hear(&mut self, session: &mut Session, outside: bool) -> Result<(), String> {
        let events = session.guarded()?;
        if events.is_empty() {
            return Ok(());
        }
        for event in &events {
            if let Some(told) = self.watch.as_ref().and_then(|span| watched(session, span, event, self.offset, self.speed)) {
                self.seen.watched.push(told);
            }
        }
        let started = !session.parts().loaded().is_empty();
        let asked = session.change::<Voice>(NAME).is_some_and(|voice| voice.asks_the_mouse());
        let ours: Vec<bool> = events
            .iter()
            .map(|event| match of_the_pointer(session, event, outside, asked) {
                Some(who) => {
                    *self.seen.pointer.entry(who).or_default() += (event.kind != Kind::Read) as u64;
                    true
                }
                None => session.who(event).is_some_and(|who| who.change.is_some()),
            })
            .collect();
        let voice = session.change_mut::<Voice>(NAME).ok_or("the voice is not there")?;
        let doing = if started { voice.doing() } else { START };
        for (event, _) in events.iter().zip(ours).filter(|one| !one.1) {
            let own = event.kind == Kind::Out && voice.wrote(event.by);
            if !own {
                let what = if event.area == Area::Picture { u32::MAX } else { event.at };
                self.counts.entry((event.by, event.kind as u8, what, doing)).or_insert((*event, 0)).1 += 1;
            }
            match (event.kind, event.area) {
                (Kind::Write, Area::Picture) => {
                    for n in 0..event.bytes {
                        if let Some(dot) = voice.hand.surface.get_mut((event.at + n) as usize) {
                            *dot = (event.value >> (8 * n)) as u8;
                        }
                    }
                }
                (Kind::Out, _) => self.out(event, voice, own),
                (Kind::In, _) => self.latches.looked(event.at),
                _ => {}
            }
        }
        Ok(())
    }

    fn out(&mut self, event: &Event, voice: &mut Voice, own: bool) {
        let time = (event.ms as i64 - self.offset) as u64 * self.speed + event.cycle as u64;
        if own {
            if let Some(wanted) = voice.check.sent.pop_front().filter(|&wanted| wanted != time) {
                *self.seen.late.entry(format!("our own port write {:+}", time as i64 - wanted as i64)).or_default() += 1;
            }
        }
        for n in 0..event.bytes.max(1) {
            let (port, value) = ((event.at + n) as u16, (event.value >> (8 * n)) as u8);
            let mark = self.latches.decode(port, value);
            if let Some(mark) = mark {
                voice.hand.chips.hear(mark);
                if let Some((at, colour)) = self.latches.colour(mark) {
                    voice.hand.colours[at..at + 3].copy_from_slice(&colour);
                }
            }
            self.heard.push(Port { time, ms: event.ms, cycle: event.cycle, port, value, mark });
        }
    }

    fn sound(&mut self, session: &Session, trace: &Trace, due: Vec<Port>, frame: &Frame) {
        let end_there = frame.time;
        let now = session.now();
        let first = self.loud;
        let recorded = trace.loud_until(&mut self.loud, now);
        let heard = self.alone.frame(&recorded, now, frame.time, frame.sound, frame.inside.as_ref());
        self.seen.begun += heard.begins.iter().filter(|one| one.1 != 1).count() as u64;
        self.seen.searched += heard.searched as u64;
        self.seen.unsettled += !heard.settled as u64;
        let alone = heard.samples;
        let looks = trace.asked[first.1..self.loud.1].iter();
        self.seen.looks += looks.len() as u64;
        let named = trace.loud[first.0..self.loud.0].iter().filter(|port| ADDRESSES.contains(&port.port)).map(|port| Write { ms: port.ms, cycle: port.cycle, port: port.port, value: port.value });
        let mut writes: Vec<Write> = looks.copied().chain(named).collect();
        self.seen.named += (writes.len() - (self.loud.1 - first.1)) as u64;
        let mut both = std::mem::take(&mut self.heard);
        both.extend(due);
        let silent: Vec<Port> = (first.0..self.loud.0).filter_map(|n| silent(&trace.loud[..=n])).collect();
        self.seen.silent += silent.len() as u64;
        both.extend(silent);
        both.sort_by_key(|port| port.time);
        for port in &both {
            if let Some((at, colour)) = port.mark.and_then(|mark| self.said.colour(mark)) {
                self.shown[at..at + 3].copy_from_slice(&colour);
            }
            if let Some((register, value)) = port.mark.filter(|mark| mark.0 & 0xFF00 == INK) {
                self.inks.hear(register as u8, value);
            }
            writes_of(port, &mut writes);
        }
        writes.sort_by_key(|one| (one.ms, one.cycle));
        let ours = play_on(&mut self.player, &writes, &heard.begins, now);
        if self.apart.is_empty() {
            let spoken = |ports: &[Port]| -> Vec<(u64, u16, u8)> { ports.iter().filter(|port| SPOKEN.contains(&port.port) && (port.port != TO_CARD || port.mark.is_some())).map(|port| (port.time, port.port, if port.port == GATE { port.value & 3 } else { port.value })).collect() };
            let (mine, those) = (spoken(&both), spoken(&trace.loud[first.0..self.loud.0]));
            let only = |these: &[(u64, u16, u8)], others: &[(u64, u16, u8)]| these.iter().filter(|one| !others.contains(one)).take(EXAMPLES).map(|one| format!("{:03X}={:02X} at {}", one.1, one.2, one.0 as i64 - frame.time as i64)).collect::<Vec<_>>().join(", ");
            if mine != those {
                self.apart = format!("at {now} ms, only in ours {}; only in the recorded run {}", only(&mine, &those), only(&those, &mine));
            }
        }
        if !heard.equal {
            self.seen.player_alone.0 += 1;
            if self.seen.player_alone.1.is_empty() {
                let differ: Vec<usize> = (0..alone.len().max(frame.samples.len())).filter(|&n| alone.get(n) != frame.samples.get(n)).collect();
                let some: Vec<String> = differ.iter().take(EXAMPLES * 2).map(|&n| format!("{n}: {:?}/{:?}", alone.get(n), frame.samples.get(n))).collect();
                let writes: Vec<String> = trace.loud[..self.loud.0].iter().rev().filter(|port| [0x42, 0x43, 0x61].contains(&port.port)).take(EXAMPLES * 4).map(|port| format!("{:03X}={:02X} at {:+} (ms {} cycle {})", port.port, port.value, port.time as i64 - frame.time as i64, port.ms, port.cycle)).collect();
                self.seen.player_alone.1 = format!("first at {now} ms, {} of {} samples ({} there): {}; the last writes to the speaker: {}", differ.len(), alone.len(), frame.samples.len(), some.join(" "), writes.join(", "));
            }
        }
        if ours.iter().all(|&one| one == 0) {
            self.seen.quiet += 1;
        }
        self.ours.extend(&ours);
        self.theirs.extend(&alone);
        let both_have = self.ours.len().min(self.theirs.len());
        let wrong = (0..both_have).find(|&n| self.ours[n] != self.theirs[n]);
        self.ours.drain(..both_have);
        self.theirs.drain(..both_have);
        self.samples += both_have as u64;
        let apart = self.ours.len().max(self.theirs.len());
        if apart > 0 {
            *self.seen.late.entry(format!("samples that fall into the next frame, {apart}")).or_default() += 1;
        }
        if wrong.is_some() || apart > APART {
            let end = session.machine.time().unwrap_or(0) as i64;
            let told = |ports: &[Port]| ports.iter().rev().take(EXAMPLES).map(|port| format!("{:03X}={:02X} at {:+}", port.port, port.value, port.time as i64 - end)).collect::<Vec<_>>().join(", ");
            let differ: Vec<usize> = (0..ours.len()).filter(|&n| alone.get(n) != Some(&ours[n])).collect();
            let some: Vec<String> = differ.iter().take(EXAMPLES).map(|&n| format!("{n}: {}/{}", ours[n], alone.get(n).copied().unwrap_or(0))).collect();
            let theirs = &trace.loud[first.0..self.loud.0];
            let text = || format!("first at {} ms, {} of {} samples: {}; the first writes that differ: {}; the last writes {}; in the recorded run {}, its end {:+}", session.now(), differ.len(), ours.len(), some.join(" "), self.apart, told(&both), told(theirs), end_there as i64 - end);
            self.seen.faults.entry("sound".to_string()).or_insert_with(|| (0, text())).0 += 1;
        }
    }

    fn fault(&mut self, kind: &str, text: impl FnOnce() -> String) {
        self.seen.faults.entry(kind.to_string()).or_insert_with(|| (0, text())).0 += 1;
    }

    fn excused(&self, at: usize, ours: u8, theirs: u8, loose: &HashSet<u32>) -> Option<&'static str> {
        let on_stack = self.stacks.iter().any(|(segment, top)| ((segment * 16) as usize..(segment * 16 + top) as usize).contains(&at));
        let rubbish = RUBBISH.contains(&ours);
        match (on_stack, rubbish) {
            (true, true) => Some("rubbish on the stack"),
            (true, false) if FLAG_BITS.iter().any(|bits| (ours ^ theirs) & !bits == 0) => Some("flags on the stack"),
            (false, true) if loose.contains(&(at as u32)) => Some("rubbish in a scratch byte"),
            _ => None,
        }
    }

    fn frame(&mut self, session: &mut Session, trace: &Trace, number: usize, how: &How, loose: &HashSet<u32>) -> Result<(), String> {
        self.hear(session, false)?;
        let Some(frame) = trace.frames.get(number) else { return Err("the recorded run has no frame left".to_string()) };
        let mut from = 0;
        for &(at, many) in &frame.spans {
            self.expected.memory[at as usize..(at + many) as usize].copy_from_slice(&frame.bytes[from..from + many as usize]);
            from += many as usize;
        }
        from = 0;
        for &(at, many) in &frame.dots {
            self.expected.picture[at as usize..(at + many) as usize].copy_from_slice(&frame.drawn[from..from + many as usize]);
            from += many as usize;
        }
        if !frame.colours.is_empty() {
            self.expected.colours.copy_from_slice(&frame.colours);
        }
        let time = session.machine.time().unwrap_or(0);
        if time != frame.time {
            *self.seen.late.entry(format!("a frame's end {:+}", time as i64 - frame.time as i64)).or_default() += 1;
        }
        let regs = session.registers();
        let spot = (regs[CS], regs[EIP] & 0xFFFF);
        let idle = session.change::<Voice>(NAME).is_some_and(|voice| voice.unsettled().is_empty());
        if spot != frame.spot && idle {
            *self.seen.late.entry("a frame that ends at another instruction".to_string()).or_default() += 1;
        }
        if spot != frame.spot && idle || time != frame.time {
            if self.seen.edges.len() < EXAMPLES * 3 {
                let voice = session.change::<Voice>(NAME).ok_or("the voice is not there")?;
                let edge = format!("frame {number} at {} ms: {:04X}:{:04X} for {:04X}:{:04X}, {:+} cycles, {}, {}", session.now(), spot.0, spot.1, frame.spot.0, frame.spot.1, time as i64 - frame.time as i64, voice.running(), voice.last_steps(frame.time));
                self.seen.edges.push(edge);
            }
        }
        let voice = session.change_mut::<Voice>(NAME).ok_or("the voice is not there")?;
        let (due, later): (Vec<Port>, Vec<Port>) = std::mem::take(&mut voice.check.due).into_iter().partition(|port| port.time <= frame.time);
        voice.check.due = later;
        self.sound(session, trace, due, frame);
        let voice = session.change::<Voice>(NAME).ok_or("the voice is not there")?;
        let unsettled = voice.unsettled();
        let mut unlike = Vec::new();
        let mut excused: BTreeMap<&'static str, u64> = BTreeMap::new();
        let ram = &session.machine.memory(RAM)[..TOP];
        if *ram != self.expected.memory[..TOP] {
            differing(&self.expected.memory[..TOP], ram, &mut |at| {
                if unsettled.iter().any(|low| (low.0..low.1).contains(&at)) {
                    return;
                }
                let (theirs, ours) = (self.expected.memory[at], ram[at]);
                if frame.either.contains(&(at as u32, ours)) {
                    return;
                }
                match self.excused(at, ours, theirs, loose).filter(|_| how.rubbish) {
                    Some(why) => *excused.entry(why).or_default() += 1,
                    None => unlike.push((at, ours, theirs)),
                }
            });
        }
        unlike.retain(|&(at, ours, _)| self.known.insert((at, ours)));
        for (why, many) in excused {
            let most = self.seen.excused.entry(why.to_string()).or_default();
            *most = (*most).max(many);
        }
        if !unlike.is_empty() {
            self.seen.unlike_at.get_or_insert(frame.time);
            let some: Vec<String> = unlike.iter().take(EXAMPLES).map(|&(at, ours, theirs)| format!("{} {ours:02X}/{theirs:02X}", told_at(session.parts(), at as u32))).collect();
            let text = format!("first at {} ms, {}: {} bytes: {}", session.now(), voice.running(), unlike.len(), some.join(" "));
            self.fault("memory", || text);
        }
        if voice.hand.surface[..PLANES] != self.expected.picture {
            let mut dots = Vec::new();
            differing(&self.expected.picture, &voice.hand.surface[..PLANES], &mut |at| dots.push(at));
            let some: Vec<String> = dots.iter().take(EXAMPLES).map(|&at| format!("{at:05X} {:02X}/{:02X}", voice.hand.surface[at], self.expected.picture[at])).collect();
            let due = voice.answer_due().map_or_else(String::new, |until| format!(", its request answered at {:+}", until as i64 - frame.time as i64));
            let text = format!("first at {} ms, {}: {} dots: {}{due}, {}", session.now(), voice.running(), dots.len(), some.join(" "), voice.last_steps(frame.time));
            self.fault("picture", || text);
        }
        if self.shown != self.expected.colours {
            let mut parts = Vec::new();
            differing(&self.expected.colours, &self.shown, &mut |at| parts.push(at));
            let some: Vec<String> = parts.iter().take(EXAMPLES).map(|&at| format!("{}.{} {}/{}", at / 3, at % 3, self.shown[at], self.expected.colours[at])).collect();
            let text = format!("first at {} ms, {}: {} colour parts: {}", session.now(), voice.running(), parts.len(), some.join(" "));
            self.fault("colours", || text);
        }
        if !Screen::of(self.expected.memory[MODE], self.expected.memory[LAST_ROW]).same_inks(&self.inks.table(), &frame.inks) {
            let text = format!("first at {} ms, {}: {:02X?} for {:02X?}", session.now(), voice.running(), self.inks.table(), frame.inks);
            self.fault("inks", || text);
        }
        self.seen.frames += 1;
        Ok(())
    }

    fn name_touches(&mut self, session: &Session) {
        for (&(_, _, what, doing), (event, many)) in &self.counts {
            let Some(who) = session.who(event) else { continue };
            let old = what == u32::MAX || WALL.iter().any(|ports| ports.contains(&what));
            let by_game = who.place.is_some() && who.service.is_none();
            let what = if what == u32::MAX { "picture memory".to_string() } else { format!("port {what:03X}") };
            if by_game && old {
                *self.seen.touches.entry(format!("{doing}: {} {what} by {who}", event.kind.word())).or_default() += many;
            } else {
                *self.seen.others.entry(if doing == START { doing.to_string() } else { format!("{doing}: {what} by {who}") }).or_default() += many;
            }
        }
    }
}

pub fn whole(game: &Game, play: &Play, statements: &Rc<Vec<Statement>>, trace: &Trace, calls: &Rc<Vec<Told>>, how: How) -> Result<Seen, String> {
    let mut session = play.open(game, true)?;
    let speed = session.machine.cycles().ok_or("this core tells no speed")? as u64;
    let only = GUARDED.iter().map(|span| span.parse()).chain(how.watch.iter().cloned().map(Ok)).collect::<Result<_, _>>()?;
    session.guard(Some(&What { kinds: "read,write,in,out".parse()?, only }))?;
    let mut voice = Voice::new(statements.clone(), speed);
    voice.check.calls = calls.clone();
    voice.check.ends = Rc::new(trace.frames.iter().map(|frame| frame.time).collect());
    voice.check.rubbish = how.rubbish;
    voice.check.plant = how.plant.clone();
    let most = if how.plant.is_some() { 0 } else { MOST_UNLIKE };
    voice.hand.surface.copy_from_slice(&session.machine.memory(VIDEO)[..VISIBLE]);
    play.under.iter().for_each(|&(at, value)| voice.hand.surface[at as usize] = value);
    voice.hand.colours = trace.colours.clone();
    voice.hand.chips.inks = trace.inks;
    session.add(Box::new(voice), true)?;
    let mut driver = Driver::again(&trace.acts, trace.end, play.pointer);
    let mut judge = Judge::new(trace, calls, speed);
    if let Some(kept) = &play.player {
        judge.player = Player::restore(kept)?;
        judge.alone = Listener::new(judge.player.clone(), speed, None);
    }
    judge.watch = how.watch.clone();
    let loose: HashSet<u32> = if how.rubbish { calls.iter().flat_map(|told| told.loose.iter().map(|one| one.0)).collect() } else { HashSet::new() };
    let entries: Vec<Place> = statements.iter().map(|statement| statement.place.clone()).collect();
    let mut probed: Option<Place> = None;
    session.probe(&entries)?;
    let mut number = 0;
    let tick = play.tick();
    loop {
        if !session.mid_frame() {
            if how.saves.is_some_and(|every| number > 0 && number as u64 % every == 0) {
                let inside = session.change::<Voice>(NAME).is_some_and(|voice| !voice.unsettled().is_empty());
                let moment = session.save()?;
                session.load(&moment)?;
                judge.seen.saved += 1;
                judge.seen.saved_inside += inside as u64;
            }
            if !driver.drive(&mut session)? {
                break;
            }
            judge.hear(&mut session, true)?;
            let stop = session.change::<Voice>(NAME).and_then(|voice| voice.stop().cloned());
            if stop != probed {
                session.probe(&entries.iter().cloned().chain(stop.clone()).collect::<Vec<_>>())?;
                probed = stop;
            }
            let ticks = session.registers()[18];
            judge.offset = session.machine.ms() as i64 - ticks as i64;
        }
        match session.next()? {
            Step::Frame => {
                judge.frame(&mut session, trace, number, &how, &loose)?;
                if let Some((tick, wanted)) = tick.zip(trace.frames[number].tick.as_ref()) {
                    judge.seen.ticks += tick.agree(wanted) as u64;
                }
                number += 1;
                let voice = session.change::<Voice>(NAME).ok_or("the voice is not there")?;
                if voice.check.parted.is_some() || judge.seen.faults.values().map(|one| one.0).sum::<u64>() > most || most == 0 && !voice.check.faults.is_empty() {
                    break;
                }
            }
            Step::Before(_) => judge.hear(&mut session, false)?,
            Step::After(_) => {}
        }
    }
    judge.name_touches(&session);
    let mut seen = judge.seen;
    seen.reached = play.reached(&session).or_else(|| play.ended(&session, false));
    let voice = session.change_mut::<Voice>(NAME).ok_or("the voice is not there")?;
    let check = std::mem::take(&mut voice.check);
    seen.planted = check.plant.map(|one| one.1);
    for (kind, (many, first)) in check.faults {
        seen.faults.insert(kind, (many, first));
    }
    for (what, many) in check.late {
        *seen.late.entry(what).or_default() += many;
    }
    (seen.calls, seen.stops, seen.handed, seen.parted, seen.origins, seen.strays) = (check.done, check.stops, check.handed, check.parted, check.origins, check.strays);
    Ok(seen)
}

pub fn player_after(play: &Play, trace: &Trace) -> Result<Vec<u8>, String> {
    let mut listener = match &play.player {
        Some(kept) => Listener::new(Player::restore(kept)?, trace.speed, None),
        None => Listener::new(Player::new(trace.speed as u32), trace.speed, Some(1)),
    };
    let mut loud = (0, 0);
    for (which, frame) in trace.frames.iter().enumerate() {
        let now = trace.from + (which as u64 + 1) * FRAME_MS;
        let writes = trace.loud_until(&mut loud, now);
        listener.frame(&writes, now, frame.time, frame.sound, frame.inside.as_ref());
    }
    Ok(listener.player.keep())
}

impl Seen {
    pub fn good(&self) -> bool {
        self.faults.is_empty() && self.player_alone.0 == 0 && self.parted.is_none() && self.reached != Some(false)
    }
}
