use super::{of_the_pointer, print_of, spot, Shadow, AUDIBLE};
use crate::listen::{Listener, Looked};
use crate::plays::{beside, Driver, Play};
use crate::sound::{Player, Write};
use crate::stated::{Back, Statement};
use game::Game;
use machine::FRAME_MS;
use session::{Kind, Place, Session, Step, What, ESP, LINEAR, SS};

const SETTLED: u64 = 2 * FRAME_MS;
const HEARD: [&str; 2] = ["picture@0/262144", "port@0/1024"];

struct Cutter<'a> {
    shadow: Shadow<'a>,
    statements: &'a [Statement],
    listener: Listener,
    looked: Looked,
    writes: Vec<Write>,
    speed: u64,
    open: Vec<(u32, u32, u32)>,
    set: Vec<u32>,
    whole: bool,
}

impl Cutter<'_> {
    fn hear(&mut self, session: &mut Session, outside: bool) -> Result<(), String> {
        for event in session.guarded()? {
            if let Some(who) = of_the_pointer(session, &event, outside, false) {
                self.shadow.point(&event, who);
                continue;
            }
            let look = self.looked.hear(&event, self.speed);
            match event.kind {
                Kind::Write => self.shadow.wrote(session, &event, outside),
                Kind::Out => {
                    let ports = (0..event.bytes.max(1)).map(|n| Write { ms: event.ms, cycle: event.cycle, port: (event.at + n) as u16, value: (event.value >> (8 * n)) as u8 });
                    self.writes.extend(ports.filter(|write| AUDIBLE.iter().any(|ports| ports.contains(&write.port))));
                }
                _ => self.writes.extend(look),
            }
        }
        Ok(())
    }

    fn listen(&mut self, session: &Session) {
        let now = session.now();
        self.writes.sort_by_key(|one| (one.ms, one.cycle));
        let later = self.writes.split_off(self.writes.partition_point(|one| one.ms <= now));
        self.listener.frame(&self.writes, now, session.machine.time().unwrap_or(0), print_of(session.sound()), None);
        self.writes = later;
    }

    fn set(&mut self, session: &mut Session) -> Result<(), String> {
        self.shadow.refresh(session);
        let mut wanted: Vec<u32> = self.shadow.entries.iter().filter(|one| self.whole || self.statements[*one.1].back != Back::Interrupt).map(|one| *one.0).chain(self.open.iter().map(|one| one.0)).collect();
        wanted.sort_unstable();
        wanted.dedup();
        if wanted != self.set {
            let places: Vec<Place> = wanted.iter().filter_map(|&at| spot(session.parts(), at)).collect();
            session.probe(&places)?;
            self.set = wanted;
        }
        Ok(())
    }

    fn stop(&mut self, session: &mut Session) -> Result<(), String> {
        let regs = session.registers();
        let (here, segment, sp) = (regs[LINEAR], regs[SS], regs[ESP] & 0xFFFF);
        while self.open.last().is_some_and(|one| one.1 == segment && (one.0 == here && one.2 == sp || sp > one.2)) {
            self.open.pop();
        }
        if let Some(statement) = self.shadow.entries.get(&here).map(|&which| &self.statements[which]) {
            let (from, back) = statement.way_back(&regs, session.machine.ram());
            self.open.push((from * 16 + back, segment, sp + statement.taken_off() as u32 & 0xFFFF));
        }
        self.set(session)
    }
}

pub fn cut(game: &Game, play: &Play, statements: &[Statement], every: u64, name: &str) -> Result<Vec<u64>, String> {
    let mut session = play.open(game, true)?;
    let only = HEARD.iter().map(|span| span.parse()).collect::<Result<_, _>>()?;
    session.guard(Some(&What { kinds: "write,in,out".parse()?, only }))?;
    let mut driver = Driver::new(play)?;
    let cycles = session.machine.cycles().ok_or("this core tells no speed")?;
    let speed = cycles as u64;
    let listener = match &play.player {
        Some(kept) => Listener::new(Player::restore(kept)?, speed, None),
        None => Listener::new(Player::new(cycles), speed, Some(1)),
    };
    let mut cutter = Cutter { shadow: Shadow::new(statements), statements, listener, looked: Looked::default(), writes: Vec::new(), speed, open: Vec::new(), set: Vec::new(), whole: false };
    cutter.shadow.begin(&mut session, &play.under)?;
    let mut next = (session.now() / every + 1) * every;
    let mut since: Option<u64> = None;
    let mut cuts = Vec::new();
    loop {
        if !session.mid_frame() {
            let now = session.now();
            if since.is_none() && now >= next {
                since = Some(now);
                cutter.whole = true;
            } else if since.is_some_and(|since| now >= since + SETTLED) && cutter.open.is_empty() && driver.rests(&session) {
                let path = format!("{name}-{now}.moment");
                let under: Vec<(u32, u8)> = cutter.shadow.pointed.keys().map(|&at| (at, cutter.shadow.mirror.picture[at as usize])).collect();
                game.keep(&path, &session.save()?)?;
                beside(path.as_ref(), &driver.pointer, &under, &cutter.listener.player.keep())?;
                cuts.push(now);
                (since, cutter.whole) = (None, false);
                next = (now / every + 1) * every;
            }
            if !driver.drive(&mut session)? {
                cuts.push(session.now());
                return Ok(cuts);
            }
            cutter.hear(&mut session, true)?;
            cutter.set(&mut session)?;
        }
        match session.next()? {
            Step::Frame => {
                cutter.hear(&mut session, false)?;
                cutter.listen(&session);
            }
            Step::Before(_) => cutter.stop(&mut session)?,
            Step::After(_) => {}
        }
    }
}
