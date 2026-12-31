use crate::page::{Act, Page};
use crate::rows::Row;
use chart::{Casting, Member};
use serde::Deserialize;
use std::path::Path;

pub(crate) const FILE: &str = "spells.toml";
const NOBODY: &str = "Nobody in the party knows a spell yet. The spells of your mages and priests will stand here.";
const HOW: &str = "When the game asks for the name of a spell, click it here and it is typed for you.";
const NOW: &str = "The game asks for the name of a spell. Click one and it is typed for you.";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Spell {
    pub name: String,
    pub school: String,
    pub level: i32,
    pub at: String,
    pub text: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Table {
    spell: Vec<Spell>,
}

pub(crate) fn read(file: &Path) -> Vec<Spell> {
    let Ok(text) = std::fs::read_to_string(file) else { return Vec::new() };
    toml::from_str::<Table>(&text).map(|table| table.spell).map_err(|why| eprintln!("{FILE}: {why}")).unwrap_or_default()
}

fn is_caster(member: &Member) -> bool {
    !member.points.is_empty() || !member.spells.is_empty()
}

fn left(member: &Member, spell: &Spell) -> i32 {
    let points = member.points.iter().find(|points| points.school == spell.school);
    points.and_then(|points| points.left.get(usize::try_from(spell.level - 1).ok()?)).copied().unwrap_or(0)
}

fn is_ready(member: &Member, spell: &Spell, casting: Option<&Casting>, who: usize) -> bool {
    casting.is_some_and(|casting| casting.who == who && spell.at.split(", ").any(|at| at == casting.at)) && left(member, spell) > 0
}

fn listed(all: &[Spell], member: &Member, who: usize, casting: Option<&Casting>) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut school, mut level) = ("", 0);
    for (which, spell) in all.iter().enumerate().filter(|(_, spell)| member.spells.iter().any(|known| known.eq_ignore_ascii_case(&spell.name))) {
        if school != spell.school {
            rows.push(Row::Head(format!("{}: {} spells", member.name, spell.school.to_lowercase())));
            (school, level) = (&spell.school, 0);
        }
        if level != spell.level {
            rows.extend((level > 0).then_some(Row::Gap));
            level = spell.level;
            rows.push(match left(member, spell) {
                0 => Row::Plain(format!("Level {level}: none left until the party rests")),
                many => Row::Lit(format!("Level {level}: {many} left")),
            });
        }
        let act = is_ready(member, spell, casting, who).then_some(Act::Cast(which));
        rows.push(Row::Key([spell.name.clone(), spell.at.clone(), spell.text.clone()], true, act));
    }
    rows
}

impl Page {
    pub(crate) fn casting(&self) -> Option<&Casting> {
        self.atlas.chart.as_ref()?.casting.as_ref().filter(|_| !self.guide.spells.is_empty())
    }

    pub(crate) fn caster(&self) -> Option<usize> {
        let party = &self.atlas.chart.as_ref()?.party;
        let casts = |who: &usize| party.get(*who).is_some_and(is_caster);
        self.atlas.caster.filter(casts).or_else(|| (0..party.len()).find(casts))
    }

    pub(crate) fn spells(&self) -> Vec<Row> {
        let Some((chart, who)) = self.atlas.chart.as_ref().zip(self.caster()) else { return vec![Row::Said(NOBODY.into())] };
        let casters = chart.party.iter().enumerate().filter(|(_, member)| is_caster(member));
        let mut rows = vec![Row::Buttons(casters.map(|(at, member)| (member.name.clone(), String::new(), Act::Caster(at))).collect())];
        rows.push(if self.casting().is_some() { Row::Asked(NOW.into()) } else { Row::Plain(HOW.into()) });
        rows.extend(listed(&self.guide.spells, &chart.party[who], who, self.casting()));
        rows
    }

    pub(crate) fn casts(&mut self, which: usize) {
        let Some(chart) = self.atlas.chart.clone() else { return };
        let Some(spell) = self.guide.spells.get(which).cloned() else { return };
        let ready = self.caster().is_some_and(|who| is_ready(&chart.party[who], &spell, self.casting(), who));
        if ready {
            let keys = spell.name.chars().map(String::from).chain(["enter".to_string()]).filter_map(|key| machine::key_number(&key));
            self.told.presses.lock().unwrap().extend(keys.map(|key| (key, None)));
            println!("the plus page types {}", spell.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chart::Points;

    fn book() -> Vec<Spell> {
        let one = |name: &str, level: i32, at: &str| Spell { name: name.into(), school: "Priest".into(), level, at: at.into(), text: "Helps.".into() };
        vec![one("Dios", 1, "camp, fight"), one("Badios", 1, "fight"), one("Matu", 2, "fight")]
    }

    fn priest() -> Member {
        Member { name: "Maren".into(), spells: vec!["DIOS".into(), "MATU".into()], points: vec![Points { school: "Priest".into(), left: vec![3, 0] }], ..Member::default() }
    }

    #[test]
    fn only_known_spells_with_what_is_left() {
        let rows = listed(&book(), &priest(), 0, None);
        let words = rows.iter().filter(|row| !matches!(row, Row::Gap)).map(|row| match row {
            Row::Head(text) | Row::Lit(text) | Row::Plain(text) => text.clone(),
            Row::Key([name, ..], _, act) => format!("{name}{}", if act.is_some() { "!" } else { "" }),
            _ => String::new(),
        });
        assert_eq!(words.collect::<Vec<_>>(), ["Maren: priest spells", "Level 1: 3 left", "Dios", "Level 2: none left until the party rests", "Matu"]);
    }

    #[test]
    fn a_click_casts_only_what_the_game_would_take_now() {
        let (book, priest, camp) = (book(), priest(), Casting { who: 2, at: "camp".into() });
        let ready = |which: usize, casting: Option<&Casting>, who: usize| is_ready(&priest, &book[which], casting, who);
        assert!(ready(0, Some(&camp), 2) && !ready(0, Some(&camp), 1) && !ready(0, None, 2) && !ready(1, Some(&camp), 2));
        assert!(!ready(2, Some(&Casting { at: "fight".into(), ..camp.clone() }), 2));
    }
}
