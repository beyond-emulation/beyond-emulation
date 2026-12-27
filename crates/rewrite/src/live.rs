use crate::accept;
use crate::calls::Bytes;
use crate::cpu::{here, Border, Code, Field, ARITHMETIC, VIDEO, WORLD};
use crate::judge::unlike;
use crate::mill::{Act, Need, Program};
use crate::oncore::BIOS_MODE;
use crate::read;
use game::{Game, Offered};
use session::{Change, Place, Put, Regs, Take, World, CS, DS, ECX, EIP, ES, ESP, FLAGS, FS, GS, LINEAR, SS};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use toml::Table;

const BURN: [u8; 6] = [0x67, 0xE2, 0xFD, 0x66, 0x59, 0xCB];
const TAKE_COUNT: u32 = 3;
const GO: u32 = 5;
const PENCIL: usize = 16;
const LEAST_STACK: u32 = 64;
const ROOM: usize = 1024;
const SEGMENTS: [(usize, &[u8]); 5] = [(DS, &[]), (ES, &[0x26]), (SS, &[0x36]), (FS, &[0x64]), (GS, &[0x65])];
const TO_PICTURE: [u8; 5] = [0x1E, 0x68, 0x00, 0xA0, 0x1F];
const AND_BACK: u8 = 0x1F;
const LONGEST: u64 = 20_000_000;
const LIMIT: u64 = 400_000_000;
const A_WHILE: u64 = 1_000_000;
const DEEPEST: usize = 64;
const BELOW: u32 = 1024;
const MOST_WINDOWS: usize = 4096;
const CALLED: usize = usize::MAX;
const WAY_OUT: usize = usize::MAX - 1;

#[derive(Clone, Debug)]
pub struct Edge {
    pub at: u32,
    pub back: Option<u32>,
    pub flags: u32,
}

#[derive(Clone)]
struct Running {
    act: Act,
    to_ip: u32,
    code: u32,
    stack: (u32, u32),
    asked: usize,
}

#[derive(Clone, Default, Debug)]
pub struct Count {
    pub calls: u64,
    pub stretches: u64,
    pub steps: u64,
    pub unequal: u64,
    pub left: u64,
    pub first: String,
}

pub struct Chosen {
    pub target: usize,
    pub program: usize,
    pub value: u8,
    pub alone: bool,
}

pub struct Later {
    pub targets: Vec<(u64, u32)>,
    pub programs: Vec<Program>,
    pub chosen: Option<Chosen>,
}

pub struct Leak {
    pub from: u64,
    pub at: usize,
}

pub struct Live {
    name: String,
    observe: Option<Observer>,
    text: String,
    pub place: Place,
    program: Program,
    edges: Vec<Edge>,
    returns: Vec<u32>,
    stops: Vec<(Place, usize)>,
    code: Code,
    room: Option<usize>,
    burning: Vec<(u32, u32)>,
    running: Vec<Running>,
    pub count: Count,
    pub windows: Vec<Range<u32>>,
    pub in_hand: Bytes,
    pub on_way: Vec<(u32, u8, u8)>,
    pub hand: (u64, u64),
    pub later: Option<Later>,
    pub leak: Option<Leak>,
    seen: Vec<bool>,
}

impl Later {
    fn choose(&mut self, target: usize, right: &Program, act: &Act, regs: &Regs, ram: &mut [u8], on_way: &[(u32, u8, u8)]) -> Option<Program> {
        let at = self.targets[target].1;
        let mut left = |program: &Program| {
            let (mut act, mut regs, mut field) = (act.clone(), *regs, Field::new(&mut *ram));
            let need = act.go(program, &mut regs, &mut field, A_WHILE, None).ok();
            let (value, mut others) = (field.ram[at as usize], field.changes(0));
            others.retain(|one| one.0 != at);
            field.undo(0);
            (value, (need, regs, others))
        };
        let known = |value: u8| on_way.iter().any(|one| one.0 == at && (one.1 == value || one.2 == value));
        let all_else = left(right).1;
        let mut all = Vec::new();
        for (program, text) in self.programs.iter().enumerate() {
            let (value, others) = left(text);
            if !known(value) && others.0.is_some() {
                all.push(Chosen { target, program, value, alone: others == all_else });
            }
        }
        all.sort_by_key(|one| !one.alone);
        self.chosen = all.into_iter().next();
        Some(self.programs[self.chosen.as_ref()?.program].clone())
    }
}

