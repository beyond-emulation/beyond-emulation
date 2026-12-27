use crate::ledger::Tracker;
use crate::{listened, LOW_MEMORY};
use machine::RAM;
use session::{Place, Session};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;

const FIRST_LINE: &[u8] = b"port exam record 3\n";
const OLDER_LINE: &[u8] = b"port exam record 2\n";

#[derive(Clone, Default)]
pub struct Stride {
    pub key: String,
    pub changes: Vec<(u32, u8)>,
}

#[derive(Clone, Default)]
pub struct Record {
    pub name: String,
    pub first: Vec<u8>,
    pub parts: Vec<(String, u32, u32)>,
    pub carried: BTreeSet<u32>,
    pub steps: Vec<Stride>,
    pub own: Option<BTreeSet<u32>>,
}

pub struct Maker {
    tracker: Rc<RefCell<Tracker>>,
    id: usize,
    image: Vec<u8>,
    record: Record,
}

fn low(session: &Session) -> &[u8] {
    let ram = session.machine.memory(RAM);
    &ram[..ram.len().min(LOW_MEMORY)]
}

impl Maker {
    pub fn begin(session: &mut Session, name: &str, number: u32) -> Result<Maker, String> {
        let image = low(session).to_vec();
        let tracker = Rc::new(RefCell::new(Tracker::new(&image, number)));
        let sink = tracker.clone();
        let id = session.listen(&listened(), Box::new(move |batch| {
            sink.borrow_mut().hear(batch);
            Ok(())
        }))?;
        let record = Record { name: name.to_string(), first: image.clone(), ..Record::default() };
        Ok(Maker { tracker, id, image, record })
    }

    pub fn plant(&mut self, plant: crate::ledger::Plant) {
        for ledger in self.tracker.borrow_mut().ledgers.iter_mut() {
            ledger.plant = plant;
        }
    }

    pub fn cut(&mut self, session: &Session, key: &str) {
        let now = low(session);
        let mut changes = Vec::new();
        for (at, (old, new)) in self.image.iter_mut().zip(now).enumerate() {
            if old != new {
                changes.push((at as u32, *new));
                *old = *new;
            }
        }
        self.record.steps.push(Stride { key: key.to_string(), changes });
    }

    pub fn end(mut self, session: &mut Session) -> Result<(Record, Rc<RefCell<Tracker>>), String> {
        session.guarded()?;
        session.unlisten(self.id)?;
        self.record.carried = self.tracker.borrow().ledgers[0].carried(0).map(|(at, _)| at as u32).filter(|&at| (at as usize) < LOW_MEMORY).collect();
        self.record.own = Some(self.tracker.borrow().ledgers[0].own().filter(|&at| at < LOW_MEMORY).map(|at| at as u32).collect());
        for loaded in session.parts().loaded() {
            let name = session.parts().name(loaded).to_string();
            if !self.record.parts.iter().any(|part| part.0 == name) {
                self.record.parts.push((name, loaded.base, loaded.end));
            }
        }
        Ok((self.record, self.tracker))
    }
}

fn put(to: &mut Vec<u8>, bytes: &[u8]) {
    to.extend((bytes.len() as u32).to_le_bytes());
    to.extend(bytes);
}

struct Taker<'a>(&'a [u8]);

impl<'a> Taker<'a> {
    fn number(&mut self) -> Result<u32, String> {
        let (head, rest) = self.0.split_at_checked(4).ok_or("the record is cut short")?;
        self.0 = rest;
        Ok(u32::from_le_bytes(head.try_into().unwrap()))
    }

    fn bytes(&mut self) -> Result<&'a [u8], String> {
        let length = self.number()? as usize;
        let (head, rest) = self.0.split_at_checked(length).ok_or("the record is cut short")?;
        self.0 = rest;
        Ok(head)
    }

    fn text(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|e| e.to_string())
    }
}

impl Record {
    pub fn address(&self, place: &Place) -> Option<u32> {
        if place.part == "@" {
            return Some(place.at);
        }
        self.parts.iter().find(|part| part.0.eq_ignore_ascii_case(&place.part)).map(|part| part.1 + place.at)
    }

    pub fn place(&self, at: u32) -> String {
        match self.parts.iter().find(|part| part.1 <= at && at < part.2) {
            Some(part) => Place::new(&part.0, at - part.1).to_string(),
            None => format!("@{at:05X}"),
        }
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let mut to = FIRST_LINE.to_vec();
        put(&mut to, self.name.as_bytes());
        put(&mut to, &self.first);
        to.extend((self.parts.len() as u32).to_le_bytes());
        for (name, base, end) in &self.parts {
            put(&mut to, name.as_bytes());
            to.extend(base.to_le_bytes());
            to.extend(end.to_le_bytes());
        }
        to.extend((self.carried.len() as u32).to_le_bytes());
        for at in &self.carried {
            to.extend(at.to_le_bytes());
        }
        to.extend((self.steps.len() as u32).to_le_bytes());
        for step in &self.steps {
            put(&mut to, step.key.as_bytes());
            to.extend((step.changes.len() as u32).to_le_bytes());
            for (at, value) in &step.changes {
                to.extend(at.to_le_bytes());
                to.push(*value);
            }
        }
        let own = self.own.clone().unwrap_or_default();
        to.extend((own.len() as u32).to_le_bytes());
        for at in &own {
            to.extend(at.to_le_bytes());
        }
        game::write(path, &to)
    }

    pub fn read(path: &Path) -> Result<Record, String> {
        let all = game::read(path)?;
        let older = all.starts_with(OLDER_LINE);
        let rest = all.strip_prefix(if older { OLDER_LINE } else { FIRST_LINE }).ok_or_else(|| format!("{} is no record", path.display()))?;
        let mut from = Taker(rest);
        let mut record = Record { name: from.text()?, first: from.bytes()?.to_vec(), ..Record::default() };
        for _ in 0..from.number()? {
            let name = from.text()?;
            let base = from.number()?;
            record.parts.push((name, base, from.number()?));
        }
        for _ in 0..from.number()? {
            record.carried.insert(from.number()?);
        }
        for _ in 0..from.number()? {
            let key = from.text()?;
            let mut changes = Vec::new();
            for _ in 0..from.number()? {
                let at = from.number()?;
                let (value, rest) = from.0.split_first().ok_or("the record is cut short")?;
                from.0 = rest;
                changes.push((at, *value));
            }
            record.steps.push(Stride { key, changes });
        }
        if !older {
            let mut own = BTreeSet::new();
            for _ in 0..from.number()? {
                own.insert(from.number()?);
            }
            record.own = Some(own);
        }
        Ok(record)
    }
}
