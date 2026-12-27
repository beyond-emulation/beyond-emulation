use crate::{
    card::{at, Allowance, Expectation},
    Result,
};
use machine::{Regs, RAM};
use session::{Layout, Picture, Put, Session, Step, Take};

#[derive(Default)]
pub struct View {
    memory: Vec<(String, Vec<u8>)>,
    raw: Vec<u32>,
    painted: Picture,
    layout: Layout,
    audio: Vec<i16>,
    step: Option<Step>,
    size: (usize, usize),
    regs: Regs,
    clock: (u64, u64),
    candidate: Picture,
}

fn delta<T: Copy + Default + Eq>(to: &mut Put, last: &mut Vec<T>, data: &[T], encode: fn(&mut Put, &[T])) {
    to.number(data.len() as u64);
    last.resize(data.len(), T::default());
    if last != data {
        let size = 4096 / std::mem::size_of::<T>();
        for (index, (old, page)) in last.chunks_mut(size).zip(data.chunks(size)).enumerate() {
            if old != page {
                to.number((index * size) as u64);
                encode(to, page);
                old.copy_from_slice(page);
            }
        }
    }
    to.number(u64::MAX)
}

fn unpack<T: Copy + Default>(from: &mut Take, last: &mut Vec<T>, decode: fn(&mut [T], &[u8])) -> Result<()> {
    let len: usize = from.small()?;
    if len > 1 << 30 {
        return Err("oversized reference".into());
    }
    last.resize(len, T::default());
    loop {
        let at = from.number()?;
        if at == u64::MAX {
            return Ok(());
        }
        let bytes = from.bytes()?;
        let width = std::mem::size_of::<T>();
        if bytes.len() % width != 0 || bytes.len() > 4096 || at > len as u64 {
            return Err("invalid page".into());
        }
        decode(last.get_mut(at as usize..at as usize + bytes.len() / width).ok_or("page past end")?, bytes);
    }
}

fn pixels(to: &mut Put, data: &[u32]) {
    let mut buf = [0u8; 4096];
    for (dest, p) in buf.chunks_exact_mut(4).zip(data) {
        dest.copy_from_slice(&p.to_le_bytes())
    }
    to.bytes(&buf[..data.len() * 4]);
}

fn dots(dest: &mut [u32], data: &[u8]) {
    for (p, b) in dest.iter_mut().zip(data.chunks_exact(4)) {
        *p = u32::from_le_bytes(b.try_into().unwrap())
    }
}

fn first_outside(want: &[u8], got: &[u8], allowed: &[std::ops::Range<usize>]) -> Option<usize> {
    let base = got.as_ptr() as usize;
    want.iter().zip(got).enumerate().find(|(i, (a, b))| a != b && !allowed.iter().any(|r| r.contains(&(base + i)))).map(|(i, _)| i)
}

fn pixel(p: &Picture, layout: Layout, x: i32, y: i32) -> Option<u32> {
    let x = x.checked_add(layout.left as i32)? as usize;
    let y = y.checked_add(layout.top as i32)? as usize;
    (x < p.width && y < p.height).then(|| p.pixels[y * p.width + x])
}

fn permitted(rects: &[[i32; 4]], x: i32, y: i32) -> bool {
    rects.iter().any(|&[a, b, w, h]| x >= a && y >= b && x < a.saturating_add(w) && y < b.saturating_add(h))
}

