use crate::canvas::{Canvas, Letters, LEFT, LINES, MIDDLE, RIGHT};
use crate::ask::CHANGING;
use crate::keys;
use crate::menu::{lines, parted, Item, Line, PUT_BACK};
use crate::mine::State;
use crate::page::{size_of_room, Act, Page, Tab, DARK, DIM, EDGE, FOLLOWED, HEAD, INK, LANE, LIT, OVER, OWN, PAPER, QUIET};
use crate::scenario::{Answer, Scenario};
use crate::typing::Typed;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{FW_NORMAL, FW_SEMIBOLD};

const KNOWN: [&str; 5] = ["Changes", "Help", "Play", "Cheats", "Saves"];
const OURS: &str = crate::bar::NAME;
const WHAT_NOW: &str = "What now?";
const FULL: &str = "Full screen";
const FULL_KEY: &str = "Alt+Enter";
const NOT_HIS: &str = "Short tests, separate from your game. Your game is saved first, and nothing in it changes. One click takes you back to exactly where you were.";
const BACK: &str = "Back to my game, exactly where I was";
const TO_ASK: &str = "Click here and type a question about the game";
const TO_SAY: &str = "Click here and say in your own words what you saw";
const TO_THE_TEAM: &str = "It is kept beside your answer. The game keeps running.";
const SENDS: &str = "Enter sends it. Esc goes back to the game.";
const ONE_MOMENT: &str = "One moment";
const LOST: &str = "Your answer could not be saved. Please answer again.";
const STOPPED: &str = "That test stopped with an error and was closed. Your own game continues where it was.";
pub(crate) const MINE: u32 = 1 << 24;
const COLUMN: i32 = 430;
const LETTERS: i32 = 44;
const ROOMY: i32 = 620;

