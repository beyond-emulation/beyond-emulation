use crate::observe::Reader;
use crate::route::{drive, Action};
use crate::{read, Result};
use game::Game;
use serde::Deserialize;
use session::Session;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    when: Option<String>,
    keys: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Routine {
    until: Option<String>,
    limit: Option<u32>,
    steps: Vec<Step>,
}

pub fn run(
    game: &Game,
    reader: &Reader,
    s: &mut Session,
    name: &str,
    goal: &str,
    log: &mut Vec<Action>,
) -> Result<bool> {
    let all: BTreeMap<String, Routine> = read(&game.path("play/scripts.toml"))?;
    let script = all.get(name).ok_or_else(|| {
        format!(
            "no script {name}, known: {}",
            all.keys().cloned().collect::<Vec<_>>().join(", ")
        )
    })?;
    for test in script
        .until
        .iter()
        .chain(script.steps.iter().filter_map(|step| step.when.as_ref()))
    {
        reader.validate(test)?;
    }
    let done = |s: &mut Session| {
        (!goal.is_empty() && reader.matches(s, goal))
            || script.until.as_ref().is_some_and(|test| reader.matches(s, test))
    };
    let first = log.len();
    for _ in 0..script.limit.unwrap_or(1) {
        let before = log.len();
        for step in &script.steps {
            if done(s) {
                return Ok(true);
            }
            if step.when.as_ref().is_none_or(|test| reader.matches(s, test)) {
                log.push(drive(reader, s, step.keys.replace(';', "\n"), goal, None)?);
            }
        }
        if before == log.len() {
            break;
        }
    }
    let ok = done(s) || (script.until.is_none() && first != log.len());
    if !ok {
        println!(
            "script {name} stopped after {} actions without reaching its condition",
            log.len() - first
        );
    }
    Ok(ok)
}