impl View {
    pub fn encode(&mut self, s: &mut Session, step: &Step, value: Option<u32>) -> Vec<u8> {
        let mut to = Put::default();
        match step {
            Step::Frame => to.number(0u8),
            Step::Before(p) => {
                to.number(1u8);
                to.text(&p.to_string())
            }
            Step::After(p) => {
                to.number(2u8);
                to.text(&p.to_string())
            }
        }
        to.option(value.map(u64::from));
        for n in s.registers() {
            to.number(n)
        }
        to.number(s.now());
        to.number(s.clock());
        if self.memory.is_empty() {
            self.memory = s.machine.areas().into_iter().map(|(k, _)| (k, vec![])).collect();
        }
        for (key, bytes) in &mut self.memory {
            to.text(key);
            delta(&mut to, bytes, s.machine.memory(key), |p, b| p.bytes(b));
        }
        let (w, h, raw) = s.machine.picture();
        to.number(w as u64);
        to.number(h as u64);
        if step == &Step::Frame {
            delta(&mut to, &mut self.raw, raw, pixels);
            let layout = s.layout();
            for n in [layout.game.0, layout.game.1, layout.left, layout.right, layout.top, layout.bottom] {
                to.number(n as u64)
            }
            s.picture((1, 1), &mut self.candidate);
            delta(&mut to, &mut self.painted.pixels, &self.candidate.pixels, pixels);
            to.bytes(&s.sound().iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        }
        to.into_bytes()
    }

    pub fn decode(&mut self, s: &Session, packet: &[u8]) -> Result<Option<u32>> {
        let mut from = Take::new(packet);
        self.step = Some(match from.number()? {
            0 => Step::Frame,
            1 => Step::Before(from.text()?.parse()?),
            2 => Step::After(from.text()?.parse()?),
            _ => return Err("bad step".into()),
        });
        let value = from.option()?.map(|v| v as u32);
        for n in &mut self.regs {
            *n = from.small()?
        }
        self.clock = (from.number()?, from.number()?);
        if self.memory.is_empty() {
            self.memory = s.machine.areas().into_iter().map(|(k, _)| (k, vec![])).collect()
        }
        for (key, bytes) in &mut self.memory {
            if from.text()? != *key {
                return Err("different memory areas".into());
            }
            unpack(&mut from, bytes, |dest, data| dest.copy_from_slice(data))?;
        }
        self.size = (from.small()?, from.small()?);
        if self.step == Some(Step::Frame) {
            unpack(&mut from, &mut self.raw, dots)?;
            self.layout = Layout {
                scale: (1, 1),
                game: (from.small()?, from.small()?),
                left: from.small()?,
                right: from.small()?,
                top: from.small()?,
                bottom: from.small()?,
                ..Layout::default()
            };
            (self.painted.width, self.painted.height) = self.layout.dots();
            unpack(&mut from, &mut self.painted.pixels, dots)?;
            self.audio.clear();
            self.audio.extend(from.bytes()?.chunks_exact(2).map(|v| i16::from_le_bytes(v.try_into().unwrap())));
        }
        if !from.is_empty() {
            return Err("trailing data from reference".into());
        }
        Ok(value)
    }

    pub fn compare(
        &mut self,
        s: &mut Session,
        step: &Step,
        ms: u64,
        allow: &[Allowance],
        checks: &[Expectation],
    ) -> Result<Option<String>> {
        if self.step.as_ref() != Some(step) {
            return Ok(Some(format!("expected {:?}, got {step:?}", self.step)));
        }
        if s.registers() != self.regs {
            return Ok(Some(format!("registers expected={:x?} actual={:x?}", self.regs, s.registers())));
        }
        if (s.now(), s.clock()) != self.clock {
            return Ok(Some("clock".into()));
        }
        let mut ranges = vec![];
        let mut rects = vec![];
        for a in allow.iter().filter(|a| a.from <= ms && a.until.is_none_or(|t| ms < t)) {
            if let Some(f) = &a.place {
                let start = at(s, &f.at)?;
                let part =
                    s.machine.memory(RAM).get(start..start.checked_add(f.bytes).ok_or("range overflow")?).ok_or("allowance outside RAM")?;
                let base = part.as_ptr() as usize;
                ranges.push(base..base + part.len());
            }
            if let Some(rect) = a.picture {
                rects.push(rect)
            }
        }
        for (key, bytes) in &self.memory {
            let got = s.machine.memory(key);
            if bytes.len() != got.len() {
                return Ok(Some(format!("{key} length")));
            }
            if bytes != got {
                if let Some(i) = first_outside(bytes, got, &ranges) {
                    let (want, found) = (bytes[i], got[i]);
                    return Ok(Some(format!("{key}[{i:#x}] {want:02x} != {found:02x}")));
                }
            }
        }
        let (w, h, _) = s.machine.picture();
        if self.size != (w, h) {
            return Ok(Some("raw picture dimensions".into()));
        }
        if step != &Step::Frame {
            return Ok(None);
        }
        if s.sound() != self.audio {
            let first = self.audio.iter().zip(s.sound()).position(|(a, b)| a != b).unwrap_or(self.audio.len().min(s.sound().len()));
            return Ok(Some(format!("sound sample {first}")));
        }
        let other = s.layout();
        if self.layout.game != other.game {
            return Ok(Some("game picture dimensions".into()));
        }
        let (_, _, raw) = s.machine.picture();
        if self.raw != raw {
            let (dx, dy) = other.game;
            for (i, (a, b)) in self.raw.iter().zip(raw).enumerate() {
                let (x, y) = ((i % w * dx / w) as i32, (i / w * dy / h) as i32);
                if a != b && !permitted(&rects, x, y) {
                    return Ok(Some(format!("raw picture at {x},{y}")));
                }
            }
        }
        s.picture((1, 1), &mut self.candidate);
        let (a, b) = (&self.painted, &self.candidate);
        if self.layout != other || a.pixels != b.pixels {
            let left = self.layout.left.max(other.left) as i32;
            let top = self.layout.top.max(other.top) as i32;
            let right = (a.width - self.layout.left).max(b.width - other.left) as i32;
            let bottom = (a.height - self.layout.top).max(b.height - other.top) as i32;
            for y in -top..bottom {
                for x in -left..right {
                    if !permitted(&rects, x, y) && pixel(a, self.layout, x, y) != pixel(b, other, x, y) {
                        return Ok(Some(format!("painted picture at {x},{y}")));
                    }
                }
            }
        }
        for c in checks.iter().filter(|c| c.ms == ms) {
            let found = match (&c.value, c.pixel) {
                (Some(f), None) => Some(f.get(s)?),
                (None, Some([x, y])) => pixel(b, other, x, y),
                _ => return Err("expect exactly one value or pixel".into()),
            };
            if found != Some(c.equals) {
                return Ok(Some(format!("expected {}, found {found:?}", c.equals)));
            }
        }
        Ok(None)
    }
}

#[test]
fn aliases_share_only_the_permitted_bytes() {
    let ram = vec![0u8, 0, 0, 1, 1, 0, 0];
    let elsewhere = ram.clone();
    let first = ram[3..].as_ptr() as usize;
    let ranges = [first..first + 2];
    assert_eq!(first_outside(&[0; 7], &ram, &ranges), None);
    assert_eq!(first_outside(&[0; 4], &ram[2..6], &ranges), None);
    assert_eq!(first_outside(&[0; 7], &elsewhere, &ranges), Some(3));
    assert_eq!(first_outside(&[0; 4], &ram[2..6], &[]), Some(1));
    assert_eq!(first_outside(&[2, 0, 0, 0], &ram[2..6], &ranges), Some(0));
    assert_eq!(first_outside(&[0, 0, 0, 2], &ram[2..6], &ranges), Some(3));
}
