use super::keys::Pane;
use super::maze::{Maze, Spot, RECORD as MAZE, SIZE};
use super::party::{Record, MOST, RECORD as MEMBER};
use super::texts::Texts;
use crate::fields::{At, Fields, Test};
use chart::{Key, Member};
use game::{read, Game};
use serde::Deserialize;
use session::World;

const APART: usize = 0x400;
const PER_BLOCK: usize = 4;
const WINDOWS: usize = 8;
const FRAME: usize = 10;
const LETTER: usize = 2;
const WALKING: u32 = 7;
const NEEDED: [&str; 14] = [
    "state", "level", "x", "y", "facing", "light", "party", "member", "shield", "front", "text_root", "text_tree", "text_index", "text_first",
];

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Where {
    when: Vec<Test>,
    name: String,
    #[serde(default)]
    town: bool,
    #[serde(default)]
    keys: Vec<(String, String)>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    file: String,
    at: usize,
    bytes: usize,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Roster {
    pub file: String,
    at: usize,
    many: usize,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Win {
    pub item: u16,
    pub text: String,
    pub told: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub depth: u8,
    pub treasures: Vec<u16>,
    pub win: Win,
    pub roster: Roster,
    texts: String,
    experience: Table,
    mazes: At,
    near: At,
    spells: Vec<String>,
    here: Vec<Where>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Here {
    Town(String),
    Maze { spot: Spot, facing: u8, name: String, sees: bool },
    Between,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Look {
    pub here: Here,
    pub shield: u16,
    pub party: Vec<u8>,
}

pub struct Wizardry {
    pub spec: Spec,
    fields: Fields,
    texts: Texts,
    experience: Vec<u8>,
}

impl Wizardry {
    pub fn new(game: &Game, spec: Spec, fields: Fields) -> Result<Wizardry, String> {
        NEEDED.iter().try_for_each(|name| fields.require(name))?;
        spec.here.iter().flat_map(|place| &place.when).try_for_each(|test| fields.require(&test.name))?;
        let texts = Texts(read(&game.files.join(&spec.texts))?);
        let Table { file, at, bytes } = &spec.experience;
        let experience = read(&game.files.join(file))?.get(*at..at + bytes).ok_or_else(|| format!("{file} is too short"))?.to_vec();
        Ok(Wizardry { spec, fields, texts, experience })
    }

    fn get(&self, w: &World, name: &str) -> Option<u32> {
        self.fields.get(w, name)
    }

    fn near(&self, w: &World) -> Option<usize> {
        w.find(&self.spec.near.0)
    }

    pub fn maze<'a>(&self, w: &'a World, level: u8) -> Option<Maze<'a>> {
        let known = (1..=self.spec.depth).contains(&level);
        let at = w.find(&self.spec.mazes.0).filter(|_| known)? + APART * (usize::from(level) - 1);
        w.ram.get(at..at + MAZE).map(Maze)
    }

    fn stands(&self, w: &World) -> Option<&Where> {
        self.spec.here.iter().find(|place| self.fields.matches(w, &place.when))
    }

    pub fn keys(&self, w: &World) -> Vec<Key> {
        self.stands(w).map_or(Vec::new(), |place| place.keys.iter().map(|(key, text)| Key { key: key.clone(), text: text.clone() }).collect())
    }

    fn here(&self, w: &World, is_party: bool) -> Option<Here> {
        let Some(place) = self.stands(w) else { return Some(Here::Between) };
        if place.town {
            return Some(Here::Town(place.name.clone()));
        }
        let part = |name: &str| self.get(w, name).map(|number| u8::try_from(number).unwrap_or(u8::MAX));
        let (level, x, y, facing) = (part("level")?, part("x")?, part("y")?, part("facing")?);
        let is_there = is_party && (1..=self.spec.depth).contains(&level) && x < SIZE && y < SIZE && facing < 4;
        Some(match is_there {
            true => {
                let sees = self.get(w, "light")? > 0 && self.get(w, "state")? == WALKING;
                Here::Maze { spot: Spot { level, x, y }, facing, name: place.name.clone(), sees }
            }
            false => Here::Between,
        })
    }

    pub fn look(&self, w: &World) -> Option<Look> {
        if !w.is_up() || self.get(w, "globals")? == 0 {
            return None;
        }
        let many = self.get(w, "party")? as usize;
        let first = self.fields.at(w, "member").filter(|_| many <= MOST)?;
        let party = w.ram.get(first..first + many * MEMBER)?;
        if !party.chunks_exact(MEMBER).all(|member| Record(member).is_whole()) {
            return None;
        }
        Some(Look { here: self.here(w, many > 0)?, shield: self.get(w, "shield")? as u16, party: party.to_vec() })
    }

    fn member(&self, w: &World, record: Record, shield: u16) -> Member {
        record.member(&self.spec.spells, shield, &self.experience, |number, is_known| self.item(w, number, is_known))
    }

    pub fn members(&self, w: &World, look: &Look) -> Vec<Member> {
        look.party.chunks_exact(MEMBER).map(|bytes| self.member(w, Record(bytes), look.shield)).collect()
    }

    pub fn residents(&self, w: &World, look: &Look) -> Vec<Member> {
        let party: Vec<String> = look.party.chunks_exact(MEMBER).filter_map(|bytes| Record(bytes).name()).collect();
        let Roster { at, many, .. } = self.spec.roster;
        let place = |which| at + which / PER_BLOCK * APART + which % PER_BLOCK * MEMBER;
        let records = (0..many).map(place).filter_map(|at| w.file.get(at..at + MEMBER)).map(Record);
        let theirs = records.filter(|record| record.is_whole() && record.is_in_town() && record.name().is_some_and(|name| !party.contains(&name)));
        theirs.map(|record| self.member(w, record, 0)).collect()
    }

    pub fn item(&self, w: &World, number: u16, is_known: bool) -> String {
        self.near(w).and_then(|near| self.texts.item(&self.fields, w, near, number, is_known)).unwrap_or_else(|| format!("Item {number}"))
    }

    pub fn message(&self, w: &World, number: i16) -> Vec<String> {
        self.near(w).map_or(Vec::new(), |near| self.texts.message(&self.fields, w, near, number))
    }

    pub fn panes(&self, w: &World) -> Vec<Pane> {
        let (mut panes, mut window) = (Vec::new(), self.get(w, "front").unwrap_or(0) as usize);
        let Some(near) = self.near(w) else { return panes };
        while window > 0 && panes.len() < WINDOWS && near + window + FRAME <= w.ram.len() {
            let at = near + window;
            let (wide, high) = (usize::from(w.byte(at + 4)).saturating_sub(2), usize::from(w.byte(at + 5)).saturating_sub(2));
            let letters = w.ram.get(at + FRAME..at + FRAME + wide * high * LETTER).unwrap_or_default();
            let plain = |&letter: &u8| if (b' '..=b'~').contains(&letter) { letter as char } else { ' ' };
            panes.push(letters.chunks_exact((wide * LETTER).max(1)).map(|row| row.iter().step_by(LETTER).map(plain).collect()).collect());
            window = usize::from(w.word(at));
        }
        panes
    }

    pub fn is_shown(&self, w: &World, line: &str) -> bool {
        let wanted: String = line.split_whitespace().collect();
        let holds = |pane: &Pane| pane.iter().flat_map(|row| row.split_whitespace()).collect::<String>().contains(&wanted);
        !wanted.is_empty() && self.panes(w).iter().any(holds)
    }
}
