use chart::{Item, Member, Points, Score};

pub const RECORD: usize = 208;
pub const MOST: usize = 6;
const RACES: [&str; 6] = ["", "Human", "Elf", "Dwarf", "Gnome", "Hobbit"];
const CLASSES: [&str; 8] = ["Fighter", "Mage", "Priest", "Thief", "Bishop", "Samurai", "Lord", "Ninja"];
const ALIGNMENTS: [&str; 4] = ["", "Good", "Neutral", "Evil"];
const STATES: [&str; 8] = ["OK", "Afraid", "Asleep", "Paralysed", "Stoned", "Dead", "Ashes", "Lost"];
pub const BEYOND_HELP: [&str; 2] = [STATES[0], STATES[7]];
const SCORES: [&str; 6] = ["Strength", "I.Q.", "Piety", "Vitality", "Agility", "Luck"];
const SPELLS: [(&str, usize, usize); 2] = [("Mage", 1, 146), ("Priest", 22, 160)];
const LONGEST: usize = 15;
const WEEKS: i32 = 52;
const CARRIES: usize = 8;
const ENTRIES: usize = 13;
const LONG: usize = 6;

pub const STONED: u16 = 4;
pub const DEAD: u16 = 5;
pub const ASHES: u16 = 6;

#[derive(Clone, Copy)]
pub struct Record<'a>(pub &'a [u8]);

fn word(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn long(bytes: &[u8], at: usize) -> i64 {
    [1, 10_000, 100_000_000].iter().enumerate().map(|(which, times)| i64::from(word(bytes, at + 2 * which)) * times).sum()
}

fn named<'a>(names: &[&'a str], which: u16) -> &'a str {
    names.get(usize::from(which)).copied().unwrap_or_default()
}

pub fn class(which: u16) -> &'static str {
    named(&CLASSES, which)
}

pub fn experience(table: &[u8], class: u16, level: u16) -> Option<i64> {
    let row = table.get(usize::from(class) * ENTRIES * LONG..)?.get(..ENTRIES * LONG)?;
    let last = ENTRIES as u16 - 1;
    Some(match level {
        0 => return None,
        _ if level <= last => long(row, usize::from(level) * LONG),
        _ => long(row, usize::from(last) * LONG) + i64::from(level - last) * long(row, 0),
    })
}

impl Record<'_> {
    pub fn word(&self, at: usize) -> u16 {
        word(self.0, at)
    }

    pub fn name(&self) -> Option<String> {
        let size = usize::from(self.0[0]);
        let letters = self.0.get(1..1 + size).filter(|_| (1..=LONGEST).contains(&size))?;
        letters.iter().all(|letter| (32..127).contains(letter)).then(|| String::from_utf8_lossy(letters).into_owned())
    }

    pub fn status(&self) -> u16 {
        self.word(40)
    }

    pub fn level(&self) -> u16 {
        self.word(132)
    }

    pub fn class(&self) -> u16 {
        self.word(36)
    }

    pub fn is_in_town(&self) -> bool {
        self.status() <= ASHES && self.word(32) == 0 && self.word(204) == 0
    }

    pub fn is_whole(&self) -> bool {
        self.name().is_some()
            && (1..RACES.len()).contains(&usize::from(self.word(34)))
            && usize::from(self.class()) < CLASSES.len()
            && usize::from(self.status()) < STATES.len()
            && usize::from(self.word(58)) <= CARRIES
    }

    pub fn carries(&self) -> impl Iterator<Item = [u16; 4]> + '_ {
        let many = usize::from(self.word(58)).min(CARRIES);
        (0..many).map(|which| [0, 2, 4, 6].map(|part| self.word(60 + 8 * which + part)))
    }

    fn scores(&self) -> Vec<Score> {
        let value = |which: usize| i32::from(self.word(44 + which / 3 * 2) >> (which % 3 * 5) & 31);
        SCORES.iter().enumerate().map(|(which, name)| Score { name: name.to_string(), value: value(which) }).collect()
    }

    fn knows(&self, spell: usize) -> bool {
        self.word(138 + spell / 16 * 2) >> (spell % 16) & 1 == 1
    }

    fn points(&self, spells: usize) -> Vec<Points> {
        let schools = SPELLS.iter().enumerate().filter_map(|(which, &(school, first, at))| {
            let end = SPELLS.get(which + 1).map_or(spells + 1, |next| next.1);
            let left: Vec<i32> = (0..7).map(|level| i32::from(self.word(at + 2 * level))).collect();
            let is_theirs = left.iter().any(|&left| left > 0) || (first..end).any(|spell| self.knows(spell));
            is_theirs.then(|| Points { school: school.to_string(), left })
        });
        schools.collect()
    }

    pub fn member(&self, spells: &[String], shield: u16, table: &[u8], item: impl Fn(u16, bool) -> String) -> Member {
        let (class, level, status) = (self.class(), self.level(), self.status());
        Member {
            name: self.name().unwrap_or_default(),
            race: named(&RACES, self.word(34)).to_string(),
            class: named(&CLASSES, class).to_string(),
            alignment: named(&ALIGNMENTS, self.word(42)).to_string(),
            level: i32::from(level),
            age: Some(i32::from(self.word(38)) / WEEKS),
            hp: i32::from(self.word(134) as i16).max(0),
            hp_max: i32::from(self.word(136) as i16),
            status: named(&STATES, status).to_string(),
            is_down: status > 1,
            is_poisoned: self.word(200) as i16 > 0,
            ac: i32::from(self.word(176) as i16) - i32::from(shield as i16),
            gold: long(self.0, 52),
            xp: long(self.0, 124),
            xp_next: experience(table, class, level),
            spells: spells.iter().enumerate().filter(|(which, _)| self.knows(which + 1)).map(|(_, name)| name.clone()).collect(),
            scores: self.scores(),
            items: self
                .carries()
                .map(|[worn, cursed, known, number]| Item { name: item(number, known != 0), is_equipped: worn != 0, is_cursed: cursed != 0, is_unknown: known == 0 })
                .collect(),
            points: self.points(spells.len()),
            ..Member::default()
        }
    }
}
