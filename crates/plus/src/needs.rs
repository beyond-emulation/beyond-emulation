use crate::atlas::USUAL;
use crate::loose::LEAST;
use crate::page::{EDGE, HEAD, LANE};

pub(crate) const LIST: i32 = 312;
pub(crate) const READABLE: i32 = 560;
const PLAIN_WIDE: i32 = 640;
const CHARTED_WIDE: i32 = 720;
const FLOOR: i32 = 480;
const GAP: i32 = 4;

#[derive(Clone, Copy, Debug)]
pub struct Needs {
    pub(crate) has_chart: bool,
    pub(crate) has_pages: bool,
    pub(crate) shelf: i32,
    pub(crate) above: i32,
    pub(crate) shape: (usize, usize),
    pub(crate) width: i32,
    pub(crate) text: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub gap: i32,
    pub floor: i32,
    pub wide: i32,
}

impl Needs {
    pub(crate) fn natural(&self, high: i32, unit: i32) -> i32 {
        let u = |of: i32| of * unit / 96;
        if self.has_chart {
            return u(CHARTED_WIDE);
        }
        if !self.has_pages {
            return u(PLAIN_WIDE);
        }
        let page = |rows: i32| ((high - u(HEAD) * (rows + self.shelf) - u(EDGE) * 2).max(1) as usize * self.shape.0 / self.shape.1) as i32;
        let wide = if page(2) >= u(READABLE) { page(2) + u(LANE * 2 + LIST) } else { page(self.above + 2) + u(LANE * 2) };
        wide.max(u(LEAST))
    }

    pub fn room(&self, high: i32, unit: i32) -> Room {
        let wide = if self.width > 0 { self.width * unit / 96 } else { self.natural(high, unit) };
        let text = if self.has_chart { self.text.max(USUAL) } else { USUAL };
        Room { gap: GAP * unit / 96, floor: (FLOOR * unit / 96 * text / USUAL).min(wide), wide }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_floor_grows_with_the_text_and_never_passes_the_page() {
        let needs = Needs { has_chart: true, has_pages: false, shelf: 0, above: 2, shape: (1200, 1357), width: 0, text: 100 };
        assert_eq!(needs.room(1286, 120), Room { gap: 5, floor: 600, wide: 900 });
        assert_eq!(needs.room(1286, 144), Room { gap: 6, floor: 720, wide: 1080 });
        assert_eq!(Needs { text: 125, ..needs }.room(1286, 120).floor, 750);
        assert_eq!(Needs { text: 200, ..needs }.room(1286, 120).floor, 900);
        assert_eq!(Needs { text: 90, ..needs }.room(1286, 120).floor, 600);
        assert_eq!(Needs { width: 400, ..needs }.room(1286, 120), Room { gap: 5, floor: 500, wide: 500 });
    }
}
