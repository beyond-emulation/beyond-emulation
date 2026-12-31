mod keys;
mod maze;
mod news;
mod party;
mod texts;
mod wizardry;

use crate::fields::Fields;
use chart::{Casting, Chart, Entry, Facing, Key, Kind, Level, Member, Place, Square, What, TOWN};
use game::{read, write, Game};
use maze::{opposite, Side, Spot, CHUTE, ELEVATOR, MESSAGE, SIZE, TRANSFER};
use news::Known;
use party::{Record, BEYOND_HELP, RECORD};
use session::{Change, Moment, Put, Take, World};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
pub use wizardry::Spec;
use wizardry::{Here, Look, Wizardry};

const NAME: &str = "Chart";
const STEADY: u8 = 2;
const READS_EVERY: u64 = 500;
const KEYS_EVERY: u8 = 5;
const FORM: u64 = 1;
const DISK_LEFT: &str = "disk.left";
const CHART_LEFT: &str = "chart.left";
const FACINGS: [Facing; 4] = [Facing::North, Facing::East, Facing::South, Facing::West];
const WHATS: [What; 10] = [
    What::Other, What::Depth, What::Level, What::Death, What::Cure, What::Item, What::Moved, What::Answer, What::Message, What::Win,
];

#[derive(Clone, Default, PartialEq)]
struct Kept {
    squares: BTreeMap<Spot, bool>,
    secrets: BTreeSet<Side>,
    at: Option<Side>,
    known: BTreeMap<String, Known>,
    treasures: BTreeSet<u16>,
    journal: Vec<Entry>,
}

struct Reading {
    spot: Spot,
    lines: Vec<String>,
}

pub struct Trail {
    game: Wizardry,
    out: PathBuf,
    kept: Kept,
    look: Option<Look>,
    steady: u8,
    reading: Option<Reading>,
    is_begun: bool,
    was_up: bool,
    is_new: bool,
    is_asking: bool,
    read_at: u64,
    turn: u8,
    offered: (Vec<Key>, Option<Casting>),
    chart: Chart,
}

fn entry(number: usize, spot: Spot, what: What, text: String) -> Entry {
    Entry { number: number as u32, level: i32::from(spot.level), x: i32::from(spot.x), y: i32::from(spot.y), what, text }
}

fn article(word: &str) -> &str {
    if word.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" }
}

impl Kept {
    fn note(&mut self, spot: Spot, what: What, text: String) {
        self.journal.push(entry(self.journal.len() + 1, spot, what, text));
    }

    fn has(&self, spot: Spot, what: What) -> bool {
        let place = (i32::from(spot.level), i32::from(spot.x), i32::from(spot.y));
        self.journal.iter().any(|entry| entry.what == what && (entry.level, entry.x, entry.y) == place)
    }

    fn put(&self, to: &mut Put) {
        let side = |&(spot, facing): &Side| spot.number() | u64::from(facing) << 24;
        to.number(FORM);
        to.list(self.squares.iter().map(|(spot, is_met)| spot.number() | u64::from(*is_met) << 24));
        to.list(self.secrets.iter().map(side));
        to.option(self.at.as_ref().map(side));
        to.number(self.known.len() as u64);
        for (name, known) in &self.known {
            to.text(name);
            to.list([known.status, known.level, known.class].map(u64::from));
        }
        to.list(self.treasures.iter().map(|&item| u64::from(item)));
        to.number(self.journal.len() as u64);
        for Entry { level, x, y, what, text, .. } in &self.journal {
            to.list([*level, *x, *y].map(|number| number as u64));
            to.number(WHATS.iter().position(|known| known == what).unwrap_or(0) as u64);
            to.text(text);
        }
    }

