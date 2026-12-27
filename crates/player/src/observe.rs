use crate::{read, write, Result};
use game::Game;
use machine::RAM;
use serde::{Deserialize, Serialize};
use session::{Picture, Place, Session};
use std::collections::BTreeMap;
use std::path::Path;
use toml::{Table, Value};

pub struct Reader {
    fields: BTreeMap<String, (Place, usize)>,
    fonts: Vec<Table>,
    dots: Option<(usize, usize)>,
}

#[derive(Serialize, Deserialize, PartialEq)]
pub struct View {
    pub clock: u64,
    image: String,
    values: BTreeMap<String, i64>,
    text: Vec<String>,
}

pub(crate) fn pixels(width: usize, height: usize, dots: &[u32]) -> u64 {
    let mut sums = [width as u64, height as u64, 0, 0];
    for row in dots.chunks_exact(4) {
        for i in 0..4 {
            sums[i] = sums[i].wrapping_mul(0x100000001b3) ^ row[i] as u64;
        }
    }
    let mut h = 0u64;
    for v in sums
        .into_iter()
        .chain(dots.chunks_exact(4).remainder().iter().map(|&p| p as u64))
    {
        h = h.rotate_left(13).wrapping_add(v).wrapping_mul(0x9e3779b185ebca87);
    }
    h
}

fn raster(p: &Picture) -> Vec<String> {
    if p.width == 0 || p.height == 0 {
        return Vec::new();
    }
    let (dx, dy) = (p.width.div_ceil(80), p.height.div_ceil(26));
    let shades = b" .:-=+*#%@";
    (0..p.height)
        .step_by(dy)
        .map(|y| {
            (0..p.width)
                .step_by(dx)
                .map(|x| {
                    let mut light = 0;
                    let mut count = 0;
                    for row in y..(y + dy).min(p.height) {
                        for col in x..(x + dx).min(p.width) {
                            let v = p.pixels[row * p.width + col];
                            light += 3 * ((v >> 16) & 255) + 6 * ((v >> 8) & 255) + (v & 255);
                            count += 1;
                        }
                    }
                    shades[((light / count) as f64 / 2550.).sqrt().mul_add(9., 0.5) as usize] as char
                })
                .collect()
        })
        .collect()
}

impl Reader {
    pub fn new(game: &Game) -> Result<Self> {
        let mut fields = BTreeMap::new();
        let mut fonts = Vec::new();
        let mut dots = None;
        for file in ["values.toml", "play/values.toml"] {
            let Some(data) = game.data(file)? else { continue };
            if let Some(size) = data.get("picture").and_then(|p| p.get("dots")) {
                let pair: (usize, usize) = size.clone().try_into().map_err(|e| format!("{file}: {e}"))?;
                if pair.0 == 0 || pair.1 == 0 {
                    return Err(format!("{file}: empty picture"));
                }
                dots = Some(pair);
            }
            if let Some(results) = data.get("result").and_then(Value::as_table) {
                for (name, field) in results {
                    let Some(place) = field.get("place").and_then(Value::as_str) else {
                        continue;
                    };
                    let width = field.get("width").and_then(Value::as_integer).unwrap_or(2);
                    if !(1..=4).contains(&width) {
                        return Err(format!("{file}: invalid width for {name}"));
                    }
                    fields.insert(name.clone(), (place.parse()?, width as usize));
                }
            }
            if let Some(all) = data.get("font").and_then(Value::as_table) {
                for f in all.values().filter_map(Value::as_table) {
                    if f.contains_key("glyphs") {
                        fonts.push(f.clone());
                    }
                }
            }
        }
        Ok(Self { fields, fonts, dots })
    }

    pub fn picture(&self, s: &mut Session) -> Picture {
        if let Some((width, height)) = self.dots {
            let (w, h, dots) = s.machine.picture();
            if w >= width && h >= height && w % width == 0 && h % height == 0 {
                let pixels = dots
                    .chunks_exact(w)
                    .step_by(h / height)
                    .flat_map(|row| row.iter().step_by(w / width).copied())
                    .collect();
                return Picture { width, height, pixels };
            }
        }
        s.dots()
    }

    pub(crate) fn number(&self, s: &Session, name: &str) -> Option<i64> {
        self.indexed(s,name,0,false)
    }

    pub(crate) fn indexed(&self, s:&Session,name:&str,offset:usize,indirect:bool)->Option<i64>{
        let (place, width) = self.fields.get(name)?;
        let mut at = s.parts().linear(place)? as usize;
        let ram=s.machine.memory(RAM);
        let width=if indirect {
            at=usize::from(u16::from_le_bytes(ram.get(at..at+2)?.try_into().ok()?))*16;
            1
        } else {*width};
        let bytes = ram.get(at.checked_add(offset)?..)?.get(..width)?;
        Some(bytes.iter().rev().fold(0i64, |n, &b| n * 256 + i64::from(b)))
    }

