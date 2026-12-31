use crate::book::Book;
use crate::config::Action;
use crate::fields::{Fields, Test, MONTHS};
use crate::{parse, source, whereabouts};
use game::Game;
use serde::Deserialize;
use session::World;
use std::collections::{BTreeMap, BTreeSet};

const FILE: &str = "manual.toml";

#[derive(Deserialize)]
#[serde(untagged)]
enum Number {
    Page(usize),
    Of(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Leaf {
    #[serde(default)]
    when: Vec<Test>,
    name: String,
    #[serde(default)]
    book: String,
    page: Number,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    key: String,
    #[serde(default)]
    fields: BTreeMap<String, String>,
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    of: BTreeMap<String, BTreeMap<String, usize>>,
    #[serde(default)]
    page: Vec<Leaf>,
    #[serde(default)]
    map: Vec<Leaf>,
}

#[derive(Debug, PartialEq)]
pub struct Place<'a> {
    pub book: &'a str,
    pub page: usize,
    pub name: String,
}

#[derive(Clone, Default, PartialEq)]
pub struct Card {
    pub title: String,
    pub lines: Vec<String>,
}

struct Line {
    change: String,
    when: Vec<Test>,
    text: String,
}

pub struct Leaves {
    pub key: Option<String>,
    fields: Fields,
    names: BTreeSet<String>,
    of: BTreeMap<String, BTreeMap<u32, usize>>,
    all: Vec<Leaf>,
    maps: Vec<Leaf>,
    books: Vec<Book>,
    keys: Vec<Line>,
}

fn always() -> BTreeSet<String> {
    MONTHS.iter().map(|(month, _)| *month).chain(["I"]).map(str::to_string).collect()
}

fn capital(word: &str) -> String {
    let (before, rest) = word.split_at(word.find(char::is_alphabetic).unwrap_or(0));
    let mut rest = rest.chars();
    let first: String = rest.next().into_iter().flat_map(char::to_uppercase).collect();
    format!("{before}{first}{}", rest.as_str())
}

impl Leaves {
    pub fn read(game: &Game) -> Result<Self, String> {
        let cfg = parse(&source(game)?)?;
        let (mut fields, mut books) = (Fields::load(game, &cfg.fields)?, Vec::new());
        for spec in &cfg.change {
            match &spec.action {
                Action::Help { book, .. } if !book.is_empty() => books.push(Book::load(game, book, &mut fields)?),
                _ => {}
            }
        }
        let line = |spec: &crate::config::Spec| {
            let lines = if cfg.chart.is_some() { spec.page_lines() } else { spec.help_lines() };
            lines.into_iter().map(|(when, text)| Line { change: spec.name.clone(), when, text }).collect::<Vec<_>>()
        };
        let keys = cfg.change.iter().flat_map(line).collect();
        let mut leaves = Self { key: None, fields, names: always(), of: BTreeMap::new(), all: Vec::new(), maps: Vec::new(), books, keys };
        if let Some(data) = game.data(FILE)? {
            leaves.join(data).map_err(|why| format!("{FILE}: {why}"))?;
        }
        Ok(leaves)
    }

    fn join(&mut self, data: toml::Table) -> Result<(), String> {
        let table: Table = toml::Value::Table(data).try_into().map_err(|e| format!("{e}"))?;
        self.fields.join(&table.fields)?;
        self.fields.indexed()?;
        for name in &table.names {
            let words = match name.strip_prefix('{').and_then(|name| name.strip_suffix('}')) {
                Some(field) => self.fields.words.get(field).ok_or_else(|| format!("names: there is no list for {field}"))?.values().cloned().collect(),
                None => vec![name.clone()],
            };
            self.names.extend(words.iter().flat_map(|words| words.split(' ')).map(str::to_uppercase));
        }
        for (field, pages) in table.of {
            self.fields.require(&field)?;
            let pages = pages.into_iter().map(|(number, page)| Ok((number.parse().map_err(|_| format!("{number} is no number"))?, page)));
            self.of.insert(field, pages.collect::<Result<_, String>>()?);
        }
        for leaf in table.page.iter().chain(&table.map) {
            leaf.when.iter().try_for_each(|test| self.fields.require(&test.name)).map_err(|why| format!("{}: {why}", leaf.name))?;
            if let Number::Of(field) = &leaf.page {
                self.of.get(field).ok_or_else(|| format!("{}: there is no table of.{field}", leaf.name))?;
            }
        }
        (self.key, self.all, self.maps) = (Some(table.key), table.page, table.map);
        Ok(())
    }

    pub fn has_cards(&self) -> bool {
        self.books.iter().any(Book::has_pages)
    }

    pub fn pages(&self) -> impl Iterator<Item = (&str, usize)> {
        self.all.iter().chain(&self.maps).flat_map(|leaf| {
            let pages = match &leaf.page {
                Number::Page(page) => vec![*page],
                Number::Of(field) => self.of.get(field).into_iter().flat_map(|pages| pages.values().copied()).collect(),
            };
            pages.into_iter().map(|page| (leaf.book.as_str(), page))
        })
    }

    pub fn now(&self, world: &World) -> Option<Place<'_>> {
        self.first(&self.all, world)
    }

