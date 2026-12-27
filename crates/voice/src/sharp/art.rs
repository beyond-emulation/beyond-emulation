use super::letters::mix;
use super::parts::{Parts, Whole};
use game::read;
use session::{Put, Take};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const SEED: u64 = 0xCBF2_9CE4_8422_2325;
const STEP: u64 = 0x100_0000_01B3;
const HOLE: u16 = u16::MAX - 1;
const FEW: usize = 4;
const NEAR: f32 = 14.0;
const MOST_KNOWN: usize = 60_000;
const MOST_USES: usize = 0x7FFF;
const ALL_ROUND: f32 = 0.25;
const LIGHT: f32 = 0.08;
const TOP: f32 = 63.0;
const WORKERS: usize = 4;
const INKS: u8 = 16;
const SHARES: &str = "inks";
const WHOLE: i32 = 255;
const DARK: i32 = 24;
pub const EMPTY: u8 = 0;
pub const MIXED: u8 = 1;
pub const SOLID: u8 = 2;
pub const OPPOSITE: u8 = 16;
pub const POINTED: u8 = 15;
pub const OWN_COLOUR: u8 = 17;
const OPPOSITE_SIGN: char = 'x';
const OWN_SIGN: char = '*';

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Picture,
    Frame,
    Strip,
    Shade,
    Letter,
    Pointer,
    Mark,
    Sheet,
}

struct Piece {
    kind: Kind,
    name: String,
    w: usize,
    h: usize,
    at: usize,
    bytes: usize,
    within: Option<[usize; 4]>,
    colours: Vec<Option<[u8; 3]>>,
    numbers: Vec<Option<u8>>,
    print: u64,
    more: Vec<u32>,
    low: Vec<u32>,
    over: Option<u64>,
    cut: Option<(usize, usize)>,
    own: Option<(usize, usize)>,
    grains: Option<[usize; 4]>,
    dots: Vec<Option<u8>>,
}

struct Art {
    w: usize,
    fine: Vec<u8>,
    palette: Vec<u32>,
    state: Vec<u8>,
    inks: Vec<Share>,
}

#[derive(Clone, Copy)]
struct Share {
    first: u8,
    other: u8,
    much: i32,
}

#[derive(Clone, Copy)]
struct Tint {
    times: [u32; 3],
    plus: [u32; 3],
    none: bool,
}

struct Use {
    piece: usize,
    then: Vec<[u8; 3]>,
    values: Vec<u8>,
    tints: Vec<Tint>,
    stamp: u32,
    turned: bool,
    inks: [u8; INKS as usize],
    palette: Vec<u32>,
    sheet: Option<usize>,
    tinted: bool,
}

struct Soft {
    corners: [[u32; 6]; 4],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Found {
    pub using: u16,
    left: usize,
    top: usize,
    across: usize,
    down: usize,
    round: bool,
}

#[derive(Default)]
pub struct Arts {
    zoom: usize,
    pieces: Arc<Vec<Piece>>,
    arts: Arc<HashMap<usize, Art>>,
    exact: HashMap<(usize, usize, u64), Vec<usize>>,
    insets: Vec<[usize; 6]>,
    cut: HashMap<(usize, usize, u32), Vec<usize>>,
    heights: HashMap<usize, Vec<usize>>,
    low: HashMap<(usize, usize, u32), Vec<usize>>,
    shapes: HashMap<(usize, usize, u64), usize>,
    whole: Vec<usize>,
    pointers: Vec<usize>,
    marks: Vec<Pointer>,
    grained: bool,
    parts: Parts,
    known: HashMap<u64, Option<Found>>,
    uses: Vec<Use>,
    ids: HashMap<(usize, Vec<u8>), u16>,
    colours: Vec<u8>,
    same: Vec<Vec<u8>>,
    now: u32,
    then: Vec<[u8; 3]>,
    light: i32,
}

pub struct Listed<'a> {
    pub which: usize,
    pub name: &'a str,
    pub size: (usize, usize),
    pub numbers: &'a [Option<u8>],
    pub print: u64,
    pub over: Option<u64>,
    pub is_shade: bool,
    pub is_cut: bool,
}

const OWN: [u8; INKS as usize] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
const NONE: Tint = Tint { times: [256; 3], plus: [0; 3], none: true };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pointer {
    piece: usize,
    pub w: i32,
    pub h: i32,
}

impl Tint {
    fn on(&self, colour: u32) -> u32 {
        let part = |which: usize, shift: u32| ((colour >> shift & 255) * self.times[which] + self.plus[which]) >> 8 << shift;
        colour & 0xFF00_0000 | part(0, 16) | part(1, 8) | part(2, 0)
    }
}

pub fn step(sum: u64, label: u16) -> u64 {
    (sum ^ (label as u64 + 1)).wrapping_mul(STEP)
}

pub fn seed(w: usize, h: usize) -> u64 {
    SEED ^ (w as u64 * 65_599 + h as u64)
}

pub fn quick(w: usize, h: usize, px: &[u8]) -> u64 {
    let mut sum = seed(w, h);
    let mut eights = px.chunks_exact(8);
    for eight in &mut eights {
        let word = u64::from_le_bytes(eight.try_into().unwrap_or_default());
        sum = (sum.rotate_left(23) ^ word).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        sum ^= sum >> 29;
    }
    eights.remainder().iter().fold(sum, |sum, &one| step(sum, one as u16))
}

pub fn labelled(px: impl Iterator<Item = Option<u8>>) -> (Vec<u16>, Vec<u8>) {
    let mut seen = [HOLE; 256];
    let mut order = Vec::new();
    let labels = px
        .map(|value| {
            let Some(value) = value else { return HOLE };
            if seen[value as usize] == HOLE {
                seen[value as usize] = order.len() as u16;
                order.push(value);
            }
            seen[value as usize]
        })
        .collect();
    (labels, order)
}

