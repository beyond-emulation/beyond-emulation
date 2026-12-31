use crate::caller::Caller;
use crate::change::Change;
use crate::doing::{Orders, Step};
use crate::manual::Manual;
use crate::menu::Line;
use crate::mine::{One, State};
use crate::page::Act;
use crate::rows::Row;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LOOKS: Duration = Duration::from_millis(200);
const ALIVE: Duration = Duration::from_secs(10);
const SHOWN: usize = 12;
const OPEN: &str = "open";
const TOO_LATE: &str = "- Not done: the game was closed before";
const TAKEN: &str = "+ The game has it now";
const PUT_BACK: &str = "+ Put back as it was before";
const TAKEN_BACK: &str = "- Taken back: the game stopped with this change";
pub(crate) const CHANGING: &str = "Changing the game, one moment";
const EXAMPLES: &str = "For example: What is this screen for? What do I do next? How do I get out of here?";
const IN_A_MAZE: &str = "For example: What can I do here? What do I do next? How do I get out of here?";

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Question {
    pub asked: String,
    pub game: String,
    pub place: String,
    pub screen: String,
    pub stands: bool,
    pub screen_page: Option<String>,
    pub open_page: Option<String>,
    pub map_page: Option<String>,
    pub pages: Vec<String>,
    pub keys: Vec<String>,
    pub help: Vec<String>,
    pub menu: Vec<String>,
    pub done: Vec<String>,
    pub state: BTreeMap<String, String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Found,
    Ordered,
    Runs,
    Taken,
}

struct Said {
    folder: PathBuf,
    asked: String,
    answer: String,
    since: Option<Instant>,
    seconds: u64,
    orders: Option<Orders>,
    change: Option<(Change, Stage)>,
    page: Option<String>,
    done: Vec<String>,
    is_told: bool,
}

pub(crate) struct Talk {
    folder: PathBuf,
    all: Vec<Said>,
    last: usize,
    looked: Option<Instant>,
    caller: Caller,
    pub helper: Option<String>,
    pub is_unread: bool,
    pub high: i32,
}

fn alive(file: &Path) -> Option<String> {
    let age = std::fs::metadata(file).ok()?.modified().ok()?.elapsed().unwrap_or_default();
    let name = std::fs::read_to_string(file).unwrap_or_default().trim().chars().take(40).collect::<String>();
    (age < ALIVE).then(|| if name.is_empty() { "Claude".into() } else { name })
}

fn passed(text: Option<String>) -> impl Iterator<Item = String> {
    text.into_iter().filter(|text| text.len() > 2)
}

fn line(text: &str) -> Row {
    let bare = text.trim().replace("**", "").replace('`', "");
    if bare.is_empty() {
        return Row::Gap;
    }
    if let Some((key, what)) = bare.split_once(" | ") {
        return Row::Key([key.trim_start_matches(['-', '|', ' ']).to_string(), String::new(), what.trim_end_matches(['|', ' ']).to_string()], false, None);
    }
    match bare.strip_prefix('#') {
        Some(head) => Row::Said(head.trim_start_matches(['#', ' ']).to_string()),
        None => Row::Said(bare),
    }
}

pub(crate) fn listed(line: &Line, why: &str) -> String {
    let mark = match (line.is_grey, line.is_switch, line.is_on) {
        (true, ..) => " [not now]",
        (_, true, true) => " [on]",
        (_, true, false) => " [off]",
        _ => "",
    };
    format!("{}{mark}{}{why}", line.path, if why.is_empty() { "" } else { " : " })
}

