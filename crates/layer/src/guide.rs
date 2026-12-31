use crate::config::{Action, Key, Spec, Stick};
use crate::controls::Shared;
use crate::detour::{Field, Lead};
use crate::fields::{At, Fields, Test};
use crate::way::Way;
use serde::Deserialize;
use session::{Canvas, Change, Put, Take, World};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

const WINDS: [&str; 8] = ["North", "North-east", "East", "South-east", "South", "South-west", "West", "North-west"];
const SIDES: [&str; 4] = ["ahead", "the right", "behind", "the left"];
const AHEAD: f64 = 12.;
const STILL_AHEAD: f64 = 18.;
const A_LITTLE: f64 = 40.;
const BEHIND: f64 = 150.;
const FRESH: u64 = 6000;
const COUNTED: f64 = 40.;
const PUSHED: i32 = 500;
const MOVED: f64 = 0.5;
const PASSED: f64 = 5.;
const DETOUR: f64 = 1.5;
const MEET: &str = "meet";
const GET_OUT: &str = "out";
const ON_FOOT: [&str; 2] = ["box", "mine"];
const ASTRAY: u32 = 3;
const SURE: f64 = 3.;
const CLOSER: f64 = 3.;
const BESIDE: f64 = 10.;
const BLINK: u64 = 800;
const SHORE_AHEAD: f64 = 20.;
const LEAD_LASTS: u64 = 2000;
const LEADS_KEPT: usize = 32;
const RIDES_TRIED: usize = 4;
const GETTING_IN: u64 = 2000;
const VILLAGE: usize = 41;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word {
    #[serde(default)]
    when: Vec<Test>,
    /// Only so near to the place.
    within: Option<f64>,
    /// Only while the nose points at it, or only while it does not.
    aimed: Option<bool>,
    /// Only while a shot from here would go like this.
    #[serde(default)]
    shot: Vec<Shot>,
    /// Only when shots from here have gone astray.
    #[serde(default)]
    astray: bool,
    say: String,
}

/// Where a shot passes the thing it is meant for: far or a little too high or too low, or a hill stands before it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shot {
    Hit,
    Over,
    High,
    Low,
    Under,
    Hill,
}

/// What he wants of the one the step is about.
#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Talk {
    /// How to win them over.
    way: String,
    /// What to choose of what they offer; nothing: it is enough that they help.
    ask: String,
    /// How the game itself shows that he has got it.
    got: Vec<Vec<Test>>,
}

/// One step of the way: the number on the map it leads to, what stands there, what to do there, and how the game itself shows that it is done.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub to: String,
    go: String,
    #[serde(default, rename = "do")]
    act: Vec<Word>,
    /// The guide's own words for such a place, after those of the step.
    #[serde(default)]
    like: Vec<String>,
    /// What to take along, said on the way while nobody shoots.
    #[serde(default)]
    on: Vec<Word>,
    #[serde(default)]
    done: Vec<Vec<Test>>,
    near: Option<f64>,
    /// Turns of a road that is known to be open, first to last.
    #[serde(default)]
    by: Vec<[f64; 2]>,
    talk: Option<Talk>,
    /// The kinds of building that must go: the way leads to the nearest of them that still stands.
    #[serde(default)]
    hit: Vec<u8>,
    /// The one who stands at the place is to be shot.
    #[serde(default)]
    shoot: bool,
    /// The vehicles that get there, if not all of the guide's do.
    #[serde(default)]
    ride: Vec<u32>,
}

impl Step {
    fn number(&self) -> &str {
        self.to.split(',').next().unwrap_or_default()
    }

    fn is_reached_on_foot(&self) -> bool {
        self.talk.is_some() || self.like.iter().any(|like| ON_FOOT.contains(&like.as_str()))
    }

    /// The places still to come on the way from here: the turns that lie before him and cost no great detour, and the goal.
    fn way(&self, here: [f64; 2], goal: [f64; 2]) -> Vec<[f64; 2]> {
        let left = apart(here, goal);
        let is_ahead = |turn: &[f64; 2]| apart(*turn, goal) + PASSED < left && apart(here, *turn) + apart(*turn, goal) < DETOUR * left;
        let from = self.by.iter().position(is_ahead).unwrap_or(self.by.len());
        self.by[from..].iter().copied().chain([goal]).collect()
    }

    pub fn check(&self, fields: &Fields) -> Result<(), String> {
        let got = self.talk.iter().flat_map(|talk| talk.got.iter().flatten());
        self.done.iter().flatten().chain(got).chain(self.act.iter().chain(&self.on).flat_map(|word| &word.when)).try_for_each(|test| fields.require(&test.name))
    }
}

/// Things that fly at him: a table of the game's, one row a thing.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fire {
    at: At,
    count: usize,
    size: usize,
    kind: usize,
    kinds: [u16; 2],
    place: [usize; 2],
    aim: [usize; 2],
    within: i32,
    ms: u64,
    say: String,
    /// The same, short, where he already has something to do.
    here: String,
}

/// What he holds to go forward, by the way he travels.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Push {
    #[serde(default)]
    when: Vec<Test>,
    /// The game counts his steps although he stands: the place alone tells.
    #[serde(default)]
    treads: bool,
    keys: Vec<Key>,
    sticks: Vec<Stick>,
}

/// He pushes on and stands: said until he is some way off.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Block {
    push: Vec<Push>,
    speed: String,
    after: u64,
    away: f64,
    say: String,
}

