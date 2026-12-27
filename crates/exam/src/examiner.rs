use crate::law::{Leaning, Scope, Stop, Target, Theory, Value};
use crate::record::Record;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

const IMPLIED: usize = usize::MAX;
const EXAMPLES: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Free,
    Leaking,
}

#[derive(Default)]
pub struct Tally {
    pub steps: u64,
    pub carried: u64,
    pub predicted: u64,
    pub leaning: u64,
    pub stays: u64,
    pub unexplained: u64,
    pub wrong: u64,
    pub missed: u64,
    pub questions: u64,
    pub clock: u64,
    pub per: BTreeMap<String, [u64; 3]>,
    pub asked: BTreeMap<String, u64>,
    pub examples: Vec<String>,
    pub claimed: BTreeSet<u32>,
    pub failed: BTreeSet<u32>,
}

impl Tally {
    pub fn changes(&self) -> u64 {
        self.predicted + self.leaning + self.unexplained + self.missed
    }

    pub fn told(&self) -> String {
        let all = self.changes().max(1) as f64;
        format!(
            "{} steps, {} bytes carried: changes {}; predicted {} ({:.1}%: {} from state and key alone, {} leaning on the clock or an answer), unexplained {}, wrong {} ({} of them at a change), questions {}; stays predicted {}; clock changes given {}",
            self.steps,
            self.carried,
            self.changes(),
            self.predicted + self.leaning,
            100.0 * (self.predicted + self.leaning) as f64 / all,
            self.predicted,
            self.leaning,
            self.unexplained,
            self.wrong,
            self.missed,
            self.questions,
            self.stays,
            self.clock
        )
    }

    pub fn most(&self, which: usize, count: usize) -> Vec<(String, u64)> {
        let mut all: Vec<(String, u64)> = self.per.iter().filter(|one| one.1[which] > 0).map(|one| (one.0.clone(), one.1[which])).collect();
        all.sort_by_key(|one| std::cmp::Reverse(one.1));
        all.truncate(count);
        all
    }
}

fn int(value: &Leaning) -> Result<i64, Stop> {
    match &value.0 {
        Value::Int(number) => Ok(*number),
        Value::Text(text) => Err(Stop::Fault(format!("\"{text}\" is no number"))),
    }
}

fn lets(theory: &Theory, scope: &Scope) -> HashMap<String, Result<Leaning, Stop>> {
    let mut kept = HashMap::new();
    for (name, body) in &theory.lets {
        let inner = Scope { lets: &kept, ..*scope };
        let value = inner.eval(body, &[], 0);
        kept.insert(name.clone(), value);
    }
    kept
}

fn learn_step(theory: &mut Theory, record: &Record, before: &[u8], after: &[u8], key: &str) -> Result<(), String> {
    let bound = theory.bind(record)?;
    let leaning = vec![false; before.len()];
    let (none, pending) = (HashMap::new(), HashMap::new());
    let mut found: Vec<(String, Vec<i64>, i64)> = Vec::new();
    {
        let base = Scope { theory, bound: &bound, memory: before, leaning: &leaning, next: after, learning: true, key, lets: &none, pending: &pending };
        let kept = lets(theory, &base);
        let scope = Scope { lets: &kept, ..base };
        for learn in &theory.learns {
            let mut locals = Vec::new();
            let done = scope.each(&learn.loops, &mut locals, &mut |locals| {
                if let Some(when) = &learn.when {
                    match scope.eval(when, locals, 0) {
                        Ok(value) if int(&value)? == 0 => return Ok(()),
                        Ok(_) => {}
                        Err(Stop::Fault(why)) => return Err(Stop::Fault(why)),
                        Err(_) => return Ok(()),
                    }
                }
                let mut key = Vec::new();
                for arg in &learn.args {
                    match scope.eval(arg, locals, 0) {
                        Ok(value) => key.push(int(&value)?),
                        Err(Stop::Fault(why)) => return Err(Stop::Fault(why)),
                        Err(_) => return Ok(()),
                    }
                }
                match scope.eval(&learn.value, locals, 0) {
                    Ok(value) => found.push((learn.name.clone(), key, int(&value)?)),
                    Err(Stop::Fault(why)) => return Err(Stop::Fault(why)),
                    Err(_) => {}
                }
                Ok(())
            });
            if let Err(Stop::Fault(why)) = done {
                return Err(format!("learn {}: {why}", learn.name));
            }
        }
    }
    for (name, key, value) in found {
        let table = theory.tables.entry(name).or_default();
        match table.get(&key) {
            Some(Some(known)) if *known != value => {
                table.insert(key, None);
            }
            Some(_) => {}
            None => {
                table.insert(key, Some(value));
            }
        }
    }
    Ok(())
}

