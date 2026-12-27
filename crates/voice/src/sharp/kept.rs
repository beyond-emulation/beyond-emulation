use super::looks::{Lean, Looks, Node, What, ART, SMOOTH};
use super::{Area, Grab, Sharp, LINEAR, STORE, USUAL_ZOOM};
use session::{Put, Take};

const FORM: u64 = 2;
const FIRST_FORM: u64 = 1;
const STEPS: u32 = 1;

#[derive(Default)]
struct Bytes(Vec<u8>);

struct Reader<'a>(&'a [u8]);

impl Bytes {
    fn number(&mut self, mut value: u32) {
        while value >= 0x80 {
            self.0.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.0.push(value as u8);
    }

    fn looks(&mut self, all: &[u32]) {
        let mut at = 0;
        while at < all.len() {
            let first = all[at];
            let step = (at + 1 < all.len() && all[at + 1] == first.wrapping_add(1)) as u32;
            let mut many = 1;
            while at + many < all.len() && all[at + many] == first.wrapping_add(step * many as u32) {
                many += 1;
            }
            self.number((many as u32) << 1 | step);
            self.number(first.rotate_left(1));
            at += many;
        }
    }

    fn values(&mut self, all: impl Iterator<Item = u8>) {
        let mut run: Option<(u8, u32)> = None;
        for value in all {
            match &mut run {
                Some((same, many)) if *same == value => *many += 1,
                _ => {
                    if let Some((value, many)) = run.replace((value, 1)) {
                        self.number(many);
                        self.0.push(value);
                    }
                }
            }
        }
        if let Some((value, many)) = run {
            self.number(many);
            self.0.push(value);
        }
    }
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, String> {
        let (&one, rest) = self.0.split_first().ok_or("the sharp picture in the saved moment is cut short")?;
        self.0 = rest;
        Ok(one)
    }

    fn number(&mut self) -> Result<u32, String> {
        let (mut value, mut shift) = (0, 0);
        loop {
            let one = self.byte()?;
            value |= ((one & 0x7F) as u32).checked_shl(shift).unwrap_or(0);
            if one < 0x80 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    fn looks(&mut self, all: &mut [u32]) -> Result<(), String> {
        let mut at = 0;
        while at < all.len() {
            let head = self.number()?;
            let first = self.number()?.rotate_right(1);
            let many = (head >> 1) as usize;
            let part = all.get_mut(at..at + many.max(1)).ok_or("the sharp picture in the saved moment is too long")?;
            part.iter_mut().enumerate().for_each(|(n, look)| *look = first.wrapping_add((head & STEPS) * n as u32));
            at += many.max(1);
        }
        Ok(())
    }

    fn values(&mut self, to: &mut dyn Iterator<Item = &mut u8>) -> Result<(), String> {
        let (mut many, mut value) = (0, 0);
        for one in to {
            if many == 0 {
                many = self.number()?;
                value = self.byte()?;
            }
            *one = value;
            many = many.saturating_sub(1);
        }
        Ok(())
    }
}

fn lean_bytes(lean: Option<Lean>) -> [u8; 4] {
    lean.map_or([0; 4], |lean| [1, lean.dx as u8, lean.dy as u8, lean.value])
}

impl Sharp {
    pub fn keep(&self, to: &mut Put) {
        to.number(FORM);
        to.number(self.zoom as u64);
        self.arts.keep(to);
        to.bytes(self.letters.covers.all());
        let mut nodes = Bytes::default();
        for node in self.nodes.all() {
            let (kind, id) = match node.what {
                What::Art(look) => (1, look & !ART),
                What::Ink(cover) => (0, cover),
            };
            nodes.0.push(kind);
            nodes.number(id);
            nodes.number(node.under.rotate_left(1));
            nodes.0.extend([node.value, node.base]);
            nodes.0.extend(lean_bytes(node.lean));
        }
        to.number(self.nodes.len() as u64);
        to.bytes(&nodes.0);
        let mut looks = Bytes::default();
        looks.looks(&self.looks);
        to.bytes(&looks.0);
        let mut guard = Bytes::default();
        guard.values(self.looks.iter().zip(&self.guard).filter(|one| *one.0 != SMOOTH).map(|one| *one.1));
        to.bytes(&guard.0);
        to.number(self.grabs.len() as u64);
        for grab in &self.grabs {
            let area = grab.area;
            to.list([area.on as u64, area.x as u32 as u64, area.y as u32 as u64, area.w as u64, area.h as u64, grab.sum]);
            to.bytes(&grab.px);
            let mut looks = Bytes::default();
            looks.looks(&grab.looks);
            to.bytes(&looks.0);
        }
        to.bytes(&self.colours);
        to.bytes(&self.bright);
    }

    pub fn restore(&mut self, from: &mut Take) -> Result<(), String> {
        self.clear();
        let done = self.take_back(from);
        if done.is_err() {
            self.clear();
        }
        done
    }

    fn take_back(&mut self, from: &mut Take) -> Result<(), String> {
        let form = from.number()?;
        if form != FORM && form != FIRST_FORM {
            return Err("the sharp picture was saved in another form".to_string());
        }
        if self.zoom as u64 != if form == FORM { from.number()? } else { USUAL_ZOOM as u64 } {
            return Err("the sharp picture was saved in another size".to_string());
        }
        let store = if form == FORM { STORE } else { LINEAR };
        let uses = self.arts.restore(from, form == FORM)?;
        let mut covers = Vec::new();
        for cover in from.bytes()?.chunks_exact(self.zoom * self.zoom) {
            covers.push(self.letters.covers.id(cover));
        }
        let art = |look: u32| uses.get((look >> 16 & 0x7FFF) as usize).copied().flatten().map(|using| ART | (using as u32) << 16 | look & 0xFFFF);
        let many = from.number()?;
        let mut nodes = Reader(from.bytes()?);
        let mut made: Vec<u32> = vec![SMOOTH, super::FLAT];
        self.nodes = Looks::default();
        let look_of = |look: u32, made: &[u32]| if look & ART != 0 { art(look).unwrap_or(SMOOTH) } else { made.get(look as usize).copied().unwrap_or(SMOOTH) };
        for _ in 0..many {
            let (kind, id) = (nodes.byte()?, nodes.number()?);
            let under = nodes.number()?.rotate_right(1);
            let (value, base) = (nodes.byte()?, nodes.byte()?);
            let lean = [nodes.byte()?, nodes.byte()?, nodes.byte()?, nodes.byte()?];
            let lean = (lean[0] == 1).then_some(Lean { dx: lean[1] as i8, dy: lean[2] as i8, value: lean[3] });
            let under = look_of(under, &made);
            let what = if kind == 1 { art(id).map(What::Art) } else { covers.get(id as usize).map(|&cover| What::Ink(cover)) };
            made.push(what.map_or(under, |what| self.nodes.id(Node { what, value, under, base, lean })));
        }
        Reader(from.bytes()?).looks(&mut self.looks[..store])?;
        let mut guard = Reader(from.bytes()?);
        guard.values(&mut self.looks.iter().zip(self.guard.iter_mut()).filter(|one| *one.0 != SMOOTH).map(|one| one.1))?;
        self.looks.iter_mut().for_each(|look| *look = look_of(*look, &made));
        for _ in 0..from.number()? {
            let told = from.list()?;
            let [on, x, y, w, h, sum] = told[..] else { return Err("a kept piece of the sharp picture is damaged".to_string()) };
            let area = Area { on: on as u16, x: x as u32 as i32, y: y as u32 as i32, w: w as i32, h: h as i32 };
            let px = from.bytes()?.to_vec();
            let mut looks = vec![SMOOTH; px.len()];
            Reader(from.bytes()?).looks(&mut looks)?;
            looks.iter_mut().for_each(|look| *look = look_of(*look, &made));
            self.grabs.push_back(Grab { area, sum, px, looks });
        }
        for to in [&mut self.colours, &mut self.bright] {
            let all = from.bytes()?;
            if all.len() == to.len() {
                to.copy_from_slice(all);
            }
        }
        Ok(())
    }
}