struct Pencil {
    code: Vec<u8>,
    steps: u64,
}

fn pencil(regs: &Regs, pattern: &[(u32, u8)], ours: &Bytes) -> Option<Pencil> {
    let mut left: BTreeMap<u32, u8> = ours.iter().filter(|one| VIDEO.contains(&(one.0 as usize))).copied().collect();
    let mut writes: Vec<(u32, Vec<u8>)> = Vec::new();
    for &(at, bytes) in pattern {
        let all: Vec<Option<u8>> = (at..at + bytes as u32).map(|one| left.get(&one).copied()).collect();
        match all.iter().copied().collect::<Option<Vec<u8>>>() {
            Some(whole) => writes.push((at, whole)),
            None => writes.extend(all.iter().enumerate().filter_map(|(one, value)| Some((at + one as u32, vec![(*value)?])))),
        }
    }
    left.retain(|at, _| !pattern.iter().any(|one| (one.0..one.0 + one.1 as u32).contains(at)));
    writes.extend(left.into_iter().map(|(at, value)| (at, vec![value])));
    let fits = |bottom: u32| writes.iter().all(|(at, bytes)| at.checked_sub(bottom).is_some_and(|offset| offset + bytes.len() as u32 <= 0x1_0000));
    let near = SEGMENTS.into_iter().find(|(which, _)| fits(regs[*which] * 16));
    let (bottom, prefix) = match near {
        Some((which, prefix)) => (regs[which] * 16, prefix),
        None if fits(VIDEO.start as u32) => (VIDEO.start as u32, &[][..]),
        None => return None,
    };
    let mut code = if near.is_none() { TO_PICTURE.to_vec() } else { Vec::new() };
    let mut steps = writes.len() as u64;
    for (at, bytes) in writes {
        code.extend(prefix);
        code.extend(match bytes.len() {
            1 => &[0xC6, 0x06][..],
            2 => &[0xC7, 0x06],
            _ => &[0x66, 0xC7, 0x06],
        });
        code.extend(((at - bottom) as u16).to_le_bytes());
        code.extend(bytes);
    }
    if near.is_none() {
        code.push(AND_BACK);
        steps += 4;
    }
    (code.len() + BURN.len() <= ROOM - PENCIL).then_some(Pencil { code, steps })
}

fn edges(told: &Table) -> Option<Vec<Edge>> {
    let hex = |digits: &str| u32::from_str_radix(digits, 16).ok();
    told.get("borders")?
        .as_array()?
        .iter()
        .map(|line| {
            let mut words = line.as_str()?.split_whitespace();
            let (at, back, flags) = (hex(words.next()?)?, words.next()?, hex(words.next()?)?);
            Some(Edge { at, back: hex(back), flags })
        })
        .collect()
}

impl Live {
    pub fn new(place: Place, text: &str, told: &Table) -> Result<Live, String> {
        let program = Program::new(read::routine(text)?);
        let edges = edges(told).ok_or(format!("{place}: the borders beside the routine do not read: judge it again"))?;
        let mut stops = vec![(place.clone(), CALLED)];
        for (which, service) in program.routine.services.iter().enumerate() {
            let back = service.after.or_else(|| edges.iter().find(|edge| edge.at == service.site)?.back);
            stops.extend(back.map(|back| (Place::new(&place.part, back), which)));
        }
        let ways_out: BTreeSet<u32> = edges.iter().map(|edge| edge.at).chain(program.routine.services.iter().map(|service| service.site)).chain(program.routine.exits.iter().map(|exit| exit.1)).collect();
        stops.extend(ways_out.into_iter().map(|at| (Place::new(&place.part, at), WAY_OUT)));
        let returns = edges.iter().filter(|edge| edge.back.is_none()).map(|edge| edge.at).collect();
        let seen = vec![false; program.steps.len()];
        Ok(Live {
            seen,
            hand: (0, 0),
            name: program.routine.name.clone(),
            observe: None,
            text: accept::text_print(text),
            place,
            program,
            edges,
            returns,
            stops,
            code: Code::new(Vec::new()),
            room: None,
            burning: Vec::new(),
            running: Vec::new(),
            count: Count::default(),
            windows: Vec::new(),
            in_hand: Vec::new(),
            on_way: Vec::new(),
            later: None,
            leak: None,
        })
    }