/// What to click while he talks, by the page of the talk.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Talking {
    when: Vec<Test>,
    /// Said while the talk shows him something else, such as the map.
    #[serde(default)]
    aside: Vec<Word>,
    pages: Vec<Word>,
    done: String,
    offers: Option<Offers>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Offers {
    when: Vec<Test>,
    at: At,
    size: usize,
    most: usize,
    pictures: BTreeMap<String, u16>,
}

/// Vehicles that stand about: a table of the game's, one row a vehicle. Said when he is on foot and the way is long.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rides {
    when: Vec<Test>,
    at: At,
    from: String,
    count: usize,
    size: usize,
    place: [usize; 2],
    unit: f64,
    kind: usize,
    names: String,
    /// The byte and the bits that say it still stands there.
    stands: (usize, u8),
    kinds: Vec<u32>,
    within: f64,
    beyond: f64,
    /// He has nothing on him that brings a building down: then one of these, however near the place is, and from further away.
    bare: Vec<Test>,
    armed: Vec<u32>,
    reach: f64,
    say: String,
}

/// The buildings that stand about: a table of the game's behind a far pointer, one row a building or a tree.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Houses {
    at: At,
    /// The number of the last row.
    last: String,
    size: usize,
    place: [usize; 2],
    /// The byte that says what it is; one that is gone says something else.
    kind: usize,
    names: String,
    /// The rounds he has left.
    rounds: String,
    /// So far from the step's place at most.
    around: f64,
    /// How far beside its middle a shot may pass.
    aim: f64,
    /// When he has to go round them, those with these kinds, and how far from their middle he gets by.
    round: Vec<Test>,
    walls: Vec<[u8; 2]>,
    /// So near to the middle of a person he cannot come.
    person: f64,
    wide: f64,
    #[serde(default)]
    wides: Vec<(Vec<Test>, f64)>,
}

/// The lie of the land and how a shot flies over it: a grid of heights behind a far pointer, him in its middle, each cell cut into two triangles.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Land {
    at: At,
    /// Cells in a row, bytes in a cell, length of a cell.
    wide: i32,
    size: i32,
    cell: i32,
    /// His own height.
    height: String,
    /// The nose, below nothing when it points down, and so much of it that a shot does not follow.
    pitch: String,
    dead: f64,
    /// So far above the ground a shot still hits.
    over: f64,
    /// So much of the nose is a little.
    little: f64,
    vehicle: String,
    #[serde(default)]
    shores: Vec<Shore>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shore {
    kinds: Vec<u32>,
    above: Option<f64>,
    below: Option<f64>,
    say: String,
}

/// The height inside a cell of a grid, by its corners (here, below, below on the right, right) and the place in it from 0 to 1.
fn slant([here, below, across, right]: [f64; 4], x: f64, y: f64, is_odd: bool) -> f64 {
    match is_odd {
        true if x < y => here + (below - here) * y + (across - below) * x,
        true => here + (right - here) * x + (across - right) * y,
        false if x + y < 1. => here + (right - here) * x + (below - here) * y,
        false => across + (below - across) * (1. - x) + (right - across) * (1. - y),
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guide {
    cell: [String; 2],
    fine: [String; 2],
    middle: i32,
    unit: f64,
    nose: String,
    turn: f64,
    near: f64,
    /// Where he goes so fast that he must be told earlier.
    #[serde(default)]
    nears: Vec<(Vec<Test>, f64)>,
    /// The same, where he has to get out.
    #[serde(default)]
    meets: Vec<(Vec<Test>, f64)>,
    speeds: Vec<(Test, f64)>,
    fire: Option<Fire>,
    block: Option<Block>,
    talk: Option<Talking>,
    rides: Option<Rides>,
    houses: Option<Houses>,
    land: Option<Land>,
    /// Said on the way where the step says nothing.
    #[serde(default)]
    going: Vec<Word>,
    /// What to do at a place, by its kind.
    #[serde(default)]
    likes: BTreeMap<String, Vec<Word>>,
    /// Where a screen of the world may lose `when` for a moment without being left.
    #[serde(default)]
    blinks: Vec<Test>,
    /// What to do on the screens before, between and after the missions.
    #[serde(default)]
    pages: Vec<Word>,
}

impl Guide {
    pub fn validate(&self, fields: &Fields) -> Result<(), String> {
        let blocks = self.block.iter().flat_map(|block| block.push.iter().flat_map(|push| push.when.iter().map(|test| &test.name)).chain([&block.speed])).chain(self.nears.iter().chain(&self.meets).flat_map(|(tests, _)| tests.iter().map(|test| &test.name))).chain(self.blinks.iter().map(|test| &test.name));
        let words = self.pages.iter().chain(&self.going).chain(self.likes.values().flatten()).chain(self.talk.iter().flat_map(|talk| &talk.pages)).flat_map(|word| &word.when);
        let tests = words.chain(self.talk.iter().flat_map(|talk| talk.when.iter().chain(talk.offers.iter().flat_map(|offers| &offers.when)))).chain(self.rides.iter().flat_map(|rides| rides.when.iter().chain(&rides.bare))).map(|test| &test.name);
        let blocks = blocks.chain(tests).chain(self.rides.iter().map(|rides| &rides.from)).chain(self.houses.iter().flat_map(|houses| houses.round.iter().map(|test| &test.name).chain([&houses.last, &houses.rounds]))).chain(self.land.iter().flat_map(|land| [&land.height, &land.pitch, &land.vehicle]));
        self.cell.iter().chain(&self.fine).chain([&self.nose]).chain(self.speeds.iter().map(|(test, _)| &test.name)).chain(blocks).try_for_each(|name| fields.require(name))?;
        let is_whole = self.unit > 0. && self.turn > 0. && self.speeds.iter().all(|(_, speed)| *speed > 0.);
        is_whole.then_some(()).ok_or("a unit, a full turn and speeds above nothing".into())
    }
}

fn apart(from: [f64; 2], to: [f64; 2]) -> f64 {
    (to[0] - from[0]).hypot(to[1] - from[1])
}

/// Which way from the nose: 0 ahead, to the right up to 180, to the left down to -180.
fn from_nose(east: f64, north: f64, nose: f64) -> f64 {
    (east.atan2(north).to_degrees() - nose + 180.).rem_euclid(360.) - 180.
}

fn wind(east: f64, north: f64) -> &'static str {
    WINDS[((east.atan2(north).to_degrees() + 22.5).rem_euclid(360.) / 45.) as usize % 8]
}

fn side(off: f64) -> &'static str {
    SIDES[((off + 45.).rem_euclid(360.) / 90.) as usize % 4]
}

