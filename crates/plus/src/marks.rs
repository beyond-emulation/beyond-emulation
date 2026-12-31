use crate::canvas::{Canvas, Point, MIDDLE};
use chart::{Chart, Face, Facing, Kind};
use std::collections::HashSet;
use std::f32::consts::TAU;
use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::FW_BOLD;

pub(crate) const SHEET: COLORREF = 0xFFFFFF;
pub(crate) const PENCIL: COLORREF = 0x423D3B;
const HOME: COLORREF = 0x1E32C8;
const WAY: COLORREF = 0x3A7A1D;
const NOTE: COLORREF = 0xA8327A;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Mark {
    Party,
    Start,
    Wall,
    Door,
    Secret,
    Edge,
    Up,
    Down,
    Elevator,
    Chute,
    Pit,
    Teleporter,
    Spinner,
    Dark,
    Antimagic,
    Message,
    Fight,
    Hurt,
    Rock,
    Note,
}

pub(crate) const LEGEND: [(Mark, &str, &str); 20] = [
    (Mark::Party, "your party", "The point shows which way it faces."),
    (Mark::Start, "START, the way home", "Every expedition starts here, and here it leaves the maze."),
    (Mark::Wall, "wall", "You cannot pass."),
    (Mark::Door, "door", "Walk forward and you go through."),
    (Mark::Secret, "secret door", "You found it. Until then it looked like a wall."),
    (Mark::Edge, "open edge", "No wall at the edge of the level. Go on and you come out at the opposite edge."),
    (Mark::Up, "stairs up", "They lead to the level above."),
    (Mark::Down, "stairs down", "They lead to the level below."),
    (Mark::Elevator, "elevator", "It carries the party to a level you choose."),
    (Mark::Chute, "chute", "The party slides down to the next level."),
    (Mark::Pit, "pit", "The party falls in and is hurt."),
    (Mark::Teleporter, "teleporter", "It moves the party to another square at once."),
    (Mark::Spinner, "spinner", "It turns the party another way without a word."),
    (Mark::Dark, "darkness", "Nothing can be seen here, not even walls."),
    (Mark::Antimagic, "no magic", "Spells do not work here."),
    (Mark::Message, "message", "Words appear when the party steps here."),
    (Mark::Fight, "fixed fight", "The same monsters always wait here."),
    (Mark::Hurt, "hurting square", "The party can be hurt when it steps here."),
    (Mark::Rock, "solid rock", "A party that lands here is lost."),
    (Mark::Note, "journal entry", "Something happened here. The journal tells what."),
];

pub(crate) fn mark_of(kind: Kind) -> Option<Mark> {
    Some(match kind {
        Kind::Plain => return None,
        Kind::Start => Mark::Start,
        Kind::Up => Mark::Up,
        Kind::Down => Mark::Down,
        Kind::Elevator => Mark::Elevator,
        Kind::Pit => Mark::Pit,
        Kind::Chute => Mark::Chute,
        Kind::Spinner => Mark::Spinner,
        Kind::Dark => Mark::Dark,
        Kind::Teleporter => Mark::Teleporter,
        Kind::Message => Mark::Message,
        Kind::Antimagic => Mark::Antimagic,
        Kind::Fight => Mark::Fight,
        Kind::Hurt => Mark::Hurt,
        Kind::Rock => Mark::Rock,
    })
}

pub(crate) fn revealed(chart: &Chart) -> Vec<usize> {
    let mut known = HashSet::new();
    for level in &chart.levels {
        for square in &level.squares {
            known.insert(Mark::Party);
            known.extend(mark_of(square.kind));
            for (side, face) in square.faces.iter().enumerate() {
                known.extend(match face {
                    Face::Wall => Some(Mark::Wall),
                    Face::Door => Some(Mark::Door),
                    Face::Secret => Some(Mark::Secret),
                    Face::Open if level.is_edge(square.x, square.y, side) => Some(Mark::Edge),
                    Face::Open | Face::Unknown => None,
                });
            }
        }
    }
    known.extend(chart.journal.iter().any(|entry| entry.level != chart::TOWN).then_some(Mark::Note));
    LEGEND.iter().enumerate().filter(|(_, (mark, ..))| known.contains(mark)).map(|(which, _)| which).collect()
}

