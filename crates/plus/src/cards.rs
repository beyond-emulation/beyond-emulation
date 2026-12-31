use crate::canvas::{Canvas, Letters, LEFT, LINES, RIGHT};
use crate::page::{size_of_room, Page, EDGE, FOLLOWED, INK, LANE, LIT, OWN, PAPER, QUIET};
use chart::{Item, Member, TOWN};
use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::{FW_NORMAL, FW_SEMIBOLD};

const HARM: COLORREF = 0x7C84F4;
const COLUMN: i32 = 330;
const LOW: i32 = 3;

struct Pen<'a> {
    canvas: &'a Canvas,
    room: RECT,
    is_seen: bool,
}

impl Pen<'_> {
    fn write(&mut self, text: &str, letters: Letters, colour: COLORREF) {
        let high = self.canvas.high(text, self.room.right - self.room.left, letters);
        if self.is_seen {
            self.canvas.write(text, self.room, letters, colour, LINES);
        }
        self.room.top += high;
    }
}

fn count(number: i64) -> String {
    let digits = number.unsigned_abs().to_string();
    let groups: Vec<_> = digits.as_bytes().rchunks(3).rev().map(|group| String::from_utf8_lossy(group).into_owned()).collect();
    format!("{}{}", if number < 0 { "-" } else { "" }, groups.join(","))
}

fn named(items: &[&Item]) -> String {
    let name = |item: &&Item| {
        let known = if item.is_unknown { " (not identified)" } else { "" };
        format!("{}{known}{}", item.name, if item.is_cursed { " (cursed)" } else { "" })
    };
    items.iter().map(name).collect::<Vec<_>>().join(", ")
}