/// `ahead`: how many degrees beside the nose still count as straight on.
fn turning(off: f64, ahead: f64) -> &'static str {
    match off {
        _ if off.abs() <= ahead => "Straight on.",
        _ if off.abs() > BEHIND => "Turn round.",
        _ if off.abs() < AHEAD => if off > 0. { "Tap D." } else { "Tap A." },
        _ if off.abs() < A_LITTLE => if off > 0. { "A little right." } else { "A little left." },
        _ => if off > 0. { "Turn right." } else { "Turn left." },
    }
}

/// Close to it he would walk in circles if he turned while walking.
fn halting(off: f64, ahead: f64, far: f64) -> String {
    let turn = turning(off, ahead);
    if far > BESIDE || off.abs() < A_LITTLE { turn.into() } else { format!("Stop. {turn}") }
}

/// How far, in what he can count: the last steps, before that the time it takes him.
fn left(far: f64, speed: f64) -> String {
    match far {
        ..10. => format!("{} steps", far.ceil().max(2.)),
        10. ..COUNTED => format!("{} steps", (far / 5.).round() * 5.),
        _ => lasting(far / speed),
    }
}

fn lasting(seconds: f64) -> String {
    match seconds {
        ..15. => "10 seconds".into(),
        15. ..25. => "20 seconds".into(),
        25. ..45. => "half a minute".into(),
        45. ..90. => "1 minute".into(),
        _ => format!("{} minutes", (seconds / 60.).round()),
    }
}

pub struct Guiding {
    spec: Spec,
    shared: Rc<Shared>,
    ways: Vec<Way>,
    flying: Vec<bool>,
    fire: Option<(&'static str, u64)>,
    sticks: BTreeMap<String, i32>,
    travels: (Option<usize>, u64),
    stood: Option<([f64; 2], u64)>,
    blocked: Option<[f64; 2]>,
    ahead: bool,
    /// From where he shoots at what, and the rounds he had when he began.
    tried: Option<([f64; 2], [f64; 2], u32)>,
    leads: RefCell<BTreeMap<[i32; 5], (u64, Lead)>>,
    taken: RefCell<Vec<String>>,
    with: RefCell<Vec<String>>,
    step: Option<String>,
    shown: u64,
    fresh: u64,
    text: Option<String>,
}

impl Guiding {
    pub fn new(spec: Spec, shared: Rc<Shared>, ways: Vec<Way>) -> Self {
        shared.flags[&spec.name].on.set(spec.on);
        Self { spec, shared, ways, flying: Vec::new(), fire: None, sticks: BTreeMap::new(), travels: (None, 0), stood: None, blocked: None, ahead: false, tried: None, leads: RefCell::default(), taken: RefCell::default(), with: RefCell::default(), step: None, shown: 0, fresh: 0, text: None }
    }

    fn forget(&mut self) {
        (self.flying, self.fire, self.stood, self.blocked, self.step, self.text) = (Vec::new(), None, None, None, None, None);
        self.taken.borrow_mut().clear();
        self.with.borrow_mut().clear();
    }

    fn guide(&self) -> &Guide {
        let Action::Guide(guide) = &self.spec.action else { unreachable!() };
        guide
    }

    fn is_shown(&self, w: &World) -> bool {
        let fields = &self.shared.fields;
        fields.matches(w, &self.spec.when) && (self.spec.unless.is_empty() || !fields.matches(w, &self.spec.unless)) && !self.shared.page_open(&self.spec.name)
    }

    fn fine(&self, w: &World) -> Option<[i32; 2]> {
        let get = |name: &String| self.shared.fields.get(w, name).map(|n| n as i32);
        Some([get(&self.guide().fine[0])?, get(&self.guide().fine[1])?])
    }

    fn nose(&self, w: &World) -> Option<f64> {
        self.shared.fields.get(w, &self.guide().nose).map(|n| f64::from(n) * 360. / self.guide().turn)
    }

    fn here(&self, w: &World) -> Option<[f64; 2]> {
        let (guide, fine) = (self.guide(), self.fine(w)?);
        let cell = |n: usize| self.shared.fields.get(w, &guide.cell[n]).map(|cell| f64::from(cell) + f64::from(fine[n] - guide.middle) / guide.unit);
        Some([cell(0)?, cell(1)?])
    }

    fn way(&self, w: &World) -> Option<&Way> {
        self.ways.iter().find(|way| !way.steps.is_empty() && self.shared.fields.matches(w, &way.when))
    }

