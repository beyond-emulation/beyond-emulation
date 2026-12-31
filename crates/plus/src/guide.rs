use crate::keys::{self, Cells};
use crate::manual::Manual;
use crate::spells::{self, Spell};
use chart::Chart;
use game::Game;
use layer::{Card, Leaves, Place};
use session::Session;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LOOKS: Duration = Duration::from_millis(200);
const RUNS: u32 = 5;

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Spot {
    pub book: usize,
    pub page: Option<usize>,
    pub name: String,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Now {
    pub spot: Spot,
    pub map: Spot,
    pub here: String,
    pub cards: Vec<Card>,
    pub keys: Vec<Cells>,
    pub stands: bool,
}

#[derive(Default)]
struct Look {
    at: Option<Instant>,
    spot: Spot,
    titles: Vec<String>,
}

#[derive(Clone, Default)]
pub struct Guide {
    pub manual: Manual,
    pub(crate) kept: PathBuf,
    pub(crate) name: String,
    pub(crate) spells: Arc<Vec<Spell>>,
    is_charted: bool,
    leaves: Option<Arc<Leaves>>,
    look: Arc<Mutex<Look>>,
    looks: Arc<AtomicU32>,
    now: Arc<Mutex<Now>>,
    chart: Arc<Mutex<Option<Arc<Chart>>>>,
    state: Arc<Mutex<Vec<(String, String)>>>,
}

impl Guide {
    pub fn of(game: &Game, manual: Option<&Manual>) -> Self {
        let mut manual = manual.cloned().unwrap_or_default();
        manual.find(game);
        let leaves = Leaves::read(game).map_err(|why| eprintln!("the plus page does not follow the game: {why}")).ok();
        for (book, page) in leaves.iter().flat_map(|leaves| leaves.pages()) {
            match manual.named(book).and_then(|which| manual.0.get(which)) {
                None if !manual.0.is_empty() => eprintln!("there is no booklet {book}"),
                Some(booklet) if booklet.pages() > 0 && !booklet.has(page) => eprintln!("{} has no page {page}", booklet.label),
                _ => {}
            }
        }
        let tables = std::fs::read_to_string(game.path("layer.toml")).ok().and_then(|text| toml::from_str::<toml::Table>(&text).ok());
        let is_charted = tables.is_some_and(|tables| tables.contains_key("chart"));
        let spells = Arc::new(spells::read(&game.path(spells::FILE)));
        Self { manual, is_charted, spells, name: game.name.clone(), kept: game.out.join("plus.toml"), leaves: leaves.map(Arc::new), ..Self::default() }
    }

    pub fn key(&self) -> Option<&str> {
        self.leaves.as_ref()?.key.as_deref().filter(|_| self.manual.has_pages())
    }

    pub fn named(&self, here: &str) -> String {
        self.leaves.as_ref().map_or_else(|| here.to_string(), |leaves| leaves.named(here))
    }

    pub(crate) fn has_cards(&self) -> bool {
        self.leaves.as_ref().is_some_and(|leaves| leaves.has_cards())
    }

    pub fn look(&self, s: &mut Session) {
        let mut look = self.look.lock().unwrap();
        if look.at.is_some_and(|at| at.elapsed() < LOOKS) {
            return;
        }
        look.at = Some(Instant::now());
        self.looks.fetch_add(1, Ordering::Relaxed);
        self.takes_chart(s);
        let Some(leaves) = &self.leaves else { return };
        let (on, stands) = (s.switches(), s.stands());
        let world = s.world();
        let spot = self.spot(leaves.now(&world));
        let cards = leaves.cards(&world);
        *self.state.lock().unwrap() = leaves.state(&world);
        let fresh = Look { at: Some(Instant::now()), spot: spot.clone(), titles: cards.iter().map(|card| card.title.clone()).collect() };
        if fresh.spot == look.spot && fresh.titles == look.titles {
            let here = leaves.here(&world).unwrap_or_default();
            let seen = Now { spot, map: self.spot(leaves.map(&world)), here, cards, keys: leaves.keys(&world, &on).iter().flat_map(|line| keys::rows(line)).collect(), stands };
            let mut now = self.now.lock().unwrap();
            if *now != seen {
                *now = seen;
            }
        }
        *look = fresh;
    }

    fn takes_chart(&self, s: &Session) {
        let Some(new) = layer::chart(s) else { return };
        let mut chart = self.chart.lock().unwrap();
        if chart.as_ref().is_none_or(|old| **old != *new) {
            *chart = Some(Arc::new(new.clone()));
        }
    }

    fn spot(&self, place: Option<Place>) -> Spot {
        let Some(Place { book, page, name }) = place else { return Spot::default() };
        let book = self.manual.named(book);
        let page = book.and_then(|book| self.manual.0.get(book)).filter(|booklet| booklet.pages() > 0).map(|booklet| booklet.leaf_of(page));
        Spot { book: book.unwrap_or(0), page, name }
    }

    pub(crate) fn runs(&self) -> bool {
        self.looks.load(Ordering::Relaxed) >= RUNS
    }

    pub(crate) fn state(&self) -> Vec<(String, String)> {
        self.state.lock().unwrap().clone()
    }

    pub fn charts(&self) -> bool {
        self.is_charted || std::env::var_os(crate::atlas::SWITCH).is_some()
    }

    pub(crate) fn for_the_map(&self) -> Self {
        Self { manual: Manual::default(), kept: self.kept.with_file_name("plus-map.toml"), ..self.clone() }
    }

    pub(crate) fn chart(&self, known: Option<&Arc<Chart>>) -> Option<Arc<Chart>> {
        let chart = self.chart.lock().unwrap();
        chart.as_ref().filter(|chart| known.is_none_or(|known| !Arc::ptr_eq(known, chart))).cloned()
    }

    pub(crate) fn now(&self, known: &Now) -> Option<Now> {
        let now = self.now.lock().unwrap();
        (*now != *known).then(|| now.clone())
    }
}
