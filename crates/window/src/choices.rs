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
