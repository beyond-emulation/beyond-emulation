use crate::canvas::{Canvas, LEFT, MIDDLE};
use crate::page::{Act, Page, Tab, DARK, DIM, EDGE, FOLLOWED, HEAD, INK, LANE, LIT, OWN, PAPER, QUIET};
use crate::rows::Row;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{FW_NORMAL, FW_SEMIBOLD};

pub(crate) const NAME: &str = "Plus Page";
const TALLEST: i32 = 22;
const PLACE: i32 = 190;
const NEAR: &str = "Let go to attach it to the game";
const HOME: &str = "Let go to put the map back";

pub(crate) struct Crown {
    tabs: Vec<(Tab, RECT)>,
    letters: i32,
    buttons: Vec<(&'static str, Option<Act>, i32)>,
    is_split: bool,
    pub rows: i32,
}

fn spread(widths: &[i32], wide: i32, gaps: std::ops::Range<i32>) -> (i32, Vec<(i32, i32)>) {
    let across = |gap: i32| widths.iter().map(|each| each + gap).sum::<i32>();
    let gap = gaps.clone().rev().find(|&gap| across(gap) <= wide).unwrap_or((gaps.start + gaps.end) / 2);
    let (mut left, mut line) = (0, 0);
    let mut places = Vec::new();
    for each in widths {
        if left > 0 && left + each + gap > wide {
            (left, line) = (0, line + 1);
        }
        places.push((left, line));
        left += each + gap;
    }
    (gap, places)
}

impl Page {
    fn bar_letters(&self) -> i32 {
        self.t(16).min(self.u(TALLEST))
    }

    pub(crate) fn crown(&self, canvas: &Canvas, wide: i32) -> Crown {
        let (letters, head) = (self.bar_letters(), self.u(HEAD));
        let part = if self.is_map { Some(("Back to the Plus Page", Some(Act::MapOut(false)))) } else { (!self.is_full).then_some((if self.kept.detached { "Attach" } else { "Detach" }, Some(Act::Detach))) };
        let sizes = [("Text \u{2212}", -1), ("Text +", 1)].map(|(text, by)| (text, self.sized(by).map(|_| Act::Text(by))));
        let buttons: Vec<_> = sizes.into_iter().chain([("Options", Some(Act::Options))]).chain(part).map(|(text, act)| (text, act, canvas.width(text, (letters, FW_NORMAL)) + self.u(22))).collect();
        let is_split = buttons.iter().map(|button| button.2).sum::<i32>() + head + self.u(PLACE) > wide;
        let first = 1 + i32::from(is_split);
        let tabs = if self.is_map { Vec::new() } else { self.tabs() };
        let widths: Vec<_> = tabs.iter().map(|tab| canvas.width(tab.name(), (letters, FW_SEMIBOLD))).collect();
        let (gap, places) = spread(&widths, wide, self.u(12)..self.u(26));
        let rows = first + places.last().map_or(0, |(_, line)| line + 1);
        let tabs = tabs.into_iter().zip(widths).zip(places).map(|((tab, each), (left, line))| (tab, RECT { left, top: head * (first + line), right: left + each + gap, bottom: head * (first + line + 1) })).collect();
        Crown { tabs, letters, buttons, is_split, rows }
    }

    pub(crate) fn draw_crown(&mut self, canvas: &Canvas, wide: i32, crown: &Crown) {
        let (head, now, letters) = (self.u(HEAD), self.tab(), crown.letters);
        let all = RECT { left: 0, top: 0, right: wide, bottom: head * crown.rows };
        canvas.fill(all, PAPER);
        self.spots.push((all, Act::Grip));
        let end = RECT { left: wide - head, top: 0, right: wide, bottom: head };
        self.button(canvas, end, "\u{2715}", Act::Close, letters);
        let line = if crown.is_split { RECT { left: self.u(LANE) - self.u(4), top: head, right: wide, bottom: head * 2 } } else { RECT { left: end.left - crown.buttons.iter().map(|button| button.2).sum::<i32>(), right: end.left, ..end } };
        let mut left = line.left;
        for &(text, act, each) in &crown.buttons {
            let room = RECT { left, right: left + each, ..line };
            match act {
                Some(act) => self.button(canvas, room, text, act, letters),
                None => canvas.write(text, room, (letters, FW_NORMAL), DIM, MIDDLE),
            }
            left = room.right;
        }
        let place = RECT { left: self.u(LANE), top: 0, right: if crown.is_split { end.left } else { line.left } - self.u(EDGE), bottom: head };
        let here = if self.is_map { "Map".to_string() } else if self.here().is_empty() { NAME.to_string() } else { format!("{NAME}: {}", self.here()) };
        let (text, ink) = if self.is_near { (if self.is_map { HOME } else { NEAR }, FOLLOWED) } else { (here.as_str(), if self.trial.is_some() { OWN } else { INK }) };
        canvas.write(text, place, (letters, FW_NORMAL), ink, LEFT);
        for &(tab, room) in &crown.tabs {
            let act = Act::Tab(tab);
            let (paper, ink) = if tab == now { (DARK, INK) } else if self.over == Some(act) { (LIT, INK) } else { (PAPER, if self.is_unread(tab) { OWN } else { QUIET }) };
            canvas.fill(room, paper);
            if tab == now {
                canvas.fill(RECT { bottom: room.top + self.u(3), ..room }, FOLLOWED);
            }
            canvas.write(tab.name(), room, (letters, FW_SEMIBOLD), ink, MIDDLE);
            self.spots.push((room, act));
        }
    }

    pub(crate) fn options(&self) -> Vec<Row> {
        let made = |text: String, button: &'static str, act: Act| [Row::Made(text, button, act), Row::Gap];
        let mut rows = vec![Row::Head(format!("Options of the {}", if self.is_map { "map" } else { NAME }))];
        rows.extend(made(format!("Text size: {} percent. Text \u{2212} and Text + at the top change it.", self.kept.text), "Normal text", Act::Usual));
        if self.is_map {
            rows.extend(made("The map stands in its own window.".into(), "Back to the Plus Page", Act::MapOut(false)));
        } else if !self.is_full {
            let (text, button) = if self.kept.detached { ("It stands on its own.", "Attach to the game") } else { ("It stands beside the game and goes where the game goes.", "Detach") };
            rows.extend(made(text.into(), button, Act::Detach));
        }
        let (text, button) = if self.kept.dots { ("Journal dots are shown on the map.", "Hide the dots") } else { ("Journal dots are hidden on the map.", "Show the dots") };
        rows.extend(made(text.into(), button, Act::Dots));
        rows.extend(made("Does it stand badly? Its first size, place and text come back.".into(), "Reset size and place", Act::Reset));
        rows.push(Row::Entry("Close the options".into(), String::new(), Act::Options, true));
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::spread;

    #[test]
    fn tabs_move_closer_first_and_then_take_a_second_line() {
        assert_eq!(spread(&[50, 50, 50], 300, 10..30), (29, vec![(0, 0), (79, 0), (158, 0)]));
        assert_eq!(spread(&[50, 50, 50], 186, 10..30), (12, vec![(0, 0), (62, 0), (124, 0)]));
        assert_eq!(spread(&[50, 50, 50], 150, 10..30), (20, vec![(0, 0), (70, 0), (0, 1)]));
    }
}