pub fn print(w: usize, h: usize, labels: &[u16]) -> u64 {
    labels.iter().fold(seed(w, h), |sum, &label| step(sum, label))
}

fn number_of(text: &str) -> Option<u8> {
    u8::from_str_radix(text.split_once('.')?.1, 16).ok()
}

fn classes(text: &str) -> Vec<Vec<u8>> {
    let mut all = vec![(0..=255).collect::<Vec<u8>>()];
    for line in text.lines().filter_map(|line| line.strip_prefix("same ")) {
        let mut first: Vec<u8> = (0..=255).collect();
        for alike in line.split(' ') {
            let numbers: Vec<u8> = alike.split(',').filter_map(|one| one.parse().ok()).collect();
            numbers.iter().for_each(|&one| first[one as usize] = numbers[0]);
        }
        all.push(first);
    }
    all
}

fn colour(text: &str) -> Option<[u8; 3]> {
    let all = u32::from_str_radix(text.split('.').next()?, 16).ok()?;
    Some([(all >> 16) as u8, (all >> 8) as u8, all as u8].map(|part| ((part as u32 * 63 + 127) / 255) as u8))
}

fn dot_of(sign: char) -> Option<u8> {
    match sign {
        OPPOSITE_SIGN => Some(OPPOSITE),
        OWN_SIGN => Some(OWN_COLOUR),
        _ => sign.to_digit(16).map(|one| one as u8),
    }
}

fn pieces(text: &str) -> Result<Vec<Piece>, String> {
    text.lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with("same "))
        .map(|line| {
            let odd = || format!("the list of redone pictures: {}", line.chars().take(60).collect::<String>());
            let parts: Vec<&str> = line.split(' ').collect();
            let number = |which: usize| parts.get(which).and_then(|part| part.parse::<usize>().ok()).ok_or_else(odd);
            let kind = match parts.first() {
                Some(&"picture") => Kind::Picture,
                Some(&"frame") => Kind::Frame,
                Some(&"strip") => Kind::Strip,
                Some(&"shade") => Kind::Shade,
                Some(&"letter") => Kind::Letter,
                Some(&"pointer") => Kind::Pointer,
                Some(&"mark") => Kind::Mark,
                Some(&"sheet") => Kind::Sheet,
                _ => return Err(odd()),
            };
            let more = |name: &str| parts.iter().skip(9).find_map(|part| part.strip_prefix(name));
            let place = |name: &str| more(name).and_then(|part| part.split_once(',')).and_then(|(at, bytes)| Some((at.parse().ok()?, bytes.parse().ok()?)));
            let sums = |part: &str| part.split(',').filter_map(|one| u32::from_str_radix(one, 16).ok()).collect::<Vec<u32>>();
            let four = |part: &str| <[usize; 4]>::try_from(part.split(',').filter_map(|part| part.parse().ok()).collect::<Vec<usize>>()).ok();
            Ok(Piece {
                kind,
                name: parts.get(1).ok_or_else(odd)?.to_string(),
                w: number(2)?,
                h: number(3)?,
                at: number(4)?,
                bytes: number(5)?,
                within: four(parts.get(6).ok_or_else(odd)?),
                colours: parts.get(7).ok_or_else(odd)?.split(',').map(colour).collect(),
                numbers: parts.get(7).ok_or_else(odd)?.split(',').map(number_of).collect(),
                print: parts.get(8).and_then(|part| u64::from_str_radix(part, 16).ok()).ok_or_else(odd)?,
                more: parts.get(9).filter(|part| !part.contains(':')).map_or(Vec::new(), |part| sums(part)),
                low: more("low:").map_or(Vec::new(), sums),
                over: more("over:").and_then(|part| u64::from_str_radix(part, 16).ok()),
                cut: place("cut:"),
                own: place("own:"),
                grains: more("grains:").and_then(four),
                dots: more("dots:").map_or(Vec::new(), |part| part.chars().map(dot_of).collect()),
            })
        })
        .collect()
}

fn dots_of(data: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let error = |e: &dyn std::fmt::Display| format!("the dots of a sheet: {e}");
    let mut reader = png::Decoder::new(data).read_info().map_err(|e| error(&e))?;
    let mut bytes = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut bytes).map_err(|e| error(&e))?;
    let is_plain = frame.color_type == png::ColorType::Grayscale && frame.bit_depth == png::BitDepth::Eight;
    if !is_plain || (frame.width as usize, frame.height as usize) != (w, h) {
        return Err(error(&"they have another form or size than the list says"));
    }
    bytes.truncate(w * h);
    Ok(bytes)
}

