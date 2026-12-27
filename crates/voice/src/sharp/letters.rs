use super::smooth::twice;
use game::read;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use toml::Table;

pub const NOTHING: u32 = 0;
pub const FULL: u32 = 1;
const ACROSS: usize = 16;
const FIRST: i32 = 32;
const WIDER: f32 = 1.14;
const NARROWER: f32 = 0.78;
const LARGE: i32 = 64;

struct Sheet {
    wide: usize,
    cell: (usize, usize),
    base: f32,
    capital: f32,
    px: Vec<u8>,
}

struct Cell {
    size: (i32, i32),
    first: i32,
    rows: (i32, i32),
    drawn: String,
    capitals: bool,
    crisp: bool,
}

#[derive(Default)]
pub struct Covers {
    parts: usize,
    all: Vec<u8>,
    ids: HashMap<Box<[u8]>, u32>,
}

#[derive(Clone)]
pub struct Shape {
    pub covers: Arc<Vec<u32>>,
    pub lettered: bool,
}

#[derive(Default)]
pub struct Letters {
    zoom: usize,
    sheet: Option<Sheet>,
    cells: Vec<Cell>,
    made: HashMap<(i32, i32, i32, u64), Shape>,
    pub covers: Covers,
}

impl Covers {
    fn new(zoom: usize) -> Covers {
        let mut covers = Covers { parts: zoom * zoom, ..Covers::default() };
        [0, 255].into_iter().for_each(|much| drop(covers.id(&vec![much; zoom * zoom])));
        covers
    }

    pub fn id(&mut self, cover: &[u8]) -> u32 {
        if let Some(&id) = self.ids.get(cover) {
            return id;
        }
        let id = self.ids.len() as u32;
        self.all.extend_from_slice(cover);
        self.ids.insert(cover.into(), id);
        id
    }

    pub fn all(&self) -> &[u8] {
        &self.all
    }

    pub fn get(&self, id: u32) -> &[u8] {
        &self.all[id as usize * self.parts..][..self.parts]
    }
}

fn number(table: &Table, name: &str) -> Result<i64, String> {
    table.get(name).and_then(|value| value.as_integer()).ok_or_else(|| format!("sharp picture: {name} is missing"))
}

fn pair(table: &Table, name: &str) -> Result<(i32, i32), String> {
    let list = table.get(name).and_then(|value| value.as_array()).ok_or_else(|| format!("sharp picture: {name} is missing"))?;
    let numbers: Vec<i32> = list.iter().filter_map(|one| Some(one.as_integer()? as i32)).collect();
    <[i32; 2]>::try_from(numbers).map(|[a, b]| (a, b)).map_err(|_| format!("sharp picture: {name} needs two numbers"))
}

impl Sheet {
    fn new(folder: &Path, told: &Table) -> Result<Sheet, String> {
        let name = told.get("sheet").and_then(|name| name.as_str()).ok_or("sharp picture: sheet is missing")?;
        let data = read(&folder.join(name))?;
        let mut decoder = png::Decoder::new(&data[..]);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|e| format!("{name}: {e}"))?;
        let mut bytes = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut bytes).map_err(|e| format!("{name}: {e}"))?;
        let step = info.color_type.samples();
        let (wide, high) = pair(told, "cell")?;
        Ok(Sheet {
            wide: info.width as usize,
            cell: (wide as usize, high as usize),
            base: number(told, "base")? as f32,
            capital: number(told, "capital")? as f32,
            px: bytes[..info.buffer_size()].iter().step_by(step).copied().collect(),
        })
    }

    fn at(&self, letter: usize, x: usize, y: usize) -> f32 {
        let (wide, high) = self.cell;
        if x >= wide || y >= high { 0.0 } else { self.px[(letter / ACROSS * high + y) * self.wide + letter % ACROSS * wide + x] as f32 }
    }

    fn ink(&self, letter: usize) -> Option<(f32, f32)> {
        let (wide, high) = self.cell;
        let filled = |x: &usize| (0..high).any(|y| self.at(letter, *x, y) > 0.0);
        Some(((0..wide).find(filled)? as f32, (0..wide).rev().find(filled)? as f32 + 1.0))
    }

    fn mean(&self, letter: usize, x: (f32, f32), y: (f32, f32)) -> f32 {
        let part = |(from, to): (f32, f32), at: usize| (to.min(at as f32 + 1.0) - from.max(at as f32)).max(0.0);
        let mut sum = 0.0;
        for row in y.0.max(0.0) as usize..y.1.max(0.0).ceil() as usize {
            for column in x.0.max(0.0) as usize..x.1.max(0.0).ceil() as usize {
                sum += self.at(letter, column, row) * part(x, column) * part(y, row);
            }
        }
        sum / ((x.1 - x.0) * (y.1 - y.0)).max(0.001)
    }
}

fn rounded(w: usize, h: usize, bits: &[u8], zoom: usize) -> Vec<u8> {
    let mut large: Vec<u8> = bits.iter().map(|&bit| if bit != 0 { 255 } else { 0 }).collect();
    let mut side = 1;
    while side <= zoom {
        large = twice(&large, w * side, h * side);
        side *= 2;
    }
    let row = w * side;
    (0..w * h * zoom * zoom)
        .map(|at| {
            let from = at / (w * zoom) * 2 * row + at % (w * zoom) * 2;
            ([from, from + 1, from + row, from + row + 1].iter().map(|&at| large[at] as u32).sum::<u32>() / 4) as u8
        })
        .collect()
}

