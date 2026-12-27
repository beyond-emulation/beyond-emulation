use session::Session;
use std::collections::BTreeMap;

pub type Needs = BTreeMap<String, String>;
pub type Switches = [(String, bool)];

pub fn carried<'a>(needs: &'a Needs, name: &'a str, on: bool) -> Vec<&'a str> {
    let mut all = vec![name];
    let mut at = 0;
    while let Some(&one) = all.get(at) {
        for (who, what) in needs {
            let (from, to) = if on { (who, what) } else { (what, who) };
            if from == one && !all.contains(&to.as_str()) {
                all.push(to);
            }
        }
        at += 1;
    }
    all.reverse();
    all
}

pub fn turn(s: &mut Session, needs: &Needs, name: &str) -> Result<(), String> {
    let there = s.switches();
    let is_on = |id: &str| there.iter().find(|(known, _)| known == id).map(|(_, on)| *on);
    let Some(was) = is_on(name) else { return Ok(()) };
    for id in carried(needs, name, !was) {
        if is_on(id) == Some(was) {
            s.switch(id, !was)?;
        }
    }
    Ok(())
}

pub fn is_served(list: &Switches, needs: &Needs, name: &str) -> bool {
    let is_on = |id: &&str| list.iter().any(|(known, on)| *on && known == id);
    carried(needs, name, true).iter().all(is_on)
}
