use crate::atlas;
use crate::canvas::{Canvas, LINES};
use crate::diary::newest;
use crate::marks::{mark_of, Mark, LEGEND};
use crate::page::{size_of_room, Act, Page, EDGE, FOLLOWED, INK, LANE, PAPER, QUIET};
use chart::Chart;
use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::{FW_NORMAL, FW_SEMIBOLD};

const WIDEST: i32 = 400;
const SHOWN: usize = 4;

type Line = (String, bool, COLORREF);

fn placed((wide, high): (i32, i32), by: RECT, within: RECT, gap: i32) -> RECT {
    let left = by.left.min(within.right - wide).max(within.left);
    let (below, above) = (by.bottom + gap, by.top - gap - high);
    if below + high <= within.bottom || above >= within.top {
        let top = if below + high <= within.bottom { below } else { above };
        return RECT { left, top, right: left + wide, bottom: top + high };
    }
    let left = if by.right + gap + wide <= within.right { by.right + gap } else { (by.left - gap - wide).max(within.left) };
    let top = (within.bottom - high).max(within.top).min(by.top.max(within.top));
    RECT { left, top, right: left + wide, bottom: top + high }
}

pub(crate) fn told(chart: &Chart, level: i32, x: i32, y: i32) -> Vec<Line> {
    let Some(square) = chart.level(level).and_then(|level| level.at(x, y)) else { return Vec::new() };
    let mark = mark_of(square.kind).and_then(|mark| LEGEND.iter().find(|line| line.0 == mark));
    let entries: Vec<_> = newest(chart, Some(level)).into_iter().filter(|entry| (entry.x, entry.y) == (x, y)).collect();
    if mark.is_none() && entries.is_empty() {
        return Vec::new();
    }
    let what = match (mark, square.text.as_str()) {
        (None, _) => String::new(),
        (Some((_, name, _)), "") => format!(": {name}"),
        (Some((_, name, _)), text) => format!(": {name}, {text}"),
    };
    let mut lines = vec![(format!("{}{what}", atlas::spot(chart.level(level).map_or_else(Default::default, |level| level.origin), x, y)), true, INK)];
    if let Some((_, _, text)) = mark.filter(|(mark, ..)| square.text.is_empty() && !matches!(mark, Mark::Up | Mark::Down)) {
        lines.push((text.to_string(), false, QUIET));
    }
    lines.extend(entries.iter().take(SHOWN).map(|entry| (format!("{}.  {}", entry.number, entry.text), false, INK)));
    if entries.len() > SHOWN {
        lines.push((format!("and {} more", entries.len() - SHOWN), false, QUIET));
    }
    if !entries.is_empty() {
        lines.push(("Click to open it in the journal".into(), false, FOLLOWED));
    }
    lines
}

impl Page {
    pub(crate) fn draw_tip(&self, canvas: &Canvas, lines: &[Line], by: RECT) {
        let (body, pad) = (self.body(), self.u(LANE));
        let within = RECT { left: body.left + self.u(EDGE), top: body.top + self.u(EDGE), right: body.right - self.u(EDGE), bottom: body.bottom - self.u(EDGE) };
        let letters = |is_bold: bool| (self.t(16), if is_bold { FW_SEMIBOLD } else { FW_NORMAL });
        let most = (size_of_room(&within).0 - pad * 2).min(self.s(WIDEST));
        let wide = lines.iter().map(|(text, is_bold, _)| canvas.width(text, letters(*is_bold))).max().unwrap_or(0).min(most) + 2;
        let sizes: Vec<_> = lines.iter().map(|(text, is_bold, _)| canvas.high(text, wide, letters(*is_bold)) + self.u(3)).collect();
        let room = placed((wide + pad * 2, sizes.iter().sum::<i32>() + pad), by, within, self.u(EDGE));
        let rim = self.u(1).max(1);
        canvas.fill(RECT { left: room.left - rim, top: room.top - rim, right: room.right + rim, bottom: room.bottom + rim }, QUIET);
        canvas.fill(room, PAPER);
        let mut top = room.top + pad / 2;
        for ((text, is_bold, colour), high) in lines.iter().zip(sizes) {
            canvas.write(text, RECT { left: room.left + pad, top, right: room.left + pad + wide, bottom: top + high }, letters(*is_bold), *colour, LINES);
            top += high;
        }
    }

    pub(crate) fn tips(&self, canvas: &Canvas) {
        let (Some(act), Some(chart)) = (self.over.filter(|_| self.held.is_none()), &self.atlas.chart) else { return };
        let Some((by, _)) = self.spots.iter().rev().find(|(_, spot)| *spot == act) else { return };
        let lines = match act {
            Act::Square(x, y) => told(chart, self.level_shown(), x, y),
            Act::Line(which) => vec![(LEGEND[which].2.to_string(), false, INK)],
            _ => return,
        };
        if !lines.is_empty() {
            self.draw_tip(canvas, &lines, *by);
        }
    }

    pub(crate) fn reads_at(&mut self, level: i32, x: i32, y: i32) {
        let Some(chart) = self.atlas.chart.clone() else { return };
        let Some(entry) = newest(&chart, Some(level)).into_iter().find(|entry| (entry.x, entry.y) == (x, y)) else { return };
        if self.kept.only.is_some_and(|only| only != level) {
            self.kept.only = None;
        }
        (self.atlas.marked, self.atlas.seeks) = (Some((level, x, y)), Some(entry.number));
        self.turn_tab(crate::page::Tab::Journal);
    }

    pub(crate) fn shows_place(&mut self, number: u32) {
        let entry = self.atlas.chart.as_ref().and_then(|chart| chart.journal.iter().find(|entry| entry.number == number).cloned());
        let Some(entry) = entry.filter(|entry| entry.level != chart::TOWN) else { return };
        self.atlas.marked = Some((entry.level, entry.x, entry.y));
        self.kept.level = Some(entry.level);
        self.turn_tab(crate::page::Tab::Map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_never_covers_what_it_explains() {
        let within = RECT { left: 0, top: 0, right: 1000, bottom: 1000 };
        for by in [(10, 10), (950, 950), (500, 960), (980, 5), (400, 500)] {
            let by = RECT { left: by.0, top: by.1, right: by.0 + 40, bottom: by.1 + 40 };
            for size in [(300, 200), (400, 700)] {
                let tip = placed(size, by, within, 9);
                assert!(tip.left >= 0 && tip.right <= 1000 && tip.top >= 0 && tip.bottom <= 1000, "{size:?}");
                assert!(tip.left >= by.right || tip.right <= by.left || tip.top >= by.bottom || tip.bottom <= by.top, "{size:?}");
            }
        }
    }

    #[test]
    fn only_what_is_worth_a_word_gets_a_tip() {
        let chart = chart::sample();
        let level = chart.level(1).unwrap();
        let plain = level.squares.iter().find(|square| mark_of(square.kind).is_none() && chart.journal.iter().all(|entry| (entry.x, entry.y) != (square.x, square.y))).unwrap();
        assert!(told(&chart, 1, plain.x, plain.y).is_empty() && told(&chart, 1, 99, 99).is_empty());
        let down = level.squares.iter().find(|square| square.kind == chart::Kind::Down).unwrap();
        assert_eq!(told(&chart, 1, down.x, down.y)[0].0, format!("{} east, {} north: stairs down, to level 2", down.x, down.y));
        let last = chart.journal.last().unwrap();
        assert!(told(&chart, 1, last.x, last.y).iter().any(|line| line.0 == "5.  Fenn was killed."));
    }
}