    pub fn plant(&mut self, program: Program) {
        self.seen = vec![false; program.steps.len()];
        self.program = program;
    }

    pub fn ran(&self) -> BTreeSet<usize> {
        accept::lines(&self.program, &self.seen)
    }

    pub fn silent(&self) -> BTreeSet<usize> {
        let ran = self.ran();
        self.program.lines.iter().map(|&line| line as usize).filter(|line| *line > 0 && !ran.contains(line)).collect()
    }

    fn enter(&mut self, world: &mut World, regs: &mut Regs) {
        let stack = (regs[SS], regs[ESP] & 0xFFFF);
        self.running.retain(|one| one.stack.0 != stack.0 || one.stack.1 > stack.1);
        if self.running.len() >= DEEPEST {
            self.count.left += 1;
            return;
        }
        self.count.calls += 1;
        if let Some(observe) = &mut self.observe {
            observe(world, regs);
        }
        self.running.push(Running { act: self.program.begin(), to_ip: (regs[EIP] & 0xFFFF).wrapping_sub(self.place.at), code: regs[CS], stack, asked: usize::MAX });
        self.stretch(world, regs);
    }

    fn back(&mut self, stop: usize, world: &mut World, regs: &mut Regs) {
        let Some(top) = self.running.last() else { return };
        let raised = (regs[ESP] & 0xFFFF).wrapping_sub(top.stack.1) & 0xFFFF;
        let same_service = self.stops[stop].1 == top.asked || self.stops.iter().any(|other| other.1 == top.asked && other.0 == self.stops[stop].0);
        if same_service && regs[SS] == top.stack.0 && regs[CS] == top.code && raised <= 64 {
            self.stretch(world, regs);
        }
    }

    fn give_up(&mut self, why: String) {
        self.running.pop();
        self.count.left += 1;
        if self.count.first.is_empty() {
            self.count.first = why;
        }
    }