pub(crate) fn wall(canvas: &Canvas, a: Point, b: Point, cell: f32) {
    canvas.line(a, b, (cell * 0.09).max(1.5), PENCIL);
}

pub(crate) fn door(canvas: &Canvas, a: Point, b: Point, cell: f32, inward: Point, is_secret: bool) {
    let (x, y) = ((a.0 + b.0) / 2.0 + inward.0 * cell, (a.1 + b.1) / 2.0 + inward.1 * cell);
    let (across, up) = if (b.0 - a.0).abs() > (b.1 - a.1).abs() { (cell * 0.27, cell * 0.12) } else { (cell * 0.12, cell * 0.27) };
    let thin = (cell * 0.06).max(1.3);
    let corners = [(x - across, y - up), (x + across, y - up), (x + across, y + up), (x - across, y + up), (x - across, y - up)];
    let paper = RECT { left: corners[0].0.round() as i32, top: corners[0].1.round() as i32, right: corners[2].0.round() as i32, bottom: corners[2].1.round() as i32 };
    canvas.fill(paper, SHEET);
    if !is_secret {
        return canvas.path(&corners, thin, PENCIL);
    }
    for pair in corners.windows(2) {
        let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
        let pieces = (((bx - ax).hypot(by - ay) / (cell * 0.11)).round().max(3.0) as i32 | 1) as f32;
        for piece in (0..pieces as i32).step_by(2) {
            let at = |part: f32| (ax + (bx - ax) * part / pieces, ay + (by - ay) * part / pieces);
            canvas.line(at(piece as f32), at(piece as f32 + 1.0), thin, PENCIL);
        }
    }
}

pub(crate) fn edge(canvas: &Canvas, at: Point, facing: Facing, cell: f32) {
    let (dx, dy) = ahead(facing);
    let point = |along: f32, aside: f32| (at.0 + (dx * along - dy * aside) * cell, at.1 + (dy * along + dx * aside) * cell);
    let thin = (cell * 0.07).max(1.5);
    canvas.line(point(-0.22, 0.0), point(0.2, 0.0), thin, PENCIL);
    canvas.path(&[point(0.04, -0.15), point(0.2, 0.0), point(0.04, 0.15)], thin, PENCIL);
}

fn ahead(facing: Facing) -> Point {
    match facing {
        Facing::North => (0.0, -1.0),
        Facing::East => (1.0, 0.0),
        Facing::South => (0.0, 1.0),
        Facing::West => (-1.0, 0.0),
    }
}

pub(crate) fn party(canvas: &Canvas, (x, y): Point, cell: f32, facing: Facing) {
    let (dx, dy) = ahead(facing);
    let shape = |by: f32| {
        let point = |along: f32, aside: f32| (x + (dx * along - dy * aside) * cell, y + (dy * along + dx * aside) * cell);
        [point(0.4 + by * 1.6, 0.0), point(-0.3 - by, 0.34 + by * 1.3), point(-0.3 - by, -0.34 - by * 1.3)]
    };
    canvas.wedge(shape(0.07), SHEET);
    canvas.wedge(shape(0.0), 0x000000);
}

pub(crate) fn note(canvas: &Canvas, at: Point, radius: f32) {
    canvas.disc(at, radius + 1.5, SHEET);
    canvas.disc(at, radius, NOTE);
}

pub(crate) fn ring(canvas: &Canvas, at: Point, cell: f32) {
    canvas.ring(at, cell * 0.95, (cell * 0.2).max(4.0), SHEET);
    canvas.ring(at, cell * 0.95, (cell * 0.1).max(2.5), NOTE);
}

fn stairs(canvas: &Canvas, (x, y): Point, cell: f32, is_up: bool, colour: COLORREF) {
    let (step, thin) = (cell * 0.29, (cell / 12.0).max(1.3));
    let point = |across: f32, down: f32| (x + across * step, y + down * step);
    let mut steps = vec![point(-1.05, 0.75)];
    for step in 0..3 {
        let (across, down) = (-1.05 + step as f32 * 0.45, 0.3 - step as f32 * 0.45);
        steps.extend([point(across, down), point(across + 0.45, down)]);
    }
    canvas.path(&steps, thin, colour);
    let (tip, head) = if is_up { (-0.8, 0.32) } else { (0.8, -0.32) };
    canvas.line(point(0.78, -tip), point(0.78, tip), thin, colour);
    canvas.path(&[point(0.46, tip + head), point(0.78, tip), point(1.1, tip + head)], thin, colour);
}

