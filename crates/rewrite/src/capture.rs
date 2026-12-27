use crate::body::text;
use crate::calls::{leg, Bank, Bytes, Call, Leg, Reply, Site};
use crate::cpu::{in_planes, stack, Border, Code, Ears, Field, ARITHMETIC, INTERRUPTS, KEPT, VIDEO, WORLD};
use crate::meter::Meter;
use machine::VIDEO as VIDEO_AREA;
use session::{Moment, Place, Regs, Script, Session, Step, EIP, ESP, FLAGS, LINEAR, SS};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

const MOST_KEPT: usize = 320;
const MOST_DRAWN: usize = 80;
const MOST_LEGS: usize = 400;
const MOST_SAME: u32 = 3;
const MOST_LOOKS: u64 = 60_000;
const LONGEST: u64 = 20_000_000;
const WINDOW: u32 = 160;
const BIOS_MODE: usize = 0x449;
const LINEAR_MODE: u8 = 0x13;
const PATIENCE: u64 = 60_000;

pub struct Wanted {
    pub bank: Bank,
    pub code: Code,
    keys: HashMap<u64, u32>,
    learned: HashSet<u32>,
    pub quiet: bool,
    pub meant: Vec<(u32, u32)>,
    drawn: usize,
    ears: Option<Ears>,
    pub first: Option<Moment>,
}

enum Waiting {
    Border(Leg),
    Reply { site: u32, regs: Regs, sure: bool },
}

struct Under {
    which: usize,
    draws: bool,
    base: u32,
    call: Call,
    waiting: Waiting,
    since: u64,
    at: i64,
}

pub struct Capture<'a> {
    pub session: &'a mut Session,
    pub wanted: &'a mut Vec<Wanted>,
    ram: Vec<u8>,
    under: Option<Under>,
    meter: Option<Meter>,
    window: Option<(usize, u32)>,
    play: String,
}

impl Wanted {
    pub fn new(bank: Bank) -> Wanted {
        Wanted { bank, code: Code::new(Vec::new()), keys: HashMap::new(), learned: HashSet::new(), quiet: false, meant: Vec::new(), drawn: 0, ears: Some(Ears::default()), first: None }
    }

    fn meant(&self, site: u32, length: u32) -> (u32, bool) {
        if let Some(told) = self.meant.iter().find(|told| told.0 == site) {
            return (told.1, true);
        }
        match self.bank.sites.get(&site) {
            Some(known) if known.known => (known.after, true),
            _ => (site + length, false),
        }
    }
}

pub fn copy_world(session: &mut Session, to: &mut [u8]) {
    to.copy_from_slice(&session.machine.ram()[..WORLD]);
    if to[BIOS_MODE] & 0x7F == LINEAR_MODE {
        let shown = session.machine.memory(VIDEO_AREA);
        (VIDEO.start..VIDEO.start + 0x1_0000).for_each(|at| to[at] = shown.get(in_planes(at)).copied().unwrap_or(0));
    }
}

