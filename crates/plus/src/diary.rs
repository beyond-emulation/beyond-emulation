use crate::atlas;
use crate::canvas::{Canvas, LEFT, LINES};
use crate::page::{size_of_room, Act, Page, Tab, DARK, EDGE, INK, LANE, LIT, OVER, OWN, QUIET};
use chart::{Chart, Entry, TOWN};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{FW_NORMAL, FW_SEMIBOLD};

const EMPTY: &str = "Nothing has happened yet. Levels gained, deaths, great finds and the messages of the maze will stand here.";
const NONE_HERE: &str = "Nothing has happened here yet.";

pub(crate) fn newest(chart: &Chart, only: Option<i32>) -> Vec<&Entry> {
    let mut entries: Vec<_> = chart.journal.iter().filter(|entry| only.is_none_or(|level| entry.level == level)).collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.number));
    entries
}

fn filters(chart: &Chart) -> Vec<(String, Option<i32>)> {
    let mut levels: Vec<_> = chart.levels.iter().map(|level| level.number).filter(|&level| level != TOWN).collect();
    levels.sort_unstable();
    [("All".to_string(), None), ("Town".to_string(), Some(TOWN))].into_iter().chain(levels.into_iter().map(|level| (format!("Level {level}"), Some(level)))).collect()
}

impl Page {
    fn sieve(&mut self, canvas: &Canvas, chart: &Chart, view: &RECT) -> i32 {
        let (letters, gap) = (self.t(16), self.u(4));
        let high = letters * 2;
        let (mut left, mut top) = (view.left - gap, view.top);
        for (name, only) in filters(chart) {
            let wide = canvas.width(&name, (letters, FW_NORMAL)) + self.u(28);
            if left + wide > view.right && left > view.left {
                (left, top) = (view.left - gap, top + high);
            }
            let room = RECT { left, top, right: left + wide, bottom: top + high };
            self.button(canvas, room, &name, Act::Only(only), letters);
            if self.kept.only == only {
                canvas.fill(RECT { left: room.left + gap, top: room.bottom - gap, right: room.right - gap, bottom: room.bottom - gap + self.u(3) }, crate::page::FOLLOWED);
            }
            left = room.right;
        }
        top + high + self.u(EDGE)
    }

    pub(crate) fn draw_journal(&mut self, canvas: &Canvas) {
        let Some(chart) = self.atlas.chart.clone() else { return };
        let view = self.view();
        let room = RECT { top: self.sieve(canvas, &chart, &view), ..view };
        self.scrolls = Some(room);
        let entries = newest(&chart, self.kept.only);
        let (small, plain) = ((self.t(15), FW_SEMIBOLD), (self.t(17), FW_NORMAL));
        let (wide, pad) = (size_of_room(&room).0 - self.u(LANE) * 2, self.u(EDGE));
        let caption = canvas.high("Xg", wide, small);
        let sizes: Vec<_> = entries.iter().map(|entry| caption + canvas.high(&entry.text, wide, plain) + pad * 2).collect();
        let gap = self.u(EDGE);
        self.tall = sizes.iter().map(|high| high + gap).sum();
        if let Some(sought) = self.atlas.seeks.take() {
            let before: i32 = entries.iter().zip(&sizes).take_while(|(entry, _)| entry.number != sought).map(|(_, high)| high + gap).sum();
            self.downs[Tab::Journal as usize] = before.saturating_sub(self.u(LANE));
        }
        let mut top = room.top - self.top();
        canvas.within(Some(room));
        if entries.is_empty() {
            canvas.write(if chart.journal.is_empty() { EMPTY } else { NONE_HERE }, RECT { top: top + gap, ..room }, plain, INK, LINES);
        }
        for (entry, high) in entries.iter().zip(sizes) {
            let card = RECT { top, bottom: top + high, ..room };
            let act = Act::Entry(entry.number);
            if card.bottom > room.top && card.top < room.bottom {
                let is_placed = entry.level != TOWN;
                canvas.fill(card, if is_placed && self.over == Some(act) { OVER } else { DARK });
                let is_marked = self.atlas.marked == Some((entry.level, entry.x, entry.y));
                canvas.fill(RECT { right: card.left + self.u(if is_marked { 6 } else { 3 }), ..card }, if is_marked { OWN } else { LIT });
                let inner = RECT { left: card.left + self.u(LANE), top: top + pad, right: card.right - self.u(LANE), bottom: top + pad + caption };
                canvas.write(&format!("{}.  {}", entry.number, atlas::place(&chart, entry.level, entry.x, entry.y)), inner, small, QUIET, LEFT);
                canvas.write(&entry.text, RECT { top: inner.bottom, bottom: card.bottom, ..inner }, plain, INK, LINES);
                if is_placed {
                    self.spots.push((RECT { top: card.top.max(room.top), bottom: card.bottom.min(room.bottom), ..card }, act));
                }
            }
            top = card.bottom + gap;
        }
        canvas.within(None);
        self.draw_thumb(canvas);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_journal_is_newest_first_and_can_show_one_place() {
        let chart = chart::sample();
        let numbers = |only: Option<i32>| newest(&chart, only).iter().map(|entry| entry.number).collect::<Vec<_>>();
        assert_eq!((numbers(None), numbers(Some(TOWN)), numbers(Some(2))), (vec![5, 4, 3, 2, 1], vec![3], vec![]));
        assert_eq!(filters(&chart).iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["All", "Town", "Level 1", "Level 2"]);
    }
}