    fn stretch(&mut self, world: &mut World, regs: &mut Regs) {
        let base = regs[LINEAR].wrapping_sub((regs[EIP] & 0xFFFF).wrapping_sub(self.running.last().map_or(0, |top| top.to_ip)));
        let now = world.now;
        let mut field = Field::new(&mut world.ram[..WORLD]);
        let mut theirs = *regs;
        let way = self.code.run(&mut theirs, &mut field, LONGEST);
        let their_changes = field.changes(0);
        let on_way: Vec<(u32, u8, u8)> = field.log.iter().map(|&(at, before)| (at, before, field.ram[at as usize])).collect();
        field.undo(0);
        let pattern = std::mem::take(&mut field.drawn);
        let hidden = |field: &Field| field.saw_video || !pattern.is_empty() && (self.room.is_none() || field.ram[BIOS_MODE] & 0x7F != 0x13);
        let way = match way {
            Ok(_) if hidden(&field) => return self.give_up("a stretch works on a picture memory we do not see, it is left to the original".to_string()),
            Ok(way) => way,
            Err(why) => return self.give_up(why),
        };
        let mut ours = *regs;
        let Some(top) = self.running.last_mut() else { return };
        if let Some(later) = self.later.as_mut().filter(|later| later.chosen.is_none()) {
            let these: Vec<usize> = (0..later.targets.len()).filter(|&which| later.targets[which].0 == self.count.stretches + 1).collect();
            if let Some(wrong) = these.into_iter().find_map(|which| later.choose(which, &self.program, &top.act, regs, field.ram, &on_way)) {
                self.program = wrong;
            }
        }
        let need = match top.act.go(&self.program, &mut ours, &mut field, LIMIT, Some(&mut self.seen)) {
            Ok(need) => need,
            Err(why) => {
                field.undo(0);
                return self.give_up(why);
            }
        };
        let changes = field.changes(0);
        for &(at, old) in field.log.iter().rev().filter(|one| VIDEO.contains(&(one.0 as usize))) {
            field.ram[at as usize] = old;
        }
        let draws = !pattern.is_empty() || !field.drawn.is_empty();
        let drawing = if draws { pencil(&ours, &pattern, &changes).filter(|drawing| drawing.steps < way.count) } else { Some(Pencil { code: Vec::new(), steps: 0 }) };
        let Some(drawing) = drawing.filter(|_| !draws || !field.saw_video && self.room.is_some() && ours[ESP] & 0xFFFF >= LEAST_STACK) else {
            field.undo(0);
            return self.give_up("a stretch draws more than we can hand to the picture memory in its time, it is left to the original".to_string());
        };
        let their_site = (here(&theirs) as u32).wrapping_sub(base);
        let site = match need {
            Need::Service(which) => self.program.routine.services[which].site,
            Need::Leave(which) => self.program.routine.exits[which].1,
            Need::Return if way.border == Border::Return => their_site,
            Need::Return => self.returns.first().copied().unwrap_or(their_site),
        };
        let mask = self.edges.iter().find(|edge| edge.at == their_site).map_or(ARITHMETIC, |edge| edge.flags);
        if !self.stops.iter().any(|stop| stop.0.at == site) {
            field.undo(0);
            return self.give_up(format!("the original goes out at {site:04X}, a way it was never judged on, it is left to it"));
        }
        let differs = match site == their_site {
            true => unlike((&ours, &changes), (&theirs, &their_changes), way.lowest, mask),
            false => Some(format!("ours goes to {site:04X}, the original to {their_site:04X}")),
        };
        self.count.stretches += 1;
        self.count.steps += way.count;
        match differs {
            Some(why) => {
                self.count.unequal += 1;
                if self.count.unequal == 1 {
                    self.count.first = format!("at {now} ms, before {site:04X}: {why}");
                }
            }
            None => ours[FLAGS] = theirs[FLAGS],
        }
        ours[EIP] = top.to_ip.wrapping_add(site) & 0xFFFF;
        top.stack = (ours[SS], ours[ESP] & 0xFFFF);
        top.asked = match need {
            Need::Service(which) => which,
            _ => usize::MAX,
        };
        if top.asked == usize::MAX {
            self.running.pop();
        }
        let bottom = ours[SS] * 16;
        let deepest = way.lowest.min(ours[ESP] & 0xFFFF);
        if self.windows.len() < MOST_WINDOWS {
            self.windows.push(bottom + deepest.saturating_sub(BELOW)..bottom + (ours[ESP] & 0xFFFF).max(regs[ESP] & 0xFFFF));
        }
        self.in_hand = changes;
        self.on_way = on_way;
        self.hand = (now, way.count);
        *regs = ours;
        if let Some(room) = self.room.filter(|_| way.count > 0) {
            let stack = (regs[SS], regs[ESP] & 0xFFFF);
            if burn(world, regs, room, way.count - drawing.steps, &drawing.code) {
                self.burning.push(stack);
            }
        }
    }
}

fn burn(world: &mut World, regs: &mut Regs, room: usize, steps: u64, drawing: &[u8]) -> bool {
    let (goal, count) = ((regs[CS], regs[EIP] & 0xFFFF), regs[ECX]);
    let low = regs[ESP] & 0xFFFF;
    let mut push = |bytes: u32, value: u32| {
        regs[ESP] = regs[ESP] & 0xFFFF_0000 | regs[ESP].wrapping_sub(bytes) & 0xFFFF;
        let at = regs[SS] as usize * 16 + (regs[ESP] as usize & 0xFFFF);
        world.put(at, &value.to_le_bytes()[..bytes as usize]);
    };
    if low < LEAST_STACK {
        return false;
    }
    push(2, goal.0);
    push(2, goal.1);
    let entry = match steps {
        1 => GO,
        2 => {
            push(4, count);
            TAKE_COUNT
        }
        _ => {
            push(4, count);
            regs[ECX] = (steps - 2) as u32;
            0
        }
    };
    let mut start = entry as usize;
    if !drawing.is_empty() {
        start = PENCIL;
        world.put(room + PENCIL, &[drawing, &BURN[entry as usize..]].concat());
    }
    regs[CS] = (room / 16) as u32;
    regs[EIP] = (room % 16 + start) as u32;
    true
}

impl Change for Live {
    fn name(&self) -> &str {
        &self.name
    }

