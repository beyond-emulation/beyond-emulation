use crate::canvas::{Canvas, Point, LEFT, LINES, MIDDLE, RIGHT};
use crate::marks::{self, LEGEND, PENCIL, SHEET};
use crate::page::{size_of_room, Act, Page, DIM, EDGE, INK, LANE};
use chart::{Corner, Face, Facing, Level};
use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::{FW_NORMAL, FW_SEMIBOLD};

const BLANK: COLORREF = 0xF6F3EE;
const GRID: COLORREF = 0xF3E3D2;
const FIFTH: COLORREF = 0xEBB996;
const SIDES: [Facing; 4] = [Facing::North, Facing::East, Facing::South, Facing::West];
const LEAST: i32 = 3;

#[derive(Clone, Copy)]
struct Board {
    cell: i32,
    left: i32,
    top: i32,
    across: i32,
    down: i32,
    origin: Corner,
}

impl Board {
    fn room(&self, x: i32, y: i32) -> RECT {
        let row = if self.origin == Corner::SouthWest { self.down - 1 - y } else { y };
        let (left, top) = (self.left + x * self.cell, self.top + row * self.cell);
        RECT { left, top, right: left + self.cell, bottom: top + self.cell }
    }

    fn all(&self) -> RECT {
        RECT { left: self.left, top: self.top, right: self.left + self.across * self.cell, bottom: self.top + self.down * self.cell }
    }
}

fn middle(room: &RECT) -> Point {
    ((room.left + room.right) as f32 / 2.0, (room.top + room.bottom) as f32 / 2.0)
}

fn side_of(room: &RECT, side: usize) -> (Point, Point) {
    let (left, top, right, bottom) = (room.left as f32, room.top as f32, room.right as f32, room.bottom as f32);
    [((left, top), (right, top)), ((right, top), (right, bottom)), ((left, bottom), (right, bottom)), ((left, top), (left, bottom))][side % 4]
}

struct Listing {
    room: RECT,
    columns: Vec<(i32, i32)>,
    rows: i32,
    row: i32,
}

fn packed(widths: &[i32], wide: i32, most: i32) -> (i32, Vec<(i32, i32)>) {
    let columns = |rows: usize| widths.chunks(rows).map(|column| column.iter().copied().max().unwrap_or(0)).collect::<Vec<_>>();
    let rows = (1..widths.len()).find(|&rows| columns(rows).iter().sum::<i32>() <= wide).unwrap_or(widths.len());
    if rows == 0 {
        return (0, Vec::new());
    }
    let columns = columns(rows);
    let spare = ((wide - columns.iter().sum::<i32>()) / columns.len() as i32).clamp(0, most);
    let mut left = 0;
    let places = columns.into_iter().map(|each| {
        left += each + spare;
        (left - each - spare, each + spare)
    });
    (rows as i32, places.collect())
}

impl Page {
    fn letters(&self) -> (i32, u32) {
        (self.t(16), FW_NORMAL)
    }

    pub(crate) fn sheet_button(&mut self, canvas: &Canvas, left: i32, top: i32, text: &str, act: Option<Act>) -> i32 {
        let letters = self.t(16);
        let room = RECT { left, top, right: left + canvas.width(text, (letters, FW_NORMAL)) + self.u(28), bottom: top + letters * 2 };
        match act {
            Some(act) => self.button(canvas, room, text, act, letters),
            None => canvas.write(text, room, (letters, FW_NORMAL), DIM, MIDDLE),
        }
        room.right
    }

    fn ways(&mut self, canvas: &Canvas, view: &RECT) -> i32 {
        let (up, down) = (self.beyond(false), self.beyond(true));
        let party = self.atlas.chart.as_ref().and_then(|chart| chart.place.as_ref()).map(|place| place.level);
        let is_followed = self.kept.level.is_none_or(|level| Some(level) == party);
        let named = |level: Option<i32>, way: &str| level.map_or_else(|| format!("Level {way}"), |level| format!("{} to level {level}", if way == "up" { "Up" } else { "Down" }));
        let mut all = vec![(named(up, "up"), up.map(Act::Level)), (named(down, "down"), down.map(Act::Level)), ("Party's level".to_string(), (!is_followed).then_some(Act::PartyLevel)), ("Save picture".into(), Some(Act::Picture))];
        all.extend((!self.is_map && !self.is_full).then(|| ("Own window".to_string(), Some(Act::MapOut(true)))));
        let (mut left, mut top, letters) = (view.left - self.u(4), view.top, self.t(16));
        for (text, act) in all {
            if left > view.left && left + canvas.width(&text, (letters, FW_NORMAL)) + self.u(28) > view.right {
                (left, top) = (view.left - self.u(4), top + letters * 2);
            }
            left = self.sheet_button(canvas, left, top, &text, act);
        }
        top + letters * 2
    }