impl Said {
    fn read(folder: PathBuf) -> Option<Self> {
        let question: Question = toml::from_str(&std::fs::read_to_string(folder.join("question.toml")).ok()?).ok()?;
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).ok();
        let answer = read("answer.md").unwrap_or_default();
        let done = read("done.txt").map_or_else(|| {
            let is_open = folder.join("do.txt").exists() || Change::of(&folder).is_some();
            let late = if Change::was_taken_back(&folder) { Some(TAKEN_BACK) } else { is_open.then_some(TOO_LATE) };
            passed(read("passed.txt")).chain(late.map(str::to_string)).collect()
        }, |text| text.lines().map(str::to_string).collect());
        Some(Self { asked: question.asked, answer, done, is_told: true, ..Self::new(folder) })
    }

    fn new(folder: PathBuf) -> Self {
        Self { folder, asked: String::new(), answer: String::new(), since: None, seconds: 0, orders: None, change: None, page: None, done: Vec::new(), is_told: false }
    }

    fn is_changing(&self) -> bool {
        self.change.as_ref().is_some_and(|(_, stage)| *stage != Stage::Taken)
    }

    fn is_waiting(&self) -> bool {
        self.orders.is_some() && !self.is_changing()
    }

    fn keep(&self) {
        if let Err(why) = game::write(&self.folder.join("done.txt"), self.done.join("\n").as_bytes()) {
            eprintln!("what was done is not kept: {why}");
        }
    }

    fn holds(&mut self) -> bool {
        if self.change.as_ref().and_then(|(change, _)| change.why()).is_none() {
            return false;
        }
        (self.change, self.orders) = (None, None);
        if self.folder.join("answer.md").exists() {
            self.done.push(TAKEN_BACK.to_string());
            self.keep();
        } else {
            (self.since, self.answer) = (Some(Instant::now()), String::new());
            self.done.clear();
            let _ = std::fs::remove_file(self.folder.join("done.txt"));
        }
        true
    }

    fn step(&mut self, menu: &[Line]) -> (bool, Option<u32>) {
        let Some(orders) = &mut self.orders else { return (false, None) };
        let step = orders.step(menu);
        if orders.is_done() {
            self.orders = None;
        }
        match step {
            Step::Wait => (false, None),
            Step::Post(id) => (true, Some(id)),
            Step::Done(worked, text) => {
                println!("the answer's wish: {text}");
                self.done.push(format!("{} {text}", if worked { '+' } else { '-' }));
                self.keep();
                (true, None)
            }
        }
    }

    fn look(&mut self) -> (bool, bool) {
        let Some(since) = self.since else { return (self.holds(), false) };
        let read = |name: &str| std::fs::read_to_string(self.folder.join(name)).ok();
        let done = read("answer.md");
        let is_done = done.is_some();
        let answer = done.or_else(|| read("writing.md")).unwrap_or_default();
        let seconds = since.elapsed().as_secs();
        let is_new = is_done || answer != self.answer || answer.is_empty() && seconds != self.seconds;
        (self.answer, self.seconds) = (answer, seconds);
        if is_done {
            self.since = None;
            self.done = passed(read("passed.txt")).collect();
            self.page = read("page.txt");
            self.change = Change::of(&self.folder).map(|change| (change, Stage::Found));
            self.orders = read("do.txt").map(|text| Orders::read(&text)).filter(|orders| !orders.is_done());
        }
        (is_new, is_done)
    }
}

impl Talk {
    pub fn none() -> Self {
        let folder = PathBuf::new();
        Self { all: Vec::new(), last: 0, caller: Caller::of(&folder), folder, looked: None, helper: None, is_unread: false, high: 0 }
    }

