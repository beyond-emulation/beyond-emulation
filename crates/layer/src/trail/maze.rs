use chart::{Face, Kind};

pub const SIZE: u8 = 20;
pub const RECORD: usize = 894;
const OPEN: u8 = 0;
const WALL: u8 = 1;
const DOOR: u8 = 2;
const SECRET: u8 = 3;
const SIDES: [usize; 4] = [180, 120, 60, 0];
const INDEX: usize = 280;
const KINDS: usize = 380;
const DATA: [usize; 3] = [384, 400, 416];
const DEEP: usize = 4;

pub const STAIRS: u8 = 1;
pub const CHUTE: u8 = 3;
const DARK: u8 = 5;
pub const TRANSFER: u8 = 6;
pub const ELEVATOR: u8 = 8;
pub const MESSAGE: u8 = 11;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Spot {
    pub level: u8,
    pub x: u8,
    pub y: u8,
}

pub type Side = (Spot, u8);

impl Spot {
    pub fn next(self, facing: u8) -> Spot {
        let along = |at: u8, by: u8| (at + by) % SIZE;
        match facing {
            0 => Spot { y: along(self.y, 1), ..self },
            1 => Spot { x: along(self.x, 1), ..self },
            2 => Spot { y: along(self.y, SIZE - 1), ..self },
            _ => Spot { x: along(self.x, SIZE - 1), ..self },
        }
    }

    pub fn number(self) -> u64 {
        u64::from(self.level) | u64::from(self.x) << 8 | u64::from(self.y) << 16
    }

    pub fn from_number(number: u64) -> Spot {
        Spot { level: number as u8, x: (number >> 8) as u8, y: (number >> 16) as u8 }
    }

    pub fn told(self) -> String {
        format!("{} east, {} north", self.x, self.y)
    }
}

pub fn opposite(facing: u8) -> u8 {
    (facing + 2) % 4
}

#[derive(Clone, Copy)]
pub struct Maze<'a>(pub &'a [u8]);

impl Maze<'_> {
    fn word(&self, at: usize) -> usize {
        usize::from(self.0[at * 2]) | usize::from(self.0[at * 2 + 1]) << 8
    }

    pub fn side(&self, (spot, facing): Side) -> u8 {
        let (x, y) = (usize::from(spot.x), usize::from(spot.y));
        (self.word(SIDES[usize::from(facing)] + x * 3 + y / 8) >> (y % 8 * 2) & 3) as u8
    }

    pub fn is_secret(&self, side: Side) -> bool {
        self.side(side) == SECRET
    }

    pub fn face(&self, side: Side, is_found: bool) -> Face {
        match self.side(side) {
            OPEN => Face::Open,
            DOOR => Face::Door,
            SECRET if is_found => Face::Secret,
            _ => Face::Wall,
        }
    }

    pub fn special(&self, spot: Spot) -> (u8, [i16; 3]) {
        let (x, y) = (usize::from(spot.x), usize::from(spot.y));
        let which = self.word(INDEX + x * 5 + y / 4) >> (y % 4 * 4) & 15;
        ((self.word(KINDS + which / 4) >> (which % 4 * 4) & 15) as u8, DATA.map(|at| self.word(at + which) as u16 as i16))
    }

    pub fn target(&self, spot: Spot) -> Option<Spot> {
        let (kind, [level, y, x]) = self.special(spot);
        [STAIRS, CHUTE, TRANSFER].contains(&kind).then_some(Spot { level: level as u8, x: x as u8, y: y as u8 })
    }

    fn is_blind(&self, spot: Spot) -> bool {
        let (kind, data) = self.special(spot);
        kind == DARK && data[2] == 0
    }

    pub fn secrets_in_view(&self, at: Spot, facing: u8) -> Vec<Side> {
        let (mut found, mut here) = (Vec::new(), at);
        if self.is_blind(at) {
            return found;
        }
        for depth in 0..DEEP {
            if depth > 0 {
                here = here.next(facing);
            }
            let (kind, data) = self.special(here);
            let is_lit = kind != DARK || data[0] == 1;
            if let Some(through) = self.target(here).filter(|to| kind == TRANSFER && to.level == at.level) {
                here = through;
            }
            let mut shown = |side: Side| match self.side(side) {
                SECRET if is_lit => {
                    found.push(side);
                    DOOR
                }
                SECRET => WALL,
                plain => plain,
            };
            let front = shown((here, facing));
            for beside in [(facing + 3) % 4, (facing + 1) % 4] {
                if shown((here, beside)) == OPEN {
                    shown((here.next(beside), facing));
                }
            }
            if front != OPEN || self.is_blind(here.next(facing)) {
                break;
            }
        }
        found
    }

    pub fn meaning(&self, spot: Spot) -> (Kind, String) {
        let (kind, data) = self.special(spot);
        let to = |level: i16| if level == 0 { "to the castle".to_string() } else { format!("to level {level}") };
        match kind {
            STAIRS if data[0] == 0 => (Kind::Start, to(0)),
            STAIRS if data[0] < i16::from(spot.level) => (Kind::Up, to(data[0])),
            STAIRS => (Kind::Down, to(data[0])),
            2 => (Kind::Pit, String::new()),
            CHUTE => (Kind::Chute, to(data[0])),
            4 => (Kind::Spinner, String::new()),
            DARK => (Kind::Dark, String::new()),
            TRANSFER if data[0] == i16::from(spot.level) => (Kind::Teleporter, format!("to {} east, {} north", data[2], data[1])),
            TRANSFER => (Kind::Teleporter, to(data[0])),
            7 => (Kind::Hurt, String::new()),
            ELEVATOR => (Kind::Elevator, format!("levels {} to {}", data[2], data[1])),
            9 => (Kind::Rock, String::new()),
            10 => (Kind::Antimagic, String::new()),
            MESSAGE => (Kind::Message, String::new()),
            12 if data[0] != 0 => (Kind::Fight, String::new()),
            _ => (Kind::Plain, String::new()),
        }
    }
}
