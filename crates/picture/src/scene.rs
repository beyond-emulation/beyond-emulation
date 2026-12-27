use crate::plan::{Disc, Plan};
use crate::side::{Act, Side, Watch, CS};
use machine::{Regs, EIP, ES, FLAGS};
use session::Place;

pub const GROUND: usize = 0;
pub const EDGE: usize = 1;
pub const FACE: usize = 2;

const FEWEST: usize = 3;

pub const NOTHING: u8 = 0;
pub const WORLD: u8 = 1;
pub const TOP: u8 = 2;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Line {
    pub from: [i16; 2],
    pub to: [i16; 2],
    pub exact: [[f32; 2]; 2],
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Round {
    pub middle: [i16; 2],
    pub far: i16,
    pub limits: [i16; 4],
    pub exact: [f32; 3],
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Face {
    pub colour: u8,
    pub rows: [i16; 2],
    pub first: u32,
    pub after: u32,
    pub round: Option<Round>,
}

#[derive(Clone, Default)]
pub struct Scene {
    pub lines: Vec<Line>,
    pub faces: Vec<Face>,
    pub marks: Vec<u8>,
    pub grounds: usize,
}

impl Scene {
    pub fn clear(&mut self, dots: usize) {
        self.lines.clear();
        self.faces.clear();
        self.marks.clear();
        self.marks.resize(dots, NOTHING);
        self.grounds = 0;
    }

    pub fn of(&self, face: &Face) -> &[Line] {
        &self.lines[face.first as usize..face.after as usize]
    }

    pub fn ring(&self, face: &Face) -> &[Line] {
        let lines = self.of(face);
        let Some(last) = lines.last() else { return lines };
        let mut closed = None;
        for first in (0..lines.len()).rev() {
            if lines[first].from == last.to && lines.len() - first >= FEWEST {
                closed = Some(first);
            }
            if first > 0 && lines[first - 1].to != lines[first].from {
                let is_flat = lines[first - 1].to[1] == lines[first].from[1];
                if closed.is_some() || !is_flat {
                    return &lines[closed.unwrap_or(first)..];
                }
            }
        }
        &lines[closed.unwrap_or(0)..]
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Linear {
    pub skip: Vec<usize>,
    pub count: Option<usize>,
    pub ground: usize,
    pub edge: usize,
    pub face: usize,
    pub colour: usize,
    pub rows: [usize; 2],
    pub fill: [usize; 2],
    pub picture: usize,
    pub world: usize,
    pub disc: Option<Disc<usize>>,
}

impl Linear {
    pub fn new(plan: &Plan, base: impl Fn(&Place) -> Option<usize>) -> Option<Linear> {
        let skip = plan.camera.iter().flat_map(|camera| &camera.skip).map(&base).collect::<Option<Vec<usize>>>()?;
        let count = match &plan.count {
            Some(place) => Some(base(place)?),
            None => None,
        };
        let disc = match &plan.disc {
            Some(disc) => {
                let [left, right, top, bottom] = &disc.limits;
                Some(Disc {
                    at: base(&disc.at)?,
                    middle: disc.middle,
                    far: disc.far,
                    limits: [base(left)?, base(right)?, base(top)?, base(bottom)?],
                    code: [base(&disc.code[0])?, base(&disc.code[1])?],
                })
            }
            None => None,
        };
        Some(Linear {
            skip,
            count,
            ground: base(&plan.ground)?,
            edge: base(&plan.edge)?,
            face: base(&plan.face)?,
            colour: base(&plan.colour)?,
            rows: [base(&plan.rows[0])?, base(&plan.rows[1])?],
            fill: [base(&plan.fill[0])?, base(&plan.fill[1])?],
            picture: base(&plan.picture)?,
            world: base(&plan.world)?,
            disc,
        })
    }

    pub fn held(&self) -> Vec<usize> {
        [self.ground, self.edge, self.face].into_iter().chain(self.skip.iter().copied()).chain(self.disc.iter().map(|disc| disc.at)).collect()
    }
}

pub struct Taker<'a> {
    pub scene: &'a mut Scene,
    pub places: Linear,
    pub ends: [usize; 4],
    pub dots: bool,
    pub whole: bool,
    pub window: usize,
    pub others: Option<&'a mut Vec<(usize, usize)>>,
    first: usize,
}

impl<'a> Taker<'a> {
    pub fn new(scene: &'a mut Scene, plan: &Plan, places: Linear, side: &mut Side, dots: bool) -> Taker<'a> {
        let size = plan.dots.0 * plan.dots.1;
        let window = (side.word(places.picture) as usize) << 4;
        side.window = (window, window + size);
        scene.clear(size);
        Taker { scene, places, ends: plan.ends, dots, whole: true, window, others: None, first: 0 }
    }
}

impl Watch for Taker<'_> {
    fn at(&mut self, which: usize, side: &mut Side) -> Act {
        match which {
            EDGE => {
                let [a, b, c, d] = self.ends.map(|end| side.settled_word(end));
                let [e, f, g, h] = self.ends.map(|end| side.r[end] as i16 as f32 + side.d[end]);
                self.scene.lines.push(Line { from: [a, b], to: [c, d], exact: [[e, f], [g, h]] });
                let Some(count) = self.places.count.filter(|_| !self.whole) else { return Act::Go };
                if d != b {
                    side.put_word(count, side.word(count).wrapping_add(1), 0.0);
                }
                if d < b {
                    let [least, most] = self.places.rows;
                    if d < side.word(least) as i16 {
                        side.put_word(least, d as u16, 0.0);
                    }
                    if b > side.word(most) as i16 {
                        side.put_word(most, b as u16, 0.0);
                    }
                }
                Act::Return
            }
            FACE => {
                let rows = self.places.rows.map(|at| side.word(at) as i16);
                let after = self.scene.lines.len();
                self.scene.faces.push(Face { colour: side.ram[self.places.colour], rows, first: self.first as u32, after: after as u32, round: None });
                self.first = after;
                if self.dots { Act::Go } else { Act::Return }
            }
            GROUND => {
                self.scene.grounds += 1;
                if self.dots { Act::Go } else { Act::Return }
            }
            _ => {
                let Some(disc) = self.places.disc.as_ref().filter(|_| which == FACE + 1 + self.places.skip.len()) else {
                    return if self.whole { Act::Go } else { Act::Return };
                };
                let [x, y, far] = [disc.middle[0], disc.middle[1], disc.far];
                let round = Round {
                    middle: [x, y].map(|at| side.settled_word(at)),
                    far: side.settled_word(far),
                    limits: disc.limits.map(|at| side.word(at) as i16),
                    exact: [x, y, far].map(|at| side.r[at] as i16 as f32 + side.d[at]),
                };
                let first = self.first as u32;
                self.scene.faces.push(Face { colour: side.ram[self.places.colour], rows: [0, -1], first, after: first, round: Some(round) });
                if self.dots { Act::Go } else { Act::Return }
            }
        }
    }

    fn wrote(&mut self, at: usize, bytes: usize, by: usize) {
        let from = at - self.window;
        let to = (from + bytes).min(self.scene.marks.len());
        let within = |code: &[usize; 2]| by >= code[0] && by < code[1];
        let whose = if within(&self.places.fill) || self.places.disc.as_ref().is_some_and(|disc| within(&disc.code)) { WORLD } else { TOP };
        self.scene.marks[from..to].fill(whose);
        if whose == TOP {
            if let Some(others) = &mut self.others {
                match others.iter_mut().find(|one| one.0 == by) {
                    Some(one) => one.1 += to - from,
                    None => others.push((by, to - from)),
                }
            }
        }
    }
}

const MOST: u64 = 20_000_000;

#[derive(Default)]
pub struct Eye {
    pub side: Side,
    places: Linear,
}

impl Eye {
    pub fn take(&mut self, ram: &[u8], regs: &Regs, places: &Linear) {
        if self.places != *places {
            self.side.hold(&places.held());
            self.places = places.clone();
        }
        self.side.take(ram);
        self.side.begin(std::array::from_fn(|at| regs[at]), std::array::from_fn(|at| regs[ES + at] as u16), regs[EIP] as u16, regs[FLAGS]);
    }

    pub fn world(&mut self, plan: &Plan, scene: &mut Scene) -> Result<(), String> {
        self.draw(plan, scene, false, false, None).map(drop)
    }

    pub fn look(&mut self, plan: &Plan, scene: &mut Scene, dots: bool, others: Option<&mut Vec<(usize, usize)>>) -> Result<usize, String> {
        self.draw(plan, scene, dots, true, others)
    }

    fn draw(&mut self, plan: &Plan, scene: &mut Scene, dots: bool, whole: bool, others: Option<&mut Vec<(usize, usize)>>) -> Result<usize, String> {
        let places = self.places.clone();
        let segment = self.side.s[CS];
        let end = places.world;
        let offset = end.checked_sub((segment as usize) << 4).filter(|&offset| offset < 0x10000).ok_or("the drawing ends in another segment than it begins in")?;
        let mut taker = Taker::new(scene, plan, places, &mut self.side, dots);
        (taker.others, taker.whole) = (others, whole);
        let window = taker.window;
        self.side.run((segment, offset as u16), MOST, &mut taker)?;
        Ok(window)
    }
}