    pub fn open(folder: PathBuf) -> Self {
        let told = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join(OPEN), std::process::id().to_string()));
        if let Err(why) = told {
            eprintln!("no question can be asked: {why}");
        }
        let number = |entry: std::fs::DirEntry| entry.file_name().to_str()?.parse::<usize>().ok();
        let mut numbers: Vec<_> = std::fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(number).collect();
        numbers.sort_unstable();
        let all = numbers.iter().rev().take(SHOWN).filter_map(|number| Said::read(folder.join(format!("{number:04}")))).collect();
        Self { all, last: numbers.last().copied().unwrap_or(0), caller: Caller::of(&folder), folder, looked: None, helper: None, is_unread: false, high: 0 }
    }

    pub fn look(&mut self) -> bool {
        if self.looked.is_some_and(|at| at.elapsed() < LOOKS) {
            return false;
        }
        self.looked = Some(Instant::now());
        let helper = alive(&self.folder.join("linked"));
        let mut is_new = helper != self.helper;
        self.helper = helper;
        is_new |= self.caller.look(self.helper.is_some());
        for said in &mut self.all {
            let (is_changed, is_done) = said.look();
            is_new |= is_changed;
            self.is_unread |= is_done;
        }
        is_new
    }

    pub fn turns(&mut self, manual: &Manual) -> Option<(usize, usize)> {
        let said = self.all.iter_mut().rfind(|said| said.page.is_some())?;
        let (book, page) = manual.leaf_called(&said.page.take()?)?;
        said.done.push(format!("+ The tab Manual is open at {}", manual.called(book, page)?));
        said.keep();
        Some((book, page))
    }

    pub fn close(&self) {
        let _ = std::fs::remove_file(self.folder.join(OPEN));
    }

    pub fn begin(&mut self, asked: &str) -> PathBuf {
        self.last += 1;
        let folder = self.folder.join(format!("{:04}", self.last));
        self.all.insert(0, Said { asked: asked.to_string(), since: Some(Instant::now()), ..Said::new(folder.clone()) });
        self.all.truncate(SHOWN);
        folder
    }

    pub fn order(&mut self) -> Option<Change> {
        if self.all.iter().any(|said| said.is_changing() && !matches!(said.change, Some((_, Stage::Found)))) {
            return None;
        }
        let (change, stage) = self.all.iter_mut().rev().filter_map(|said| said.change.as_mut()).find(|(_, stage)| *stage == Stage::Found)?;
        *stage = Stage::Ordered;
        Some(change.clone())
    }

    pub fn is_changing(&self) -> bool {
        self.all.iter().any(Said::is_changing)
    }

    pub fn renewed(&mut self) {
        for (_, stage) in self.all.iter_mut().filter_map(|said| said.change.as_mut()).filter(|(_, stage)| *stage == Stage::Ordered) {
            *stage = Stage::Runs;
        }
        self.looked = None;
    }

    pub fn runs(&mut self) -> bool {
        let Some(said) = self.all.iter_mut().find(|said| matches!(said.change, Some((_, Stage::Runs)))) else { return false };
        if !said.holds() {
            if let Some((change, stage)) = &mut said.change {
                change.taken();
                *stage = Stage::Taken;
            }
            said.done.push(TAKEN.to_string());
            said.keep();
        }
        true
    }

    pub fn has_orders(&self) -> bool {
        self.all.iter().any(Said::is_waiting)
    }

    pub fn step(&mut self, menu: &[Line]) -> (bool, Option<u32>) {
        self.all.iter_mut().rfind(|said| said.is_waiting()).map_or((false, None), |said| said.step(menu))
    }

    pub fn news(&mut self) -> Vec<String> {
        let fresh = self.all.iter_mut().rev().filter(|said| !said.is_told && !said.done.is_empty() && said.orders.is_none());
        fresh.flat_map(|said| {
            said.is_told = true;
            said.done.clone()
        }).collect()
    }

    pub fn failed(&mut self, why: &str) {
        if let Some(said) = self.all.first_mut() {
            (said.answer, said.since) = (format!("The question could not be passed on: {why}"), None);
        }
    }

    pub fn put_back(&mut self, from: &str) {
        for said in self.all.iter_mut().filter(|said| said.folder.ends_with(from)) {
            said.done.push(PUT_BACK.to_string());
            said.keep();
        }
    }

    pub fn rows(&self, mine: &[One], has_chart: bool) -> Vec<Row> {
        let mut rows = Vec::new();
        match (&self.helper, self.all.is_empty()) {
            (None, _) => rows.extend([Row::Plain(self.caller.says()), Row::Gap]),
            (_, true) => rows.push(Row::Plain(if has_chart { IN_A_MAZE } else { EXAMPLES }.into())),
            _ => {}
        }
        for said in &self.all {
            rows.push(Row::Asked(said.asked.clone()));
            if !said.answer.trim().is_empty() {
                rows.extend(said.answer.trim().lines().map(line));
                rows.extend(said.done.iter().map(|text| Row::Done(text.get(2..).unwrap_or_default().to_string(), text.starts_with('+'))));
                rows.extend(said.is_changing().then(|| Row::Plain(CHANGING.into())));
                let own = mine.iter().position(|one| one.state == State::On && said.folder.ends_with(&one.from));
                rows.extend(own.map(|which| Row::Entry("Put it back as it was before".into(), String::new(), Act::PutBack(which), true)));
            } else if said.since.is_some() {
                rows.push(Row::Plain(if said.seconds < 2 { "Thinking".into() } else { format!("Thinking, {} seconds", said.seconds) }));
            } else {
                rows.push(Row::Plain("Not answered.".into()));
            }
            rows.push(Row::Gap);
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_answered_through_its_folder() {
        let folder = std::env::temp_dir().join(format!("plus-ask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let mut talk = Talk::open(folder.clone());
        assert!(!talk.look() && talk.helper.is_none() && folder.join(OPEN).is_file());
        std::fs::write(folder.join("linked"), "Claude").unwrap();
        let own = talk.begin("Where am I?");
        let question = Question { asked: "Where am I?".into(), state: [("screen".into(), "2".into())].into(), ..Question::default() };
        game::write(&own.join("question.toml"), toml::to_string(&question).unwrap().as_bytes()).unwrap();
        let looks = |talk: &mut Talk| {
            talk.looked = None;
            talk.look()
        };
        assert!(looks(&mut talk) && talk.helper.as_deref() == Some("Claude"));
        std::fs::write(own.join("writing.md"), "At the").unwrap();
        assert!(looks(&mut talk) && !talk.is_unread);
        std::fs::write(own.join("answer.md"), "At the **training** menu.\n\nF10 | leaves it").unwrap();
        assert!(looks(&mut talk) && talk.is_unread && !looks(&mut talk));
        for talk in [talk, Talk::open(folder.clone())] {
            let rows = talk.rows(&[], false);
            let is_said = |row: &Row| matches!(row, Row::Said(text) if text == "At the training menu.");
            let is_key = |row: &Row| matches!(row, Row::Key([key, _, what], ..) if key == "F10" && what == "leaves it");
            assert!(rows.iter().any(is_said) && rows.iter().any(is_key));
            assert_eq!(talk.last, 1);
            talk.close();
            assert!(!folder.join(OPEN).exists());
        }
        let mut talk = Talk::open(folder.clone());
        for (answer, is_here) in [("Switched off.", true), ("Too late.", false)] {
            let own = talk.begin("Sharp picture off");
            game::write(&own.join("question.toml"), toml::to_string(&Question { asked: "Sharp picture off".into(), ..Question::default() }).unwrap().as_bytes()).unwrap();
            std::fs::write(own.join("do.txt"), "Changes > Sharp picture = off").unwrap();
            std::fs::write(own.join("passed.txt"), format!("+ Passed on, {is_here}")).unwrap();
            std::fs::write(own.join("answer.md"), answer).unwrap();
            if is_here {
                let menu = |is_on| [Line { path: "Changes > Sharp picture".into(), id: 7, is_on, is_switch: true, ..Line::default() }];
                assert!(looks(&mut talk) && talk.has_orders());
                assert_eq!(talk.step(&menu(true)), (true, Some(7)));
                assert_eq!(talk.step(&menu(false)), (true, None));
                assert!(!talk.has_orders());
                assert_eq!((talk.news().len(), talk.news().len()), (2, 0));
            }
        }
        let mut talk = Talk::open(folder.clone());
        let own = talk.begin("Bigger letters");
        game::write(&own.join("question.toml"), toml::to_string(&Question { asked: "Bigger letters".into(), ..Question::default() }).unwrap().as_bytes()).unwrap();
        for (number, is_good) in [(1, false), (2, true)] {
            game::write(&own.join(format!("try-{number}/new/layer.toml")), b"size = 2").unwrap();
            std::fs::write(own.join("do.txt"), "Changes > Bigger letters = on").unwrap();
            std::fs::write(own.join("answer.md"), "They are bigger.").unwrap();
            assert!(looks(&mut talk) && talk.is_changing() && !talk.has_orders());
            let change = talk.order().unwrap();
            assert!(talk.order().is_none() && !talk.runs());
            game::write(&folder.join("game/layer.toml"), b"size = 1").unwrap();
            change.lay(&folder.join("game")).unwrap();
            if !is_good {
                change.back(&folder.join("game"), "it does not start");
            }
            talk.renewed();
            assert!(talk.runs() && !talk.is_changing() && talk.has_orders() == is_good);
            assert_eq!(talk.all[0].since.is_some(), !is_good);
            assert_eq!(std::fs::read(folder.join("game/layer.toml")).unwrap(), if is_good { b"size = 2" } else { b"size = 1" });
        }
        let change = talk.all[0].change.clone().unwrap().0;
        change.back(&folder.join("game"), "it stopped");
        std::fs::write(own.join("answer.md"), "They are bigger.").unwrap();
        assert!(looks(&mut talk) && talk.all[0].done == [TAKEN, TAKEN_BACK]);
        let rows = Talk::open(folder.clone()).rows(&[], false);
        let done = |text: &str, worked| rows.iter().any(|row| matches!(row, Row::Done(own, is_so) if own == text && *is_so == worked));
        assert!(done("Sharp picture: now off", true) && done("Not done: the game was closed before", false));
        assert!(done("Passed on, true", true) && done("Passed on, false", true));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
