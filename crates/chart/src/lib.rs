mod faces;
mod sample;

pub use sample::sample;
use serde::{Deserialize, Serialize};

pub const TOWN: i32 = 0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Facing {
    #[default]
    North,
    East,
    South,
    West,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Face {
    #[default]
    Unknown,
    Open,
    Wall,
    Door,
    Secret,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    #[default]
    Plain,
    Start,
    Up,
    Down,
    Elevator,
    Pit,
    Chute,
    Spinner,
    Dark,
    Teleporter,
    Message,
    Antimagic,
    Fight,
    Hurt,
    Rock,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    #[default]
    Other,
    Depth,
    Level,
    Death,
    Cure,
    Item,
    Moved,
    Answer,
    Message,
    Win,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    #[default]
    SouthWest,
    NorthWest,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub level: i32,
    pub x: i32,
    pub y: i32,
    pub facing: Facing,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Square {
    pub x: i32,
    pub y: i32,
    #[serde(with = "faces")]
    pub faces: [Face; 4],
    pub kind: Kind,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Level {
    pub number: i32,
    pub width: i32,
    pub height: i32,
    pub origin: Corner,
    pub squares: Vec<Square>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub name: String,
    pub is_equipped: bool,
    pub is_cursed: bool,
    pub is_unknown: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Points {
    pub school: String,
    pub left: Vec<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Score {
    pub name: String,
    pub value: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub name: String,
    pub race: String,
    pub class: String,
    pub alignment: String,
    pub level: i32,
    pub age: Option<i32>,
    pub hp: i32,
    pub hp_max: i32,
    pub status: String,
    pub is_down: bool,
    pub is_poisoned: bool,
    pub ac: i32,
    pub gold: i64,
    pub xp: i64,
    pub xp_next: Option<i64>,
    pub spells: Vec<String>,
    pub scores: Vec<Score>,
    pub items: Vec<Item>,
    pub points: Vec<Points>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub number: u32,
    pub level: i32,
    pub x: i32,
    pub y: i32,
    pub what: What,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Key {
    pub key: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Casting {
    pub who: usize,
    pub at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chart {
    pub revision: u64,
    pub depth: i32,
    pub place: Option<Place>,
    pub levels: Vec<Level>,
    pub party: Vec<Member>,
    pub roster: Vec<Member>,
    pub journal: Vec<Entry>,
    pub keys: Vec<Key>,
    pub casting: Option<Casting>,
}

impl Chart {
    pub fn read(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    pub fn written(&self) -> Result<String, String> {
        toml::to_string(self).map_err(|e| e.to_string())
    }

    pub fn level(&self, number: i32) -> Option<&Level> {
        self.levels.iter().find(|level| level.number == number)
    }
}

impl Level {
    pub fn at(&self, x: i32, y: i32) -> Option<&Square> {
        self.squares.iter().find(|square| (square.x, square.y) == (x, y))
    }

    pub fn beside(&self, x: i32, y: i32, side: usize) -> (i32, i32) {
        let north = if self.origin == Corner::SouthWest { 1 } else { -1 };
        let (across, up) = [(0, north), (1, 0), (0, -north), (-1, 0)][side % 4];
        (x + across, y + up)
    }

    pub fn is_edge(&self, x: i32, y: i32, side: usize) -> bool {
        let (x, y) = self.beside(x, y, side);
        !(0..self.width).contains(&x) || !(0..self.height).contains(&y)
    }
}