    fn next(&self, w: &World) -> Option<(&Step, [f64; 2])> {
        let way = self.way(w)?;
        let step = way.steps.iter().find(|step| !self.is_done(w, step))?;
        Some((step, way.place(&step.to)?))
    }

    fn look_up(&mut self, w: &World) {
        let Some((fire, [x, y], nose)) = self.guide().fire.clone().zip(self.fine(w)).zip(self.nose(w)).map(|((fire, at), nose)| (fire, at, nose)) else { return };
        let Some(table) = w.find(&fire.at.0).filter(|at| at + fire.count * fire.size <= w.ram.len()) else { return };
        let off = |at: usize, from: i32| i32::from((w.word(at) as i16).wrapping_sub(from as i16));
        let was = std::mem::take(&mut self.flying);
        for n in 0..fire.count {
            let row = table + n * fire.size;
            let at_him = off(row + fire.aim[0], x).abs() < fire.within && off(row + fire.aim[1], y).abs() < fire.within;
            let flies = (fire.kinds[0]..=fire.kinds[1]).contains(&w.word(row + fire.kind)) && at_him;
            if flies && !was.get(n).copied().unwrap_or(true) {
                let from = from_nose(f64::from(off(row + fire.place[0], x)), f64::from(off(row + fire.place[1], y)), nose);
                self.fire = Some((side(from), w.clock + fire.ms));
            }
            self.flying.push(flies);
        }
    }

    fn pushes(&self, push: &Push) -> bool {
        let down = self.shared.down.borrow();
        let leans = |stick: &Stick| stick.sign * self.sticks.get(&stick.name).copied().unwrap_or(0) > PUSHED;
        push.keys.iter().any(|key| down.contains(&key.0)) || push.sticks.iter().any(leans)
    }

    fn feel(&mut self, w: &World) {
        let Some((block, here)) = self.guide().block.clone().zip(self.here(w)) else { return };
        let goal = self.next(w).map(|(_, goal)| goal);
        let away = |at: &[f64; 2]| goal.map_or(block.away, |goal| block.away.min(apart(*at, goal) / 2.));
        self.blocked = self.blocked.filter(|at| apart(*at, here) < away(at));
        let by = block.push.iter().position(|push| self.shared.fields.matches(w, &push.when));
        if by != self.travels.0 {
            (self.travels, self.stood) = ((by, w.clock), None);
        }
        let since = w.clock.max(self.travels.1 + GETTING_IN);
        let stood = self.stood.filter(|stood| apart(stood.0, here) < MOVED).unwrap_or((here, since));
        self.stood = by.is_some_and(|by| self.pushes(&block.push[by])).then_some(stood);
        let stands = by.is_some_and(|by| block.push[by].treads) || self.shared.fields.get(w, &block.speed) == Some(0);
        if stands && self.stood.is_some_and(|stood| w.clock >= stood.1 + block.after) {
            if self.blocked.is_none() {
                self.fresh = w.clock + FRESH;
            }
            self.blocked = Some(here);
        }
    }

    /// Shots at the thing the step is about, from where he stands, that did not bring it down.
    fn astray(&mut self, w: &World) -> bool {
        let fields = &self.shared.fields;
        let rounds = self.guide().houses.as_ref().and_then(|houses| fields.get(w, &houses.rounds));
        let aimed = self.next(w).zip(self.here(w)).and_then(|((step, at), here)| Some((here, self.house(w, step, at, here)?.1)));
        let Some(((here, at), rounds)) = aimed.zip(rounds) else { return false };
        let was = self.tried.filter(|(from, to, had)| apart(*from, here) < CLOSER && apart(*to, at) < MOVED && *had >= rounds);
        let tried = was.unwrap_or((here, at, rounds));
        self.tried = Some(tried);
        apart(here, at) > SURE && tried.2 - rounds >= ASTRAY
    }

    fn near(&self, w: &World, step: &Step) -> f64 {
        let meets = self.guide().meets.iter().filter(|_| step.is_reached_on_foot());
        let by_way = meets.chain(&self.guide().nears).find(|(tests, _)| self.shared.fields.matches(w, tests)).map(|(_, near)| *near);
        by_way.or(step.near).unwrap_or(self.guide().near)
    }

    fn is_done(&self, w: &World, step: &Step) -> bool {
        self.taken.borrow().contains(&step.to) || step.done.iter().any(|done| self.shared.fields.matches(w, done))
    }

    /// While he talks with the one a step is about: what to click.
    fn talks(&self, w: &World) -> Option<String> {
        let fields = &self.shared.fields;
        let talking = self.guide().talk.as_ref().filter(|_| !self.shared.page_open(&self.spec.name))?;
        if let Some(aside) = talking.aside.iter().find(|aside| fields.matches(w, &aside.when)) {
            return Some(fields.expand(w, &aside.say));
        }
        let (here, way) = (self.here(w).filter(|_| fields.matches(w, &talking.when))?, self.way(w)?);
        if self.with.borrow().is_empty() {
            let is_near = |step: &&Step| way.place(&step.to).is_some_and(|at| apart(here, at) <= self.near(w, step));
            *self.with.borrow_mut() = way.steps.iter().filter(is_near).map(|step| step.to.clone()).collect();
        }
        let with = self.with.borrow();
        let near: Vec<_> = way.steps.iter().filter(|step| with.contains(&step.to)).filter_map(|step| step.talk.as_ref().map(|talk| (step, talk))).collect();
        let (step, talk) = near.iter().find(|(step, _)| !self.is_done(w, step)).or(near.last())?;
        let has = |tests: &[Vec<Test>]| tests.iter().any(|got| fields.matches(w, got));
        if !self.taken.borrow().contains(&step.to) && (has(&talk.got) || talking.offers.as_ref().is_some_and(|offers| self.is_taken(w, offers, &talk.ask))) {
            self.taken.borrow_mut().push(step.to.clone());
        }
        if self.is_done(w, step) && (talk.ask.is_empty() || self.taken.borrow().contains(&step.to)) {
            let next = self.next(w).map(|(next, _)| format!("\nNext: {}, {}.", next.number(), next.go)).unwrap_or_default();
            return Some(format!("{}{next}", talking.done));
        }
        let page = talking.pages.iter().find(|page| fields.matches(w, &page.when))?;
        Some(fields.expand(w, &page.say.replace("{way}", &talk.way).replace("{ask}", &talk.ask)))
    }