impl Art {
    fn new(data: &[u8], w: usize, h: usize, zoom: usize) -> Result<Art, String> {
        let error = |e: &dyn std::fmt::Display| format!("a redone picture: {e}");
        let mut reader = png::Decoder::new(data).read_info().map_err(|e| error(&e))?;
        let mut bytes = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut bytes).map_err(|e| error(&e))?;
        let info = reader.info();
        let (Some(colours), true) = (&info.palette, frame.color_type == png::ColorType::Indexed) else { return Err(error(&"it has no colour table")) };
        if (frame.width as usize, frame.height as usize) != (w * zoom, h * zoom) {
            return Err(error(&"it has another size than the list says"));
        }
        let alpha = info.trns.as_deref().unwrap_or(&[]);
        let mut palette: Vec<u32> = colours.chunks_exact(3).enumerate().map(|(n, c)| u32::from_be_bytes([alpha.get(n).copied().unwrap_or(255), c[0], c[1], c[2]])).collect();
        palette.resize(256, 0xFF00_0000);
        let depth = frame.bit_depth as usize;
        let mut fine = Vec::with_capacity(w * h * zoom * zoom);
        for line in bytes.chunks_exact(frame.line_size).take(h * zoom) {
            if depth == 8 {
                fine.extend_from_slice(&line[..w * zoom]);
            } else {
                fine.extend((0..w * zoom).map(|x| line[x * depth / 8] >> (8 - depth - x * depth % 8) & ((1u16 << depth) - 1) as u8));
            }
        }
        let told = info.uncompressed_latin1_text.iter().find(|one| one.keyword == SHARES).map_or("", |one| &one.text);
        let share = |four: &[u8]| {
            let all = i32::from_str_radix(std::str::from_utf8(four).unwrap_or_default(), 16).unwrap_or_default();
            Share { first: (all >> 12) as u8, other: (all >> 8 & 15) as u8, much: all & WHOLE }
        };
        let inks = told.as_bytes().chunks_exact(4).map(share).collect();
        let clear = palette.iter().any(|colour| colour >> 24 != 255);
        let state = (0..w * h)
            .map(|dot| {
                if !clear {
                    return SOLID;
                }
                let first = (dot / w * w * zoom + dot % w) * zoom;
                let seen = (0..zoom * zoom).map(|n| palette[fine[first + n / zoom * w * zoom + n % zoom] as usize] >> 24);
                let (low, high) = seen.fold((255, 0), |(low, high), alpha| (alpha.min(low), alpha.max(high)));
                if low == 255 { SOLID } else if high == 0 { EMPTY } else { MIXED }
            })
            .collect();
        Ok(Art { w, fine, palette, state, inks })
    }
}

impl Found {
    pub fn dot(&self, w: usize, h: usize, x: usize, y: usize) -> Option<usize> {
        let (x, y) = if self.round { ((x + self.left) % w, y) } else { (x.checked_sub(self.left)? + self.across, y.checked_sub(self.top)? + self.down) };
        (x < w && y < h).then_some(y * w + x)
    }
}

impl Arts {
    pub fn new(folder: &Path, list: &str, pack: &str, zoom: usize) -> Result<Arts, String> {
        let text = String::from_utf8(read(&folder.join(list))?).map_err(|e| format!("{list}: {e}"))?;
        let pieces = Arc::new(pieces(&text)?);
        let mut arts = Arts { zoom, pieces: pieces.clone(), colours: vec![0; 768], same: classes(&text), grained: pieces.iter().any(|piece| piece.grains.is_some()), now: 1, ..Arts::default() };
        for (which, piece) in pieces.iter().enumerate() {
            match (piece.kind, piece.within) {
                (Kind::Pointer, _) => arts.pointers.push(which),
                (Kind::Mark, _) => arts.marks.push(Pointer { piece: which, w: piece.w as i32, h: piece.h as i32 }),
                (Kind::Sheet, _) => {}
                (Kind::Shade | Kind::Letter, _) => drop(arts.shapes.insert((piece.w, piece.h, piece.print), which)),
                (Kind::Picture, None) => {
                    arts.exact.entry((piece.w, piece.h, piece.print)).or_default().push(which);
                    for (row, &sum) in piece.more.iter().enumerate() {
                        arts.cut.entry((piece.w, row + 1, sum)).or_default().push(which);
                    }
                    for (rows, &sum) in piece.low.iter().enumerate() {
                        arts.low.entry((piece.w, rows + 1, sum)).or_default().push(which);
                    }
                    let heights = arts.heights.entry(piece.w).or_default();
                    if !piece.more.is_empty() && !heights.contains(&piece.h) {
                        heights.push(piece.h);
                    }
                }
                (Kind::Picture, Some([wide, high, left, top])) => {
                    arts.exact.entry((piece.w, piece.h, piece.print)).or_default().push(which);
                    let inset = [wide, high, left, top, piece.w, piece.h];
                    if !arts.insets.contains(&inset) {
                        arts.insets.push(inset);
                    }
                }
                _ => arts.whole.push(which),
            }
        }
        let packed = read(&folder.join(pack))?;
        let part = |(at, bytes): (usize, usize)| packed.get(at..at + bytes).ok_or_else(|| format!("{pack}: it is cut short"));
        let sheets = pieces.iter().enumerate().filter_map(|(which, piece)| Some((which, piece, piece.own.filter(|_| piece.kind == Kind::Sheet)?)));
        arts.parts = Parts::new(sheets.map(|(piece, one, own)| Ok(Whole { piece, size: (one.w, one.h), dots: dots_of(part(own)?, one.w, one.h)? })).collect::<Result<_, String>>()?);
        let whole = arts.pieces.iter().map(|piece| (piece.at, piece.bytes, piece.w, piece.h));
        let mut wanted: Vec<(usize, usize, usize, usize)> = whole.chain(arts.pieces.iter().filter_map(|piece| piece.cut.map(|(at, bytes)| (at, bytes, piece.w, piece.h)))).collect();
        wanted.sort_unstable();
        wanted.dedup_by_key(|one| one.0);
        let (next, turn) = (AtomicUsize::new(0), Vec::new);
        let made: Vec<Result<Vec<(usize, Art)>, String>> = std::thread::scope(|scope| {
            let work = || {
                let mut mine = turn();
                while let Some(&(at, bytes, w, h)) = wanted.get(next.fetch_add(1, Ordering::Relaxed)) {
                    mine.push((at, Art::new(part((at, bytes))?, w, h, zoom)?));
                }
                Ok(mine)
            };
            let all: Vec<_> = (0..WORKERS).map(|_| scope.spawn(work)).collect();
            all.into_iter().map(|one| one.join().unwrap_or_else(|_| Err(format!("{pack}: it cannot be read")))).collect()
        });
        arts.arts = Arc::new(made.into_iter().collect::<Result<Vec<_>, String>>()?.into_iter().flatten().collect());
        if arts.arts.values().any(|art| !art.inks.is_empty()) {
            arts.then = vec![[0; 3]; INKS as usize];
            for (number, colour) in arts.pieces.iter().flat_map(|piece| piece.numbers.iter().zip(&piece.colours)) {
                if let (Some(number), Some(colour)) = (number.filter(|number| *number < INKS), colour) {
                    arts.then[number as usize] = *colour;
                }
            }
        }
        Ok(arts)
    }

