use super::{num, record, section, string, strings, Result};
use session::Picture;
use std::path::Path;
use toml::{Table, Value};

pub fn shot(pic: &Picture, path: &Path) -> Result<()> {
    let mut buf = vec![];
    let mut encoder = png::Encoder::new(&mut buf, pic.width as u32, pic.height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels = pic
        .pixels
        .iter()
        .flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8])
        .collect::<Vec<_>>();
    encoder
        .write_header()
        .map_err(|e| e.to_string())?
        .write_image_data(&pixels)
        .map_err(|e| e.to_string())?;
    game::write(path, &buf)?;
    println!("{}x{} dots at {}", pic.width, pic.height, path.display());
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Word {
    pub x: usize,
    pub y: usize,
    pub text: String,
}

struct Line<'a> {
    pic: &'a Picture,
    height: usize,
    paper: u32,
    gap: usize,
}

fn position(text: &str) -> Result<(usize, usize, &str)> {
    let mut fields = text.splitn(3, ' ');
    let mut coord = || fields.next().and_then(|v| v.parse().ok()).ok_or("expected x y then text or width");
    Ok((coord()?, coord()?, fields.next().ok_or("missing sample text or line width")?))
}

impl<'a> Line<'a> {
    fn new(pic: &'a Picture, font: &Table) -> Result<Self> {
        let height = num(font, "height")
            .filter(|n| (1..=64).contains(n))
            .ok_or("font height must be 1 to 64")?;
        let (x, y, _) = position(&format!("{} paper", string(font, "paper")))?;
        if x >= pic.width || y >= pic.height || pic.width.checked_mul(pic.height) != Some(pic.pixels.len()) {
            return Err("paper outside picture".into());
        }
        Ok(Self {
            pic,
            height,
            paper: pic.pixels[y * pic.width + x],
            gap: num(font, "gap").unwrap_or(3),
        })
    }

    fn shapes(&self, x: usize, y: usize, width: usize) -> Result<Vec<(usize, usize, String)>> {
        if x >= self.pic.width || width > self.pic.width - x || y >= self.pic.height || self.height > self.pic.height - y {
            return Err(format!("line {x} {y} {width} off picture"));
        }
        let mut glyphs = vec![];
        let mut form = String::new();
        let mut begin = x;
        for i in x..=x + width {
            let bits = if i == x + width {
                0
            } else {
                (0..self.height).fold(0u64, |bits, j| {
                    bits * 2 + u64::from(self.pic.pixels[(y + j) * self.pic.width + i] != self.paper)
                })
            };
            if bits == 0 {
                if !form.is_empty() {
                    glyphs.push((begin, i, std::mem::take(&mut form)))
                }
                begin = i + 1;
            } else {
                if !form.is_empty() {
                    form.push('-')
                }
                form += &format!("{bits:x}");
            }
        }
        Ok(glyphs)
    }

    fn learn(&self, font: &Table) -> Result<Table> {
        let mut glyphs = font.get("glyphs").and_then(Value::as_table).cloned().unwrap_or_default();
        for sample in strings(font, "samples") {
            let (x, y, text) = position(sample)?;
            let shapes = self.shapes(x, y, self.pic.width.saturating_sub(x))?;
            let mut shapes = shapes.into_iter();
            for ch in text.chars().filter(|c| !c.is_whitespace()) {
                let (at, _, form) = shapes.next().ok_or_else(|| format!("ran out of glyphs learning {sample}"))?;
                if let Some(prev) = glyphs.insert(form, ch.to_string().into()) {
                    if prev.as_str() != Some(&ch.to_string()) {
                        return Err(format!("font conflict {prev} and {ch} at {at},{y}"));
                    }
                }
            }
        }
        Ok(glyphs)
    }
}

pub fn words(pic: &Picture, font: &Table) -> Result<Vec<Word>> {
    let line = Line::new(pic, font)?;
    let glyphs = font.get("glyphs").and_then(Value::as_table).ok_or("learn this font first")?;
    let mut words = Vec::<Word>::new();
    for row in strings(font, "rows") {
        let (x, y, width) = position(row)?;
        let mut last = None;
        for (at, end, shape) in line.shapes(x, y, width.parse().map_err(|_| "bad row width")?)? {
            if last.is_none_or(|i| at - i >= line.gap) {
                words.push(Word {
                    x: at,
                    y,
                    text: String::new(),
                })
            }
            words.last_mut().unwrap().text += glyphs.get(&shape).and_then(Value::as_str).unwrap_or("?");
            last = Some(end);
        }
    }
    Ok(words)
}

pub fn scan(pic: &Picture, q: &Table, name: &str, data: &mut Table) -> Result<()> {
    let id = if q.contains_key("font") { string(q, "font") } else { name };
    let mut font = section(data, "font", id).ok_or_else(|| format!("missing [font.{id}]"))?.clone();
    if !font.contains_key("glyphs") || q.get("learn").and_then(Value::as_bool) == Some(true) {
        let glyphs = Line::new(pic, &font)?.learn(&font)?;
        if glyphs.is_empty() {
            return Err("supply font samples".into());
        }
        font.insert("glyphs".into(), glyphs.into());
    }
    let words = words(pic, &font)?;
    let mut total = 0;
    let mut unknown = 0;
    let mut lines = vec![];
    for w in words {
        total += w.text.chars().count();
        unknown += w.text.matches('?').count();
        lines.push(Value::String(format!("{} {} {}", w.x, w.y, w.text)));
    }
    println!("{} of {total} glyphs matched, {} words", total - unknown, lines.len());
    for v in &lines {
        println!("{}", v.as_str().unwrap())
    }
    let mut result = Table::new();
    result.insert("words".into(), lines.into());
    result.insert("matched".into(), ((total - unknown) as i64).into());
    result.insert("total".into(), (total as i64).into());
    record(data, "font", id, font)?;
    record(data, "screen", name, result)
}
