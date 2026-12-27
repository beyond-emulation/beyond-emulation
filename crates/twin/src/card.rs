use crate::{data, events, word, Result};
use game::{read, Game, With};
use machine::{sha256, RAM};
use serde::Deserialize;
use session::{Moment, Place, Session, FRAME_MS};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub wish: String,
    pub change: String,
    pub rule: Option<String>,
    pub version: Option<String>,
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub boot: String,
    #[serde(default)]
    pub keys: String,
    #[serde(default)]
    pub probes: Vec<String>,
    pub credit: Option<Credit>,
    pub save: Option<Save>,
    pub reload: Option<Reload>,
    #[serde(default)]
    pub allow: Vec<Allowance>,
    pub case: Vec<Case>,
    pub faults: Faults,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Faults {
    #[serde(default)]
    pub from: u64,
    pub until: u64,
    pub early: String,
    pub repeat: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credit {
    pub at: String,
    pub value: Field,
    pub extra: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    pub file: String,
    pub offset: usize,
    pub bytes: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reload {
    pub ms: u64,
    pub keys: String,
    pub display: Option<Display>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Display {
    pub from: u64,
    pub until: u64,
    pub glyph: String,
    pub read: String,
    pub label: String,
    pub segment: String,
    pub base: String,
    pub index: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub name: String,
    pub moment: Option<String>,
    pub fixture: Option<String>,
    #[serde(default)]
    pub from: u64,
    pub until: u64,
    pub keys: Option<String>,
    pub initial: Option<u32>,
    pub seed: Option<u32>,
    pub paid: Option<u32>,
    pub expected: Option<u32>,
    #[serde(default)]
    pub lookalike: bool,
    #[serde(default)]
    pub hits: Vec<String>,
    #[serde(default)]
    pub arrival: Vec<Check>,
    #[serde(default)]
    pub saved: Vec<Check>,
    pub save_key: Option<u64>,
    pub resume: u64,
    #[serde(default)]
    pub expect: Vec<Expectation>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub at: String,
    pub bytes: usize,
    pub equals: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub at: String,
    pub bytes: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allowance {
    pub place: Option<Field>,
    pub picture: Option<[i32; 4]>,
    #[serde(default)]
    pub from: u64,
    pub until: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expectation {
    pub ms: u64,
    pub value: Option<Field>,
    pub pixel: Option<[i32; 2]>,
    pub equals: u32,
}

pub fn at(s: &Session, name: &str) -> Result<usize> {
    s.parts().linear(&name.parse()?).map(|v| v as usize).ok_or_else(|| format!("{name} is not loaded"))
}

pub fn number(buf: &[u8], at: usize, width: usize) -> Result<u32> {
    if !matches!(width, 1 | 2 | 4) {
        return Err("use a 1, 2 or 4 byte value".into());
    }
    let mut bytes = [0; 4];
    bytes[..width].copy_from_slice(buf.get(at..at.checked_add(width).ok_or("offset overflow")?).ok_or("value outside data")?);
    Ok(u32::from_le_bytes(bytes))
}

impl Field {
    pub fn get(&self, s: &Session) -> Result<u32> {
        number(s.machine.memory(RAM), at(s, &self.at)?, self.bytes)
    }
    pub fn set(&self, s: &mut Session, value: u32) -> Result<()> {
        let addr = at(s, &self.at)?;
        self.get(s)?;
        if (value as u64) >> (self.bytes * 8) != 0 {
            return Err(format!("{value} too large for {}", self.at));
        }
        s.machine.ram()[addr..addr + self.bytes].copy_from_slice(&value.to_le_bytes()[..self.bytes]);
        Ok(())
    }
}

pub fn matches(s: &Session, tests: &[Check]) -> Result<bool> {
    for c in tests {
        if number(s.machine.memory(RAM), at(s, &c.at)?, c.bytes)? != c.equals {
            return Ok(false);
        }
    }
    Ok(!tests.is_empty())
}

pub fn send(s: &mut Session, key: &str) -> Result<()> {
    if let Some(name) = key.strip_prefix('+').or_else(|| key.strip_prefix('-')) {
        if machine::key_number(name).is_none() {
            return Err(format!("unknown key {name}"));
        }
        s.key(name, key.starts_with('+'), false);
    } else if !s.type_key(word(key)?) {
        return Err(format!("keyboard full at {key}"));
    }
    Ok(())
}

impl Card {
    pub fn open(game: &Game, name: &str) -> Result<(Self, String)> {
        if name.is_empty() || name.contains(['/', '\\', ':']) {
            return Err("name one card".into());
        }
        let path = game.path(&format!("cards/{name}.toml"));
        let c: Self = data(&path)?;
        if c.wish.trim().is_empty()
            || c.change.trim().is_empty()
            || c.case.first().is_none_or(|v| v.lookalike)
            || c.case.iter().filter(|v| !v.lookalike).count() < 2
            || !c.case.iter().any(|v| v.lookalike)
        {
            return Err("a wish, switch, two positive examples (positive first) and a look-alike are required".into());
        }
        let mut prints = String::new();
        for text in
            [include_str!("lib.rs"), include_str!("card.rs"), include_str!("twin.rs"), include_str!("compare.rs"), include_str!("disk.rs")]
        {
            prints.push_str(&sha256::hex(text.replace("\r\n", "\n").as_bytes()));
        }
        for p in [path, game.path("game.toml")] {
            let bytes = read(&p)?;
            prints.push_str(&sha256::hex(String::from_utf8_lossy(&bytes).replace("\r\n", "\n").as_bytes()));
        }
        if let Some(credit) = &c.credit {
            if !c.allow.is_empty() || c.version.is_some() || c.reload.is_none() || c.save.is_none() || credit.extra == 0 {
                return Err("credit requires a disk save, cold reload and no allowances or replacement reference".into());
            }
        }
        for a in &c.allow {
            if a.place.is_some() == a.picture.is_some() {
                return Err("allow one place or picture rectangle".into());
            }
        }
        for case in &c.case {
            if case.resume < case.from
                || case.resume >= case.until
                || [case.resume, case.from, case.until].iter().any(|v| v % FRAME_MS != 0)
            {
                return Err(format!("{}: resume must be within the route, times at frame boundaries", case.name));
            }
            if let Some(file) = &case.fixture {
                prints.push_str(&sha256::hex(&read(&game.path(&format!("cards/{file}")))?));
            }
            if let Some(m) = &case.moment {
                prints.push_str(&sha256::hex(&read(&game.moment_file(m))?))
            }
            if c.credit.is_none() && !case.lookalike && case.expect.is_empty() {
                return Err(format!("{} needs a positive expectation", case.name));
            }
            if let Some(rule) = &c.credit {
                let (initial, paid, expected) = case.amounts()?;
                let extra = if case.lookalike { 0 } else { rule.extra };
                if paid.checked_add(extra) != Some(expected) || case.hits.is_empty() || initial == paid {
                    return Err(format!("{}: inconsistent credit witness", case.name));
                }
            }
        }
        let f = &c.faults;
        if f.from < c.case[0].from || f.from >= f.until || f.until > c.case[0].until || f.from % FRAME_MS != 0 || f.until % FRAME_MS != 0 {
            return Err("invalid fault interval".into());
        }
        Ok((c, sha256::hex(prints.as_bytes())))
    }

    pub fn probes(&self) -> Result<Vec<Place>> {
        let mut out: Vec<Place> = self.probes.iter().map(|s| s.parse()).collect::<Result<_>>()?;
        if let Some(c) = &self.credit {
            for name in [&c.at, &self.faults.early, &self.faults.repeat] {
                let p = name.parse()?;
                if !out.contains(&p) {
                    out.push(p)
                }
            }
        }
        Ok(out)
    }

    pub fn boot(&self, s: &mut Session) -> Result<()> {
        if self.boot.is_empty() {
            return Ok(());
        }
        s.run_up(30_000)?;
        let deadline = s.clock() + 45_000;
        for action in self.boot.split_whitespace() {
            let (wait, key) = action.split_once('/').ok_or("boot wants time/key or ~polls/key")?;
            let polls = wait.starts_with('~');
            let count = if polls { s.looks() } else { s.clock() };
            let end = count + wait.trim_start_matches('~').parse::<u64>().map_err(|_| "bad wait")?;
            while (if polls { s.looks() } else { s.clock() }) < end {
                if s.clock() >= deadline {
                    return Err(format!("boot timeout at {action}"));
                }
                s.advance()?;
            }
            if !key.is_empty() {
                send(s, key)?;
            }
        }
        Ok(())
    }

    pub fn moment(&self, game: &Game, case: &Case, from: u64) -> Result<Moment> {
        let mut s = if let Some(name) = &case.moment {
            game.load_with(&game.moment(name)?, &With { bare: true, ..With::default() })?
        } else {
            let mut setup = With { how: &self.start, bare: true, ..With::default() };
            if let Some(file) = &case.fixture {
                let dest = &self.save.as_ref().ok_or("fixture needs save file name")?.file;
                setup.changed.push((dest.clone(), read(&game.path(&format!("cards/{file}")))?));
            }
            let mut s = game.start_with(&setup)?;
            self.boot(&mut s)?;
            s
        };
        let keys = events(case.keys.as_ref().unwrap_or(&self.keys))?;
        let mut next = keys.iter().peekable();
        for ms in (0..from).step_by(FRAME_MS as usize) {
            while let Some((_, k)) = next.next_if(|(t, _)| *t == ms) {
                send(&mut s, k)?
            }
            s.advance()?;
        }
        if let Some(c) = &self.credit {
            let (initial, _, _) = case.amounts()?;
            let found = c.value.get(&s)?;
            if found != case.seed.unwrap_or(initial) {
                return Err(format!("{}: starting value {found}, expected {}", case.name, case.seed.unwrap_or(initial)));
            }
            if case.seed.is_some() {
                c.value.set(&mut s, initial)?
            }
        }
        s.save()
    }
}

impl Case {
    pub fn amounts(&self) -> Result<(u32, u32, u32)> {
        Ok((self.initial.ok_or("missing initial")?, self.paid.ok_or("missing paid")?, self.expected.ok_or("missing expected")?))
    }
}