    fn laid(&self, canvas: &Canvas, room: RECT, level: &Level, lines: &[usize]) -> (Board, Listing) {
        let letters = self.letters();
        let (wide, high) = size_of_room(&room);
        let row = canvas.high("Xg", wide, letters).max(self.t(22)) + self.u(3);
        let widths: Vec<_> = lines.iter().map(|&which| canvas.width(LEGEND[which].1, letters) + row + self.u(LANE) * 2).collect();
        let (rows, columns) = packed(&widths, wide, self.u(LANE) * 3);
        let (side, foot) = (canvas.width("00", letters) + self.u(EDGE), canvas.high("0", wide, letters) + self.u(2));
        let (across, down) = (level.width.max(1), level.height.max(1));
        let fits = |high: i32| ((wide - side - self.u(EDGE)) / across).min((high - foot - self.u(EDGE)) / down);
        let cell = fits(high - rows * row - self.u(LANE)).max(fits(high) * LEAST / 4).max(6);
        let board = Board { cell, left: room.left + side, top: room.top + self.u(EDGE), across, down, origin: level.origin };
        let listing = Listing { room: RECT { top: board.all().bottom + foot + self.u(LANE), ..room }, columns, rows, row };
        (board, listing)
    }

    fn grid(&self, canvas: &Canvas, board: &Board, letters: (i32, u32)) {
        let all = board.all();
        canvas.fill(all, BLANK);
        let every = [1, 2, 5, 10].into_iter().find(|every| canvas.width("00", letters) + self.u(4) < every * board.cell).unwrap_or(10);
        for x in 0..=board.across {
            let (at, is_fifth) = (all.left + x * board.cell, x % 5 == 0);
            canvas.fill(RECT { left: at, right: at + 1 + i32::from(is_fifth), ..all }, if is_fifth { FIFTH } else { GRID });
            if x < board.across && x % every == 0 {
                let room = RECT { left: at - board.cell, top: all.bottom + self.u(2), right: at + board.cell * 2, bottom: all.bottom + self.u(2) + letters.0 * 3 / 2 };
                canvas.write(&x.to_string(), room, letters, PENCIL, MIDDLE);
            }
        }
        for y in 0..=board.down {
            let from = if board.origin == Corner::SouthWest { board.down - y } else { y };
            let (at, is_fifth) = (all.top + from * board.cell, y % 5 == 0);
            canvas.fill(RECT { top: at, bottom: at + 1 + i32::from(is_fifth), ..all }, if is_fifth { FIFTH } else { GRID });
            if y < board.down && y % every == 0 {
                let room = board.room(0, y);
                canvas.write(&y.to_string(), RECT { left: 0, top: room.top - board.cell, right: all.left - self.u(EDGE), bottom: room.bottom + board.cell }, letters, PENCIL, RIGHT);
            }
        }
    }

    fn squares(&mut self, canvas: &Canvas, board: &Board, level: &Level) {
        let cell = board.cell as f32;
        for square in &level.squares {
            let room = board.room(square.x, square.y);
            let grid = |at: i32| 1 + i32::from(at % 5 == 0);
            let line = if board.origin == Corner::SouthWest { square.y + 1 } else { square.y };
            canvas.fill(RECT { left: room.left + grid(square.x), top: room.top + grid(line), ..room }, SHEET);
            if let Some(mark) = marks::mark_of(square.kind) {
                marks::mark(canvas, mark, middle(&room), cell);
            }
            self.spots.push((room, Act::Square(square.x, square.y)));
        }
        let faces = || level.squares.iter().flat_map(|square| square.faces.iter().enumerate().map(move |(side, face)| (square, side, *face)));
        for (square, side, face) in faces() {
            let (a, b) = side_of(&board.room(square.x, square.y), side);
            if matches!(face, Face::Wall | Face::Door | Face::Secret) {
                marks::wall(canvas, a, b, cell);
            } else if face == Face::Open && level.is_edge(square.x, square.y, side) {
                let (dx, dy) = [(0.0, 1.0), (-1.0, 0.0), (0.0, -1.0), (1.0, 0.0)][side];
                marks::edge(canvas, ((a.0 + b.0) / 2.0 + dx * cell * 0.24, (a.1 + b.1) / 2.0 + dy * cell * 0.24), SIDES[side], cell);
            }
        }
        for (square, side, face) in faces().filter(|(.., face)| matches!(face, Face::Door | Face::Secret)) {
            let (a, b) = side_of(&board.room(square.x, square.y), side);
            let (x, y) = level.beside(square.x, square.y, side);
            let is_one_way = level.at(x, y).is_some_and(|beyond| beyond.faces[(side + 2) % 4] == Face::Wall);
            let inward = if is_one_way { [(0.0, 0.14), (-0.14, 0.0), (0.0, -0.14), (0.14, 0.0)][side] } else { (0.0, 0.0) };
            marks::door(canvas, a, b, cell, inward, face == Face::Secret);
        }
    }

