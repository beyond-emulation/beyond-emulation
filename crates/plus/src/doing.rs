use crate::menu::{found, Line, PUT_BACK};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(2);
const SETTLES: Duration = Duration::from_millis(400);

#[derive(Debug, PartialEq)]
struct Wish {
    path: String,
    is_on: Option<bool>,
}

struct Posted {
    at: Instant,
    name: String,
    is_on: Option<bool>,
    of: Option<(String, usize)>,
}

#[derive(Default)]
pub(crate) struct Orders {
    left: VecDeque<Wish>,
    sought: Option<Instant>,
    posted: Option<Posted>,
}

pub(crate) enum Step {
    Post(u32),
    Wait,
    Done(bool, String),
}

fn wish(line: &str) -> Option<Wish> {
    let (path, value) = line.rsplit_once('=').unwrap_or((line, ""));
    let (path, is_on) = match value.trim().to_lowercase().as_str() {
        "on" => (path, Some(true)),
        "off" => (path, Some(false)),
        _ => (line, None),
    };
    let path = path.split(" [").next().unwrap_or_default().trim().trim_start_matches("- ").to_string();
    (!path.is_empty()).then_some(Wish { path, is_on })
}

fn many(menu: &[Line], path: &str) -> usize {
    menu.iter().filter(|line| line.path == path).count()
}

fn said(is_on: bool) -> &'static str {
    if is_on { "on" } else { "off" }
}

impl Orders {
    pub fn read(text: &str) -> Self {
        Self { left: text.lines().filter_map(wish).collect(), ..Self::default() }
    }

    pub fn is_done(&self) -> bool {
        self.left.is_empty()
    }

    fn done(&mut self, worked: bool, text: String) -> Step {
        self.left.pop_front();
        (self.posted, self.sought) = (None, None);
        Step::Done(worked, text)
    }

    pub fn step(&mut self, menu: &[Line]) -> Step {
        let Some(wish) = self.left.front() else { return Step::Wait };
        let line = found(menu, &wish.path);
        if let Some(Posted { at, name, is_on, of }) = &self.posted {
            let (waited, name) = (at.elapsed(), name.clone());
            let is_left = of.as_ref().is_some_and(|(path, before)| many(menu, path) >= *before);
            return match (*is_on, line) {
                (None, _) if waited >= SETTLES && is_left => self.done(false, format!("{name}: that did not work, everything is as it was")),
                (None, _) if waited >= SETTLES => self.done(true, format!("{name}: done")),
                (Some(is_on), Some(line)) if line.is_on == is_on => self.done(true, format!("{name}: now {}", said(is_on))),
                (Some(is_on), _) if waited >= PATIENCE => self.done(false, format!("{name}: still {}, it did not change", said(!is_on))),
                _ => Step::Wait,
            };
        }
        let Some(line) = line else {
            if self.sought.get_or_insert_with(Instant::now).elapsed() < PATIENCE {
                return Step::Wait;
            }
            let text = format!("{}: not in the menu now", wish.path);
            return self.done(false, text);
        };
        let is_on = line.is_switch.then(|| wish.is_on.unwrap_or(line.is_choice || !line.is_on));
        let name = if line.is_switch { line.name() } else { line.name().split(" (").next().unwrap_or_default().to_string() };
        if is_on == Some(line.is_on) {
            return self.done(true, format!("{name}: {} already", said(line.is_on)));
        }
        if line.is_grey {
            return self.done(false, format!("{name}: not possible at this moment"));
        }
        let of = line.path.starts_with(PUT_BACK).then(|| (line.path.clone(), many(menu, &line.path)));
        self.posted = Some(Posted { at: Instant::now(), name, is_on, of });
        Step::Post(line.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{lines, Item};

    fn item(label: &str, right: &str, id: u32) -> Item {
        Item { label: label.into(), right: right.into(), id, ..Item::default() }
    }

    fn menu(is_sharp: bool) -> Vec<Line> {
        let changes = vec![Item { is_on: is_sharp, ..item("Sharp picture", "", 1) }, Item { is_grey: true, ..item("Smooth motion", "", 2) }];
        let play = vec![item("Training", "28 Dec 08:12", 3), item("Training", "28 Dec 08:20", 4)];
        let bar = [("Changes", changes), ("Play", play)].map(|(name, sub)| Item { sub: Some(sub), ..item(name, "", 0) });
        let mut all = lines(&[bar.to_vec(), vec![item("Save game   F8", "", 5)]].concat(), "");
        all.iter_mut().take(2).for_each(|line| line.is_switch = true);
        all
    }

    #[test]
    fn an_order_is_done_once_and_says_what_is_so_now() {
        let text = "changes >  Sharp Picture [on] = off\nSharp picture = off\nSmooth motion = on\nPlay > Training (28 Dec 08:20)\nSave game\nTraining\nGive me gold = on\n\n";
        let mut orders = Orders::read(text);
        assert_eq!(orders.left.len(), 7);
        assert!(matches!(orders.step(&menu(true)), Step::Post(1)));
        assert!(matches!(orders.step(&menu(true)), Step::Wait));
        let said = |step: Step| if let Step::Done(worked, text) = step { (worked, text) } else { panic!("nothing is said") };
        assert_eq!(said(orders.step(&menu(false))), (true, "Sharp picture: now off".into()));
        assert_eq!(said(orders.step(&menu(false))), (true, "Sharp picture: off already".into()));
        assert_eq!(said(orders.step(&menu(false))), (false, "Smooth motion: not possible at this moment".into()));
        for (id, name) in [(4, "Training"), (5, "Save game")] {
            assert!(matches!(orders.step(&menu(false)), Step::Post(own) if own == id));
            orders.posted.as_mut().unwrap().at -= SETTLES;
            assert_eq!(said(orders.step(&[])), (true, format!("{name}: done")));
        }
        for name in ["Training", "Give me gold"] {
            assert!(matches!(orders.step(&menu(false)), Step::Wait));
            *orders.sought.as_mut().unwrap() -= PATIENCE;
            assert_eq!(said(orders.step(&menu(false))), (false, format!("{name}: not in the menu now")));
        }
        assert!(orders.is_done());
    }

    #[test]
    fn what_is_put_back_is_gone_from_the_list() {
        let line = Line { path: format!("{PUT_BACK} > Bigger letters"), id: 5, ..Line::default() };
        for (left, text) in [(1, "Putting it back: done"), (2, "Putting it back: that did not work, everything is as it was")] {
            let mut orders = Orders::read("Put back > Bigger letters");
            assert!(matches!(orders.step(&[line.clone(), line.clone()]), Step::Post(5)));
            orders.posted.as_mut().unwrap().at -= SETTLES;
            assert!(matches!(orders.step(&vec![line.clone(); left]), Step::Done(worked, own) if worked == (left == 1) && own == text));
        }
    }

    #[test]
    fn a_choice_is_taken_and_never_switched_off() {
        let choice = |is_on| [Line { path: "Aim with the mouse > Slowest".into(), id: 9, is_on, is_switch: true, is_choice: true, ..Line::default() }];
        for is_first in [false, true] {
            let mut orders = Orders::read("Aim with the mouse > Slowest");
            assert!(is_first || matches!(orders.step(&choice(false)), Step::Post(9)));
            let is_said = |text: &str| text == if is_first { "Aim with the mouse, Slowest: on already" } else { "Aim with the mouse, Slowest: now on" };
            assert!(matches!(orders.step(&choice(true)), Step::Done(true, text) if is_said(&text)));
        }
    }
}