    fn take(from: &mut Take) -> Result<Kept, String> {
        let side = |number: u64| (Spot::from_number(number), (number >> 24) as u8 % 4);
        if from.number()? != FORM {
            return Err("the chart was kept by a newer program".into());
        }
        let mut kept = Kept {
            squares: from.list()?.into_iter().map(|number| (Spot::from_number(number), number >> 24 & 1 == 1)).collect(),
            secrets: from.list()?.into_iter().map(side).collect(),
            at: from.option()?.map(side),
            ..Kept::default()
        };
        for _ in 0..from.number()? {
            let name = from.text()?;
            let [status, level, class] = from.list()?.try_into().map_err(|_| "a member of the party does not fit")?;
            kept.known.insert(name, Known { status: status as u16, level: level as u16, class: class as u16 });
        }
        kept.treasures = from.list()?.into_iter().map(|item| item as u16).collect();
        for _ in 0..from.number()? {
            let [level, x, y] = from.list()?.try_into().map_err(|_| "a place of the journal does not fit")?;
            let spot = Spot { level: level as u8, x: x as u8, y: y as u8 };
            let what = WHATS.get(from.small::<usize>()?).copied().unwrap_or_default();
            kept.note(spot, what, from.text()?);
        }
        Ok(kept)
    }
}

impl Trail {
    pub fn new(game: &Game, spec: Spec, fields: Fields) -> Result<Trail, String> {
        let depth = i32::from(spec.depth);
        Ok(Trail {
            game: Wizardry::new(game, spec, fields)?,
            out: game.out.clone(),
            kept: Kept::default(),
            look: None,
            steady: 0,
            reading: None,
            is_begun: false,
            was_up: false,
            is_new: false,
            is_asking: false,
            read_at: 0,
            turn: 0,
            offered: Default::default(),
            chart: Chart { depth, ..Chart::default() },
        })
    }

    pub fn chart(&self) -> &Chart {
        &self.chart
    }

    fn go_on_with(&mut self, disk: &str) {
        let left = read(&self.out.join(DISK_LEFT)).and_then(|bytes| Moment::from_bytes(&bytes));
        if !left.is_ok_and(|left| left.origin.disk == disk) {
            return;
        }
        if let Some(kept) = read(&self.out.join(CHART_LEFT)).ok().and_then(|bytes| Kept::take(&mut Take::new(&bytes)).ok()) {
            self.kept = kept;
            self.is_new = true;
        }
    }

    fn put_aside(&self) {
        let mut to = Put::default();
        self.kept.put(&mut to);
        if let Err(why) = write(&self.out.join(CHART_LEFT), &to.into_bytes()) {
            eprintln!("the map and the journal were not kept: {why}");
        }
    }

    fn settle(&mut self, w: &World, look: &Look) {
        let before = (self.kept.clone(), self.chart.place.clone(), self.chart.party.clone());
        match &look.here {
            Here::Town(name) => {
                (self.kept.at, self.reading) = (None, None);
                self.chart.place = Some(Place { level: TOWN, name: name.clone(), ..Place::default() });
            }
            Here::Maze { spot, facing, name, sees } => {
                self.arrive(w, (*spot, *facing), *sees);
                self.chart.place = Some(Place {
                    level: i32::from(spot.level),
                    x: i32::from(spot.x),
                    y: i32::from(spot.y),
                    facing: FACINGS[usize::from(*facing)],
                    name: name.clone(),
                });
            }
            Here::Between => {}
        }
        self.hear(w, look);
        self.chart.party = self.game.members(w, look);
        let is_new = std::mem::take(&mut self.is_new) || before.0 != self.kept;
        if is_new {
            self.draw(w);
        }
        if is_new || (&before.1, &before.2) != (&self.chart.place, &self.chart.party) {
            self.chart.revision += 1;
        }
    }

    fn arrive(&mut self, w: &World, to: Side, sees: bool) {
        let from = self.kept.at.replace(to);
        let (spot, facing) = to;
        let Some(maze) = self.game.maze(w, spot.level) else { return };
        let is_first = !self.kept.squares.keys().any(|known| known.level == spot.level);
        let is_back = self.reading.as_ref().is_some_and(|reading| from.is_some_and(|from| from.0 == reading.spot));
        if let Some(from) = from.filter(|from| from.0 != spot) {
            self.travel(w, from, spot);
        }
        if is_first {
            self.kept.note(spot, What::Depth, format!("The party reached maze level {} for the first time.", spot.level));
        }
        if from.is_none_or(|from| from.0 != spot) {
            if !is_back {
                self.reading = None;
            }
            self.stand(w, spot);
        }
        if sees {
            self.kept.secrets.extend(maze.secrets_in_view(spot, facing));
        }
    }

