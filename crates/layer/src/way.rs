use crate::fields::{At, Fields, Test};
use crate::guide::Step;
use crate::paint::{upright, Font};
use serde::Deserialize;
use session::{Canvas, Regs, World, EAX, EBX};
use std::collections::BTreeMap;

const RING: i32 = 2;
const SHORT: i32 = 3;
const LONG: i32 = 11;
const PAD: i32 = 1;
const SHIFTS: [i32; 3] = [0, 3, -3];
const SHADE: i32 = 4;
const SIDES: [Dot; 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

type Dot = (i32, i32);

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Way {
    #[serde(default)]
    pub when: Vec<Test>,
    #[serde(default)]
    marks: Vec<(String, i32, i32)>,
    #[serde(default)]
    moving: Vec<(String, String)>,
    #[serde(default)]
    stands: BTreeMap<String, [f64; 2]>,
    #[serde(default)]
    pub steps: Vec<Step>,
}

impl Way {
    pub fn check(&self, fields: &Fields) -> Result<(), String> {
        self.when.iter().try_for_each(|test| fields.require(&test.name))?;
        if let Some((_, name)) = self.moving.iter().find(|(_, name)| !fields.bands.contains_key(name)) {
            return Err(format!("no band {name}"));
        }
        self.steps.iter().try_for_each(|step| step.check(fields))?;
        let missing = self.stands.keys().chain(self.steps.iter().map(|step| &step.to)).find(|stands| !self.marks.iter().any(|(label, ..)| label == *stands));
        missing.map_or(Ok(()), |label| Err(format!("no number {label}")))
    }

    pub fn place(&self, label: &str) -> Option<[f64; 2]> {
        let mark = || self.marks.iter().find(|mark| mark.0 == label).map(|&(_, x, y)| [f64::from(x), f64::from(y)]);
        self.stands.get(label).copied().or_else(mark)
    }

    fn exact(&self, (left, low, unit): (i32, i32, i32), set: (u16, u16), [east, north]: [i32; 2]) -> Option<(u16, u16)> {
        let on_dot = |at: i32, edge: i32| ((at - edge).div_euclid(unit) * unit + edge) as u16;
        let mut here = self.marks.iter().filter(|(_, x, y)| (on_dot(*x, left), on_dot(*y, low)) == set);
        let [x, y] = here.find_map(|(label, ..)| self.stands.get(label))?;
        Some(((x.floor() as i32 + east) as u16, (y.floor() as i32 + north) as u16))
    }

    fn beyond(&self, goal: (i32, i32), beside: &[[i32; 2]]) -> Option<[f64; 2]> {
        let leads = |at: &[f64; 2]| beside.iter().any(|[east, north]| (at[0].floor() as i32 + east, at[1].floor() as i32 + north) == goal);
        self.stands.values().find(|at| leads(at)).map(|at| at.map(|at| at - at.floor()))
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marks {
    left: String,
    low: String,
    unit: String,
    turn: i32,
    area: [[i32; 2]; 2],
    #[serde(default)]
    keep: Vec<Keep>,
    cover: Option<Cover>,
    arrow: Option<Arrow>,
    pub exact: Option<Exact>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exact {
    pub at: At,
    #[serde(default)]
    beside: Vec<Beside>,
    pub end: Option<End>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct End {
    pub at: At,
    goal: [String; 2],
    whole: [String; 2],
    fine: [String; 2],
    zero: i32,
    unit: i32,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Beside {
    #[serde(default)]
    when: Vec<Test>,
    by: [i32; 2],
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Keep {
    #[serde(default)]
    when: Vec<Test>,
    within: [[i32; 2]; 2],
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cover {
    ink: u32,
    run: i32,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Arrow {
    inks: BTreeMap<char, u32>,
    shape: Vec<String>,
}

#[derive(Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Rect {
    fn of([[left, right], [top, bottom]]: [[i32; 2]; 2]) -> Self {
        Self { left, top, right, bottom }
    }

    fn around((x, y): Dot, by: i32) -> Self {
        Self { left: x - by, top: y - by, right: x + by, bottom: y + by }
    }

    fn grown(self, by: i32) -> Self {
        Self { left: self.left - by, top: self.top - by, right: self.right + by, bottom: self.bottom + by }
    }

    fn holds(&self, (x, y): Dot) -> bool {
        (self.left..=self.right).contains(&x) && (self.top..=self.bottom).contains(&y)
    }

    fn meets(&self, other: &Self) -> bool {
        self.left <= other.right && other.left <= self.right && self.top <= other.bottom && other.top <= self.bottom
    }

    fn lies_in(&self, other: &Self) -> bool {
        other.holds((self.left, self.top)) && other.holds((self.right, self.bottom))
    }

    fn with(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn dots(self) -> impl Iterator<Item = Dot> {
        (self.top..=self.bottom).flat_map(move |y| (self.left..=self.right).map(move |x| (x, y)))
    }
}

pub struct Plate {
    label: String,
    at: Dot,
    side: Dot,
    tail: i32,
    body: Rect,
}

impl Plate {
    fn new(label: &str, at: Dot, (wide, high): Dot, side: Dot, tail: i32, shift: i32) -> Self {
        let from = RING + tail;
        let most = if side.0 == 0 { wide } else { high } / 2 - 1;
        let shift = shift.clamp(-most, most);
        let (left, top) = match side {
            (1, _) => (at.0 + from + 1, at.1 - high / 2 + shift),
            (-1, _) => (at.0 - from - wide, at.1 - high / 2 + shift),
            (_, 1) => (at.0 - wide / 2 + shift, at.1 + from + 1),
            _ => (at.0 - wide / 2 + shift, at.1 - from - high),
        };
        let body = Rect { left, top, right: left + wide - 1, bottom: top + high - 1 };
        Self { label: label.to_string(), at, side, tail, body }
    }

    fn stalk(&self) -> Rect {
        let spot = |along: i32| (self.at.0 + self.side.0 * along, self.at.1 + self.side.1 * along);
        Rect::around(spot(RING + 2), 1).with(Rect::around(spot(RING + self.tail), 1))
    }

    fn fills(&self, (x, y): Dot) -> bool {
        let body = &self.body;
        if body.holds((x, y)) {
            return !((x == body.left || x == body.right) && (y == body.top || y == body.bottom));
        }
        let (dx, dy) = (x - self.at.0, y - self.at.1);
        let along = dx * self.side.0 + dy * self.side.1;
        let across = (dx * self.side.1 + dy * self.side.0).abs();
        let end = RING + self.tail;
        (RING + 2..=end).contains(&along) && across <= (along + 1 - end).max(0)
    }

    fn is_edge(&self, (x, y): Dot) -> bool {
        SIDES.iter().any(|(dx, dy)| self.fills((x + dx, y + dy)))
    }

    fn whole(&self) -> Rect {
        self.body.grown(1).with(self.stalk())
    }

    fn is_clear_of(&self, other: &Rect) -> bool {
        !self.body.grown(1).meets(other) && !self.stalk().meets(other)
    }
}

pub struct Chart {
    pub change: String,
    pub when: Vec<Test>,
    pub unless: Vec<Test>,
    pub marks: Marks,
    pub ways: Vec<Way>,
    pub cell: (usize, usize),
}

fn lay(c: &mut Canvas, (sx, sy): (usize, usize), (x, y): (usize, usize), ink: u32) {
    for v in y * sy..(y + 1) * sy {
        c.pixels[v * c.width + x * sx..][..sx].fill(0xff000000 | ink);
    }
}

fn dot_of<'a>(c: &Canvas<'a>) -> impl Fn(Dot) -> Option<u32> + 'a {
    let (scale, _, _) = upright(c);
    let ((wide, high), lines, dots) = (c.layout.game, scale.1 / c.layout.scale.1.max(1), c.dots);
    move |(x, y)| (x >= 0 && y >= 0 && (x as usize) < wide && y as usize * lines < high).then(|| dots[y as usize * lines * wide + x as usize] & 0xffffff)
}

impl Marks {
    pub fn validate(&self, fields: &Fields) -> Result<(), String> {
        [&self.left, &self.low, &self.unit].into_iter().try_for_each(|name| fields.require(name))?;
        let beside = self.exact.iter().flat_map(|exact| &exact.beside).flat_map(|beside| &beside.when);
        self.keep.iter().flat_map(|keep| &keep.when).chain(beside).try_for_each(|test| fields.require(&test.name))?;
        let end = self.exact.iter().flat_map(|exact| &exact.end);
        end.flat_map(|end| [&end.goal, &end.whole, &end.fine]).flatten().try_for_each(|name| fields.require(name))?;
        let inks = |arrow: &Arrow| arrow.shape.iter().flat_map(|row| row.chars()).all(|ch| ch == ' ' || arrow.inks.contains_key(&ch));
        if self.arrow.as_ref().is_some_and(|arrow| arrow.shape.is_empty() || !inks(arrow)) || self.cover.as_ref().is_some_and(|cover| cover.run < 1) {
            return Err("supply an ink for every letter of the arrow, and a run of at least one dot".into());
        }
        Ok(())
    }
}

impl Chart {
    fn view(&self, fields: &Fields, w: &World) -> Option<(i32, i32, i32)> {
        let get = |name: &str| fields.get(w, name).map(|n| n as i32);
        let is_shown = fields.matches(w, &self.when) && (self.unless.is_empty() || !fields.matches(w, &self.unless));
        Some((get(&self.marks.left)?, get(&self.marks.low)?, get(&self.marks.unit)?)).filter(|&(_, _, unit)| is_shown && unit > 0)
    }

    pub fn plates(&self, fields: &Fields, w: &World) -> Vec<Plate> {
        let Some((left, low, unit)) = self.view(fields, w) else { return Vec::new() };
        let Some(way) = self.ways.iter().find(|way| fields.matches(w, &way.when)) else { return Vec::new() };
        let area = Rect::of(self.marks.area);
        let keep: Vec<_> = self.marks.keep.iter().filter(|keep| fields.matches(w, &keep.when)).map(|keep| Rect::of(keep.within)).collect();
        let point = |x: i32, y: i32| (area.left + (x - left).div_euclid(unit), self.marks.turn - (y - low).div_euclid(unit));
        let moving = way.moving.iter().filter_map(|(label, name)| {
            let band = fields.bands.get(name)?;
            let (across, up) = band.nearest(band.next(fields, w)?, (left, low), unit);
            Some((label, (area.left + across, self.marks.turn - up)))
        });
        let seen: Vec<_> = moving
            .chain(way.marks.iter().map(|(label, x, y)| (label, point(*x, *y))))
            .filter(|(_, at)| area.holds(*at) && !keep.iter().any(|keep| keep.holds(*at)))
            .collect();
        let mut plates: Vec<Plate> = Vec::new();
        for (label, at) in &seen {
            let size = (label.chars().count() as i32 * self.cell.0 as i32, self.cell.1 as i32);
            let tries = [true, false].into_iter().flat_map(|apart| [SHORT, LONG].map(|tail| (apart, tail)));
            let tries = tries.flat_map(|(apart, tail)| SHIFTS.map(|shift| SIDES.map(|side| (apart, Plate::new(label, *at, size, side, tail, shift)))));
            let free = tries.flatten().find(|(apart, plate)| {
                plate.whole().lies_in(&area)
                    && keep.iter().all(|keep| plate.is_clear_of(keep))
                    && plates.iter().all(|other| plate.is_clear_of(&other.body.grown(1)) && plate.is_clear_of(&other.stalk()))
                    && (!apart || seen.iter().filter(|(_, other)| other != at).all(|(_, other)| plate.is_clear_of(&Rect::around(*other, RING))))
            });
            plates.extend(free.map(|(_, plate)| plate));
        }
        plates
    }

    pub fn meant(&self, fields: &Fields, w: &World, at: Dot) -> Option<Dot> {
        let is_on = |plate: &&Plate| plate.whole().holds(at) || Rect::around(plate.at, RING).holds(at);
        self.plates(fields, w).iter().find(is_on).map(|plate| plate.at)
    }

    pub fn settle(&self, fields: &Fields, w: &World, regs: &mut Regs) {
        let Some((view, exact)) = self.view(fields, w).zip(self.marks.exact.as_ref()) else { return };
        let Some(way) = self.ways.iter().find(|way| fields.matches(w, &way.when)) else { return };
        let by = exact.beside.iter().find(|beside| fields.matches(w, &beside.when)).map_or([0, 0], |beside| beside.by);
        if let Some((x, y)) = way.exact(view, (regs[EAX] as u16, regs[EBX] as u16), by) {
            regs[EAX] = regs[EAX] & 0xffff0000 | u32::from(x);
            regs[EBX] = regs[EBX] & 0xffff0000 | u32::from(y);
        }
    }

    pub fn finish(&self, fields: &Fields, w: &mut World) {
        let Some((exact, end)) = self.marks.exact.as_ref().and_then(|exact| Some((exact, exact.end.as_ref()?))) else { return };
        let Some(way) = self.ways.iter().find(|way| fields.matches(w, &way.when)) else { return };
        let read = |[east, north]: &[String; 2]| Some((fields.get(w, east)? as i32, fields.get(w, north)? as i32));
        let Some((goal, whole)) = read(&end.goal).zip(read(&end.whole)) else { return };
        let beside: Vec<_> = std::iter::once([0, 0]).chain(exact.beside.iter().map(|beside| beside.by)).collect();
        if let Some([east, north]) = way.beyond(goal, &beside) {
            for (name, units) in end.fine.iter().zip([f64::from(goal.0 - whole.0) + east, f64::from(goal.1 - whole.1) + north]) {
                fields.set(w, name, (end.zero + (f64::from(end.unit) * units) as i32) as u32);
            }
        }
    }

    fn is_covered(&self, dot: &impl Fn(Dot) -> Option<u32>, plate: &Plate) -> bool {
        let Some(Cover { ink, run }) = &self.marks.cover else { return false };
        let place = plate.whole();
        (place.top - SHADE..=place.bottom).any(|y| {
            let mut length = 0;
            (place.left - SHADE - run..=place.right + run).any(|x| {
                length = if dot((x, y)) == Some(*ink) { length + 1 } else { 0 };
                length >= *run && x >= place.left - SHADE && x - length < place.right
            })
        })
    }

    fn arrow(&self, dot: &impl Fn(Dot) -> Option<u32>, near: Rect) -> Vec<(Dot, u32)> {
        let Some(Arrow { inks, shape }) = &self.marks.arrow else { return Vec::new() };
        let shape: Vec<_> = shape
            .iter()
            .enumerate()
            .flat_map(|(y, row)| row.chars().enumerate().filter_map(move |(x, ch)| Some(((x as i32, y as i32), *inks.get(&ch)?))))
            .collect();
        let far = shape.iter().map(|&((x, y), _)| x.max(y)).max().unwrap_or(0);
        let from = Rect { left: near.left - far, top: near.top - far, ..near };
        let laid = |(x, y): Dot| shape.iter().map(move |&((dx, dy), ink)| ((x + dx, y + dy), ink));
        from.dots().find(|at| laid(*at).all(|(at, ink)| dot(at) == Some(ink))).map(|at| laid(at).collect()).unwrap_or_default()
    }

    pub fn lift_arrow(&self, c: &mut Canvas, place: [[i32; 2]; 2]) {
        let (scale, top, _) = upright(c);
        let left = c.layout.left;
        for ((x, y), ink) in self.arrow(&dot_of(c), Rect::of(place)) {
            if (x as usize) < c.layout.game.0 {
                lay(c, scale, (left + x as usize, top + y as usize), ink);
            }
        }
    }

    pub fn draw(&self, fields: &Fields, w: &World, font: &Font, c: &mut Canvas) {
        let (scale, top, _) = upright(c);
        let (wide, high) = c.layout.game;
        let lines = scale.1 / c.layout.scale.1.max(1);
        let dot = dot_of(c);
        let (left, area) = (c.layout.left, Rect::of(self.marks.area));
        let spot = |(x, y): Dot| (left + x as usize, top + y as usize);
        if area.right as usize >= wide || area.bottom as usize * lines >= high {
            return;
        }
        for plate in self.plates(fields, w).iter().filter(|plate| !self.is_covered(&dot, plate)) {
            let whole = plate.whole();
            for at in whole.dots() {
                if plate.fills(at) {
                    lay(c, scale, spot(at), font.theme.accent);
                } else if plate.is_edge(at) {
                    lay(c, scale, spot(at), font.theme.paper);
                }
            }
            let (x, y) = spot((plate.body.left + PAD, plate.body.top + PAD));
            for (n, ch) in plate.label.chars().enumerate() {
                font.glyph(c, scale, x + n * self.cell.0, y, ch, font.theme.paper);
            }
            for (at, ink) in self.arrow(&dot, whole) {
                lay(c, scale, spot(at), ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_to_a_number_ends_where_the_person_stands() {
        let way: Way = toml::from_str("marks = [[\"1\", 6951, 1013], [\"2\", 6990, 1020], [\"3\", 6951, 1014]]\nstands = { 1 = [6952, 1014], 3 = [6954.5, 1013.25] }").unwrap();
        let view = (6800, 900, 8);
        assert_eq!(way.exact(view, (6944, 1012), [0, 0]), Some((6952, 1014)));
        assert_eq!(way.exact(view, (6944, 1012), [-1, 0]), Some((6951, 1014)));
        assert_eq!(way.exact((6800, 900, 1), (6951, 1014), [0, 0]), Some((6954, 1013)));
        assert_eq!(way.exact(view, (6952, 1012), [0, 0]), None);
        assert_eq!(way.exact(view, (6984, 1020), [0, 0]), None);
        let beside = [[0, 0], [-1, 0]];
        assert_eq!([6952, 6951, 6950].map(|x| way.beyond((x, 1014), &beside)), [Some([0., 0.]), Some([0., 0.]), None]);
        assert_eq!(way.beyond((6954, 1013), &beside), Some([0.5, 0.25]));
        assert_eq!(way.beyond((6951, 1014), &beside[..1]), None);
    }
}