    fn is_taken(&self, w: &World, offers: &Offers, ask: &str) -> bool {
        let shown = offers.pictures.iter().find(|(name, _)| ask.contains(name.as_str())).zip(w.find(&offers.at.0));
        let is_gone = shown.is_some_and(|((_, picture), at)| (0..usize::from(w.word(at)).min(offers.most)).all(|n| w.word(at + 2 + n * offers.size) != *picture));
        self.shared.fields.matches(w, &offers.when) && (ask.is_empty() || is_gone)
    }

    /// On foot, the way is long and a vehicle stands near: which one, and where.
    fn ride(&self, w: &World, step: &Step, here: [f64; 2], goal: [f64; 2], far: f64) -> Option<(String, [f64; 2])> {
        let fields = &self.shared.fields;
        let rides = self.guide().rides.as_ref().filter(|rides| fields.matches(w, &rides.when))?;
        let is_bare = !step.hit.is_empty() && fields.matches(w, &rides.bare);
        if far <= rides.beyond && !is_bare {
            return None;
        }
        let table = w.find(&rides.at.0)? + fields.get(w, &rides.from)? as usize;
        if table + rides.count * rides.size > w.ram.len() {
            return None;
        }
        let (kinds, within) = match &step.ride {
            _ if is_bare => (&rides.armed, rides.reach),
            own if own.is_empty() => (&rides.kinds, rides.within),
            own => (own, rides.within),
        };
        let row = |n: usize| {
            let row = table + n * rides.size;
            let place = rides.place.map(|at| f64::from(w.long(row + at) as i32) / rides.unit);
            (u32::from(w.word(row + rides.kind)), place, w.byte(row + rides.stands.0) & rides.stands.1 != 0)
        };
        let mut near: Vec<_> = (0..rides.count).map(row).filter(|(kind, place, stands)| *stands && kinds.contains(kind) && apart(here, *place) < within).map(|(kind, place, _)| (kind, place)).collect();
        near.sort_by(|one, other| apart(here, one.1).total_cmp(&apart(here, other.1)));
        let gets_there = |(kind, place): &(u32, [f64; 2])| !matches!(self.lead(w, *kind, *place, goal), Some((Lead::DeadEnd { .. }, _)));
        let (kind, place) = near.into_iter().take(RIDES_TRIED).find(gets_there)?;
        Some((rides.say.replace("{ride}", &fields.told(&rides.names, "", kind)), place))
    }

    /// All that stands round him: the byte that says what it is, and where.
    fn stands(&self, w: &World, houses: &Houses, here: [f64; 2]) -> Option<Vec<(u8, [f64; 2])>> {
        let (fine, at) = (self.fine(w)?, w.find(&houses.at.0)?);
        let table = usize::from(w.word(at + 2)) * 16 + usize::from(w.word(at));
        let count = (self.shared.fields.get(w, &houses.last)? as i16 + 1).max(0) as usize;
        let row = |n: usize| {
            let row = table + n * houses.size;
            let place = [0, 1].map(|k| here[k] + f64::from((w.long(row + houses.place[k]) as i32).wrapping_sub(fine[k])) / self.guide().unit);
            (w.byte(row + houses.kind), place)
        };
        (table + count * houses.size <= w.ram.len()).then(|| (0..count).map(row).collect())
    }

    /// The nearest building at the place that the step wants gone and that still stands: what it is, and where.
    fn house(&self, w: &World, step: &Step, goal: [f64; 2], here: [f64; 2]) -> Option<(String, [f64; 2])> {
        let houses = self.guide().houses.as_ref().filter(|_| !step.hit.is_empty())?;
        let stands = self.stands(w, houses, here)?.into_iter().filter(|(kind, place)| step.hit.contains(kind) && apart(*place, goal) < houses.around);
        let (kind, place) = stands.min_by(|one, other| apart(here, one.1).total_cmp(&apart(here, other.1)))?;
        Some((self.shared.fields.told(&houses.names, "", kind.into()), place))
    }