    fn stand(&mut self, w: &World, spot: Spot) {
        let Some(maze) = self.game.maze(w, spot.level) else { return };
        let is_met = maze.meaning(spot).0 != Kind::Plain;
        *self.kept.squares.entry(spot).or_default() |= is_met;
        let (kind, data) = maze.special(spot);
        if kind == MESSAGE && !self.kept.has(spot, What::Message) {
            self.reading = Some(Reading { spot, lines: self.game.message(w, data[1]) });
        }
    }

    fn travel(&mut self, w: &World, (from, facing): Side, to: Spot) {
        let Some(maze) = self.game.maze(w, from.level) else { return };
        let ahead = from.next(facing);
        let way = [facing, 0, 1, 2, 3].into_iter().find(|&facing| from.next(facing) == to);
        if let Some(way) = way {
            for side in [(from, way), (to, opposite(way))] {
                if maze.is_secret(side) {
                    self.kept.secrets.insert(side);
                }
            }
            return;
        }
        if maze.special(from).0 == ELEVATOR {
            return;
        }
        let Some(by) = [from, ahead].into_iter().find(|&spot| maze.target(spot) == Some(to)) else {
            self.kept.note(to, What::Moved, format!("The party was teleported from {} to {}.", self.told(from, to), to.told()));
            return;
        };
        let kind = maze.special(by).0;
        self.stand(w, by);
        if self.kept.has(by, What::Moved) {
            return;
        }
        match kind {
            CHUTE => self.kept.note(by, What::Moved, format!("The party fell down a chute to level {}.", to.level)),
            TRANSFER if to.level == by.level => self.kept.note(by, What::Moved, format!("A teleporter moved the party from {} to {}.", by.told(), to.told())),
            TRANSFER => self.kept.note(by, What::Moved, format!("A teleporter moved the party to level {}, {}.", to.level, to.told())),
            _ => {}
        }
    }

    fn told(&self, from: Spot, to: Spot) -> String {
        if from.level == to.level { from.told() } else { format!("level {}", from.level) }
    }

    fn hear(&mut self, w: &World, look: &Look) {
        let spot = match (&look.here, self.kept.at) {
            (Here::Town(_), _) | (_, None) => Spot::default(),
            (_, Some((spot, _))) => spot,
        };
        for record in look.party.chunks_exact(RECORD).map(Record) {
            let Some(name) = record.name() else { continue };
            let now = Known::of(record);
            let was = self.kept.known.insert(name.clone(), now);
            for (what, text) in was.map_or(Vec::new(), |was| now.news(was, &name)) {
                self.kept.note(spot, what, text);
            }
            for [_, _, is_known, number] in record.carries() {
                if self.game.spec.treasures.contains(&number) && self.kept.treasures.insert(number) && was.is_some() {
                    let item = self.game.item(w, number, is_known != 0);
                    let what = if is_known != 0 { format!("the {item}") } else { format!("{} {item}, not identified yet", article(&item)) };
                    self.kept.note(spot, What::Item, format!("{name} now carries {what}."));
                }
            }
        }
    }

    fn cheer(&mut self, w: &World) {
        let win = &self.game.spec.win;
        let may_win = self.kept.treasures.contains(&win.item) && self.look.as_ref().is_some_and(|look| matches!(look.here, Here::Town(_)));
        if may_win && !self.kept.has(Spot::default(), What::Win) && self.game.is_shown(w, &win.text) {
            self.kept.note(Spot::default(), What::Win, win.told.clone());
            self.draw(w);
            self.chart.revision += 1;
        }
    }

    fn overhear(&mut self, w: &World) {
        let is_shown = self.reading.as_ref().is_some_and(|reading| reading.lines.first().is_some_and(|line| self.game.is_shown(w, line)));
        if let Some(Reading { spot, lines }) = self.reading.take_if(|_| is_shown) {
            self.kept.note(spot, What::Message, lines.join(" "));
            self.draw(w);
            self.chart.revision += 1;
        }
    }