    fn places(&self) -> Vec<Place> {
        self.stops.iter().map(|stop| stop.0.clone()).collect()
    }

    fn at(&mut self, which: usize, world: &mut World, regs: &mut Regs) {
        self.burning.retain(|&(segment, pointer)| segment != regs[SS] || pointer > regs[ESP] & 0xFFFF);
        match self.stops[which].1 {
            _ if world.leaving() => {}
            CALLED => self.enter(world, regs),
            WAY_OUT => {}
            _ => self.back(which, world, regs),
        }
    }

    fn loaded(&mut self, world: &mut World, part: &str) {
        if part != self.place.part {
            return;
        }
        self.running.clear();
        if self.room.is_none() {
            self.room = world.own_room(ROOM);
            if let Some(room) = self.room {
                world.put(room, &BURN);
            }
        }
    }

    fn switched(&mut self, world: &mut World, on: bool) {
        self.running.clear();
        if let Some(leak) = self.leak.take_if(|leak| !on && world.now >= leak.from) {
            world.set_byte(leak.at, !world.byte(leak.at));
        }
    }

    fn inside(&self) -> bool {
        !self.burning.is_empty()
    }

    fn left(&mut self) {
        self.room = None;
    }

    fn told(&self) -> String {
        let Count { calls, stretches, unequal, left, first, .. } = &self.count;
        let time = if self.room.is_some() { "" } else { ", without the original's time" };
        let odd = if *unequal + *left > 0 { format!(", {unequal} unlike the original, {left} left to it: {first}") } else { String::new() };
        format!("{} for {}: {calls} calls, {stretches} stretches{time}{odd}", self.name, self.place)
    }

    fn keep(&self, to: &mut Put) {
        to.text(&self.text);
        to.list(self.room.iter().map(|&room| room as u64).chain(self.burning.iter().flat_map(|one| [one.0, one.1].map(u64::from))));
        to.list([self.count.calls, self.count.stretches, self.count.steps, self.count.unequal, self.count.left]);
        to.text(&self.count.first);
        to.number(self.running.len() as u64);
        for one in &self.running {
            to.list([one.to_ip as u64, one.code as u64, one.stack.0 as u64, one.stack.1 as u64, one.asked as u64]);
            one.act.keep(to);
        }
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        let odd = "the state of a rewritten routine does not fit";
        let same = from.text()? == self.text;
        let own = from.list()?;
        self.room = own.first().map(|&room| room as usize);
        self.burning = own.get(1..).unwrap_or_default().chunks_exact(2).map(|one| (one[0] as u32, one[1] as u32)).collect();
        let [calls, stretches, steps, unequal, left] = from.list()?.try_into().map_err(|_| odd)?;
        self.count = Count { calls, stretches, steps, unequal, left, first: from.text()? };
        self.running.clear();
        self.windows.clear();
        self.in_hand.clear();
        self.on_way.clear();
        for _ in 0..from.number()? {
            let [to_ip, code, segment, pointer, asked] = from.list()?.try_into().map_err(|_| odd)?;
            let act = if same { Act::restore(&self.program, from)? } else { return Ok(()) };
            self.running.push(Running { act, to_ip: to_ip as u32, code: code as u32, stack: (segment as u32, pointer as u32), asked: asked as usize });
        }
        Ok(())
    }
}

pub fn accepted(game: &Game) -> Result<Vec<(Live, String, bool)>, String> {
    let mut all = Vec::new();
    for (place, path, text) in accept::files(game)? {
        let Some(told) = accept::told(&path)? else { continue };
        if told.get("text").and_then(|print| print.as_str()) != Some(&accept::text_print(&text)) {
            continue;
        }
        let on = told.get("on").and_then(|on| on.as_bool()).unwrap_or(false);
        if let Ok(live) = Live::new(place, &text, &told) {
            all.push((live, text, on));
        }
    }
    Ok(all)
}

type Observer = Box<dyn FnMut(&World, &Regs)>;

pub fn with_observers(game: &Game, mut observers: BTreeMap<Place, Observer>) -> Result<Offered, String> {
    Ok(accepted(game)?.into_iter().map(|(mut live, _, on)| {
        live.observe = observers.remove(&live.place);
        (Box::new(live) as Box<dyn Change>, on)
    }).collect())
}
