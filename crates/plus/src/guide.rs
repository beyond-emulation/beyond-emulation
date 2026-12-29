use crate::keys::{self, Cells};
use crate::manual::Manual;
use game::Game;
use layer::{Card, Leaves};
use session::Session;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LOOKS: Duration = Duration::from_millis(200);
const RUNS: u32 = 5;

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Spot {
    pub page: Option<usize>,
    pub name: String,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Now {
    pub spot: Spot,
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
    leaves: Option<Arc<Leaves>>,
    look: Arc<Mutex<Look>>,
    looks: Arc<AtomicU32>,
    now: Arc<Mutex<Now>>,
    state: Arc<Mutex<Vec<(String, String)>>>,
}

impl Guide {
    pub fn of(game: &Game, manual: Option<&Manual>) -> Self {
        let mut manual = manual.cloned().unwrap_or_default();
        manual.find(game);
        let leaves = Leaves::read(game).map_err(|why| eprintln!("the plus page does not follow the game: {why}")).ok();
        for page in leaves.iter().flat_map(|leaves| leaves.pages()).filter(|&page| manual.pages() > 0 && !manual.has(page)) {
            eprintln!("the manual has no page {page}");
        }
        Self { manual, name: game.name.clone(), kept: game.out.join("plus.toml"), leaves: leaves.map(Arc::new), ..Self::default() }
    }

    pub fn key(&self) -> Option<&str> {
        self.leaves.as_ref()?.key.as_deref().filter(|_| self.manual.pages() > 0)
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
        let Some(leaves) = &self.leaves else { return };
        let (on, stands) = (s.switches(), s.stands());
        let world = s.world();
        let spot = leaves.at(&world).map_or_else(Spot::default, |(page, name)| Spot { page: Some(self.manual.leaf_of(page)), name });
        let cards = leaves.cards(&world);
        *self.state.lock().unwrap() = leaves.state(&world);
        let fresh = Look { at: Some(Instant::now()), spot: spot.clone(), titles: cards.iter().map(|card| card.title.clone()).collect() };
        if fresh.spot == look.spot && fresh.titles == look.titles {
            let here = leaves.here(&world).unwrap_or_default();
            let seen = Now { spot, here, cards, keys: leaves.keys(&world, &on).iter().flat_map(|line| keys::rows(line)).collect(), stands };
            let mut now = self.now.lock().unwrap();
            if *now != seen {
                *now = seen;
            }
        }
        *look = fresh;
    }

    pub(crate) fn runs(&self) -> bool {
        self.looks.load(Ordering::Relaxed) >= RUNS
    }

    pub(crate) fn state(&self) -> Vec<(String, String)> {
        self.state.lock().unwrap().clone()
    }

    pub(crate) fn now(&self, known: &Now) -> Option<Now> {
        let now = self.now.lock().unwrap();
        (*now != *known).then(|| now.clone())
    }
}