pub(crate) fn mark(canvas: &Canvas, mark: Mark, (x, y): Point, cell: f32) {
    let thin = (cell / 14.0).max(1.3);
    let letter = |text: &str, colour: COLORREF| {
        let half = cell / 2.0;
        let room = RECT { left: (x - half) as i32, top: (y - half) as i32, right: (x + half) as i32, bottom: (y + half) as i32 };
        canvas.write(text, room, ((cell * 0.66) as i32, FW_BOLD), colour, MIDDLE);
    };
    match mark {
        Mark::Party => party(canvas, (x, y), cell, Facing::North),
        Mark::Start => {
            let inset = cell * 0.41;
            let corners = [(x - inset, y - inset), (x + inset, y - inset), (x + inset, y + inset), (x - inset, y + inset), (x - inset, y - inset)];
            canvas.path(&corners, (cell / 10.0).max(1.5), HOME);
            stairs(canvas, (x, y), cell * 0.76, true, HOME);
        }
        Mark::Wall => wall(canvas, (x - cell / 2.0, y), (x + cell / 2.0, y), cell),
        Mark::Door | Mark::Secret => {
            let ends = ((x - cell / 2.0, y), (x + cell / 2.0, y));
            wall(canvas, ends.0, ends.1, cell);
            door(canvas, ends.0, ends.1, cell, (0.0, 0.0), mark == Mark::Secret);
        }
        Mark::Edge => edge(canvas, (x, y), Facing::East, cell),
        Mark::Up | Mark::Down => stairs(canvas, (x, y), cell, mark == Mark::Up, WAY),
        Mark::Elevator => letter("E", WAY),
        Mark::Teleporter => letter("T", PENCIL),
        Mark::Antimagic => letter("A", PENCIL),
        Mark::Message => letter("!", PENCIL),
        Mark::Fight => letter("X", PENCIL),
        Mark::Hurt => letter("O", PENCIL),
        Mark::Rock => letter("R", PENCIL),
        Mark::Pit => [0.27, 0.11].iter().for_each(|part| canvas.ring((x, y), cell * part, thin, PENCIL)),
        Mark::Chute => {
            canvas.ring((x, y), cell * 0.3, thin, PENCIL);
            canvas.line((x, y - cell * 0.17), (x, y + cell * 0.17), thin, PENCIL);
            canvas.path(&[(x - cell * 0.1, y + cell * 0.06), (x, y + cell * 0.17), (x + cell * 0.1, y + cell * 0.06)], thin, PENCIL);
        }
        Mark::Spinner => {
            let turn = |step: i32| {
                let (angle, far) = (step as f32 * TAU / 20.0, cell * (0.03 + 0.0073 * step as f32));
                (x + far * angle.cos(), y + far * angle.sin())
            };
            canvas.path(&(0..=40).map(turn).collect::<Vec<_>>(), thin, PENCIL);
        }
        Mark::Dark => {
            for slant in [-0.3, 0.0, 0.3] {
                let (from, to) = ((x + (slant - 0.3f32).max(-0.4) * cell, y + (slant + 0.3f32).min(0.4) * cell), (x + (slant + 0.3f32).min(0.4) * cell, y + (slant - 0.3f32).max(-0.4) * cell));
                canvas.line(from, to, thin, 0x8C8682);
            }
        }
        Mark::Note => note(canvas, (x, y), cell * 0.17),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_legend_lists_only_what_was_met_on_any_level() {
        let names = |chart: &Chart| revealed(chart).iter().map(|&which| LEGEND[which].1).collect::<Vec<_>>();
        assert!(names(&Chart::default()).is_empty());
        let mut chart = chart::sample();
        assert!(names(&chart).contains(&"elevator") && !names(&chart).contains(&"solid rock"));
        chart.levels.retain(|level| level.number == 1);
        assert!(!names(&chart).contains(&"elevator") && names(&chart).contains(&"secret door"));
    }
}