impl Letters {
    pub fn new(folder: &Path, told: &Table, zoom: usize) -> Result<Letters, String> {
        let covers = Covers::new(zoom);
        let Some(letters) = told.get("letters").and_then(|letters| letters.as_table()) else { return Ok(Letters { zoom, covers, ..Letters::default() }) };
        let sheet = Some(Sheet::new(folder, letters)?);
        let mut cells = Vec::new();
        for one in told.get("cell").and_then(|cells| cells.as_array()).into_iter().flatten().filter_map(|cell| cell.as_table()) {
            cells.push(Cell {
                size: pair(one, "size")?,
                first: number(one, "first").unwrap_or_default() as i32,
                rows: pair(one, "rows").unwrap_or_default(),
                drawn: one.get("as drawn").and_then(|text| text.as_str()).unwrap_or_default().to_string(),
                capitals: one.get("capitals").and_then(|only| only.as_bool()).unwrap_or(false),
                crisp: one.get("crisp").and_then(|only| only.as_bool()).unwrap_or(false),
            });
        }
        Ok(Letters { zoom, sheet, cells, covers, ..Letters::default() })
    }

    pub fn shape(&mut self, (w, h): (i32, i32), bits: &[u8], code: Option<i32>, redone: impl Fn() -> Option<Vec<u8>>) -> Shape {
        let packed = if w * h <= LARGE { bits.iter().fold(1, |sum: u64, &bit| sum << 1 | (bit != 0) as u64) } else { super::art::quick(w as usize, h as usize, bits) };
        let key = (w, h, code.unwrap_or(-1), packed);
        if let Some(shape) = self.made.get(&key) {
            return shape.clone();
        }
        let written = redone().or_else(|| self.written((w, h), bits, code?));
        let lettered = written.is_some();
        let covers = if written.is_none() && self.cells.iter().any(|cell| cell.size == (w, h) && cell.crisp) {
            bits.iter().map(|&bit| if bit != 0 { FULL } else { NOTHING }).collect()
        } else {
            let fine = written.unwrap_or_else(|| rounded(w as usize, h as usize, bits, self.zoom));
            self.blocks(w as usize, h as usize, &fine)
        };
        let shape = Shape { covers: Arc::new(covers), lettered };
        self.made.insert(key, shape.clone());
        shape
    }

    pub fn blocks(&mut self, w: usize, h: usize, fine: &[u8]) -> Vec<u32> {
        let zoom = self.zoom;
        let mut cover = vec![0; zoom * zoom];
        (0..w * h)
            .map(|dot| {
                for (row, line) in cover.chunks_exact_mut(zoom).enumerate() {
                    line.copy_from_slice(&fine[((dot / w * zoom + row) * w + dot % w) * zoom..][..zoom]);
                }
                self.covers.id(&cover)
            })
            .collect()
    }

    fn written(&self, (w, h): (i32, i32), bits: &[u8], code: i32) -> Option<Vec<u8>> {
        let sheet = self.sheet.as_ref()?;
        let cell = self.cells.iter().find(|cell| cell.size == (w, h) && !cell.crisp)?;
        let mut letter = u8::try_from(code + cell.first).ok().filter(|letter| (33..127).contains(letter))? as char;
        if cell.drawn.contains(letter) {
            return None;
        }
        if cell.capitals {
            letter = letter.to_ascii_uppercase();
        }
        let filled = |column: &i32| (0..h).any(|row| bits[(row * w + column) as usize] != 0);
        let (from, to) = ((0..w).find(filled)?, (0..w).rev().find(filled)? + 1);
        let number = (letter as i32 - FIRST) as usize;
        let (left, right) = sheet.ink(number)?;
        let zoom = self.zoom as f32;
        let down = (cell.rows.1 - cell.rows.0) as f32 * zoom / sheet.capital;
        let base = cell.rows.1 as f32 * zoom;
        let below = (h as f32 * zoom - base) / (sheet.cell.1 as f32 - sheet.base);
        let natural = (right - left) * down;
        let room = (to - from) as f32 * zoom;
        let wide = room.clamp(natural * NARROWER, natural * WIDER).min(room + 1.0);
        let start = from as f32 * zoom + (room - wide) / 2.0;
        let across = wide / (right - left);
        let row = |y: f32| sheet.base + if y <= base { (y - base) / down } else { (y - base) / below.min(down) };
        let column = |x: f32| left + (x - start) / across;
        let mut fine = Vec::with_capacity((w * h) as usize * self.zoom * self.zoom);
        for y in 0..h as usize * self.zoom {
            for x in 0..w as usize * self.zoom {
                let (x, y) = (x as f32, y as f32);
                fine.push(sheet.mean(number, (column(x), column(x + 1.0)), (row(y), row(y + 1.0))).round().clamp(0.0, 255.0) as u8);
            }
        }
        Some(fine)
    }
}

pub fn mix(under: u32, over: u32, much: u32) -> u32 {
    let much = much + (much >> 7);
    let two = |mask: u32| ((under & mask) as u64 * (256 - much) as u64 + (over & mask) as u64 * much as u64) >> 8;
    0xFF00_0000 | (two(0xFF_00FF) as u32 & 0xFF_00FF) | (two(0xFF00) as u32 & 0xFF00)
}