    fn list(&mut self, canvas: &Canvas, listing: &Listing, lines: &[usize]) {
        let (room, letters, sample) = (listing.room, self.letters(), listing.row - self.u(EDGE));
        self.scrolls = Some(room);
        self.tall = listing.rows * listing.row;
        let from = room.top - self.top();
        canvas.within(Some(room));
        for (at, &which) in lines.iter().enumerate() {
            let (column, row) = (at as i32 / listing.rows, at as i32 % listing.rows);
            let (left, each) = listing.columns[column as usize];
            let (left, top) = (room.left + left, from + row * listing.row);
            if top + listing.row <= room.top || top >= room.bottom {
                continue;
            }
            let (mark, name, _) = LEGEND[which];
            let line = RECT { left, top, right: left + each, bottom: top + listing.row };
            let place = RECT { right: left + listing.row, ..line };
            marks::mark(canvas, mark, middle(&place), sample as f32);
            canvas.write(name, RECT { left: place.right + self.u(EDGE), ..line }, letters, PENCIL, LEFT);
            self.spots.push((RECT { top: line.top.max(room.top), bottom: line.bottom.min(room.bottom), ..line }, Act::Line(which)));
        }
        canvas.within(None);
        self.draw_thumb(canvas);
    }

    pub(crate) fn draw_gone(&mut self, canvas: &Canvas) {
        let (view, letters) = (self.view(), (self.t(17), FW_NORMAL));
        let text = "The map stands in its own window.";
        let high = canvas.high(text, view.right - view.left, letters) + self.u(LANE);
        canvas.write(text, RECT { top: view.top + self.u(EDGE), ..view }, letters, INK, LINES);
        self.sheet_button(canvas, view.left - self.u(4), view.top + high, "Bring the map back", Some(Act::MapOut(false)));
    }

    pub(crate) fn is_told(&self, x: i32, y: i32) -> bool {
        let level = self.level_shown();
        self.atlas.chart.as_ref().is_some_and(|chart| chart.journal.iter().any(|entry| (entry.level, entry.x, entry.y) == (level, x, y)))
    }

    pub(crate) fn draw_map(&mut self, canvas: &Canvas) {
        let (view, number) = (self.view(), self.level_shown());
        canvas.fill(self.body(), SHEET);
        let Some(chart) = self.atlas.chart.clone() else { return };
        let mut room = RECT { top: self.ways(canvas, &view), ..view };
        let level = chart.level(number);
        let title = format!("Level {number}");
        let (large, plain) = ((self.t(21), FW_SEMIBOLD), self.letters());
        let high = canvas.high(&title, view.right - view.left, large) + self.u(EDGE);
        let after = view.left + canvas.width(&title, large) + self.u(LANE) * 2;
        canvas.write(&title, RECT { bottom: room.top + high, ..room }, large, PENCIL, LEFT);
        let heading = self.atlas.told.as_ref().map_or_else(|| self.heading(level), |(told, _)| told.clone());
        self.atlas.sheet = Some(RECT { left: self.body().left, right: self.body().right, ..room });
        canvas.write(&heading, RECT { left: after, bottom: room.top + high, ..room }, plain, PENCIL, LEFT);
        room.top += high;
        let Some(level) = level else {
            canvas.write("The map begins when the party walks into the maze. Every square you step on is drawn here.", RECT { top: room.top + self.u(LANE), ..room }, plain, PENCIL, LINES);
            return;
        };
        let lines = marks::revealed(&chart);
        let (board, listing) = self.laid(canvas, room, level, &lines);
        self.grid(canvas, &board, plain);
        self.squares(canvas, &board, level);
        if let Some(place) = chart.place.as_ref().filter(|place| place.level == number) {
            marks::party(canvas, middle(&board.room(place.x, place.y)), board.cell as f32, place.facing);
        }
        for entry in chart.journal.iter().filter(|entry| self.kept.dots && entry.level == number) {
            let square = board.room(entry.x, entry.y);
            let cell = board.cell as f32;
            marks::note(canvas, (square.right as f32 - cell * 0.21, square.top as f32 + cell * 0.21), (cell * 0.13).max(3.0));
        }
        if let Some((_, x, y)) = self.atlas.marked.filter(|place| place.0 == number) {
            marks::ring(canvas, middle(&board.room(x, y)), board.cell as f32);
        }
        self.list(canvas, &listing, &lines);
    }
}

#[cfg(test)]
mod tests {
    use super::packed;

    #[test]
    fn the_legend_takes_as_few_lines_as_the_room_allows() {
        let widths = [100, 200, 50, 60];
        assert_eq!(packed(&widths, 500, 0), (1, vec![(0, 100), (100, 200), (300, 50), (350, 60)]));
        assert_eq!(packed(&widths, 400, 20), (2, vec![(0, 220), (220, 80)]));
        assert_eq!(packed(&widths, 90, 9), (4, vec![(0, 200)]));
        assert_eq!(packed(&[], 90, 9), (0, vec![]));
    }
}