pub(crate) enum Row {
    Head(String),
    Lit(String),
    Line(String),
    Plain(String),
    Said(String),
    Asked(String),
    Done(String, bool),
    Key([String; 3], bool, Option<Act>),
    Buttons(Vec<(String, String, Act)>),
    Entry(String, String, Act, bool),
    Made(String, &'static str, Act),
    Fold(String, usize),
    Tick { name: String, why: String, item: Item },
    Pick(String, Vec<(String, u32, bool)>),
    Write(&'static str, String),
    Gap,
}

fn tail(all: &[Item]) -> String {
    let bare = |item: &Item| parted(&item.label).0;
    let first = all.first().map(bare).unwrap_or_default();
    let is_shared = |tail: &&str| all.len() > 2 && all.iter().all(|item| bare(item).ends_with(*tail));
    first.match_indices(' ').map(|(at, _)| &first[at..]).find(is_shared).unwrap_or_default().to_string()
}

fn wrapped(canvas: &Canvas, typed: &Typed, wide: i32, letters: Letters) -> (Vec<String>, (i32, i32)) {
    let (mut lines, mut left, mut caret) = (vec![String::new()], typed.caret, None);
    for word in typed.text.split_inclusive(' ') {
        let last = lines.last_mut().unwrap();
        if last.is_empty() || canvas.width(&format!("{last}{}", word.trim_end()), letters) <= wide {
            last.push_str(word);
        } else {
            lines.push(word.to_string());
        }
    }
    let many = lines.len();
    for (number, line) in lines.iter().enumerate() {
        let own = line.chars().count();
        if caret.is_none() && (left < own || number + 1 == many) {
            let before: String = line.chars().take(left).collect();
            caret = Some((canvas.width(&before, letters), number as i32));
        }
        left = left.saturating_sub(own);
    }
    (lines, caret.unwrap_or_default())
}

impl Page {
    pub(crate) fn bar(&self, name: &str) -> &[Item] {
        self.menu.iter().find(|item| item.label == name).and_then(|item| item.sub.as_deref()).unwrap_or_default()
    }

    fn picks(&self) -> impl Iterator<Item = (&Item, &Vec<Item>)> {
        self.menu.iter().filter(|item| !KNOWN.contains(&item.label.as_str())).filter_map(|item| Some((item, item.sub.as_ref()?)))
    }

    pub(crate) fn lines(&self) -> Vec<Line> {
        let mut all = lines(&self.menu, "");
        for line in &mut all {
            let top = line.path.split(" > ").next().unwrap_or_default().to_string();
            let is_full = line.path.starts_with(FULL);
            line.is_on |= is_full && self.is_full;
            line.is_choice = top != line.path && !KNOWN.contains(&top.as_str());
            line.is_switch = is_full || line.is_choice || match top.as_str() {
                "Changes" => true,
                "Cheats" => line.path.contains(" ("),
                _ => false,
            };
        }
        let his = self.changes.iter().enumerate().filter(|(_, one)| one.state == State::On);
        all.extend(his.map(|(which, one)| Line { path: format!("{PUT_BACK} > {}", one.short()), id: MINE + which as u32, ..Line::default() }));
        all
    }

    fn made(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        if !self.changes.is_empty() || self.note.is_some() {
            rows.push(Row::Head("Made for you".into()));
        }
        rows.extend(self.own.is_some().then(|| Row::Plain(CHANGING.into())));
        rows.extend(self.note.map(|note| Row::Done(note.into(), false)));
        for (which, one) in self.changes.iter().enumerate() {
            let (button, more) = match one.state {
                State::On => ("Put it back", None),
                State::Within => ("Take it off this list", Some(Row::Plain("The game itself has it now.".into()))),
                State::Off => ("Take it off this list", Some(Row::Done("Off: the game was renewed and this does not fit any more. Ask for it again.".into(), false))),
            };
            rows.push(Row::Made(one.asked.clone(), button, Act::PutBack(which)));
            rows.extend(more);
        }
        rows
    }

    pub(crate) fn why(&self, name: &str) -> String {
        self.bar("Help").iter().find_map(|item| Some(item.label.strip_prefix(name)?.strip_prefix("    ")?.to_string())).unwrap_or_default()
    }

    pub(crate) fn tabs(&self) -> Vec<Tab> {
        let comes = |tab: Tab| !self.guide.runs() && self.kept.tab == Some(tab);
        let mut tabs = self.charted();
        if self.is_map {
            return tabs;
        }
        tabs.push(Tab::Manual);
        tabs.extend(self.guide.has_cards().then_some(Tab::Now));
        tabs.extend([Tab::Ask, Tab::Keys]);
        tabs.extend((comes(Tab::Play) || !self.menu.is_empty()).then_some(Tab::Play));
        let has_changes = comes(Tab::Changes) || self.picks().next().is_some() || !self.bar("Changes").is_empty() || !self.bar("Cheats").is_empty() || !self.changes.is_empty();
        tabs.extend(has_changes.then_some(Tab::Changes));
        let has_tries = comes(Tab::Try) || self.trial.is_some() || self.refused.is_some() || !self.tries.is_empty();
        tabs.extend(has_tries.then_some(Tab::Try));
        tabs
    }

    fn listed(&self, items: &[Item]) -> Vec<Row> {
        let mut rows = Vec::new();
        for item in items {
            match &item.sub {
                Some(sub) => {
                    rows.push(Row::Fold(item.label.clone(), sub.len()));
                    if self.unfolded.contains(&item.label) {
                        rows.extend(self.listed(sub));
                    }
                }
                None if item.label.is_empty() => rows.push(Row::Gap),
                None if item.id == 0 => rows.push(Row::Head(item.label.clone())),
                None => rows.push(Row::Entry(item.label.clone(), item.right.clone(), Act::Do(item.id), false)),
            }
        }
        rows
    }

    fn play(&self) -> Vec<Row> {
        let is_own = |item: &Item| item.label == OURS || item.label.starts_with(WHAT_NOW) && self.guide.has_cards();
        let own = self.menu.iter().filter(|item| item.sub.is_none() && item.id != 0 && !is_own(item));
        let command = |item: &Item| {
            let (left, right) = parted(&item.label);
            (left, right, Act::Do(item.id))
        };
        let mut rows = vec![Row::Buttons(own.map(command).collect())];
        let play = self.bar("Play");
        let (starts, kept) = play.split_at(play.iter().position(|item| item.label.is_empty()).unwrap_or(play.len()));
        if !starts.is_empty() {
            rows.push(Row::Head("Start".into()));
            rows.extend(starts.iter().map(|item| Row::Entry(item.label.clone(), item.right.clone(), Act::Do(item.id), true)));
        }
        rows.extend(self.listed(kept));
        let saves = self.bar("Saves");
        if !saves.is_empty() {
            rows.push(Row::Head("Saved games".into()));
            rows.extend(self.listed(saves));
        }
        rows
    }

    fn changes(&self) -> Vec<Row> {
        let mut rows = self.made();
        for (item, all) in self.picks() {
            let tail = tail(all);
            let short = |one: &Item| (one.label.replacen(&tail, "", usize::from(!tail.is_empty())), one.id, one.is_on);
            let name = if tail.is_empty() { item.label.clone() } else { format!("{},{tail}", item.label) };
            rows.push(Row::Pick(name, all.iter().map(short).collect()));
        }
        let changes = self.bar("Changes");
        if !changes.is_empty() {
            rows.push(Row::Head("Options".into()));
            rows.extend(changes.iter().map(|item| Row::Tick { name: item.label.clone(), why: self.why(&item.label), item: item.clone() }));
        }
        let cheats = self.bar("Cheats");
        if !cheats.is_empty() {
            rows.push(Row::Head("Cheats".into()));
        }
        for item in cheats.iter().filter(|item| !item.label.is_empty()) {
            let (name, why) = parted(&item.label);
            rows.push(if item.id == 0 {
                Row::Plain(name)
            } else if why.is_empty() {
                Row::Entry(name, String::new(), Act::Do(item.id), true)
            } else {
                Row::Tick { name, why, item: item.clone() }
            });
        }
        rows
    }

    fn keys(&self) -> Vec<Row> {
        let told = self.atlas.chart.iter().flat_map(|chart| &chart.keys).map(|key| [keys::named(&key.key), String::new(), key.text.clone()]);
        let now: Vec<_> = told.chain(self.now.keys.iter().cloned()).collect();
        let has_pad = now.iter().any(|[_, pad, _]| !pad.is_empty());
        let mut rows = Vec::new();
        if !now.is_empty() {
            rows.push(Row::Head(if !self.has_chart() { "Controls for this screen".into() } else if self.here().is_empty() { "Controls right now".into() } else { format!("Controls: {}", self.here()) }));
            if now.iter().any(|[key, ..]| self.pressing(key).is_some()) {
                rows.push(Row::Plain("Click a line and the game gets that key.".into()));
            }
            rows.extend(now.into_iter().map(|cells| match cells {
                [key, pad, what] if key.is_empty() && pad.is_empty() => Row::Said(what),
                _ => {
                    let act = self.pressing(&cells[0]);
                    Row::Key(cells, has_pad, act)
                }
            }));
        }
        let is_switch = |item: &Item| self.bar("Changes").iter().any(|change| change.label == parted(&item.label).0);
        let mut always: Vec<_> = self.bar("Help").iter().filter(|item| item.id == 0 && item.sub.is_none() && !item.is_grey && !item.label.is_empty() && !is_switch(item)).collect();
        always.sort_by_key(|item| parted(&item.label).1.is_empty());
        if !always.is_empty() {
            rows.push(Row::Head("At any time".into()));
        }
        if let Some(key) = self.guide.key() {
            let what = if self.has_chart() { "Turn the manual to what the game shows" } else { "Show the manual page for this screen" };
            rows.push(Row::Key([key.to_uppercase(), String::new(), what.into()], has_pad, self.pressing(key)));
        }
        for item in always {
            let (left, right) = parted(&item.label);
            let act = self.pressing(&left);
            rows.push(if right.is_empty() { Row::Plain(left) } else { Row::Key([left, String::new(), right], has_pad, act) });
        }
        rows
    }

    fn pressing(&self, key: &str) -> Option<Act> {
        if !self.has_chart() {
            return None;
        }
        let has_key = |item: &&Item| item.id != 0 && (item.right == key || key == FULL_KEY && item.label == FULL);
        let item = || self.menu.iter().find(has_key).map(|item| Act::Do(item.id));
        keys::single(key).map(Act::Press).or_else(item)
    }

    fn cards(&self) -> Vec<Vec<Row>> {
        let row = |line: &String| match line.strip_prefix('>') {
            Some(line) => Row::Lit(line.to_string()),
            None if line.trim().is_empty() => Row::Gap,
            None => Row::Line(line.clone()),
        };
        let card = |card: &layer::Card| std::iter::once(Row::Head(card.title.clone())).chain(card.lines.iter().map(row)).chain([Row::Gap]).collect();
        if self.now.cards.is_empty() {
            return vec![vec![Row::Plain(if self.has_chart() { "There is no help for this moment yet." } else { "There is no help for this screen yet." }.into())]];
        }
        self.now.cards.iter().map(card).collect()
    }

    fn blocks(&self) -> Vec<Vec<Row>> {
        match self.tab() {
            Tab::Map | Tab::Party | Tab::Journal | Tab::Manual => Vec::new(),
            Tab::Now => self.cards(),
            Tab::Spells => vec![self.spells()],
            Tab::Ask => vec![self.talk.rows(&self.changes, self.has_chart())],
            Tab::Keys => vec![self.keys()],
            Tab::Play => vec![self.play()],
            Tab::Changes => vec![self.changes()],
            Tab::Try => vec![self.tries()],
            Tab::Options => vec![self.options()],
        }
    }

    fn tries(&self) -> Vec<Row> {
        if self.is_leaving {
            return vec![Row::Plain(ONE_MOMENT.into())];
        }
        let Some(trial) = &self.trial else {
            let mut rows = vec![Row::Said(NOT_HIS.into()), Row::Gap];
            rows.extend(self.refused.is_some().then(|| Row::Done(STOPPED.into(), false)));
            let mark = |scenario: &Scenario| if scenario.answer == Answer::default() { String::new() } else { "answered".into() };
            rows.extend(self.tries.iter().enumerate().map(|(number, scenario)| Row::Entry(scenario.card.title.clone(), mark(scenario), Act::Try(number), true)));
            return rows;
        };
        let (card, given) = (&trial.card, &trial.answer);
        let mut rows = vec![Row::Entry(BACK.into(), String::new(), Act::Back, true), Row::Head(card.title.clone())];
        rows.extend((!card.now.is_empty()).then(|| Row::Said(card.now.clone())));
        rows.push(Row::Gap);
        rows.extend(card.keys.iter().map(|line| {
            let (key, what) = line.split_once(" : ").unwrap_or(("", line));
            Row::Key([key.trim().to_string(), String::new(), what.trim().to_string()], false, None)
        }));
        rows.push(Row::Gap);
        if !card.question.is_empty() {
            rows.push(Row::Asked(card.question.clone()));
            rows.push(Row::Buttons(card.answers.iter().enumerate().map(|(number, answer)| (answer.clone(), String::new(), Act::Answer(number))).collect()));
        }
        rows.extend((!given.answer.is_empty()).then(|| Row::Done(format!("Your answer: {}", given.answer), true)));
        rows.extend(given.said.iter().map(|said| Row::Done(format!("You said: {said}"), true)));
        rows.extend(trial.is_lost.then(|| Row::Done(LOST.into(), false)));
        rows.extend([Row::Gap, Row::Write(TO_SAY, TO_THE_TEAM.into())]);
        rows
    }

    pub(crate) fn draw_ask(&mut self, canvas: &Canvas) {
        let Some(helper) = self.talk.helper.clone() else {
            self.talk.high = 0;
            return self.draw_rows(canvas);
        };
        let (lane, (wide, high)) = (self.u(LANE), size_of_room(&self.room));
        let all = RECT { left: lane, top: self.u(HEAD) * self.above() + lane, right: wide - lane, bottom: high };
        self.talk.high = lane + self.row(canvas, &Row::Write(TO_ASK, format!("{helper} answers. The game keeps running.")), all, Some(&all));
        self.draw_rows(canvas);
    }

    pub(crate) fn draw_rows(&mut self, canvas: &Canvas) {
        let (view, blocks) = (self.view(), self.blocks());
        let (wide, gap) = (size_of_room(&view).0, self.u(LANE) * 2);
        let fitting = if self.tab() == Tab::Now { (wide + gap) / (self.u(COLUMN) + gap) } else { 1 };
        let many = fitting.clamp(1, blocks.len().max(1) as i32);
        let each = (wide - gap * (many - 1)) / many;
        let mut tall = vec![0; many as usize];
        let widest = |row: &Row| if let Row::Key([key, ..], _, act) = row { canvas.width(key, (self.t(15), FW_SEMIBOLD)) + self.u(EDGE) * if act.is_some() { 6 } else { 3 } } else { 0 };
        self.column = blocks.iter().flatten().map(widest).max().unwrap_or(0);
        let mut places = Vec::new();
        for block in &blocks {
            let column = (0..tall.len()).min_by_key(|&column| tall[column]).unwrap_or(0);
            places.push((column as i32, tall[column]));
            tall[column] += block.iter().map(|row| self.row(canvas, row, RECT { right: each, ..RECT::default() }, None)).sum::<i32>();
        }
        self.tall = tall.into_iter().max().unwrap_or(0);
        self.folds.clear();
        let from = view.top - self.top();
        canvas.within(Some(view));
        for (block, (column, down)) in blocks.iter().zip(places) {
            let left = view.left + column * (each + gap);
            let mut top = from + down;
            for row in block {
                top += self.row(canvas, row, RECT { left, top, right: left + each, bottom: view.bottom }, Some(&view));
            }
        }
        canvas.within(None);
        self.draw_thumb(canvas);
    }

    fn touch(&mut self, canvas: &Canvas, face: RECT, act: Act, plain: COLORREF, view: &RECT) -> COLORREF {
        let is_pressed = matches!((act, self.pressed), (Act::Do(id), Some((which, _))) if id == which) || matches!(act, Act::Caster(who) if self.caster() == Some(who));
        let is_over = self.over == Some(act);
        let (paper, ink) = match (is_pressed, is_over) {
            (true, _) => (FOLLOWED, PAPER),
            (_, true) if plain == LIT => (QUIET, PAPER),
            (_, true) => (OVER, INK),
            _ => (plain, INK),
        };
        canvas.fill(face, paper);
        self.reach(face, act, view);
        ink
    }

    fn reach(&mut self, face: RECT, act: Act, view: &RECT) {
        let seen = RECT { top: face.top.max(view.top), bottom: face.bottom.min(view.bottom), ..face };
        if seen.top < seen.bottom {
            self.spots.push((seen, act));
        }
    }

    fn row(&mut self, canvas: &Canvas, row: &Row, room: RECT, view: Option<&RECT>) -> i32 {
        let (wide, edge) = (room.right - room.left, self.u(EDGE));
        let (plain, bold) = ((self.t(15), FW_NORMAL), (self.t(15), FW_SEMIBOLD));
        let seen = |high: i32| view.filter(|view| room.top + high > view.top && room.top < view.bottom);
        let line = |high: i32| RECT { bottom: room.top + high, ..room };
        match row {
            Row::Gap => self.u(12),
            Row::Head(text) => {
                let letters = (self.t(17), FW_SEMIBOLD);
                let high = canvas.high(text, wide, letters) + edge * 2;
                if seen(high).is_some() {
                    canvas.write(text, RECT { top: room.top + edge, ..line(high) }, letters, FOLLOWED, LINES);
                    canvas.fill(RECT { top: room.top + high - self.u(1), ..line(high) }, LIT);
                }
                high + edge
            }
            Row::Lit(text) => {
                let high = self.s(23);
                if seen(high).is_some() {
                    canvas.write(text, line(high), bold, FOLLOWED, LEFT);
                }
                high
            }
            Row::Line(text) => {
                let step = (self.t(15) * 62 / 100).min(wide / LETTERS).max(1);
                let (high, letters) = (step * 100 / 62 * 3 / 2, (step * 100 / 62, FW_NORMAL));
                if seen(high).is_some() {
                    let (mut at, mut end) = (0, 0);
                    for part in text.split("  ") {
                        let word = part.trim();
                        if !word.is_empty() {
                            let before = part.chars().take_while(|c| *c == ' ').count() as i32;
                            let left = ((at + before) * step).max(end);
                            canvas.write(word, RECT { left: room.left + left, ..line(high) }, letters, INK, LEFT);
                            end = left + canvas.width(word, letters) + step;
                        }
                        at += part.chars().count() as i32 + 2;
                    }
                }
                high
            }
            Row::Plain(text) | Row::Said(text) => {
                let high = canvas.high(text, wide, plain) + edge;
                if seen(high).is_some() {
                    canvas.write(text, line(high), plain, if matches!(row, Row::Said(_)) { INK } else { QUIET }, LINES);
                }
                high
            }
            Row::Done(text, worked) => {
                let split = self.s(24);
                let high = canvas.high(text, wide - split, bold) + edge;
                if seen(high).is_some() {
                    let ink = if *worked { FOLLOWED } else { OWN };
                    canvas.write(if *worked { "\u{2713}" } else { "\u{2715}" }, line(high), bold, ink, LINES);
                    canvas.write(text, RECT { left: room.left + split, ..line(high) }, bold, ink, LINES);
                }
                high
            }
            Row::Asked(text) => {
                let high = canvas.high(text, wide, bold) + edge;
                if seen(high).is_some() {
                    canvas.write(text, line(high), bold, OWN, LINES);
                }
                high
            }
            Row::Key([key, pad, what], has_pad, act) => {
                let (first, second) = (self.column.clamp(self.s(110), wide * 2 / 5), if *has_pad { self.s(90).min(wide / 4) } else { 0 });
                let rest = RECT { left: room.left + first + second, ..room };
                let own = RECT { right: room.left + first - edge, ..room };
                let high = canvas.high(what, rest.right - rest.left, plain).max(canvas.high(key, own.right - own.left, bold)).max(self.s(20)) + self.u(5);
                let Some(act) = *act else {
                    if seen(high).is_some() {
                        canvas.write(key, RECT { bottom: room.top + high, ..own }, bold, INK, LINES);
                        canvas.write(pad, RECT { left: room.left + first, right: rest.left - edge, ..line(high) }, plain, QUIET, LINES);
                        canvas.write(what, RECT { bottom: room.top + high, ..rest }, plain, INK, LINES);
                    }
                    return high;
                };
                let high = high + self.u(5);
                if let Some(view) = seen(high) {
                    let face = RECT { left: room.left - self.u(3), right: room.right + edge, ..line(high - self.u(4)) };
                    let ink = self.touch(canvas, face, act, DARK, view);
                    let cap = RECT { left: room.left, top: face.top + self.u(3), right: room.left + (canvas.width(key, bold) + edge * 2).max(face.bottom - face.top - self.u(6)), bottom: face.bottom - self.u(3) };
                    canvas.fill(cap, LIT);
                    canvas.write(key, cap, bold, INK, MIDDLE);
                    let top = room.top + self.u(3);
                    canvas.write(pad, RECT { left: room.left + first, top, right: rest.left - edge, bottom: face.bottom }, plain, QUIET, LINES);
                    canvas.write(what, RECT { top, bottom: face.bottom, ..rest }, plain, ink, LINES);
                }
                high
            }
            Row::Write(empty, hint) => {
                let (lane, step, rim, letters) = (self.u(LANE), self.s(23), self.u(2), (self.t(16), FW_NORMAL));
                let (lines, caret) = wrapped(canvas, &self.typed, wide - lane * 2, letters);
                let tall = step * lines.len().max(2) as i32 + edge * 2;
                if let Some(view) = seen(tall + step) {
                    let (face, is_on) = (line(tall), self.typed.is_on);
                    let own = RECT { left: face.left + lane, top: face.top + edge, right: face.right - lane, bottom: face.bottom };
                    canvas.fill(face, if is_on { OWN } else if self.over == Some(Act::Write) { QUIET } else { LIT });
                    canvas.fill(RECT { left: face.left + rim, top: face.top + rim, right: face.right - rim, bottom: face.bottom - rim }, PAPER);
                    for (number, text) in lines.iter().enumerate() {
                        let top = own.top + step * number as i32;
                        canvas.write(text, RECT { top, bottom: top + step, ..own }, letters, INK, LEFT);
                    }
                    if self.typed.text.is_empty() && !is_on {
                        canvas.write(empty, RECT { bottom: own.top + step, ..own }, letters, QUIET, LEFT);
                    }
                    if is_on {
                        let (left, top) = (own.left + caret.0, own.top + step * caret.1);
                        canvas.fill(RECT { left, top: top + rim, right: left + rim, bottom: top + step - rim }, OWN);
                    }
                    let below = RECT { top: face.bottom, bottom: face.bottom + step, ..face };
                    canvas.write(if is_on { SENDS } else { hint }, below, (self.t(14), FW_NORMAL), if is_on { OWN } else { QUIET }, LEFT);
                    self.reach(face, Act::Write, view);
                }
                tall + step
            }
            Row::Buttons(all) => {
                let many = (wide / self.s(170)).clamp(1, all.len().max(1) as i32);
                let (each, step) = (wide / many, self.s(40));
                for (number, (name, key, act)) in all.iter().enumerate() {
                    let (column, down) = (number as i32 % many, number as i32 / many * step);
                    let (left, top) = (room.left + column * each, room.top + down);
                    let Some(view) = view else { continue };
                    let face = RECT { left: left + edge / 2, top: top + edge / 2, right: left + each - edge / 2, bottom: top + step - edge / 2 };
                    let ink = self.touch(canvas, face, *act, LIT, view);
                    let text = if key.is_empty() { name.clone() } else { format!("{name}   {key}") };
                    canvas.write(&text, face, plain, ink, MIDDLE);
                }
                (all.len() as i32 + many - 1) / many * step + edge
            }
            Row::Entry(left, right, act, is_button) => {
                let high = self.s(if *is_button { 34 } else { 27 });
                if let Some(view) = seen(high) {
                    let face = RECT { bottom: room.top + high - self.u(if *is_button { 4 } else { 1 }), ..room };
                    let ink = self.touch(canvas, face, *act, if *is_button { LIT } else { DARK }, view);
                    let text = RECT { left: face.left + edge * 2, right: face.right - edge * 2, ..face };
                    let taken = canvas.width(right, plain);
                    canvas.write(right, text, plain, if ink == INK { QUIET } else { ink }, RIGHT);
                    canvas.write(left, RECT { right: text.right - taken - edge * 2, ..text }, plain, ink, LEFT);
                }
                high
            }
            Row::Made(text, button, act) => {
                let (own, tall) = (canvas.width(button, plain) + edge * 4, self.s(28));
                let high = canvas.high(text, wide - own - edge * 2, plain).max(tall) + edge;
                if let Some(view) = seen(high) {
                    let face = RECT { left: room.right - own, bottom: room.top + tall, ..room };
                    let ink = self.touch(canvas, face, *act, LIT, view);
                    canvas.write(button, face, plain, ink, MIDDLE);
                    canvas.write(text, RECT { top: room.top + self.u(4), right: face.left - edge * 2, ..line(high) }, plain, INK, LINES);
                }
                high
            }
            Row::Fold(name, many) => {
                let high = self.s(32);
                if let Some(view) = seen(high) {
                    let which = self.folds.len();
                    self.folds.push(name.clone());
                    let ink = self.touch(canvas, line(high - self.u(2)), Act::Fold(which), PAPER, view);
                    let mark = if self.unfolded.contains(name) { "\u{25BE}" } else { "\u{25B8}" };
                    let text = RECT { left: room.left + edge, right: room.right - edge * 2, ..line(high - self.u(2)) };
                    canvas.write(&format!("{mark}  {name}"), text, bold, ink, LEFT);
                    canvas.write(&many.to_string(), text, plain, QUIET, RIGHT);
                }
                high
            }
            Row::Tick { name, why, item } => {
                let (box_wide, small) = (self.s(26), (self.t(14), FW_NORMAL));
                let is_roomy = wide >= self.u(ROOMY);
                let split = if is_roomy { box_wide + self.s(262) } else { box_wide };
                let more = canvas.high(why, wide - split - edge, small);
                let high = if why.is_empty() { self.s(26) } else if is_roomy { more.max(self.s(18)) + self.u(8) } else { self.s(24) + more + edge };
                if let Some(view) = seen(high) {
                    let ink = if item.is_grey { DIM } else { self.touch(canvas, line(high - self.u(1)), Act::Do(item.id), DARK, view) };
                    let side = self.s(15);
                    let mark = RECT { left: room.left + edge, top: room.top + self.u(5), right: room.left + edge + side, bottom: room.top + self.u(5) + side };
                    canvas.fill(mark, if item.is_on { FOLLOWED } else { QUIET });
                    if item.is_on {
                        canvas.write("\u{2713}", mark, (self.s(13), FW_SEMIBOLD), PAPER, MIDDLE);
                    } else {
                        let rim = self.u(1).max(1);
                        canvas.fill(RECT { left: mark.left + rim, top: mark.top + rim, right: mark.right - rim, bottom: mark.bottom - rim }, DARK);
                    }
                    let own = RECT { left: room.left + box_wide, top: room.top + self.u(3), right: if is_roomy { room.left + split - edge } else { room.right }, bottom: room.top + self.s(24) };
                    canvas.write(name, own, plain, ink, LEFT);
                    let below = if is_roomy { self.u(4) } else { self.s(23) };
                    canvas.write(why, RECT { left: room.left + split, top: room.top + below, right: room.right - edge, bottom: room.top + high }, small, if ink == INK { QUIET } else { ink }, LINES);
                }
                high
            }
            Row::Pick(name, all) => {
                let (top, step) = (self.s(26), self.s(32));
                if seen(top).is_some() {
                    canvas.write(name, line(top), bold, INK, LEFT);
                }
                let (mut left, mut down) = (0, top);
                for (label, id, is_on) in all {
                    let each = canvas.width(label, plain) + edge * 4;
                    if left > 0 && left + each > wide {
                        (left, down) = (0, down + step);
                    }
                    if let Some(view) = view {
                        let face = RECT { left: room.left + left, top: room.top + down, right: room.left + (left + each - edge / 2).min(wide), bottom: room.top + down + step - edge / 2 };
                        let ink = self.touch(canvas, face, Act::Do(*id), if *is_on { FOLLOWED } else { LIT }, view);
                        canvas.write(label, face, plain, if *is_on && self.over != Some(Act::Do(*id)) { PAPER } else { ink }, MIDDLE);
                    }
                    left += each;
                }
                down + step + edge * 2
            }
        }
    }
}