    pub fn bare(zoom: usize) -> Arts {
        Arts { zoom, colours: vec![0; 768], now: 1, ..Arts::default() }
    }

    pub fn still(&self) -> Arts {
        Arts { zoom: self.zoom, pieces: self.pieces.clone(), arts: self.arts.clone(), shapes: self.shapes.clone(), pointers: self.pointers.clone(), parts: self.parts.still(), ..Arts::default() }
    }

    fn art(&mut self, which: usize) -> Option<&Art> {
        self.arts.get(&self.pieces[which].at)
    }

    fn away(&self, which: usize, order: &[u8], colours: &[u8]) -> f32 {
        let (mut sum, mut many) = (0u32, 0u32);
        for (then, &value) in self.pieces[which].colours.iter().zip(order) {
            if let Some(then) = then {
                many += 3;
                sum += then.iter().zip(&colours[value as usize * 3..]).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>();
            }
        }
        sum as f32 * 4.0 / many.max(1) as f32
    }

    fn holed(&self, which: usize, order: &[u8], key: u8) -> bool {
        let numbers = &self.pieces[which].numbers;
        numbers.contains(&None) && numbers.iter().zip(order).all(|(number, &value)| number.map_or(value == key, |number| number == value && value != key))
    }

    fn best(&self, among: &[usize], order: &[u8], key: Option<u8>, colours: &[u8]) -> Option<usize> {
        let nearest = |among: &mut dyn Iterator<Item = usize>| among.map(|which| (self.away(which, order, colours), which)).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, which)) = key.and_then(|key| nearest(&mut among.iter().copied().filter(|&which| self.holed(which, order, key)))) {
            return Some(which);
        }
        let exact = |which: &&usize| {
            let numbers = &self.pieces[**which].numbers;
            self.same.iter().any(|first| numbers.iter().zip(order).all(|(number, &value)| number.is_some_and(|number| first[number as usize] == first[value as usize])))
        };
        if let Some(&which) = among.iter().find(exact) {
            return Some(which);
        }
        let (away, which) = nearest(&mut among.iter().copied())?;
        (order.len() >= FEW || away < NEAR).then_some(which)
    }

    fn using(&mut self, piece: usize, order: &[u8]) -> Option<u16> {
        let key = (piece, order.to_vec());
        if let Some(&id) = self.ids.get(&key) {
            return Some(id);
        }
        if self.uses.len() >= MOST_USES {
            return None;
        }
        self.art(piece)?;
        let mut then = vec![[0; 3]; 256];
        for (value, colour) in order.iter().zip(&self.pieces[piece].colours) {
            then[*value as usize] = colour.unwrap_or_default();
        }
        let values = order.iter().zip(&self.pieces[piece].colours).filter(|one| one.1.is_some()).map(|one| *one.0).collect();
        let mut inks = OWN;
        for (value, number) in order.iter().zip(&self.pieces[piece].numbers) {
            number.iter().filter(|number| **number < INKS).for_each(|&number| inks[number as usize] = *value);
        }
        self.uses.push(Use { piece, then, values, tints: Vec::new(), stamp: 0, turned: false, inks, palette: Vec::new(), sheet: self.parts.of(piece), tinted: false });
        let id = (self.uses.len() - 1) as u16;
        self.ids.insert(key, id);
        Some(id)
    }

    pub fn find(&mut self, (w, h): (usize, usize), px: &[u8], key: Option<u8>, sum: u64, colours: &[u8]) -> Option<Found> {
        let sum = step(sum, key.map_or(HOLE, u16::from));
        if let Some(found) = self.known.get(&sum) {
            return *found;
        }
        let found = self.search(w, h, px, key, colours);
        if self.known.len() > MOST_KNOWN {
            self.known.clear();
        }
        self.known.insert(sum, found);
        found
    }

    pub fn part(&mut self, to: (i32, i32), size: (usize, usize), px: &[u8], sum: u64) -> Option<Found> {
        let part = self.parts.find(to, size, px, sum)?;
        let using = self.whole_sheet(part.piece)?;
        Some(Found { using, left: 0, top: 0, across: part.x, down: part.y, round: false })
    }

    pub fn sheets(&self) -> Arc<Vec<Whole>> {
        self.parts.all.clone()
    }

    pub fn is_sheet(&self, using: u16) -> bool {
        self.uses[using as usize].sheet.is_some()
    }

    pub fn whole_sheet(&mut self, piece: usize) -> Option<u16> {
        let order: Vec<u8> = self.pieces[piece].numbers.iter().flatten().copied().collect();
        self.using(piece, &order)
    }

    pub fn own(&self, using: u16) -> Option<(Arc<Vec<Whole>>, usize)> {
        Some((self.parts.all.clone(), self.parts.of(self.uses[using as usize].piece)?))
    }

    fn search(&mut self, w: usize, h: usize, px: &[u8], key: Option<u8>, colours: &[u8]) -> Option<Found> {
        if let Some(found) = self.seek(w, h, px, key, colours) {
            return Some(found);
        }
        let mut met = [false; 256];
        px.iter().for_each(|&value| met[value as usize] = true);
        let values: Vec<u8> = (0..=255).filter(|&value| met[value as usize]).collect();
        for first in self.same.clone() {
            if values.iter().all(|&value| first[value as usize] == value) {
                continue;
            }
            let merged: Vec<u8> = px.iter().map(|&value| first[value as usize]).collect();
            let Some(found) = self.seek(w, h, &merged, key, colours) else { continue };
            let one = &mut self.uses[found.using as usize];
            for &value in &values {
                let alike = first[value as usize];
                if alike != value && one.values.contains(&alike) && !one.values.contains(&value) {
                    one.then[value as usize] = one.then[alike as usize];
                    one.values.push(value);
                }
            }
            one.stamp = 0;
            return Some(found);
        }
        None
    }

    fn seek(&mut self, w: usize, h: usize, px: &[u8], key: Option<u8>, colours: &[u8]) -> Option<Found> {
        let (labels, order) = labelled(px.iter().map(|&value| Some(value)));
        let at = |using: u16| Found { using, left: 0, top: 0, across: 0, down: 0, round: false };
        if let Some(among) = self.exact.get(&(w, h, print(w, h, &labels))) {
            let whole: Vec<usize> = among.iter().copied().filter(|&which| self.pieces[which].within.is_none()).collect();
            if let Some(piece) = self.best(&whole, &order, key, colours) {
                return self.using(piece, &order).map(at);
            }
        }
        for high in self.heights.get(&w).cloned().unwrap_or_default() {
            let sum = labels.iter().fold(seed(w, high), |sum, &label| step(sum, label)) as u32;
            if let Some(piece) = self.cut.get(&(w, h, sum)).and_then(|among| self.best(among, &order, key, colours)) {
                return self.using(piece, &order).map(at);
            }
        }
        if let Some(piece) = self.low.get(&(w, h, print(w, h, &labels) as u32)).and_then(|among| self.best(among, &order, key, colours)) {
            let down = self.pieces[piece].h - h;
            return self.using(piece, &order).map(|using| Found { down, ..at(using) });
        }
        for [wide, high, left, top, iw, ih] in self.insets.clone() {
            if (wide, high) != (w, h) {
                continue;
            }
            let inner = (0..iw * ih).map(|n| Some(px[(top + n / iw) * w + left + n % iw]));
            let (labels, order) = labelled(inner);
            let among: Vec<usize> = self.exact.get(&(iw, ih, print(iw, ih, &labels))).map_or(Vec::new(), |all| all.iter().copied().filter(|&which| self.pieces[which].within == Some([wide, high, left, top])).collect());
            if let Some(piece) = self.best(&among, &order, key, colours) {
                return self.using(piece, &order).map(|using| Found { using, left, top, across: 0, down: 0, round: false });
            }
        }
        for which in self.whole.clone() {
            let piece = &self.pieces[which];
            let (kind, wide, high, sum) = (piece.kind, piece.w, piece.h, piece.print);
            if kind == Kind::Frame && (wide, high) == (w, h) {
                let state = &self.art(which)?.state;
                let (labels, order) = labelled(px.iter().zip(state).map(|(&value, &state)| (state != EMPTY).then_some(value)));
                if print(w, h, &labels) == sum {
                    return self.using(which, &order).map(at);
                }
            }
            if kind == Kind::Strip && high == h && w <= wide {
                if let Some(left) = turn(&self.pieces[which].more, w, h, px) {
                    let mut own = order.clone();
                    own.sort_unstable();
                    return self.strip(which, &own, colours).map(|using| Found { using, left, top: 0, across: 0, down: 0, round: true });
                }
            }
        }
        None
    }

    fn strip(&mut self, piece: usize, values: &[u8], colours: &[u8]) -> Option<u16> {
        let key = (piece, Vec::new());
        if let Some(&id) = self.ids.get(&key) {
            let one = &mut self.uses[id as usize];
            for &value in values.iter().filter(|value| !one.values.contains(value)).collect::<Vec<_>>() {
                one.then[value as usize].copy_from_slice(&colours[value as usize * 3..][..3]);
                one.values.push(value);
            }
            one.stamp = 0;
            return Some(id);
        }
        let id = self.using(piece, &[])?;
        self.ids.insert(key, id);
        self.strip(piece, values, colours)
    }

    fn shape(&self, kind: Kind, (w, h): (usize, usize), bits: &[u8]) -> Option<usize> {
        if self.shapes.is_empty() {
            return None;
        }
        let (labels, _) = labelled(bits.iter().map(|&bit| Some((bit != 0) as u8)));
        self.shapes.get(&(w, h, print(w, h, &labels))).copied().filter(|&which| self.pieces[which].kind == kind)
    }

    pub fn shade(&mut self, size: (usize, usize), bits: &[u8], color: u8) -> Option<Found> {
        let piece = self.shape(Kind::Shade, size, bits)?;
        self.using(piece, &[color]).map(|using| Found { using, left: 0, top: 0, across: 0, down: 0, round: false })
    }

    pub fn letter(&self, size: (usize, usize), bits: &[u8]) -> Option<Vec<u8>> {
        let art = self.arts.get(&self.pieces[self.shape(Kind::Letter, size, bits)?].at)?;
        Some(art.fine.iter().map(|&index| (art.palette[index as usize] >> 24) as u8).collect())
    }

    pub fn is_shade(&self, using: u16) -> bool {
        self.pieces[self.uses[using as usize].piece].kind == Kind::Shade
    }

    pub fn follow(&mut self, colours: &[u8]) -> bool {
        self.colours.copy_from_slice(colours);
        self.now = self.now.wrapping_add(1).max(1);
        let sum = |all: &[u8]| all.iter().map(|&part| part as i32).sum::<i32>();
        let pairs = self.then.iter().zip(colours.chunks_exact(3));
        let mut parts: Vec<i32> = pairs.filter(|(then, _)| sum(&then[..]) > DARK).map(|(then, now)| sum(now) * WHOLE / sum(&then[..])).collect();
        parts.sort_unstable();
        let light = parts.get(parts.len() / 2).map_or(WHOLE, |&part| part.min(WHOLE));
        std::mem::replace(&mut self.light, light) != light
    }

    pub fn ready(&mut self, using: u16) {
        let one = &mut self.uses[using as usize];
        if one.stamp != self.now {
            one.stamp = self.now;
            let piece = &self.pieces[one.piece];
            match self.arts.get(&piece.at).filter(|art| !art.inks.is_empty()) {
                Some(art) => one.mix(art, piece, &self.colours, self.light),
                None => one.follow(&self.colours),
            }
        }
    }

    pub fn size(&self, using: u16) -> (usize, usize) {
        let piece = &self.pieces[self.uses[using as usize].piece];
        (piece.w, piece.h)
    }

    pub fn name(&self, using: u16) -> &str {
        &self.pieces[self.uses[using as usize].piece].name
    }

    pub fn identity(&self, using: u16) -> (usize, bool, [u8; INKS as usize], Vec<u8>) {
        let one = &self.uses[using as usize];
        let mut values = one.values.clone();
        values.sort_unstable();
        (one.piece, one.turned, one.inks, values.into_iter().flat_map(|value| [[value; 3], one.then[value as usize]].concat()).collect())
    }

    pub fn listed(&self) -> impl Iterator<Item = Listed<'_>> {
        let known = |piece: &&Piece| piece.within.is_none() && matches!(piece.kind, Kind::Picture | Kind::Shade);
        self.pieces.iter().enumerate().filter(move |one| known(&one.1)).map(|(which, piece)| Listed { which, name: &piece.name, size: (piece.w, piece.h), numbers: &piece.numbers, print: piece.print, over: piece.over, is_shade: piece.kind == Kind::Shade, is_cut: piece.cut.is_some() })
    }

    pub fn is_inked(&self, which: usize, these: impl Fn(usize) -> bool) -> bool {
        let (mut sums, mut many) = ([0f32; 2], [0f32; 2]);
        for (n, &state) in self.arts[&self.pieces[which].at].state.iter().enumerate() {
            let side = these(n) as usize;
            (sums[side], many[side]) = (sums[side] + state as f32, many[side] + 1.0);
        }
        sums[1] * many[0] > sums[0] * many[1]
    }

    pub fn letter_of(&self, w: usize, h: usize, sum: u64) -> Option<usize> {
        self.shapes.get(&(w, h, sum)).copied().filter(|&which| self.pieces[which].kind == Kind::Letter)
    }

    pub fn letter_sizes(&self) -> Vec<(usize, usize)> {
        let mut sizes: Vec<(usize, usize)> = self.pieces.iter().filter(|piece| piece.kind == Kind::Letter).map(|piece| (piece.w, piece.h)).collect();
        sizes.sort_unstable();
        sizes.dedup();
        sizes
    }

    pub fn all_pointers(&self) -> Vec<Pointer> {
        self.pointers.iter().map(|&piece| Pointer { piece, w: self.pieces[piece].w as i32, h: self.pieces[piece].h as i32 }).collect()
    }

    pub fn many(&self) -> usize {
        self.pieces.len()
    }

    fn drawn(&self, using: u16) -> (&Use, &Piece, &Art) {
        let one = &self.uses[using as usize];
        let piece = &self.pieces[one.piece];
        (one, piece, &self.arts[&piece.at])
    }

    pub fn state(&self, using: u16, dot: usize) -> u8 {
        let (_, piece, art) = self.drawn(using);
        match (art.state[dot], piece.cut.map(|(at, _)| self.arts[&at].state[dot])) {
            (EMPTY, _) | (_, Some(EMPTY)) => EMPTY,
            (own, None | Some(SOLID)) => own,
            _ => MIXED,
        }
    }

    pub fn shaded(&self, shade: u16, picture: u16) -> bool {
        let piece = |using: u16| &self.pieces[self.uses[using as usize].piece];
        piece(shade).kind == Kind::Shade && piece(picture).over == Some(piece(shade).print)
    }

    pub fn uses(&self, using: u16, other: &[bool; 256]) -> bool {
        self.uses[using as usize].values.iter().any(|&value| other[value as usize])
    }

    pub fn moved(&mut self, using: u16, map: &[u8]) -> u16 {
        let one = &self.uses[using as usize];
        let turns = (0..INKS).all(|value| map[value as usize] == INKS - 1 - value);
        let (piece, turned, mut then) = (one.piece, one.turned ^ turns, vec![[0; 3]; 256]);
        let inks = one.inks.map(|value| map[value as usize]);
        let mut values: Vec<u8> = Vec::new();
        for &value in &one.values {
            let new = map[value as usize];
            then[new as usize] = one.then[value as usize].map(|part| if turns { TOP as u8 - part } else { part });
            if !values.contains(&new) {
                values.push(new);
            }
        }
        if values == one.values && then == one.then && inks == one.inks && !turns {
            return using;
        }
        let key = (piece, values.iter().chain(&[0]).copied().chain(values.iter().flat_map(|&value| then[value as usize])).chain(turned.then_some(1)).chain(inks.into_iter().filter(|_| inks != one.inks)).collect::<Vec<u8>>());
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        if self.uses.len() >= MOST_USES {
            return using;
        }
        self.uses.push(Use { piece, then, values, tints: Vec::new(), stamp: 0, turned, inks, palette: Vec::new(), sheet: self.parts.of(piece), tinted: false });
        self.ids.insert(key, (self.uses.len() - 1) as u16);
        (self.uses.len() - 1) as u16
    }

    pub fn keep(&self, to: &mut Put) {
        to.number(self.uses.len() as u64);
        let mut keys: Vec<Vec<(usize, &[u8])>> = vec![Vec::new(); self.uses.len()];
        self.ids.iter().for_each(|((piece, key), &id)| keys[id as usize].push((*piece, key)));
        for (one, keys) in self.uses.iter().zip(&mut keys) {
            let piece = &self.pieces[one.piece];
            to.text(&piece.name);
            to.number(piece.print);
            to.bytes(&one.values);
            to.bytes(&one.values.iter().flat_map(|&value| one.then[value as usize]).collect::<Vec<u8>>());
            to.number(one.turned);
            to.bytes(&one.inks);
            keys.sort_unstable();
            to.number(keys.len() as u64);
            keys.iter().for_each(|(_, key)| to.bytes(key));
        }
    }

    pub fn restore(&mut self, from: &mut Take, turns: bool) -> Result<Vec<Option<u16>>, String> {
        self.uses.clear();
        self.ids.clear();
        self.known.clear();
        let many: usize = from.small()?;
        let mut new = Vec::new();
        for _ in 0..many {
            let (name, print) = (from.text()?, from.number()?);
            let (values, colours) = (from.bytes()?.to_vec(), from.bytes()?);
            let mut then = vec![[0; 3]; 256];
            values.iter().zip(colours.chunks_exact(3)).for_each(|(&value, colour)| then[value as usize].copy_from_slice(colour));
            let turned = turns && from.flag()?;
            let inks = if turns { from.bytes()?.try_into().unwrap_or(OWN) } else { OWN };
            let keys: Vec<Vec<u8>> = (0..from.number()?).map(|_| from.bytes().map(<[u8]>::to_vec)).collect::<Result<_, _>>()?;
            let piece = self.pieces.iter().position(|piece| piece.print == print && piece.name == name);
            new.push(piece.map(|piece| {
                let id = self.uses.len() as u16;
                self.uses.push(Use { piece, then, values, tints: Vec::new(), stamp: 0, turned, inks, palette: Vec::new(), sheet: self.parts.of(piece), tinted: false });
                keys.into_iter().for_each(|key| {
                    self.ids.insert((piece, key), id);
                });
                id
            }));
        }
        let colours = self.colours.clone();
        self.follow(&colours);
        Ok(new)
    }

    fn soft(&self, one: &Use, dot: usize) -> Option<Soft> {
        let whole = &self.parts.all[one.sheet.filter(|_| one.tinted)?];
        let (wide, high) = whole.size;
        let around = |x: usize, y: usize| &one.tints[whole.dots[((dot / wide + y).clamp(1, high) - 1) * wide + (dot % wide + x).clamp(1, wide) - 1] as usize];
        let nine: [&Tint; 9] = std::array::from_fn(|n| around(n % 3, n / 3));
        if nine.iter().all(|tint| tint.none) {
            return None;
        }
        let corners = [0, 1, 3, 4].map(|first| std::array::from_fn(|n| [0, 1, 3, 4].map(|next| if n < 3 { nine[first + next].times[n] } else { nine[first + next].plus[n - 3] }).iter().sum()));
        Some(Soft { corners })
    }

    pub fn paint<const Z: usize>(&self, out: &mut [u32], wide: usize, (using, dot): (u16, usize), value: u8, set: impl Fn(u32, u32) -> u32) {
        let (one, piece, art) = self.drawn(using);
        let soft = self.soft(one, dot);
        let mixed = !art.inks.is_empty();
        let palette = if mixed { &one.palette } else { &art.palette };
        let tint = if mixed { NONE } else { one.tints[value as usize] };
        let cut = piece.cut.map(|(at, _)| &self.arts[&at]);
        let across = art.w * Z;
        let first = (dot / art.w * across + dot % art.w) * Z;
        for row in 0..Z {
            let from = first + row * across;
            let line = out[row * wide..][..Z].iter_mut();
            if let Some(soft) = &soft {
                let fine = &art.fine[from..from + Z];
                line.zip(fine).enumerate().for_each(|(n, (to, &index))| *to = set(*to, soft.on::<Z>((n, row), palette[index as usize])));
                continue;
            }
            if tint.none && (mixed || !one.turned) && cut.is_none() {
                line.zip(&art.fine[from..from + Z]).for_each(|(to, &index)| *to = set(*to, palette[index as usize]));
                continue;
            }
            for (n, to) in line.enumerate() {
                let mut colour = palette[art.fine[from + n] as usize];
                if one.turned && !mixed {
                    colour ^= 0xFF_FFFF;
                }
                if !tint.none {
                    colour = tint.on(colour);
                }
                if let Some(cut) = cut {
                    let left = (colour >> 24) * (cut.palette[cut.fine[from + n] as usize] >> 24) / 255;
                    colour = colour & 0xFF_FFFF | left << 24;
                }
                *to = set(*to, colour);
            }
        }
    }

    pub fn pointer(&self, odd: [usize; 4], fits: impl Fn(&Pointer, i32, i32) -> bool) -> Option<(Pointer, i32, i32)> {
        let [left, top, right, bottom] = odd.map(|one| one as i32);
        self.pointers.iter().find_map(|&piece| {
            let one = &self.pieces[piece];
            let (w, h) = (one.w as i32, one.h as i32);
            let pointer = Pointer { piece, w, h };
            let mut places = (bottom - h..=top).flat_map(|y| (right - w..=left).map(move |x| (x, y)));
            places.find(|&(x, y)| fits(&pointer, x, y)).map(|(x, y)| (pointer, x, y))
        })
    }

    pub fn dots(&self, pointer: &Pointer) -> &[Option<u8>] {
        &self.pieces[pointer.piece].dots
    }

    pub fn point<const Z: usize>(&self, pointer: &Pointer, dot: usize, out: &mut [u32], wide: usize, inks: Option<[u32; 2]>) {
        let art = &self.arts[&self.pieces[pointer.piece].at];
        let across = art.w * Z;
        let first = (dot / art.w * across + dot % art.w) * Z;
        for row in 0..Z {
            let fine = &art.fine[first + row * across..][..Z];
            out[row * wide..][..Z].iter_mut().zip(fine).for_each(|(to, &index)| {
                let colour = art.palette[index as usize];
                let shown = inks.map_or(colour, |[dark, light]| mix(dark, light, colour & 255));
                *to = mix(*to, shown, colour >> 24);
            });
        }
    }

    pub fn points(&self) -> bool {
        !self.pointers.is_empty()
    }

    pub fn marks(&self) -> Vec<Pointer> {
        self.marks.clone()
    }

    pub fn has_grains(&self) -> bool {
        self.grained
    }

    pub fn is_grained(&self, (using, dot): (u16, usize)) -> bool {
        let piece = &self.pieces[self.uses[using as usize].piece];
        let (x, y) = (dot % piece.w, dot / piece.w);
        piece.grains.is_some_and(|[left, top, w, h]| (left..left + w).contains(&x) && (top..top + h).contains(&y))
    }

    pub fn has_marks(&self) -> bool {
        !self.marks.is_empty()
    }

    pub fn parts_of_mark(&self, mark: &Pointer, dot: usize) -> [Vec<u8>; 2] {
        let art = &self.arts[&self.pieces[mark.piece].at];
        let across = art.w * self.zoom;
        let first = (dot / art.w * across + dot % art.w) * self.zoom;
        let colours: Vec<u32> = (0..self.zoom * self.zoom).map(|n| art.palette[art.fine[first + n / self.zoom * across + n % self.zoom] as usize]).collect();
        [colours.iter().map(|colour| (colour >> 24) as u8).collect(), colours.iter().map(|colour| ((colour >> 24) * (colour & 255) / 255) as u8).collect()]
    }
}

