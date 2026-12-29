use crate::fields::{At, Fields, Test};
use serde::Deserialize;
use session::World;
use std::collections::BTreeMap;

pub type Spot = (i32, i32);

/// The sides of a group, counted from the open sea.
const TURNS: [f64; 8] = [0.0, 45.0, -45.0, 90.0, -90.0, 135.0, -135.0, 180.0];
/// The sides of a group, counted from where the player comes from: there first, because he then has it ahead of him when he
/// arrives. Beside it he is shot down before he has turned, and on the way through to its far side.
const HIS_TURNS: [f64; 5] = [0.0, 45.0, -45.0, 90.0, -90.0];

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    first: At,
    size: usize,
    many: usize,
    there: (usize, u16),
    order: Vec<usize>,
    apart: i32,
    beside: i32,
    /// Another distance for some of them: those that come to him are met farther out.
    #[serde(default)]
    far: BTreeMap<String, i32>,
    #[serde(default)]
    with: BTreeMap<String, Vec<usize>>,
    land: Option<Land>,
    /// The fields that hold the player's own place in map units.
    me: Option<(String, String)>,
    #[serde(default)]
    when: Vec<Test>,
    #[serde(default)]
    meet: Vec<Meet>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Meet {
    number: usize,
    when: Vec<Test>,
    at: Spot,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Land {
    at: usize,
    bits: u16,
    middles: At,
    /// How near its middle must be for the land to count.
    within: i32,
}

impl Land {
    fn counts(&self, middle: Spot, group: Spot) -> bool {
        far(middle, group) <= self.within
    }
}

#[derive(Clone, Copy)]
struct Group {
    at: Spot,
    land: Option<Spot>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Next {
    pub number: usize,
    pub at: Spot,
    pub from: Spot,
}

fn far(a: Spot, b: Spot) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

fn direction(from: Spot, to: Spot) -> f64 {
    f64::from(to.1 - from.1).atan2(f64::from(to.0 - from.0)).to_degrees()
}

impl Band {
    pub fn check(&self) -> Result<(), String> {
        let is_known = |number: &usize| *number < self.many;
        let with = self.with.iter().all(|(number, more)| number.parse().is_ok_and(|number| self.order.contains(&number)) && more.iter().all(is_known));
        let far = self.far.iter().all(|(number, far)| number.parse().is_ok_and(|number| self.order.contains(&number)) && *far > 0);
        if self.size < 4 || !far || self.there.0 + 2 > self.size || self.land.as_ref().is_some_and(|land| land.at + 2 > self.size || land.within < 1) || self.beside < 1 || !with || !self.order.iter().all(is_known) || !self.meet.iter().all(|meet| self.order.contains(&meet.number)) {
            return Err("a band needs records of at least two words, and numbers below their count".into());
        }
        Ok(())
    }

    pub fn needs(&self) -> impl Iterator<Item = &str> {
        let tests = self.when.iter().chain(self.meet.iter().flat_map(|meet| &meet.when));
        tests.map(|test| test.name.as_str()).chain(self.me.iter().flat_map(|(east, north)| [east.as_str(), north.as_str()]))
    }

    fn groups(&self, w: &World) -> Vec<Option<Group>> {
        let Some(first) = w.find(&self.first.0).filter(|first| first + self.size * self.many <= w.ram.len()) else { return Vec::new() };
        let spot = |at: usize| (i32::from(w.word(at) as i16), i32::from(w.word(at + 2) as i16));
        let land = |at: usize| {
            let land = self.land.as_ref()?;
            let middle = w.find(&land.middles.0)? + 4 * usize::from(w.word(at + land.at) & land.bits);
            (middle + 4 <= w.ram.len()).then(|| spot(middle)).filter(|middle| land.counts(*middle, spot(at)))
        };
        (0..self.many)
            .map(|number| first + number * self.size)
            .map(|at| (w.word(at + self.there.0) & self.there.1 != 0).then(|| Group { at: spot(at), land: land(at) }))
            .collect()
    }

    fn choose(&self, groups: &[Option<Group>], me: Option<Spot>, is_fresh: bool, meet: impl Fn(usize) -> Option<Spot>) -> Option<Next> {
        self.order.iter().find_map(|&number| {
            let Group { at, land } = (*groups.get(number)?)?;
            if let Some(at) = meet(number) {
                return Some(Next { number, at, from: at });
            }
            let with = self.with.get(&number.to_string());
            let others: Vec<_> = groups
                .iter()
                .enumerate()
                .filter(|(other, _)| !self.order.contains(other) && !with.is_some_and(|with| with.contains(other)))
                .filter_map(|(_, group)| group.map(|group| group.at))
                .collect();
            let clear = |spot: Spot| others.iter().map(|other| far(spot, *other)).min().unwrap_or(i32::MAX);
            if !is_fresh || clear(at) < self.apart {
                return None;
            }
            let beside = f64::from(*self.far.get(&number.to_string()).unwrap_or(&self.beside));
            let land = land.filter(|land| *land != at);
            let out = land.map_or(90.0, |land| direction(land, at));
            let is_at_sea = |angle: &f64| land.is_none() || (angle - out).to_radians().cos() > -0.01;
            let his = me.filter(|me| *me != at).map(|me| HIS_TURNS.map(|turn| direction(at, me) + turn));
            let sides: Vec<_> = his
                .into_iter()
                .flatten()
                .filter(is_at_sea)
                .chain(TURNS.map(|turn| out + turn))
                .map(|angle| {
                    let (up, across) = angle.to_radians().sin_cos();
                    let along = |part: f64| (part * beside).round() as i32;
                    (at.0 + along(across), at.1 + along(up))
                })
                .collect();
            let first = sides.iter().find(|side| clear(**side) >= self.apart);
            let from = *first.or(sides.iter().max_by_key(|side| clear(**side)))?;
            Some(Next { number, at, from })
        })
    }

    pub fn next(&self, fields: &Fields, w: &World) -> Option<Next> {
        let meet = |number| self.meet.iter().find(|meet| meet.number == number && fields.matches(w, &meet.when)).map(|meet| meet.at);
        let me = self.me.as_ref().and_then(|(east, north)| Some((fields.get(w, east)? as i32, fields.get(w, north)? as i32)));
        self.choose(&self.groups(w), me, fields.matches(w, &self.when), meet)
    }

    pub fn nearest(&self, next: Next, (left, low): Spot, unit: i32) -> Spot {
        let (across, up) = ((next.from.0 - left).div_euclid(unit), (next.from.1 - low).div_euclid(unit));
        let length = |a: Spot, b: Spot| f64::from(a.0 - b.0).hypot(f64::from(a.1 - b.1));
        let beside = length(next.from, next.at);
        let miss = |&(i, j): &Spot| {
            let spot = (left + i * unit, low + j * unit);
            2.0 * (length(spot, next.at) - beside).abs() + length(spot, next.from)
        };
        let dots = (-2..=2).flat_map(|i| (-2..=2).map(move |j| (across + i, up + j)));
        dots.min_by(|a, b| miss(a).total_cmp(&miss(b))).unwrap_or((across, up))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band() -> Band {
        toml::from_str("first = \"A+0\"\nsize = 48\nmany = 6\nthere = [12, 128]\norder = [2, 0, 1]\napart = 60\nbeside = 34\nwith = { 1 = [4] }").unwrap()
    }

    fn choose(groups: &[Option<Group>]) -> Option<Next> {
        band().choose(groups, None, true, |_| None)
    }

    fn at(x: i32, y: i32) -> Option<Group> {
        Some(Group { at: (x, y), land: None })
    }

    #[test]
    fn only_a_group_that_is_alone_is_next() {
        let crowd = at(7920, 1392);
        assert!(band().check().is_ok());
        assert_eq!(choose(&[crowd, crowd, crowd, crowd, None, None]), None);
        let left = [at(7843, 1414), crowd, crowd, crowd, None, None];
        assert_eq!(choose(&left), Some(Next { number: 0, at: (7843, 1414), from: (7843, 1448) }));
        let both = [at(7843, 1414), crowd, at(7000, 1300), crowd, None, None];
        assert_eq!(choose(&both).map(|next| next.number), Some(2));
        let company = [None, at(7000, 1300), None, crowd, at(7000, 1300), None];
        assert_eq!(choose(&company).map(|next| next.number), Some(1));
        let stranger = [None, at(7000, 1300), None, crowd, None, at(7000, 1300)];
        assert_eq!(choose(&stranger), None);
    }

    #[test]
    fn a_group_with_a_place_to_meet_is_awaited_there() {
        let groups = [at(7843, 1414), None, at(7000, 1300), at(7000, 1300), None, None];
        let awaited = Some(Next { number: 2, at: (2094, 4795), from: (2094, 4795) });
        let meet = |number| (number == 2).then_some((2094, 4795));
        assert_eq!(band().choose(&groups, None, true, meet), awaited);
        assert_eq!(band().choose(&groups, Some((7000, 1200)), false, meet), awaited);
        assert_eq!(band().choose(&groups, None, false, |_| None), None);
        assert_eq!(band().nearest(awaited.unwrap(), (2000, 4700), 8), (12, 12));
    }

    #[test]
    fn the_place_to_go_to_keeps_away_from_the_others() {
        let north = [at(7000, 1300), None, None, at(7000, 1362), None, None];
        assert_eq!(choose(&north).map(|next| next.from), Some((6966, 1300)));
    }

    #[test]
    fn the_place_to_go_to_lies_off_the_coast() {
        let coast = |middle| [Some(Group { at: (7000, 1300), land: Some(middle) }), None, None, None, None, None];
        let from = |middle| choose(&coast(middle)).map(|next| next.from);
        assert_eq!(from((7000, 1500)), Some((7000, 1266)));
        assert_eq!(from((6700, 1300)), Some((7034, 1300)));
        assert_eq!(from((7300, 1600)), Some((6976, 1276)));
    }

    #[test]
    fn land_far_away_does_not_count() {
        let land: Land = toml::from_str("at = 38\nbits = 255\nmiddles = \"A+0\"\nwithin = 1000").unwrap();
        assert!(land.counts((7392, 1568), (7193, 1532)));
        assert!(!land.counts((9504, 1312), (7804, 1426)));
    }

    #[test]
    fn he_has_them_ahead_when_he_arrives() {
        let from = |land: Option<Spot>, me| band().choose(&[None, None, Some(Group { at: (7423, 1555), land }), None, None, None], Some(me), true, |_| None).map(|next| next.from);
        assert_eq!(from(None, (7123, 1555)), Some((7389, 1555)));
        assert_eq!(from(Some((7223, 1555)), (7123, 1555)), Some((7423, 1521)));
        assert_eq!(from(Some((7323, 1455)), (7123, 1555)), Some((7399, 1579)));
        assert_eq!(from(None, (7423, 1555)), Some((7423, 1589)));
        let crowd = [None, None, at(7423, 1555), at(7360, 1555), None, None];
        assert_eq!(band().choose(&crowd, Some((7123, 1555)), true, |_| None).map(|next| next.from), Some((7423, 1521)));
    }

    #[test]
    fn those_that_come_to_him_are_met_farther_out() {
        let far = |order: &str| toml::from_str::<Band>(&format!("first = \"A+0\"\nsize = 48\nmany = 6\nthere = [12, 128]\norder = {order}\napart = 60\nbeside = 34\nfar = {{ 0 = 45 }}")).unwrap();
        let band = far("[2, 0, 1]");
        assert!(band.check().is_ok() && far("[2, 1]").check().is_err());
        let from = |groups: &[Option<Group>]| band.choose(groups, Some((7123, 1555)), true, |_| None).map(|next| next.from);
        assert_eq!(from(&[at(7423, 1555), None, None, None, None, None]), Some((7378, 1555)));
        assert_eq!(from(&[None, None, at(7423, 1555), None, None, None]), Some((7389, 1555)));
    }

    #[test]
    fn at_every_size_of_the_map_the_place_lies_at_the_right_distance() {
        let band = band();
        for (unit, least, most) in [(2, 32.0, 36.0), (4, 31.0, 37.0), (8, 29.0, 39.0), (16, 25.0, 43.0), (32, 19.0, 50.0)] {
            for shift in 0..32 {
                let next = Next { number: 0, at: (7000 + shift, 1300 - shift), from: (7000 + shift, 1334 - shift) };
                let (i, j) = band.nearest(next, (5000, 900), unit);
                let far = f64::from(5000 + i * unit - next.at.0).hypot(f64::from(900 + j * unit - next.at.1));
                assert!((least..=most).contains(&far), "{unit} units a dot, {shift}: {far}");
            }
        }
    }
}