    /// Where to turn first: past the nearest house on the straight way, or the place itself.
    fn round(&self, w: &World, here: [f64; 2], to: [f64; 2]) -> [f64; 2] {
        let fields = &self.shared.fields;
        let houses = self.guide().houses.as_ref().filter(|houses| fields.matches(w, &houses.round));
        let Some((stands, houses)) = houses.and_then(|houses| self.stands(w, houses, here)).zip(houses) else { return to };
        let half = (VILLAGE / 2) as f64;
        let is_near = |(kind, at): &(u8, [f64; 2])| houses.walls.iter().any(|walls| (walls[0]..=walls[1]).contains(kind)) && apart(*at, here) < half * 1.5;
        let wide = houses.wides.iter().find(|(tests, _)| fields.matches(w, tests)).map_or(houses.wide, |(_, wide)| *wide);
        let way = self.way(w);
        let people = way.iter().flat_map(|way| way.steps.iter().filter(|step| step.talk.is_some()).filter_map(|step| way.place(&step.to)));
        let in_the_way = people.filter(|at| apart(*at, to) > houses.person && apart(*at, here) < half).map(|at| (at, houses.person.max(wide)));
        let walls: Vec<_> = stands.into_iter().filter(is_near).map(|(_, at)| (at, wide)).chain(in_the_way).collect();
        if walls.is_empty() {
            return to;
        }
        let place = |at: [f64; 2]| [here[0] + at[0] - half, here[1] + at[1] - half];
        let points = (0..VILLAGE * VILLAGE).map(|n| place([(n % VILLAGE) as f64, (n / VILLAGE) as f64]));
        let field = Field { wide: VILLAGE, open: points.map(|at| walls.iter().all(|(wall, wide)| apart(at, *wall) > *wide)).collect() };
        match field.lead([half, half], [to[0] - here[0] + half, to[1] - here[1] + half]) {
            Lead::Straight => to,
            Lead::Turn { at, .. } | Lead::DeadEnd { at, .. } => place(at),
        }
    }

    fn heights(&self, w: &World, land: &Land) -> Option<i32> {
        let far = w.find(&land.at.0)?;
        let table = i32::from(w.word(far + 2)) * 16 + i32::from(w.word(far));
        ((table + land.wide * land.wide * land.size) as usize <= w.ram.len()).then_some(table)
    }

    fn lead(&self, w: &World, kind: u32, from: [f64; 2], to: [f64; 2]) -> Option<(Lead, &Shore)> {
        let land = self.guide().land.as_ref()?;
        let shore = land.shores.iter().find(|shore| shore.kinds.contains(&kind))?;
        let step = |n: f64| (n / 2.).floor() as i32;
        let key = [kind as i32, step(from[0]), step(from[1]), step(to[0]), step(to[1])];
        if let Some((_, lead)) = self.leads.borrow().get(&key).filter(|(until, _)| w.clock < *until && *until <= w.clock + LEAD_LASTS) {
            return Some((*lead, shore));
        }
        let (table, here, fine) = (self.heights(w, land)?, self.here(w)?, self.fine(w)?);
        let height = |n: i32| f64::from(w.word((table + n * land.size) as usize) as i16);
        let is_open = |height: f64| shore.above.is_none_or(|above| height > above) && shore.below.is_none_or(|below| height < below);
        let field = Field { wide: land.wide as usize, open: (0..land.wide * land.wide).map(|n| is_open(height(n))).collect() };
        let (cell, unit, half) = (f64::from(land.cell), self.guide().unit, f64::from(land.wide / 2));
        let off = fine.map(|n| f64::from(n - self.guide().middle));
        let point = |at: [f64; 2]| [((at[0] - here[0]) * unit + off[0]) / cell + half, half - ((at[1] - here[1]) * unit + off[1]) / cell];
        let place = |at: [f64; 2]| [here[0] + ((at[0] - half) * cell - off[0]) / unit, here[1] + ((half - at[1]) * cell - off[1]) / unit];
        let lead = match field.lead(point(from), point(to)) {
            Lead::Straight => Lead::Straight,
            Lead::Turn { at, far } => Lead::Turn { at: place(at), far: far * cell / unit },
            Lead::DeadEnd { at, far } => Lead::DeadEnd { at: place(at), far: far * cell / unit },
        };
        let mut leads = self.leads.borrow_mut();
        leads.retain(|_, (until, _)| w.clock < *until);
        if leads.len() >= LEADS_KEPT {
            leads.clear();
        }
        leads.insert(key, (w.clock + LEAD_LASTS, lead));
        Some((lead, shore))
    }

    fn ground(&self, w: &World, at: [f64; 2]) -> Option<f64> {
        let land = self.guide().land.as_ref()?;
        let table = self.heights(w, land)?;
        let (x, y) = (at[0] as i32 - self.guide().middle, self.guide().middle - at[1] as i32);
        let (column, row) = (x.div_euclid(land.cell) + land.wide / 2, y.div_euclid(land.cell) + land.wide / 2);
        if !(0..land.wide - 1).contains(&column) || !(0..land.wide - 1).contains(&row) {
            return None;
        }
        let corner = |column: i32, row: i32| f64::from(w.word((table + (row * land.wide + column) * land.size) as usize) as i16);
        let corners = [corner(column, row), corner(column, row + 1), corner(column + 1, row + 1), corner(column + 1, row)];
        let part = |n: i32| f64::from(n.rem_euclid(land.cell)) / f64::from(land.cell);
        Some(slant(corners, part(x), part(y), (column + row) % 2 != 0))
    }