impl Soft {
    fn on<const Z: usize>(&self, (x, y): (usize, usize), colour: u32) -> u32 {
        let (across, down) = ((2 * x + 1) as u32, (2 * y + 1) as u32);
        let (left, up) = (2 * Z as u32 - across, 2 * Z as u32 - down);
        let [one, two, three, four] = &self.corners;
        let sum = |n: usize| (one[n] * left + two[n] * across) * up + (three[n] * left + four[n] * across) * down;
        let part = |which: usize, shift: u32| ((colour >> shift & 255) * sum(which) + sum(which + 3)) / (256 * 16 * (Z * Z) as u32) << shift;
        colour & 0xFF00_0000 | part(0, 16) | part(1, 8) | part(2, 0)
    }
}

fn turn(columns: &[u32], w: usize, h: usize, px: &[u8]) -> Option<usize> {
    let sums: Vec<u32> = (0..w)
        .map(|x| {
            let (labels, _) = labelled((0..h).map(|y| Some(px[y * w + x])));
            print(1, h, &labels) as u32
        })
        .collect();
    let round = columns.len();
    (0..round).find(|&left| sums.iter().enumerate().all(|(x, sum)| columns[(left + x) % round] == *sum))
}

impl Use {
    fn mix(&mut self, art: &Art, piece: &Piece, colours: &[u8], light: i32) {
        let full = |part: u8| ((part & 63) << 2 | (part & 63) >> 4) as i32;
        let (mut before, mut after) = ([[0; 3]; INKS as usize], [[0; 3]; INKS as usize]);
        for number in 0..INKS as usize {
            let label = piece.numbers.iter().position(|one| *one == Some(number as u8));
            let then = label.and_then(|label| piece.colours[label]).unwrap_or_default().map(full);
            before[number] = if self.turned { then.map(|part| WHOLE - part) } else { then };
            after[number] = [0, 1, 2].map(|part| full(colours[self.inks[number] as usize * 3 + part]));
        }
        let shift = |colour: u32, share: &Share| {
            let colour = if self.turned { colour ^ 0xFF_FFFF } else { colour };
            let part = |which: usize, down: u32| {
                let mixed = |of: &[[i32; 3]]| of[share.first as usize][which] * share.much + of[share.other as usize][which] * (WHOLE - share.much);
                let over = (colour >> down & 255) as i32 * WHOLE - mixed(&before);
                (((mixed(&after) + over * light / WHOLE) / WHOLE).clamp(0, WHOLE) as u32) << down
            };
            colour & 0xFF00_0000 | part(0, 16) | part(1, 8) | part(2, 0)
        };
        self.palette = art.palette.iter().enumerate().map(|(n, &colour)| art.inks.get(n).map_or(colour, |share| shift(colour, share))).collect();
        self.tints.resize(256, NONE);
    }

