use crate::alter::Rolls;
use crate::live::{Later, Live};
use crate::mill::Program;
use crate::plant::{faults, Fault};
use crate::plays::Play;
use crate::read;
use crate::tree::{Expr, Node, Op, Routine, Target, What};
use crate::whole::{beside, Journal, Planted, Way};
use game::Game;
use std::collections::BTreeSet;

pub const HALF_WAY: &str = "  half way ";
pub const PROOF: &str = "  planted half way, ";
pub const NOTICED: &str = "noticed in that very frame";
pub const NONE: &str = "no wrong value of ours leaves";
pub const KINDS: [&str; 3] = ["not yet written", "between two writes and changed in the end", "between two writes and put back in the end"];
pub const PUT_BACK: usize = 2;

pub struct Half {
    pub at: u32,
    pub place: String,
    pub now: u64,
    pub whose: usize,
    pub stretch: u64,
    pub values: (u8, u8),
    pub kind: usize,
}

pub fn kind(before: u8, theirs: u8, ours: u8) -> usize {
    match (theirs == before, ours == before) {
        (true, _) => 0,
        (_, false) => 1,
        _ => PUT_BACK,
    }
}

fn nothing_added(routine: &Routine) -> Routine {
    let mut same = routine.clone();
    same.walk(&mut |node| {
        if let Node::Stmt(it) = node {
            if let What::Set(Target::Memory(_), value) | What::Update(Target::Memory(_), _, value) = &mut it.what {
                let stored = std::mem::replace(value, Expr::Number(0));
                *value = Expr::Two(Op::Add, Box::new(stored), Box::new(Expr::Number(0)));
            }
        }
    });
    same
}

fn proven(game: &Game, play: &Play, journal: &Journal, names: &[String], text: &str, these: &[&Half]) -> Result<bool, String> {
    let name = &names[these[0].whose];
    let same = nothing_added(&read::routine(text)?);
    let right = Program::new(same.clone());
    let fits = |fault: Fault| Some(Program::new(fault.routine.clone())).filter(|program| program.steps.len() == right.steps.len()).map(|program| (fault, program));
    let (all, programs): (Vec<Fault>, Vec<Program>) = faults(&same).into_iter().filter_map(fits).unzip();
    let later = Later { targets: these.iter().map(|one| (one.stretch, one.at)).collect(), programs, chosen: None };
    let mut run = beside(game, play, journal, names, Some((name, Planted::Fault(right, Some(later)))), Way::On)?;
    let head = |one: &Half| format!("{PROOF}{}: {} at {} ms, {name}", KINDS[one.kind], one.place, one.now);
    let Some(chosen) = run.session.change_mut::<Live>(name).and_then(|live| live.later.take()?.chosen) else {
        println!("{}: {NONE} this byte at one the original never has there, {} bytes tried", head(these[0]), these.len());
        return Ok(true);
    };
    let (one, fault, value) = (these[chosen.target], &all[chosen.program], chosen.value);
    let expected = format!("at {} ms: memory at {} is {value:02X}, in the original's run {:02X}", one.now, one.place, one.values.1);
    let good = run.wrong.as_ref().is_some_and(|wrong| *wrong == expected || !chosen.alone && wrong.starts_with(&format!("at {} ms: ", one.now)));
    let how = if good { NOTICED.to_string() } else { format!("NOT noticed there: {}", run.wrong.unwrap_or("equal to the end".to_string())) };
    let others = if chosen.alone { "this byte alone" } else { "it, and others," };
    println!("{}: line {}, {}, leaves {others} at {value:02X}, which the original never has there: {how}", head(one), fault.line, fault.what);
    Ok(good)
}

pub fn all_proven(game: &Game, play: &Play, journal: &Journal, names: &[String], texts: &[&str], half: &[Half]) -> Result<bool, String> {
    let mut stretches = BTreeSet::new();
    let mut asked: Vec<Vec<&Half>> = half.iter().filter(|one| one.kind == PUT_BACK && stretches.insert((one.now, one.whose))).map(|one| vec![one]).collect();
    for kind in 0..PUT_BACK {
        let these: Vec<&Half> = half.iter().filter(|one| one.kind == kind).collect();
        if !these.is_empty() {
            let seed = play.name.bytes().fold(these.len() as u64, |sum, one| sum * 31 % 0xFFFF_FFFB + one as u64);
            let from = Rolls::new(seed).below(these.len());
            asked.push(these[from..].iter().filter(|one| one.whose == these[from].whose).copied().collect());
        }
    }
    asked.iter().try_fold(true, |good, these| Ok(proven(game, play, journal, names, texts[these[0].whose], these)? && good))
}
