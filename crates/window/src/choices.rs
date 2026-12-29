use crate::audit::Panel;
use session::Session;
use std::collections::BTreeMap;

pub type Choice = (String, Vec<String>, usize);
pub type Chosen = BTreeMap<String, usize>;

#[derive(Default)]
pub struct Shown {
    pub bar: Option<usize>,
    pub list: Vec<Choice>,
}

pub fn chosen(all: &[Choice]) -> Chosen {
    all.iter().map(|(name, _, which)| (name.clone(), *which)).collect()
}

pub struct His {
    switches: Vec<(String, bool)>,
    choices: Chosen,
}

impl His {
    pub fn now(cfg: &crate::Config, s: &Session) -> His {
        His { switches: s.wishes(cfg.changes(s)), choices: chosen(&cfg.choices(s)) }
    }

    pub fn kept(settings: &crate::Settings) -> His {
        His { switches: settings.changes.iter().map(|(name, on)| (name.clone(), *on)).collect(), choices: settings.choices.clone() }
    }

    pub fn stand(&self, cfg: &crate::Config, s: &mut Session) -> Result<(), String> {
        let mut switches = cfg.changes(s);
        for (name, on) in &mut switches {
            *on = self.switches.iter().find(|his| his.0 == *name).map_or(*on, |his| his.1);
        }
        s.settle(&switches)?;
        cfg.disable_omitted(s)?;
        settle(cfg, s, &self.choices, &Panel::default())
    }
}

pub fn settle(cfg: &crate::Config, s: &mut Session, kept: &Chosen, panel: &Panel) -> Result<(), String> {
    let mut wanted = kept.clone();
    wanted.extend(chosen(&panel.choices));
    for (name, all, now) in cfg.choices(s) {
        if let Some(&which) = wanted.get(&name).filter(|&&which| which < all.len() && which != now) {
            s.choose(&name, which)?;
        }
    }
    Ok(())
}

pub fn choose(cfg: &crate::Config, s: &mut Session, change: usize, which: usize) -> Result<(), String> {
    match cfg.choices(s).get(change) {
        Some((name, all, _)) if which < all.len() => s.choose(name, which),
        _ => Ok(()),
    }
}