    fn follow(&mut self, colours: &[u8]) {
        self.tints.clear();
        self.tints.resize(256, NONE);
        self.tinted = false;
        let now = |value: u8| [0, 1, 2].map(|part| colours[value as usize * 3 + part]);
        if self.values.iter().all(|&value| self.then[value as usize] == now(value)) {
            return;
        }
        let mean = |of: &dyn Fn(u8) -> [u8; 3]| [0, 1, 2].map(|part| self.values.iter().map(|&value| of(value)[part] as f32).sum::<f32>() / self.values.len() as f32);
        let (before, after) = (mean(&|value| self.then[value as usize]), mean(&now));
        let light = |all: [f32; 3]| all.iter().sum::<f32>() / 3.0;
        for &value in &self.values {
            let (then, now) = (self.then[value as usize], now(value));
            let mut tint = NONE;
            for part in 0..3 {
                let smooth = |one: u8, mean: [f32; 3]| (one as f32 + ALL_ROUND * mean[part] + LIGHT * light(mean)) / (1.0 + ALL_ROUND + LIGHT);
                let (from, to) = (smooth(then[part], before), smooth(now[part], after));
                if (from - to).abs() < 0.2 {
                    continue;
                }
                let times = if to <= from { to / from.max(0.01) } else { (TOP - to) / (TOP - from).max(0.01) };
                tint.times[part] = (times * 256.0).round().clamp(0.0, 256.0) as u32;
                tint.plus[part] = if to <= from { 0 } else { 255 * (256 - tint.times[part]) };
                tint.none = false;
            }
            self.tinted |= !tint.none;
            self.tints[value as usize] = tint;
        }
    }
}