    /// How a shot from here passes the place, both in map units, if the nose points there.
    fn shot(&self, w: &World, here: [f64; 2], to: [f64; 2]) -> Option<Shot> {
        let (guide, land, fine) = (self.guide(), self.guide().land.as_ref()?, self.fine(w)?);
        let get = |name: &String| self.shared.fields.get(w, name).map(|n| f64::from(n as i16));
        let (own, pitch) = (get(&land.height)?, get(&land.pitch)?);
        let turn = std::f64::consts::TAU / guide.turn;
        let slope = |pitch: f64| (pitch.signum() * (pitch.abs() - land.dead).max(0.) * turn).tan() / 2.;
        let way = [0, 1].map(|k| (to[k] - here[k]) * guide.unit);
        let far = way[0].hypot(way[1]);
        let above = |part: f64| Some(own + slope(pitch) * far * part - self.ground(w, [0, 1].map(|k| f64::from(fine[k]) + way[k] * part))?);
        let over = above(1.)?;
        let a_little = turn * land.little / 2. * far;
        let before = (far / guide.unit * 2.) as i32;
        let is_clear = (1..before - 1).all(|n| above(f64::from(n) / f64::from(before)).is_none_or(|above| above > 0.));
        Some(match over {
            _ if over > land.over + a_little => Shot::Over,
            _ if over > land.over => Shot::High,
            _ if over < -a_little => Shot::Under,
            _ if over < 0. => Shot::Low,
            _ if !is_clear => Shot::Hill,
            _ => Shot::Hit,
        })
    }

    fn page(&self, w: &World) -> Option<String> {
        let fields = &self.shared.fields;
        let page = self.guide().pages.iter().find(|page| fields.matches(w, &page.when)).filter(|_| !self.shared.page_open(&self.spec.name))?;
        Some(fields.expand(w, &page.say))
    }

    fn told(&mut self, w: &World) -> Option<String> {
        let astray = self.astray(w);
        let fields = &self.shared.fields;
        let fire = self.fire.filter(|fire| w.clock < fire.1).zip(self.guide().fire.as_ref()).map(|((from, _), fire)| [&fire.say, &fire.here].map(|say| say.replace("{from}", from)));
        let said = self.next(w).zip(self.here(w)).zip(self.nose(w)).map(|(((step, at), here), nose)| {
            let house = self.house(w, step, at, here).or_else(|| step.shoot.then(|| (step.go.clone(), at)));
            let way = step.way(here, house.as_ref().map_or(at, |(_, at)| *at));
            let far = apart(here, way[0]) + way.windows(2).map(|leg| apart(leg[0], leg[1])).sum::<f64>();
            let speed = self.guide().speeds.iter().find(|(test, _)| fields.matches(w, std::slice::from_ref(test))).map_or(1., |(_, speed)| *speed);
            let ride = self.ride(w, step, here, way[0], far);
            let first = ride.as_ref().map_or(way[0], |(_, at)| *at);
            let lead = self.guide().land.as_ref().and_then(|land| fields.get(w, &land.vehicle)).and_then(|kind| self.lead(w, kind, here, first));
            let (first, longer, shore) = match lead {
                Some((Lead::Turn { at, far }, _)) => (at, far - apart(here, first), None),
                Some((Lead::DeadEnd { at, far }, shore)) => (at, 0., Some(shore).filter(|_| far <= SHORE_AHEAD)),
                _ => (first, 0., None),
            };
            let to = self.round(w, here, first);
            let (east, north) = (to[0] - here[0], to[1] - here[1]);
            let off = from_nose(east, north, nose);
            let is_near = far <= self.near(w, step);
            let aim = house.as_ref().filter(|_| is_near).and(self.guide().houses.as_ref()).map(|houses| houses.aim.atan2(far).to_degrees());
            let ahead = aim.unwrap_or(if self.ahead { STILL_AHEAD } else { AHEAD });
            let is_ahead = off.abs() <= ahead;
            let shot = house.as_ref().filter(|_| is_near).and_then(|(_, at)| self.shot(w, here, *at));
            let holds = |word: &&Word| word.within.is_none_or(|within| far <= within) && word.aimed.is_none_or(|aimed| house.is_some() && aimed == is_ahead) && (word.shot.is_empty() || shot.is_some_and(|shot| word.shot.contains(&shot))) && (!word.astray || astray) && fields.matches(w, &word.when);
            let word = |words: Vec<&Word>| words.into_iter().find(holds).map(|word| fields.expand(w, &word.say)).unwrap_or_default();
            let urgent = |words: &[Word]| words.iter().filter(|word| word.within.is_some()).find(holds).map(|word| fields.expand(w, &word.say));
            let out = step.is_reached_on_foot().then_some(GET_OUT);
            let like = out.into_iter().chain(step.like.iter().map(String::as_str)).chain(step.talk.as_ref().map(|_| MEET)).filter_map(|like| self.guide().likes.get(like)).flatten();
            let on_ground = self.guide().houses.as_ref().is_some_and(|houses| fields.matches(w, &houses.round));
            let mut is_brief = is_near;
            let text = if is_brief {
                let turn = if is_ahead { " ahead.".into() } else { format!(". {}", if on_ground { halting(off, ahead, far) } else { turning(off, ahead).into() }) };
                let go = house.as_ref().map_or(&step.go, |(name, _)| name);
                let act = self.blocked.and(self.guide().block.as_ref()).map_or_else(|| word(step.act.iter().chain(like).collect()), |block| block.say.clone());
                format!("Here: {}, {go}, {}{turn}\n{}", step.number(), left(far, 1.), act)
            } else if let Some(block) = self.blocked.and(self.guide().block.as_ref()) {
                format!("{}\nNext: {}, {}.", block.say, step.number(), step.go)
            } else if let Some(shore) = shore {
                format!("Next: {}, {}.\n{}", step.number(), step.go, fields.expand(w, &shore.say))
            } else if let Some((say, at)) = ride {
                format!("Next: {}, {}.\n{}", step.number(), step.go, say.replace("{far}", &left(apart(here, at), speed)).replace("{turn}", &halting(off, ahead, apart(here, at))))
            } else {
                let hurry = urgent(&step.on).or_else(|| urgent(&self.guide().going));
                is_brief = hurry.is_some();
                let on = hurry.unwrap_or_else(|| if fire.is_none() { word(step.on.iter().chain(&self.guide().going).collect()) } else { String::new() });
                format!("Next: {}, {}.\n{}, {}. {}\n{on}", step.number(), step.go, wind(east, north), left(far + longer.max(0.), speed), turning(off, ahead))
            };
            (step.to.clone(), is_ahead, is_brief, text.trim_end().to_string())
        });
        let (step, is_ahead, is_brief, text) = said.map_or((None, false, false, None), |(step, is_ahead, is_brief, text)| (Some(step), is_ahead, is_brief, Some(text)));
        let fire = fire.map(|[say, here]| if is_brief { here } else { say });
        self.ahead = is_ahead;
        if step != self.step || fire.is_some() {
            self.fresh = w.clock + FRESH;
        }
        self.step = step;
        match (fire, text) {
            (Some(fire), Some(text)) => Some(format!("{fire}\n{text}")),
            (fire, text) => fire.or(text),
        }
    }
}

impl Change for Guiding {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn keep(&self, to: &mut Put) {
        to.number(self.shared.flags[self.name()].on.get());
    }

    fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        self.shared.flags[self.name()].on.set(from.flag()?);
        self.forget();
        Ok(())
    }

    fn switched(&mut self, _: &mut World, on: bool) {
        self.shared.flags[self.name()].on.set(on);
        self.forget();
        self.shared.say(self.name(), None);
    }

    fn blur(&mut self) {
        self.sticks.clear();
    }

    fn stick(&mut self, _: &mut World, name: &str, value: i32) {
        self.sticks.insert(name.to_string(), value);
    }

    fn tick(&mut self, w: &mut World) {
        let is_shown = self.is_shown(w);
        if is_shown {
            self.shown = w.clock;
            self.with.borrow_mut().clear();
        } else if self.text.is_some() && w.clock < self.shown + BLINK && self.shared.fields.matches(w, &self.guide().blinks) {
            return;
        }
        self.text = if is_shown {
            self.look_up(w);
            self.feel(w);
            self.told(w)
        } else {
            self.talks(w).or_else(|| self.page(w).inspect(|_| self.taken.borrow_mut().clear()))
        };
        self.shared.say(self.name(), self.text.clone().map(|text| (3, text)));
    }

    fn paint(&self, w: &World, canvas: &mut Canvas) {
        let said = self.text.clone().filter(|_| w.clock < self.fresh && self.shared.words().is_none());
        self.shared.note(canvas, said.map(|text| (3, text)));
    }

    fn told(&self) -> String {
        self.text.clone().unwrap_or_default().replace('\n', "   ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_for_a_way_and_a_shot() {
        assert_eq!((wind(250., -82.), wind(7., 252.), wind(-1., 300.)), ("East", "North", "North"));
        assert_eq!(turning(from_nose(250., -82., 135.), AHEAD), "A little left.");
        assert_eq!((turning(15., AHEAD), turning(15., STILL_AHEAD), turning(-170., AHEAD)), ("A little right.", "Straight on.", "Turn round."));
        assert_eq!((turning(5., 4.), turning(-5., 4.), turning(5., 6.)), ("Tap D.", "Tap A.", "Straight on."));
        assert_eq!((halting(90., AHEAD, 4.), halting(90., AHEAD, 40.), halting(20., AHEAD, 4.)), ("Stop. Turn right.".into(), "Turn right.".into(), "A little right.".into()));
        assert_eq!((side(-90.), side(170.), side(44.), side(46.)), ("the left", "behind", "ahead", "the right"));
        assert_eq!((left(2.4, 4.), left(33., 4.), left(63., 4.2)), ("3 steps".to_string(), "35 steps".to_string(), "20 seconds".to_string()));
        assert_eq!((lasting(40.), lasting(60.), lasting(150.)), ("half a minute".to_string(), "1 minute".to_string(), "3 minutes".to_string()));
    }

    #[test]
    fn heights_inside_a_cell() {
        let corners = [0., 10., 40., 20.];
        assert_eq!([(0., 0.), (0., 1.), (1., 1.), (1., 0.)].map(|(x, y)| slant(corners, x, y, true)), corners);
        assert_eq!([(0., 0.), (0., 1.), (1., 1.), (1., 0.)].map(|(x, y)| slant(corners, x, y, false)), corners);
        assert_eq!((slant(corners, 0.5, 0.5, true), slant(corners, 0.5, 0.5, false)), (20., 15.));
    }

    #[test]
    fn turns_of_a_road_that_lie_ahead() {
        let step = Step { to: "1".into(), go: String::new(), act: Vec::new(), on: Vec::new(), done: Vec::new(), near: None, talk: None, like: Vec::new(), hit: Vec::new(), shoot: false, ride: Vec::new(), by: vec![[50., 40.], [80., 30.]] };
        let goal = [100., 0.];
        assert_eq!(step.way([0., 0.], goal), [[50., 40.], [80., 30.], goal]);
        assert_eq!(step.way([52., 38.], goal), [[80., 30.], goal]);
        assert_eq!(step.way([90., 10.], goal), [goal]);
        assert_eq!(step.way([100., -90.], goal), [goal]);
    }
}
