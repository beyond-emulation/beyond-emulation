use crate::calls::{Bank, Call};
use crate::capture::quiet;
use crate::cpu::{in_planes, Field, ARITHMETIC, DIRECTION, KEPT, VIDEO, WORLD};
use crate::judge::Bench;
use machine::{Input, Mouse, NO_KEYS, VIDEO as VIDEO_AREA};
use session::{Moment, Regs, Session, ESP, FLAGS, LINEAR, SS};

const PATIENCE: u64 = 400;
pub const BIOS_MODE: usize = 0x449;

fn nothing() -> Input {
    Input { keys: NO_KEYS, joysticks: Default::default(), mouse: Mouse::default() }
}

fn reach(session: &mut Session, at: u32, stack: (u32, u32)) -> Result<Regs, String> {
    let machine = &mut session.machine;
    let (mut stopped, mut frames, mut others) = (machine.go_on(), 0, 0);
    loop {
        if stopped {
            let regs = machine.registers();
            if regs[LINEAR] == at && (regs[SS], regs[ESP]) == stack {
                return Ok(regs);
            }
            others += 1;
            if others > 200_000 {
                return Err("the core went another way".to_string());
            }
            stopped = machine.go_on();
        } else {
            machine.finish();
            frames += 1;
            if frames > PATIENCE {
                return Err("the core did not get there".to_string());
            }
            stopped = machine.begin(&nothing());
        }
    }
}

fn unlike(ram: &[u8], field: &Field) -> Option<usize> {
    let whole = |from: usize, to: usize| if ram[from..to] == field.ram[from..to] { None } else { (from..to).find(|&at| ram[at] != field.ram[at]) };
    whole(0, VIDEO.start).or_else(|| whole(VIDEO.end, WORLD))
}

fn one(session: &mut Session, bench: &mut Bench, bank: &Bank, base: u32, call: &Call) -> Result<(), String> {
    let mut field = bench.field(bank, call);
    session.machine.ram()[..WORLD].copy_from_slice(field.ram);
    let mut regs = call.regs;
    let mut work = || {
        for (number, leg) in call.legs.iter().enumerate() {
            if leg.count > 0 {
                if !session.machine.set_registers(&quiet(&regs)) {
                    return Err("the core refused the registers".to_string());
                }
                let there = reach(session, base + leg.site, (leg.regs[SS], leg.regs[ESP]))?;
                leg.changes.iter().for_each(|&(at, value)| field.put(at as usize, 1, value as u32));
                if let Some(which) = KEPT.into_iter().find(|&which| there[which] != leg.regs[which]) {
                    return Err(format!("register {which} is {:X} on the core, {:X} by our reading", there[which], leg.regs[which]));
                }
                let mask = bank.flags.get(&leg.site).copied().unwrap_or(0) & ARITHMETIC | DIRECTION;
                if (there[FLAGS] ^ leg.regs[FLAGS]) & mask != 0 {
                    return Err("the flags differ on the core".to_string());
                }
                if let Some(at) = unlike(&session.machine.ram()[..WORLD], &field) {
                    return Err(format!("memory at {at:05X} differs on the core"));
                }
                if field.ram[BIOS_MODE] & 0x7F == 0x13 {
                    let shown = session.machine.memory(VIDEO_AREA);
                    let wrong = |&&(at, value): &&(u32, u8)| (VIDEO.start..VIDEO.start + 0x1_0000).contains(&(at as usize)) && shown[in_planes(at as usize)] != value;
                    if let Some(byte) = leg.changes.iter().find(wrong) {
                        return Err(format!("the picture at {:05X} differs on the core", byte.0));
                    }
                }
            }
            regs = leg.regs;
            if let Some(reply) = call.replies.get(number) {
                reply.give(leg.site, &mut regs, &mut field);
                let ram = session.machine.ram();
                reply.memory.iter().for_each(|&(at, value)| ram[at as usize] = value);
            }
        }
        Ok(())
    };
    let result = work();
    field.undo(0);
    result
}

pub fn confirm(session: &mut Session, start: &Moment, bank: &Bank, calls: Vec<Call>) -> Result<(Vec<Call>, Vec<String>), String> {
    let base = session.parts().linear(&bank.place).ok_or("the program is not loaded in the moment kept")? - bank.place.at;
    let mut sites: Vec<u32> = calls.iter().flat_map(|call| call.legs.iter().map(|leg| base + leg.site)).collect();
    sites.sort_unstable();
    sites.dedup();
    let bench = &mut Bench::new();
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    session.machine.set_stops(&sites)?;
    for call in calls {
        if call.base(&bank.place) != base {
            bad.push("the program lay elsewhere in this play".to_string());
            continue;
        }
        match one(session, bench, bank, base, &call) {
            Ok(()) => good.push(call),
            Err(why) => {
                bad.push(format!("{}: {why}", call.from));
                session.load(start)?;
                session.machine.set_stops(&sites)?;
            }
        }
    }
    Ok((good, bad))
}