fn who(member: &Member) -> String {
    let words = [&member.alignment, &member.race, &member.class].into_iter().filter(|word| !word.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    let age = member.age.map(|age| format!(", age {age}")).unwrap_or_default();
    format!("Level {} {words}{age}", member.level)
}

fn state(member: &Member) -> (String, COLORREF) {
    let word = if member.status.is_empty() { "OK" } else { &member.status };
    match (member.is_down, member.is_poisoned) {
        (true, _) => (word.to_string(), HARM),
        (false, true) if word.eq_ignore_ascii_case("ok") => ("Poisoned".into(), OWN),
        (false, true) => (format!("{word}, poisoned"), OWN),
        (false, false) => (word.to_string(), if word.eq_ignore_ascii_case("ok") { FOLLOWED } else { OWN }),
    }
}

impl Page {
    fn card(&self, canvas: &Canvas, member: &Member, number: usize, room: RECT, view: Option<&RECT>) -> i32 {
        let (large, plain, bold) = ((self.t(20), FW_SEMIBOLD), (self.t(16), FW_NORMAL), (self.t(16), FW_SEMIBOLD));
        let pad = self.u(LANE);
        let is_seen = view.is_some_and(|view| room.bottom > view.top && room.top < view.bottom);
        if is_seen {
            canvas.fill(room, PAPER);
        }
        let mut pen = Pen { canvas, room: RECT { left: room.left + pad, top: room.top + self.u(EDGE), right: room.right - pad, bottom: room.bottom }, is_seen };
        let head = RECT { bottom: pen.room.top + canvas.high(&member.name, i32::MAX / 2, large), ..pen.room };
        let (state, colour) = state(member);
        if is_seen {
            canvas.write(&format!("{number}  {}", member.name), RECT { right: head.right - canvas.width(&state, bold) - pad, ..head }, large, INK, LEFT);
            canvas.write(&state, head, bold, colour, RIGHT);
        }
        pen.room.top = head.bottom;
        pen.write(&who(member), plain, QUIET);
        pen.room.top += self.u(EDGE);
        let bar = RECT { bottom: pen.room.top + self.u(8), ..pen.room };
        let most = member.hp_max.max(1);
        let part = member.hp.clamp(0, most);
        if is_seen {
            canvas.fill(bar, LIT);
            canvas.fill(RECT { right: bar.left + (bar.right - bar.left) * part / most, ..bar }, if part * LOW <= most { HARM } else { FOLLOWED });
        }
        pen.room.top = bar.bottom + self.u(3);
        pen.write(&format!("Hit points {} of {}, armor class {}", member.hp, member.hp_max, member.ac), bold, INK);
        let next = member.xp_next.map_or(String::new(), |next| if next <= member.xp { ", ready for the next level".into() } else { format!(", next level at {}", count(next)) });
        pen.write(&format!("Experience {}{next}", count(member.xp)), plain, INK);
        pen.write(&format!("Gold {}", count(member.gold)), plain, INK);
        for points in &member.points {
            let left = points.left.iter().map(i32::to_string).collect::<Vec<_>>().join(" ");
            pen.write(&format!("{} spells left, level 1 to {}: {left}", points.school, points.left.len()), plain, INK);
        }
        let scores = member.scores.iter().map(|score| format!("{} {}", score.name, score.value)).collect::<Vec<_>>().join(", ");
        if !scores.is_empty() {
            pen.write(&scores, plain, QUIET);
        }
        let (worn, carried): (Vec<_>, Vec<_>) = member.items.iter().partition(|item| item.is_equipped);
        for (label, items) in [("In use", worn), ("Carried", carried)] {
            if !items.is_empty() {
                pen.write(&format!("{label}: {}", named(&items)), plain, if items.iter().any(|item| item.is_cursed) { OWN } else { INK });
            }
        }
        pen.room.top + self.u(EDGE + 2) - room.top
    }

    fn people(&mut self, canvas: &Canvas, people: &[Member], room: RECT, view: &RECT) -> i32 {
        let gap = self.u(LANE);
        let many = ((size_of_room(&room).0 + gap) / (self.t(COLUMN) + gap)).clamp(1, 3) as usize;
        let each = (size_of_room(&room).0 - gap * (many as i32 - 1)) / many as i32;
        let rows = people.len().div_ceil(many).max(1);
        let sized = |which: usize| self.card(canvas, &people[which], which + 1, RECT { left: 0, top: 0, right: each, bottom: 0 }, None);
        let mut top = room.top;
        for row in 0..rows {
            let line: Vec<_> = (0..many).map(|column| column * rows + row).filter(|&which| which < people.len()).collect();
            let high = line.iter().map(|&which| sized(which)).max().unwrap_or(0);
            for &which in &line {
                let left = room.left + (which / rows) as i32 * (each + gap);
                self.card(canvas, &people[which], which + 1, RECT { left, top, right: left + each, bottom: top + high }, Some(view));
            }
            top += high + gap;
        }
        top - room.top
    }

    pub(crate) fn draw_party(&mut self, canvas: &Canvas) {
        let Some(chart) = self.atlas.chart.clone() else { return };
        let view = self.view();
        let mut room = RECT { top: view.top - self.top(), ..view };
        let from = room.top;
        canvas.within(Some(view));
        if chart.party.is_empty() {
            let text = "No party yet. Its members stand here as soon as they set out together.";
            canvas.write(text, room, (self.t(16), FW_NORMAL), INK, LINES);
            room.top += canvas.high(text, size_of_room(&view).0, (self.t(16), FW_NORMAL)) + self.u(LANE);
        } else {
            room.top += self.people(canvas, &chart.party, room, &view);
        }
        if !chart.roster.is_empty() && chart.place.as_ref().is_none_or(|place| place.level == TOWN) {
            let letters = (self.t(18), FW_SEMIBOLD);
            let high = canvas.high("Xg", i32::MAX / 2, letters) + self.u(EDGE) * 2;
            canvas.write("In town, not in the party", RECT { bottom: room.top + high, ..room }, letters, FOLLOWED, LEFT);
            room.top += high;
            room.top += self.people(canvas, &chart.roster, room, &view);
        }
        canvas.within(None);
        self.tall = room.top - from;
        self.draw_thumb(canvas);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_is_told_in_plain_words() {
        let chart = chart::sample();
        let of = |name: &str| chart.party.iter().find(|member| member.name == name).unwrap();
        assert_eq!(who(of("Berta")), "Level 3 Good Human Fighter, age 21");
        assert_eq!((state(of("Osric")).0.as_str(), state(of("Fenn")).0.as_str()), ("Poisoned", "Dead"));
        assert_eq!((count(1234567), count(-12), count(999)), ("1,234,567".into(), "-12".into(), "999".into()));
        assert_eq!(named(&of("Osric").items.iter().skip(1).collect::<Vec<_>>()), "Small Shield (cursed), Chain Mail");
    }
}