    fn welcome(&mut self, w: &World) {
        let is_town = self.look.as_ref().filter(|look| matches!(look.here, Here::Town(_)));
        if std::mem::replace(&mut self.is_asking, is_town.is_some() && w.now.wrapping_sub(self.read_at) >= READS_EVERY) {
            self.read_at = w.now;
            let roster = is_town.map_or(Vec::new(), |look| self.game.residents(w, look));
            if self.chart.roster != roster {
                self.chart.roster = roster;
                self.chart.revision += 1;
            }
            self.is_asking = false;
        }
    }

    fn offer(&mut self, w: &World) {
        self.turn = (self.turn + 1) % KEYS_EVERY;
        if self.turn > 0 {
            return;
        }
        let names = |members: &[Member]| members.iter().map(|member| member.name.clone()).collect::<Vec<_>>();
        let ill = self.chart.roster.iter().filter(|member| !BEYOND_HELP.contains(&member.status.as_str())).map(|member| member.name.clone()).collect::<Vec<_>>();
        let (panes, party) = (self.game.panes(w), names(&self.chart.party));
        let shown = keys::keys(&panes, &party, &names(&self.chart.roster), &ill);
        let offered = (if shown.is_empty() { self.game.keys(w) } else { shown }, keys::casting(&panes, &party));
        if self.offered == offered && (&self.chart.keys, &self.chart.casting) != (&offered.0, &offered.1) {
            (self.chart.keys, self.chart.casting) = offered.clone();
            self.chart.revision += 1;
        }
        self.offered = offered;
    }

    fn draw(&mut self, w: &World) {
        let mut levels: BTreeMap<u8, Vec<Square>> = BTreeMap::new();
        for (&spot, &is_met) in &self.kept.squares {
            let Some(maze) = self.game.maze(w, spot.level) else { continue };
            let faces = [0, 1, 2, 3].map(|facing| maze.face((spot, facing), self.kept.secrets.contains(&(spot, facing))));
            let (kind, text) = if is_met { maze.meaning(spot) } else { Default::default() };
            levels.entry(spot.level).or_default().push(Square { x: i32::from(spot.x), y: i32::from(spot.y), faces, kind, text });
        }
        let level = |(number, squares)| Level { number: i32::from(number), width: i32::from(SIZE), height: i32::from(SIZE), squares, ..Level::default() };
        self.chart.levels = levels.into_iter().map(level).collect();
        self.chart.journal.clone_from(&self.kept.journal);
    }
}

impl Change for Trail {
    fn name(&self) -> &str {
        NAME
    }

    fn is_onlooker(&self) -> bool {
        true
    }

    fn reads(&self) -> Option<&str> {
        self.is_asking.then_some(&self.game.spec.roster.file)
    }

    fn keep(&self, to: &mut Put) {
        self.kept.put(to);
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        self.kept = Kept::take(from)?;
        (self.look, self.steady, self.reading, self.is_begun, self.is_new) = (None, 0, None, true, true);
        self.chart.place = None;
        self.chart.roster.clear();
        self.chart.keys.clear();
        self.chart.casting = None;
        Ok(())
    }

    fn tick(&mut self, w: &mut World) {
        if !std::mem::replace(&mut self.is_begun, true) {
            self.go_on_with(w.disk);
        }
        let is_up = w.is_up();
        if std::mem::replace(&mut self.was_up, is_up) && !is_up {
            self.put_aside();
            self.chart.place = None;
            self.chart.keys.clear();
            self.chart.casting = None;
            self.chart.revision += 1;
        }
        let Some(look) = self.game.look(w) else { return };
        self.offer(w);
        if self.look.as_ref() != Some(&look) {
            (self.look, self.steady) = (Some(look), 0);
            return;
        }
        self.steady = self.steady.saturating_add(1);
        if self.steady == STEADY {
            self.settle(w, &look);
        }
        if self.reading.is_some() {
            self.overhear(w);
        }
        self.cheer(w);
        self.welcome(w);
    }
}