pub fn run(theory: &mut Theory, record: &Record, learn: Range<usize>, exam: Range<usize>, mode: Mode, tally: &mut Tally) -> Result<(), String> {
    let bound = theory.bind(record)?;
    let clocks: HashSet<u32> = bound.names.values().filter(|one| one.2).flat_map(|one| one.0..one.0 + one.1).collect();
    let mut targets: Vec<u32> = Vec::new();
    for rule in &theory.rules {
        if let Target::Name(name) = &rule.target {
            let (at, bytes, _) = bound.names[name];
            targets.extend(at..at + bytes);
        }
    }
    targets.sort();
    targets.dedup();
    let mut before = record.first.clone();
    let mut after = record.first.clone();
    let mut memory: Vec<u8> = Vec::new();
    let mut leaning: Vec<bool> = Vec::new();
    let none = HashMap::new();
    if !exam.is_empty() {
        tally.carried += record.carried.iter().filter(|at| !clocks.contains(at)).count() as u64;
    }
    for (number, step) in record.steps.iter().enumerate() {
        for (at, value) in &step.changes {
            after[*at as usize] = *value;
        }
        if learn.contains(&number) {
            learn_step(theory, record, &before, &after, &step.key)?;
        }
        if exam.contains(&number) {
            if memory.is_empty() || mode == Mode::Leaking {
                memory = before.clone();
                leaning = vec![false; memory.len()];
            }
            tally.steps += 1;
            let mut pending: HashMap<u32, (u8, bool)> = HashMap::new();
            let mut claim: HashMap<u32, usize> = HashMap::new();
            let mut asked: HashSet<u32> = HashSet::new();
            let mut reasons: Vec<String> = Vec::new();
            let empty = HashMap::new();
            let base = Scope { theory, bound: &bound, memory: &memory, leaning: &leaning, next: &after, learning: false, key: &step.key, lets: &none, pending: &empty };
            let kept = lets(theory, &base);
            for (which, rule) in theory.rules.iter().enumerate() {
                let mut writes: Vec<(u32, u8, bool)> = Vec::new();
                let mut asks: Vec<u32> = Vec::new();
                let scope = Scope { lets: &kept, pending: &pending, ..base };
                let mut locals = Vec::new();
                let done = scope.each(&rule.loops, &mut locals, &mut |locals| {
                    if let Some(when) = &rule.when {
                        match scope.eval(when, locals, 0) {
                            Ok(value) if int(&value)? == 0 => return Ok(()),
                            Ok(_) => {}
                            Err(Stop::Silent) => return Ok(()),
                            Err(Stop::Unknown(why)) => {
                                reasons.push(why);
                                return Ok(());
                            }
                            Err(stop) => return Err(stop),
                        }
                    }
                    let (at, bytes) = match &rule.target {
                        Target::Name(name) => {
                            let (at, bytes, _) = scope.named(name)?;
                            (at, bytes)
                        }
                        Target::Byte(address) => (int(&scope.eval(address, locals, 0)?)? as u32, 1),
                    };
                    match scope.eval(&rule.value, locals, 0) {
                        Ok(value) => {
                            let number = int(&value)?;
                            writes.extend((0..bytes).map(|byte| (at + byte, (number >> (8 * byte)) as u8, value.1)));
                        }
                        Err(Stop::Silent) => {}
                        Err(Stop::Unknown(why)) => {
                            asks.extend(at..at + bytes);
                            reasons.push(why);
                        }
                        Err(fault) => return Err(fault),
                    }
                    Ok(())
                });
                match done {
                    Err(Stop::Fault(why)) => return Err(format!("{}: step {}: {why}", rule.text, number + 1)),
                    Err(Stop::Unknown(why)) => reasons.push(why),
                    _ => {}
                }
                for (at, value, leans) in writes {
                    if (at as usize) < memory.len() && !asked.contains(&at) {
                        pending.insert(at, (value, leans));
                        claim.insert(at, which);
                    }
                }
                for at in asks {
                    if (at as usize) < memory.len() {
                        pending.insert(at, (after[at as usize], true));
                        claim.remove(&at);
                        asked.insert(at);
                    }
                }
            }
            for &at in &targets {
                if !pending.contains_key(&at) {
                    pending.insert(at, (memory[at as usize], leaning[at as usize]));
                    claim.insert(at, IMPLIED);
                }
            }
            if !reasons.is_empty() {
                tally.questions += 1;
                for why in reasons {
                    *tally.asked.entry(why).or_default() += 1;
                }
            }
            for (&at, &which) in &claim {
                if clocks.contains(&at) || !record.carried.contains(&at) {
                    continue;
                }
                let (said, leans) = pending[&at];
                let (was, is) = (before[at as usize], after[at as usize]);
                tally.claimed.insert(at);
                let per = tally.per.entry(record.place(at)).or_default();
                if said == is {
                    if was == is {
                        tally.stays += 1;
                    } else if leans {
                        tally.leaning += 1;
                        per[0] += 1;
                    } else {
                        tally.predicted += 1;
                        per[0] += 1;
                    }
                } else {
                    tally.wrong += 1;
                    tally.missed += (was != is) as u64;
                    tally.failed.insert(at);
                    per[2] += 1;
                    if tally.examples.len() < EXAMPLES {
                        let by = if which == IMPLIED { "no rule fired, so it should have stayed".to_string() } else { theory.rules[which].text.clone() };
                        tally.examples.push(format!("{} step {} key {}: {} was {was}, the law said {said}, the game made it {is}; {by}", record.name, number + 1, step.key, record.place(at)));
                    }
                }
            }
            for (at, _) in &step.changes {
                if clocks.contains(at) {
                    tally.clock += 1;
                } else if record.carried.contains(at) && !claim.contains_key(at) {
                    tally.unexplained += 1;
                    tally.per.entry(record.place(*at)).or_default()[1] += 1;
                }
            }
            for (at, (value, leans)) in pending {
                memory[at as usize] = value;
                leaning[at as usize] = leans;
            }
            for &at in &clocks {
                if (at as usize) < memory.len() {
                    memory[at as usize] = after[at as usize];
                    leaning[at as usize] = true;
                }
            }
        }
        for (at, value) in &step.changes {
            before[*at as usize] = *value;
        }
    }
    Ok(())
}