    fn text(&self, picture: &Picture) -> Vec<String> {
        let mut rows = BTreeMap::<usize, BTreeMap<usize, String>>::new();
        for font in &self.fonts {
            if let Ok(words) = find::words(picture, font) {
                for w in words {
                    rows.entry(w.y).or_default().insert(w.x, w.text);
                }
            }
        }
        rows.into_values()
            .map(|line| line.into_values().collect::<Vec<_>>().join(" "))
            .collect()
    }

    pub fn view(&self, s: &mut Session) -> View {
        let p = self.picture(s);
        View {
            clock: s.clock(),
            image: format!("{:016x}", pixels(p.width, p.height, &p.pixels)),
            values: self
                .fields
                .keys()
                .filter_map(|k| Some((k.clone(), self.number(s, k)?)))
                .collect(),
            text: self.text(&p),
        }
    }

    pub fn fingerprint(&self, s: &Session) -> u64 {
        let (w, h, dots) = s.machine.picture();
        let mut v = pixels(w, h, dots);
        for k in self.fields.keys() {
            v = v.rotate_left(7).wrapping_mul(0x100000001b3) ^ self.number(s, k).unwrap_or(-1) as u64;
        }
        v
    }

    pub fn look(&self, s: &mut Session, last: &Path, path: Option<&Path>) -> Result<()> {
        let p = self.picture(s);
        let scene = self.view(s);
        println!("{} ms, {}x{}, picture {}", scene.clock, p.width, p.height, scene.image);
        for line in raster(&p) {
            println!("|{line}|");
        }
        for line in &scene.text {
            println!("text {line}");
        }
        if scene.text.is_empty() {
            println!("No words recognized");
        }
        for k in self.fields.keys() {
            if let Some(value) = scene.values.get(k) {
                println!("{k} = {value}");
            }
        }
        if last.is_file() {
            let before: View = read(last)?;
            println!("since last look {}", before.diff(&scene));
        }
        if let Some(file) = path {
            game::keep_picture(file, &p)?;
            println!("picture {}", file.display());
        }
        write(last, &scene)
    }

    pub fn validate(&self, expr: &str) -> Result<()> {
        for cond in expr.split(" && ") {
            if let Some(t) = cond.strip_prefix("text ").or_else(|| cond.strip_prefix("not-text ")) {
                if !t.trim().is_empty() {
                    continue;
                }
            }
            let v = cond.split_whitespace().collect::<Vec<_>>();
            if let [k, "=" | "==" | "!=" | "<" | ">" | "<=" | ">=", n] = v.as_slice() {
                if self.fields.contains_key(*k) && n.parse::<i64>().is_ok() {
                    continue;
                }
            }
            return Err(format!(
                "invalid condition {cond:?}, use FIELD OP INTEGER or text WORDS"
            ));
        }
        Ok(())
    }

    pub fn matches(&self, s: &mut Session, expr: &str) -> bool {
        expr.split(" && ").all(|cond| {
            if let Some(t) = cond.strip_prefix("text ").or_else(|| cond.strip_prefix("not-text ")) {
                let found = self
                    .text(&self.picture(s))
                    .iter()
                    .any(|line| line.to_uppercase().contains(&t.to_uppercase()));
                return found != cond.starts_with("not-text ");
            }
            let v = cond.split_whitespace().collect::<Vec<_>>();
            let [name, op, n] = v.as_slice() else { return false };
            let (Some(a), Ok(b)) = (self.number(s, name), n.parse::<i64>()) else {
                return false;
            };
            match *op {
                "=" | "==" => a == b,
                "!=" => a != b,
                "<" => a < b,
                ">" => a > b,
                "<=" => a <= b,
                ">=" => a >= b,
                _ => false,
            }
        })
    }
}

impl View {
    pub fn diff(&self, next: &Self) -> String {
        let mut delta = Vec::new();
        if self.clock != next.clock {
            delta.push(format!("{} -> {} ms", self.clock, next.clock));
        }
        if self.image != next.image {
            delta.push(format!("picture {} -> {}", self.image, next.image));
        }
        for line in self.text.iter().filter(|t| !next.text.contains(t)) {
            delta.push(format!("- {line}"));
        }
        for line in next.text.iter().filter(|t| !self.text.contains(t)) {
            delta.push(format!("+ {line}"));
        }
        for k in self
            .values
            .keys()
            .chain(next.values.keys().filter(|k| !self.values.contains_key(*k)))
        {
            let value = |view: &View| view.values.get(k).map_or_else(|| "?".into(), i64::to_string);
            if self.values.get(k) != next.values.get(k) {
                delta.push(format!("{k} {} -> {}", value(self), value(next)));
            }
        }
        if delta.is_empty() {
            "unchanged".into()
        } else {
            delta.join(", ")
        }
    }
}