    pub fn map(&self, world: &World) -> Option<Place<'_>> {
        self.first(&self.maps, world)
    }

    fn first<'a>(&'a self, leaves: &'a [Leaf], world: &World) -> Option<Place<'a>> {
        leaves.iter().filter(|leaf| self.fields.matches(world, &leaf.when)).find_map(|leaf| {
            let page = match &leaf.page {
                Number::Page(page) => *page,
                Number::Of(field) => *self.of.get(field)?.get(&self.fields.get(world, field)?)?,
            };
            let name = self.spoken(&leaf.name, &self.fields.expand(world, &leaf.name));
            Some(Place { book: &leaf.book, page, name })
        })
    }

    fn spoken(&self, line: &str, text: &str) -> String {
        let bare: String = line.split('{').map(|part| part.split_once('}').map_or(part, |(_, rest)| rest)).collect();
        let own: Vec<_> = bare.split(' ').filter(|_| bare.contains(char::is_lowercase)).collect();
        let calm = |(at, word): (usize, &str)| {
            let is_loud = word.contains(char::is_uppercase) && !word.contains(char::is_lowercase);
            if !is_loud || own.contains(&word) {
                return word.to_string();
            }
            let (low, name) = (word.to_lowercase(), word.trim_matches(|c: char| !c.is_alphanumeric()));
            if at == 0 || self.names.contains(name) { capital(&low) } else { low }
        };
        text.split(' ').enumerate().map(calm).collect::<Vec<_>>().join(" ")
    }

    pub fn named(&self, here: &str) -> String {
        self.spoken("", here)
    }

    pub fn here(&self, world: &World) -> Option<String> {
        self.books.iter().find_map(|book| whereabouts(&book.here, &self.fields, world)).map(|(here, _)| self.named(&here))
    }

    pub fn state(&self, world: &World) -> Vec<(String, String)> {
        let told = |name: &str| (name.to_string(), self.fields.expand(world, &format!("{{{name}}}")).trim().to_string());
        self.fields.all().map(told).filter(|(_, value)| !value.is_empty() && value != "--").collect()
    }

    pub fn cards(&self, world: &World) -> Vec<Card> {
        self.books.iter().flat_map(|book| book.now(&self.fields, world)).map(|(title, lines)| Card { title, lines }).collect()
    }

    pub fn keys(&self, world: &World, on: &[(String, bool)]) -> Vec<String> {
        let is_on = |line: &&Line| on.iter().any(|(name, on)| *on && *name == line.change) && self.fields.matches(world, &line.when);
        self.keys.iter().filter(is_on).flat_map(|line| line.text.lines().map(str::to_string)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_with_a_map_has_a_line_for_each_save_key() {
        let spec: crate::config::Spec = toml::from_str("name = 'Save anywhere'\nkind = 'slots'\nsave = 'f8'\nload = 'f9'\nslot = 'quick'\nhelp = 'Quick save, quick load'").unwrap();
        let texts = |lines: Vec<(Vec<_>, String)>| lines.into_iter().map(|(_, text)| text).collect::<Vec<_>>();
        assert_eq!(texts(spec.page_lines()), ["F8  Quick save", "F9  quick load"]);
        assert_eq!(texts(spec.help_lines()), ["F8 / F9  Quick save, quick load"]);
    }

    #[test]
    fn only_the_first_word_and_names_have_a_capital() {
        let mut fields = Fields::default();
        let islands = [(1, "AGORA"), (24, "GRAN PARADISO")].map(|(number, name)| (number, name.to_string()));
        fields.words.insert("island".into(), BTreeMap::from(islands));
        let mut leaves = Leaves { key: None, fields, names: always(), of: BTreeMap::new(), all: Vec::new(), maps: Vec::new(), books: Vec::new(), keys: Vec::new() };
        let table = |text: &str| text.parse::<toml::Table>().unwrap();
        leaves.join(table("key = 'f12'\nnames = ['{island}', 'Armada']")).unwrap();
        for (line, text, told) in [
            ("", "RAID ON AGORA, ON FOOT", "Raid on Agora, on foot"),
            ("", "HEADQUARTERS, NO CAMPAIGN YET", "Headquarters, no campaign yet"),
            ("", "TRAINING, CHOOSING A VEHICLE", "Training, choosing a vehicle"),
            ("", "THE ARMADA IS COMING, 8 JULY 08:20", "The Armada is coming, 8 July 08:20"),
            ("", "GRAN PARADISO, LATE MAY, ROCKET PACK", "Gran Paradiso, late May, rocket pack"),
            ("{island}, on foot", "AGORA, on foot", "Agora, on foot"),
            ("{island}, {mode}", "AGORA, FLYING SUB", "Agora, flying sub"),
            ("{mode}", "FLYING SUB", "Flying sub"),
            ("Control's desk, yes or no", "Control's desk, yes or no", "Control's desk, yes or no"),
            ("The spell DIALMA", "The spell DIALMA", "The spell DIALMA"),
        ] {
            assert_eq!(leaves.spoken(line, text), told);
        }
        assert!(leaves.join(table("key = 'f12'\nnames = ['{weapon}']")).is_err());
        let own = "key = 'f12'\n[fields]\nmeeting = 'long:START+100'\n[[page]]\nwhen = ['meeting=1']\nname = 'Meeting'\npage = 16";
        assert!(leaves.join(table(&own.replace("[fields]\nmeeting = 'long:START+100'\n", ""))).is_err());
        leaves.join(table(own)).unwrap();
        assert!(leaves.join(table(own)).is_err());
    }
}
