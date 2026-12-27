use crate::alter::Rolls;
use crate::plays::Play;
use game::Game;
use session::{Place, Session, Step, CS, EIP, ESP, LINEAR, SS};
use std::collections::BTreeSet;

const MOST_STOPS: usize = 3500;
const NEAR: u8 = 0xE8;
const FAR: u8 = 0x9A;
const SETTLE_EACH: u64 = 1000;

fn word(ram: &[u8], at: usize) -> usize {
    ram.get(at..at + 2).map_or(0, |two| two[0] as usize | (two[1] as usize) << 8)
}

fn targets(session: &mut Session) -> BTreeSet<Place> {
    let loaded: Vec<(usize, usize)> = session.parts().loaded().iter().map(|part| (part.base as usize, part.end as usize)).collect();
    let ram = session.machine.ram().to_vec();
    let inside = |to: usize| loaded.iter().any(|part| (part.0..part.1).contains(&to));
    let mut all = BTreeSet::new();
    for &(from, to) in &loaded {
        for at in from..to.saturating_sub(5) {
            let goal = match ram[at] {
                NEAR => (at as i64 + 3 + word(&ram, at + 1) as i16 as i64) as usize,
                FAR => word(&ram, at + 3) * 16 + word(&ram, at + 1),
                _ => continue,
            };
            all.extend(session.parts().place_of(goal as u32).filter(|_| inside(goal)));
        }
    }
    all
}

fn was_called(session: &mut Session) -> bool {
    let regs = session.registers();
    let ram = session.machine.ram();
    let stack = regs[SS] as usize * 16 + (regs[ESP] as usize & 0xFFFF);
    let (back, segment) = (word(ram, stack), word(ram, stack + 2));
    let near = regs[CS] as usize * 16 + back.wrapping_sub(3);
    let far = segment * 16 + back.wrapping_sub(5);
    let to_here = |at: usize| (back + word(ram, at + 1)) & 0xFFFF == regs[EIP] as usize & 0xFFFF;
    ram.get(near) == Some(&NEAR) && to_here(near) || ram.get(far) == Some(&FAR) && word(ram, far + 3) * 16 + word(ram, far + 1) == regs[LINEAR] as usize
}

pub fn called(game: &Game, play: &Play, seed: u64) -> Result<bool, String> {
    let mut found: BTreeSet<Place> = BTreeSet::new();
    let mut tried: BTreeSet<Place> = BTreeSet::new();
    let mut seconds = 0;
    for _ in 0..4 {
        let (mut session, mut script, ms) = play.open(game)?;
        let from = session.now();
        let (mut open, mut next, mut left_over) = (BTreeSet::<Place>::new(), 0, false);
        loop {
            if !session.mid_frame() {
                if ms.is_some_and(|ms| session.now() >= from + ms) || ms.is_none() && script.as_ref().is_none_or(|script| script.done(&session)) {
                    break;
                }
                if session.now() >= next {
                    next = session.now() + SETTLE_EACH;
                    for place in targets(&mut session) {
                        if tried.contains(&place) || open.contains(&place) || found.contains(&place) {
                            continue;
                        }
                        if open.len() >= MOST_STOPS {
                            left_over = true;
                            break;
                        }
                        open.insert(place);
                    }
                    open.retain(|place| !found.contains(place));
                    session.probe(&open.iter().cloned().collect::<Vec<_>>())?;
                }
                if let Some(script) = &mut script {
                    script.step(&mut session)?;
                }
            }
            if let Step::Before(place) = session.next()? {
                if !found.contains(&place) && was_called(&mut session) {
                    found.insert(place);
                }
            }
        }
        seconds = (session.now() - from) / 1000;
        tried.append(&mut open);
        if !left_over {
            break;
        }
    }
    println!("{}: {} routines are called by name in {seconds} s of play, of {} places that a call names", play.name, found.len(), found.len() + tried.difference(&found).count());
    let all: Vec<&Place> = found.iter().collect();
    let drawn = Rolls::new(seed).one(&all).copied();
    all.chunks(10).for_each(|some| println!("  {}", some.iter().map(|place| place.to_string()).collect::<Vec<_>>().join(" ")));
    if let Some(drawn) = drawn {
        println!("drawn with seed {seed}: {drawn}");
    }
    Ok(!found.is_empty())
}
