use crate::fields::{Fields, Test};
use crate::paint::Font;
use crate::way::Way;
use game::Game;
use serde::Deserialize;
use session::World;
use std::collections::BTreeMap;

const MOST: usize = 15;
const TURNS: &str = "D OR CLICK: NEXT PAGE  A: BACK  ESC: CLOSE";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    #[serde(default)]
    at: u32,
    title: String,
    #[serde(default)]
    when: Vec<Test>,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Here {
    #[serde(default)]
    when: Vec<Test>,
    text: String,
    mark: String,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Texts {
    fields: BTreeMap<String, String>,
    names: BTreeMap<String, BTreeMap<String, String>>,
    here: Vec<Here>,
    page: Vec<Page>,
    way: Vec<Way>,
}

#[derive(Default)]
pub struct Book {
    pub here: Vec<Here>,
    pub ways: Vec<Way>,
    pages: Vec<Page>,
}

pub fn whereabouts(all: &[Here], fields: &Fields, w: &World) -> Option<(String, String)> {
    let here = all.iter().find(|here| fields.matches(w, &here.when))?;
    Some((fields.expand(w, &here.text), fields.expand(w, &here.mark)))
}

impl Book {
    pub fn load(game: &Game, files: &[String], fields: &mut Fields) -> Result<Self, String> {
        let mut book = Self::default();
        let mut all = Vec::new();
        for file in files {
            let Some(data) = game.data(file)? else { return Err(format!("{file} is missing")) };
            let texts: Texts = toml::Value::Table(data).try_into().map_err(|e| format!("{file}: {e}"))?;
            fields.join(&texts.fields).map_err(|e| format!("{file}: {e}"))?;
            all.push((file, texts));
        }
        fields.indexed()?;
        for (file, texts) in all {
            for (field, names) in texts.names {
                fields.require(&field).map_err(|e| format!("{file}: {e}"))?;
                for (number, name) in names {
                    let number = number.parse().map_err(|_| format!("{file}: {number} is no number"))?;
                    fields.words.entry(field.clone()).or_default().insert(number, name);
                }
            }
            book.here.extend(texts.here);
            book.pages.extend(texts.page);
            for test in texts.way.iter().flat_map(|way| &way.when) {
                fields.require(&test.name).map_err(|e| format!("{file}: a way: {e}"))?;
            }
            book.ways.extend(texts.way);
        }
        for (name, test) in book.pages.iter().flat_map(|page| page.when.iter().map(move |test| (&page.title, test)))
            .chain(book.here.iter().flat_map(|here| here.when.iter().map(move |test| (&here.text, test))))
        {
            fields.require(&test.name).map_err(|e| format!("{name}: {e}"))?;
        }
        book.pages.sort_by_key(|page| page.at);
        Ok(book)
    }

    pub fn fits(&self, font: &Font) -> Result<(), String> {
        font.fits(TURNS)?;
        for page in &self.pages {
            font.fits(&page.title)?;
            if page.text.trim_end().lines().count() > MOST {
                return Err(format!("{}: a page holds {MOST} lines", page.title));
            }
            let shown = |line| Fields::guard(line).map_or(line, |(_, body)| body).trim_start_matches('>');
            page.text.lines().filter(|line| !line.contains('{')).try_for_each(|line| font.fits(shown(line)))
                .map_err(|e| format!("{}: {e}", page.title))?;
        }
        Ok(())
    }

    fn open(&self, fields: &Fields, w: &World) -> Vec<&Page> {
        self.pages.iter().filter(|page| fields.matches(w, &page.when)).collect()
    }

    pub fn has_pages(&self) -> bool {
        !self.pages.is_empty()
    }

    pub fn now(&self, fields: &Fields, w: &World) -> Vec<(String, Vec<String>)> {
        let shown = |line: &str| Some(fields.expand(w, line)).filter(|text| !text.is_empty() || Fields::guard(line).is_none());
        self.open(fields, w).into_iter().map(|page| (page.title.clone(), page.text.trim_end().lines().filter_map(shown).collect())).collect()
    }

    pub fn leaves(&self, fields: &Fields, w: &World) -> usize {
        1 + self.open(fields, w).len()
    }

    pub fn leaf(&self, fields: &Fields, w: &World, leaf: usize, wide: usize) -> Option<(String, Vec<String>)> {
        let open = self.open(fields, w);
        let page = open.get(leaf.checked_sub(1)?)?;
        let mut lines: Vec<_> = page.text.trim_end().lines().map(|line| fields.expand(w, line)).collect();
        lines.resize(MOST + 1, String::new());
        lines.push(TURNS.to_string());
        Some((heading(&page.title, &format!("{leaf}/{}", open.len()), wide), lines))
    }
}

pub fn heading(title: &str, right: &str, wide: usize) -> String {
    let gap = wide.saturating_sub(title.chars().count() + right.chars().count());
    if gap < 2 { title.to_string() } else { format!("{title}{}{right}", " ".repeat(gap)) }
}
