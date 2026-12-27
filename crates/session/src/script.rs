use crate::session::Session;
use machine::{key_number, typed_key};

const A_PRESS: u64 = 100;

#[derive(Clone, Debug)]
enum When {
    After(u64),
    Looks(u64),
}

#[derive(Clone, Debug)]
enum What {
    Press(String, u64),
    Down(String),
    Up(String),
    Type(u16),
    Switch(String, bool),
    Stick(String, i32),
    Choose(String, usize),
    Click(i32, i32, usize),
    Button(usize, bool),
    Mouse(i32, i32),
    Point(i32, i32),
    Mark(String),
}

#[derive(Clone, Debug)]
struct Range {
    from: u64,
    to: u64,
    key: String,
}

#[derive(Clone, Debug, Default)]
pub struct Script {
    ranges: Vec<Range>,
    down: Vec<String>,
    lines: Vec<(When, What)>,
    at: usize,
    last: Option<(u64, u64)>,
    releases: Vec<(u64, String)>,
}

fn key(name: &str) -> Result<String, String> {
    key_number(name).map(|_| name.to_string()).ok_or(format!("no key is named {name}"))
}

fn line(words: &[&str]) -> Result<(When, What), String> {
    let short = "the line is cut short";
    let word = |at: usize| words.get(at).copied().ok_or(short);
    let number = |text: &str| text.parse::<u64>().map_err(|_| format!("{text} is no number"));
    let signed = |text: &str| text.parse::<i32>().map_err(|_| format!("{text} is no number"));
    let when = match (word(0)?.strip_prefix('+'), word(0)?.strip_prefix('~')) {
        (Some(ms), _) => When::After(number(ms)?),
        (_, Some(looks)) => When::Looks(number(looks)?),
        _ => return Err(format!("{} is no time: write +MS or ~LOOKS", word(0)?)),
    };
    let what = match word(1)? {
        "press" => What::Press(key(word(2)?)?, words.get(3).map_or(Ok(A_PRESS), |ms| number(ms))?),
        "down" => What::Down(key(word(2)?)?),
        "up" => What::Up(key(word(2)?)?),
        "type" => What::Type(typed_key(word(2)?).ok_or(format!("{} cannot be typed", word(2)?))?),
        "switch" => What::Switch(words[2..words.len() - 1].join(" "), match words[words.len() - 1] {
            "on" => true,
            "off" => false,
            other => return Err(format!("{other} is not on or off")),
        }),
        "stick" => What::Stick(word(2)?.to_string(), signed(word(3)?)?),
        "choose" if words.len() > 3 => What::Choose(words[2..words.len() - 1].join(" "), number(words[words.len() - 1])? as usize),
        "click" => What::Click(number(word(2)?)? as i32, number(word(3)?)? as i32, words.get(4).map_or(Ok(0), |which| number(which))? as usize),
        "button" => What::Button(number(word(2)?)? as usize, match word(3)? {
            "down" => true,
            "up" => false,
            other => return Err(format!("{other} is not down or up")),
        }),
        "mouse" => What::Mouse(signed(word(2)?)?, signed(word(3)?)?),
        "point" => What::Point(signed(word(2)?)?, signed(word(3)?)?),
        "mark" => What::Mark(word(2)?.to_string()),
        other => return Err(format!("{other} is no act: press, down, up, type, switch, stick, choose, click, button, mouse, point or mark")),
    };
    Ok((when, what))
}

impl Script {
    pub fn new(text: &str) -> Result<Script, String> {
        let mut script = Script::default();
        for (number, text) in text.lines().enumerate() {
            let words: Vec<&str> = text.split_whitespace().collect();
            let wrong = |why: String| format!("line {} of the keys, \"{text}\": {why}", number + 1);
            match words.as_slice() {
                [] => {}
                [first, ..] if first.starts_with('#') => {}
                [from, to, name] if from.bytes().all(|digit| digit.is_ascii_digit()) => {
                    let time = |text: &str| text.parse::<u64>().map_err(|_| wrong(format!("{text} is no time")));
                    script.ranges.push(Range { from: time(from)?, to: time(to)?, key: key(name).map_err(wrong)? });
                }
                words if words.get(1) == Some(&"switch") && words.len() < 4 => return Err(wrong("write switch NAME on or off".to_string())),
                words => script.lines.push(line(words).map_err(wrong)?),
            }
        }
        Ok(script)
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty() && self.lines.is_empty()
    }

    pub fn done(&self, session: &Session) -> bool {
        let now = session.clock();
        self.at == self.lines.len() && self.releases.is_empty() && self.down.is_empty() && self.ranges.iter().all(|range| range.to <= now)
    }

    pub fn step(&mut self, session: &mut Session) -> Result<Option<String>, String> {
        let now = session.clock();
        let ending: Vec<String> = self.releases.iter().filter(|release| release.0 <= now).map(|release| release.1.clone()).collect();
        self.releases.retain(|release| release.0 > now);
        for key in &ending {
            session.key(key, false, false);
        }
        let due: Vec<String> = self.ranges.iter().filter(|range| range.from <= now && now < range.to).map(|range| range.key.clone()).collect();
        for key in self.down.iter().filter(|key| !due.contains(key)) {
            session.key(key, false, false);
        }
        for key in due.iter().filter(|key| !self.down.contains(key)) {
            session.key(key, true, false);
        }
        self.down = due;
        while let Some((when, what)) = self.lines.get(self.at).cloned() {
            let (last, looks) = *self.last.get_or_insert((now, session.looks()));
            let is_due = match when {
                When::After(ms) => now >= last + ms,
                When::Looks(count) => session.looks() >= looks + count || session.waits_for_a_key(),
            };
            if !is_due {
                break;
            }
            self.at += 1;
            self.last = Some((now, session.looks()));
            match what {
                What::Press(key, ms) => {
                    session.key(&key, true, false);
                    self.releases.push((now + ms, key));
                }
                What::Down(key) => {
                    session.key(&key, true, false);
                }
                What::Up(key) => {
                    session.key(&key, false, false);
                }
                What::Type(key) => {
                    session.type_key(key);
                }
                What::Switch(name, on) => session.switch(&name, on)?,
                What::Stick(name, value) => session.stick(&name, value),
                What::Choose(name, which) => session.choose(&name, which)?,
                What::Click(x, y, button) => [true, false].iter().for_each(|&down| {
                    session.click(x, y, button, down);
                }),
                What::Button(which, down) => {
                    session.click(0, 0, which, down);
                }
                What::Mouse(x, y) => session.moved(x, y),
                What::Point(x, y) => session.pointer(x, y),
                What::Mark(word) => return Ok(Some(word)),
            }
        }
        Ok(None)
    }
}