impl<'a> Capture<'a> {
    pub fn new(session: &'a mut Session, wanted: &'a mut Vec<Wanted>, play: &str) -> Result<Capture<'a>, String> {
        let mut capture = Capture { session, wanted, ram: vec![0; WORLD], under: None, meter: Meter::new(), window: None, play: play.to_string() };
        capture.probe()?;
        Ok(capture)
    }

    fn probe(&mut self) -> Result<(), String> {
        let mut places: HashSet<Place> = HashSet::new();
        for (which, wanted) in self.wanted.iter().enumerate() {
            let part = &wanted.bank.place.part;
            if !wanted.quiet {
                places.insert(wanted.bank.place.clone());
            }
            for (&at, site) in &wanted.bank.sites {
                places.insert(Place::new(part, at));
                places.insert(Place::new(part, site.after));
            }
            if let Some((_, from)) = self.window.filter(|window| window.0 == which) {
                places.extend((from..from + WINDOW).map(|at| Place::new(part, at)));
            }
        }
        let places: Vec<Place> = places.into_iter().collect();
        self.session.probe(&places)
    }

    pub fn play(&mut self, mut script: Option<Script>, ms: Option<u64>) -> Result<(), String> {
        let end = ms.map(|ms| self.session.now() + ms);
        loop {
            if !self.session.mid_frame() {
                if end.is_some_and(|end| self.session.now() >= end) {
                    break;
                }
                if let Some(script) = &mut script {
                    if end.is_none() && script.done(self.session) {
                        break;
                    }
                    script.step(self.session)?;
                }
            }
            match self.session.next()? {
                Step::Before(_) => self.stop()?,
                Step::After(_) | Step::Frame => {}
            }
        }
        self.under = None;
        self.session.probe(&[])
    }

    fn stop(&mut self) -> Result<(), String> {
        let regs = self.session.registers();
        let at = regs[LINEAR];
        for _ in 0..1000 {
            let Some(under) = &self.under else { break };
            if self.session.now() > under.since + PATIENCE {
                let which = under.which;
                self.wanted[which].bank.note("a call was given up, a service did not come back within a minute");
                self.under = None;
                break;
            }
            let same = |other: &Regs| other[SS] == regs[SS];
            let again = match &under.waiting {
                Waiting::Border(leg) if at == under.base + leg.site && same(&leg.regs) && regs[ESP] == leg.regs[ESP] => self.border(&regs)?,
                Waiting::Reply { site, regs: asked, sure } if same(asked) => {
                    let raised = regs[ESP].wrapping_sub(asked[ESP]) & 0xFFFF;
                    let there = at.wrapping_sub(under.base);
                    let after = self.wanted[under.which].bank.sites.get(site).map_or(0, |site| site.after);
                    let fits = if *sure { there == after } else { (after..after + WINDOW).contains(&there) };
                    match fits && raised <= 64 {
                        true => self.reply(&regs, there)?,
                        false => false,
                    }
                }
                _ => false,
            };
            if !again {
                break;
            }
        }
        for which in 0..self.wanted.len() {
            let wanted = &self.wanted[which];
            if wanted.quiet || self.session.parts().linear(&wanted.bank.place) != Some(at) {
                continue;
            }
            let left = |under: &Under| matches!(under.waiting, Waiting::Reply { .. }) && under.call.regs[SS] == regs[SS] && regs[ESP] >= under.call.regs[ESP];
            if self.under.as_ref().is_some_and(left) {
                self.drop_call("a call was left without its end")?;
            }
            self.entry(which, &regs)?;
        }
        Ok(())
    }

    fn entry(&mut self, which: usize, regs: &Regs) -> Result<(), String> {
        let wanted = &mut self.wanted[which];
        wanted.bank.seen += 1;
        if wanted.bank.seen >= MOST_LOOKS && wanted.bank.captured.len() >= MOST_KEPT / 4 {
            wanted.quiet = true;
            return self.probe();
        }
        if self.under.is_some() || wanted.bank.captured.len() >= MOST_KEPT + MOST_DRAWN {
            return Ok(());
        }
        let base = regs[LINEAR] - wanted.bank.place.at;
        let mut hasher = DefaultHasher::new();
        let draws = {
            let mut field = Field::new(&mut self.session.machine.ram()[..WORLD]);
            let mut ears = wanted.ears.take().unwrap_or_default();
            ears.clear();
            field.ears = Some(ears);
            let mut later = *regs;
            let way = wanted.code.run(&mut later, &mut field, LONGEST);
            field.undo(0);
            let ears = field.ears.take().unwrap_or_default();
            KEPT.iter().for_each(|&which| regs[which].hash(&mut hasher));
            for read in &ears.reads {
                read.hash(&mut hasher);
                field.ram.get(read.at as usize..read.at as usize + read.bytes as usize).hash(&mut hasher);
            }
            wanted.ears = Some(ears);
            if let Err(why) = way {
                wanted.bank.note(&format!("a call was left out: {why}"));
                return Ok(());
            }
            field.saw_video || !field.drawn.is_empty()
        };
        let (kept, most) = if draws { (wanted.drawn, MOST_DRAWN) } else { (wanted.bank.captured.len() - wanted.drawn, MOST_KEPT) };
        if kept >= most {
            return Ok(());
        }
        let same = wanted.keys.entry(hasher.finish()).or_insert(0);
        *same += 1;
        let single = wanted.bank.sites.values().all(|site| site.border == Border::Return);
        if *same > if single { 1 } else { MOST_SAME } {
            return Ok(());
        }
        if wanted.first.is_none() {
            wanted.first = Some(self.session.save()?);
        }
        copy_world(self.session, &mut self.ram);
        let last = wanted.bank.images.last().cloned().unwrap_or_default();
        let image = wanted.bank.pages.take(&self.ram, &last);
        wanted.bank.images.push(image);
        let call = Call { from: format!("{} at {} ms", self.play, self.session.now()), image: wanted.bank.images.len() - 1, patches: Vec::new(), regs: *regs, legs: Vec::new(), replies: Vec::new() };
        let mut now = *regs;
        let leg = leg(&mut wanted.code, base, &mut now, &mut Field::new(&mut self.ram), LONGEST)?;
        let at = self.meter.as_ref().map_or(0, Meter::now);
        self.under = Some(Under { which, draws, base, call, waiting: Waiting::Border(leg.clone()), since: self.session.now(), at });
        self.expect(which, &leg)?;
        if leg.count == 0 {
            self.border(regs)?;
        }
        Ok(())
    }

    fn expect(&mut self, which: usize, leg: &Leg) -> Result<(), String> {
        let wanted = &mut self.wanted[which];
        if wanted.bank.sites.contains_key(&leg.site) {
            return Ok(());
        }
        let known = wanted.code.at(&self.ram, &leg.regs)?;
        let ins = wanted.code.known(known).ins;
        let (after, sure) = wanted.meant(leg.site, ins.len() as u32);
        wanted.bank.sites.insert(leg.site, Site { border: leg.border, after, next: leg.site + ins.len() as u32, text: text(&ins), asked: 0, known: sure });
        self.probe()
    }

    fn drop_call(&mut self, why: &str) -> Result<bool, String> {
        if let Some(under) = self.under.take() {
            self.wanted[under.which].bank.note(why);
        }
        Ok(false)
    }

    fn border(&mut self, regs: &Regs) -> Result<bool, String> {
        let Some(under) = &mut self.under else { return Ok(false) };
        let wanted = &mut self.wanted[under.which];
        let Waiting::Border(leg) = &under.waiting else { return Ok(false) };
        let mut leg = leg.clone();
        let read = {
            let mut field = Field::new(&mut self.ram);
            wanted.code.flags_read(regs, &mut field)
        };
        *wanted.bank.flags.entry(leg.site).or_insert(0) |= read;
        let ram = self.session.machine.ram();
        let wrong_register = KEPT.iter().find(|&&which| regs[which] != leg.regs[which]);
        let wrong_flags = (regs[FLAGS] ^ leg.regs[FLAGS]) & read & ARITHMETIC;
        let mut wrong_byte = leg.changes.iter().find(|&&(at, value)| !VIDEO.contains(&(at as usize)) && ram[at as usize] != value);
        if ram[BIOS_MODE] & 0x7F == LINEAR_MODE && wrong_byte.is_none() {
            let shown = self.session.machine.memory(VIDEO_AREA);
            wrong_byte = leg.changes.iter().find(|&&(at, value)| (VIDEO.start..VIDEO.start + 0x1_0000).contains(&(at as usize)) && shown.get(in_planes(at as usize)) != Some(&value));
        }
        let spent = self.meter.as_ref().map_or(0, Meter::now) - under.at;
        let interrupted = spent != leg.count as i64;
        if interrupted {
            wanted.bank.note(if spent > leg.count as i64 { "a stretch in which an interrupt came or the count of steps was too low" } else { "a stretch in which the count of steps was too high" });
        } else {
            wanted.bank.note("a stretch as long as the core took");
        }
        if wrong_register.is_some() || wrong_flags != 0 || wrong_byte.is_some() {
            let what = format!(
                "the core left something else than our reading of the code at {:04X}: register {wrong_register:?}, flags {wrong_flags:X}, memory {wrong_byte:X?}, interrupted {interrupted}",
                leg.site
            );
            return self.drop_call(if interrupted { "a call was left out, an interrupt changed what it worked on" } else { &what });
        }
        leg.regs[FLAGS] = regs[FLAGS];
        let (site, border) = (leg.site, leg.border);
        under.call.legs.push(leg);
        if let Some(known) = wanted.bank.sites.get_mut(&site) {
            known.asked += 1;
        }
        if matches!(border, Border::Return | Border::Away) {
            let call = self.under.take().map(|under| (under.which, under.draws, under.call));
            if let Some((which, draws, call)) = call {
                self.wanted[which].drawn += draws as usize;
                if border == Border::Return {
                    let back = self.back(regs);
                    let ahead = self.wanted[which].code.flags_ahead(&self.ram, &back);
                    *self.wanted[which].bank.flags.entry(site).or_insert(0) |= ahead;
                }
                self.wanted[which].bank.captured.push(call);
            }
            return Ok(false);
        }
        let sure = wanted.bank.sites.get(&site).is_some_and(|site| site.known);
        under.waiting = Waiting::Reply { site, regs: *regs, sure };
        if !sure && matches!(border, Border::Call | Border::Interrupt) {
            let from = wanted.bank.sites[&site].after;
            self.window = Some((under.which, from));
            self.probe()?;
        }
        Ok(false)
    }

    fn back(&self, regs: &Regs) -> Regs {
        let mut back = *regs;
        let at = stack(regs);
        back[EIP] = self.ram[at] as u32 | (self.ram[at + 1] as u32) << 8;
        back
    }

    fn reply(&mut self, regs: &Regs, there: u32) -> Result<bool, String> {
        let Some(under) = &mut self.under else { return Ok(false) };
        let which = under.which;
        let Waiting::Reply { site, regs: asked, sure } = &under.waiting else { return Ok(false) };
        let (site, asked, sure) = (*site, *asked, *sure);
        let mut now = std::mem::take(&mut self.ram);
        let before = now.clone();
        copy_world(self.session, &mut now);
        let mut memory: Bytes = Vec::new();
        for (page, (old, new)) in before.chunks_exact(256).zip(now.chunks_exact(256)).enumerate() {
            if old != new {
                memory.extend(old.iter().zip(new).enumerate().filter(|(_, (old, new))| old != new).map(|(one, (_, new))| ((page * 256 + one) as u32, *new)));
            }
        }
        self.ram = now;
        under.call.replies.push(Reply::between(&asked, regs, site, memory));
        let wanted = &mut self.wanted[which];
        if !sure {
            if let Some(known) = wanted.bank.sites.get_mut(&site) {
                (known.after, known.known) = (there, true);
            }
            wanted.learned.insert(there);
        }
        if under.call.legs.len() >= MOST_LEGS {
            wanted.bank.note("a call was cut after its first 400 services");
            wanted.bank.captured.extend(self.under.take().map(|under| under.call));
            return Ok(false);
        }
        let mut next = *regs;
        let leg = leg(&mut wanted.code, under.base, &mut next, &mut Field::new(&mut self.ram), LONGEST);
        under.at = self.meter.as_ref().map_or(0, Meter::now);
        let leg = match leg {
            Ok(leg) => leg,
            Err(why) => return self.drop_call(&format!("a call was left out: {why}")),
        };
        under.waiting = Waiting::Border(leg.clone());
        if !sure {
            self.window = None;
            self.probe()?;
        }
        self.expect(which, &leg)?;
        Ok(leg.count == 0)
    }
}

pub fn quiet(regs: &Regs) -> Regs {
    let mut quiet = *regs;
    quiet[FLAGS] &= !INTERRUPTS;
    quiet
}
