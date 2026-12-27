use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

pub const SMOOTH: u32 = 0;
pub const FLAT: u32 = 1;
pub const ART: u32 = 1 << 31;
const FIRST: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Lean {
    pub dx: i8,
    pub dy: i8,
    pub value: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum What {
    Art(u32),
    Ink(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Node {
    pub what: What,
    pub value: u8,
    pub under: u32,
    pub base: u8,
    pub lean: Option<Lean>,
}

#[derive(Clone, Copy)]
struct Known {
    floor: u8,
    deep: u8,
    soft: bool,
    leans: bool,
}

#[derive(Default, Clone, Copy)]
pub struct Mixer(u64);

type Table = HashMap<Node, u32, BuildHasherDefault<Mixer>>;

#[derive(Default)]
pub struct Looks {
    nodes: Vec<Node>,
    known: Vec<Known>,
    ids: Table,
}

impl Hasher for Mixer {
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&one| self.write_u64(one as u64));
    }

    fn write_u8(&mut self, one: u8) {
        self.write_u64(one as u64);
    }

    fn write_i8(&mut self, one: i8) {
        self.write_u64(one as u8 as u64);
    }

    fn write_u32(&mut self, one: u32) {
        self.write_u64(one as u64);
    }

    fn write_isize(&mut self, one: isize) {
        self.write_u64(one as u64);
    }

    fn write_u64(&mut self, one: u64) {
        self.0 = (self.0.rotate_left(5) ^ one).wrapping_mul(0x517C_C1B7_2722_0A95);
    }
}

impl Looks {
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn all(&self) -> &[Node] {
        &self.nodes
    }

    pub fn get(&self, look: u32) -> Option<&Node> {
        if look & ART != 0 || look < FIRST { None } else { self.nodes.get((look - FIRST) as usize) }
    }

    fn known(&self, look: u32) -> Option<&Known> {
        if look & ART != 0 || look < FIRST { None } else { self.known.get((look - FIRST) as usize) }
    }

    pub fn id(&mut self, node: Node) -> u32 {
        if let Some(&id) = self.ids.get(&node) {
            return id;
        }
        let below = self.known(node.under).copied();
        self.known.push(Known {
            floor: below.map_or(node.base, |below| below.floor),
            deep: below.map_or(1, |below| below.deep + 1),
            soft: below.map_or(node.under == SMOOTH, |below| below.soft),
            leans: node.lean.is_some() || below.is_some_and(|below| below.leans),
        });
        self.nodes.push(node);
        let id = self.nodes.len() as u32 - 1 + FIRST;
        self.ids.insert(node, id);
        id
    }

    pub fn floor(&self, look: u32) -> Option<u8> {
        self.known(look).map(|known| known.floor)
    }

    pub fn lowest(&self, look: u32) -> u32 {
        self.get(look).map_or(look, |node| self.lowest(node.under))
    }

    pub fn is_art(&self, look: u32) -> bool {
        match self.get(look) {
            None => look & ART != 0,
            Some(node) if node.lean.is_some() => self.is_art(node.under),
            Some(node) => matches!(node.what, What::Art(_)),
        }
    }

    pub fn deep(&self, look: u32) -> u8 {
        self.known(look).map_or(0, |known| known.deep)
    }

    pub fn soft(&self, look: u32) -> bool {
        look == SMOOTH || self.known(look).is_some_and(|known| known.soft)
    }

    pub fn over(&mut self, (look, old): (u32, u8), floor: u8) -> (u32, u8) {
        let Some(&node) = self.get(look) else { return (look, floor) };
        let (under, base) = self.over((node.under, node.base), floor);
        (self.id(Node { under, base, ..node }), old)
    }

    pub fn state(&self, look: u32, holds: impl Fn(&Lean) -> bool) -> u16 {
        if !self.known(look).is_some_and(|known| known.leans) {
            return 0;
        }
        let (mut look, mut state) = (look, 1);
        while let Some(node) = self.get(look) {
            state = state << 1 | node.lean.as_ref().map_or(true, &holds) as u16;
            look = node.under;
        }
        state
    }

    pub fn adopt(&mut self, old: &Looks, look: u32, done: &mut HashMap<u32, u32>) -> u32 {
        let Some(node) = old.get(look) else { return look };
        if let Some(&new) = done.get(&look) {
            return new;
        }
        let under = self.adopt(old, node.under, done);
        let new = self.id(Node { under, ..*node });
        done.insert(look, new);
        new
    }
}
