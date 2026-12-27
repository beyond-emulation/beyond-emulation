use game::{read, write, Game};
use serde::Deserialize;
use session::{Canvas, Layout, Picture};
use std::cell::Cell;
use std::path::{Component, Path};

struct Image {
    w: usize,
    h: usize,
    pixels: Vec<u32>,
}

pub fn read_art(game: &Game, name: &str) -> Result<Picture, String> {
    let Image { w, h, pixels } = Image::read(game, name)?;
    Ok(Picture { width: w, height: h, pixels })
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Image {
    fn read(game: &Game, name: &str) -> Result<Self, String> {
        if !Path::new(name).components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(format!("invalid art path {name}"));
        }
        let data = read(&game.path("art").join(name))?;
        let mut decoder = png::Decoder::new(&data[..]);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(error)?;
        let mut bytes = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut bytes).map_err(error)?;
        let pixels = bytes[..info.buffer_size()]
            .chunks_exact(info.color_type.samples())
            .map(|p| {
                let (c, a) = match p {
                    [v] => ([*v; 3], 255),
                    [v, a] => ([*v; 3], *a),
                    [r, g, b] => ([*r, *g, *b], 255),
                    [r, g, b, a] => ([*r, *g, *b], *a),
                    _ => unreachable!(),
                };
                u32::from_be_bytes([a, c[0], c[1], c[2]])
            })
            .collect();
        Ok(Self { w: info.width as usize, h: info.height as usize, pixels })
    }

    fn sample(&self, x: usize, y: usize, width: usize, height: usize, from: (usize, usize), size: (usize, usize)) -> u32 {
        let span = |n: usize, output: usize, start: usize, len: usize| {
            let a = n * len / output;
            start + a..start + ((n + 1) * len / output).max(a + 1)
        };
        let mut sums = [0u64; 4];
        let mut count = 0;
        for sy in span(y, height, from.1, size.1) {
            for sx in span(x, width, from.0, size.0) {
                let [a, r, g, b] = self.pixels[sy * self.w + sx].to_be_bytes().map(u64::from);
                count += 1;
                sums[0] += a;
                sums[1] += r * a;
                sums[2] += g * a;
                sums[3] += b * a;
            }
        }
        let [a, r, g, b] = sums;
        if a == 0 {
            0
        } else {
            u32::from_be_bytes([(a / count) as u8, (r / a) as u8, (g / a) as u8, (b / a) as u8])
        }
    }
}

pub fn upright(c: &Canvas) -> ((usize, usize), usize, usize) {
    let Layout { scale, game: (wide, high), top, .. } = c.layout;
    let lines = (high * 8 / (wide * 5).max(1)).max(1);
    ((scale.0, scale.1 * lines), top / lines, (top + high) / lines)
}

fn blend(out: &mut u32, ink: u32) {
    let a = ink >> 24;
    let channel = |shift: u32| ((((ink >> shift) & 255) * a + ((*out >> shift) & 255) * (255 - a) + 127) / 255) << shift;
    *out = 0xff000000 | channel(16) | channel(8) | channel(0);
}

pub struct Art {
    original: Image,
    new: Image,
    pattern: Vec<(usize, usize, u32)>,
    tolerance: u8,
    misses: usize,
    pub hits: Cell<usize>,
}

impl Art {
    pub fn load(game: &Game, original: &str, new: &str, tolerance: u8, misses: usize) -> Result<Self, String> {
        let original = Image::read(game, original)?;
        let new = Image::read(game, new)?;
        let mut pattern: Vec<_> = original
            .pixels
            .iter()
            .enumerate()
            .filter(|(_, p)| **p >> 24 != 0)
            .map(|(i, &p)| (i % original.w, i / original.w, p))
            .collect();
        if pattern.len() <= misses {
            return Err("picture has too few opaque dots for that many misses".into());
        }
        pattern.sort_by_key(|&(_, _, rgb)| {
            let [_, r, g, b] = rgb.to_be_bytes();
            std::cmp::Reverse(r.max(g).max(b) - r.min(g).min(b))
        });
        Ok(Self { original, new, pattern, tolerance, misses, hits: Cell::new(0) })
    }

    fn same(&self, a: u32, b: u32) -> bool {
        [0, 8, 16].into_iter().all(|shift| ((a >> shift) as u8).abs_diff((b >> shift) as u8) <= self.tolerance)
    }

    pub fn draw(&self, c: &mut Canvas) {
        self.hits.set(0);
        let (w, h) = c.layout.game;
        let (ow, oh) = (self.original.w, self.original.h);
        if ow > w || oh > h {
            return;
        }
        let (sx, sy) = c.layout.scale;
        for y in 0..=h - oh {
            'scan: for x in 0..=w - ow {
                let mut misses = 0;
                for &(dx, dy, color) in &self.pattern {
                    if !self.same(c.dots[(y + dy) * w + x + dx], color) {
                        misses += 1;
                        if misses > self.misses {
                            continue 'scan;
                        }
                    }
                }
                self.hits.set(self.hits.get() + 1);
                let dest = (y + c.layout.top) * sy * c.width + (x + c.layout.left) * sx;
                for v in 0..oh * sy {
                    for u in 0..ow * sx {
                        let old = self.original.pixels[v / sy * ow + u / sx];
                        if old >> 24 == 0 || !self.same(c.dots[(y + v / sy) * w + x + u / sx], old) {
                            continue;
                        }
                        let color = self.new.sample(u, v, ow * sx, oh * sy, (0, 0), (self.new.w, self.new.h));
                        blend(&mut c.pixels[dest + v * c.width + u], color);
                    }
                }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    font: String,
    grid: [usize; 2],
    first: u32,
    pub letter: [usize; 2],
    pub advance: usize,
    line: usize,
    pad: usize,
    rule: usize,
    ink: u32,
    pub accent: u32,
    pub paper: u32,
    heading: u32,
    wide: Option<usize>,
}

pub struct Font {
    pub theme: Theme,
    sheet: Image,
    cell: (usize, usize),
    opaque: bool,
}

impl Font {
    pub fn load(game: &Game, theme: Theme) -> Result<Self, String> {
        let sheet = Image::read(game, &theme.font)?;
        let [cols, rows] = theme.grid;
        if cols == 0
            || rows == 0
            || sheet.w % cols != 0
            || sheet.h % rows != 0
            || theme.advance == 0
            || theme.line == 0
            || theme.letter.contains(&0)
        {
            return Err("invalid font grid or text spacing".into());
        }
        let cell = (sheet.w / cols, sheet.h / rows);
        let opaque = sheet.pixels.iter().all(|p| p >> 24 == 255);
        Ok(Self { theme, sheet, cell, opaque })
    }

    pub fn letters(&self, wide: usize) -> usize {
        let t = &self.theme;
        (wide + t.advance).saturating_sub(2 * t.pad + t.letter[0]) / t.advance
    }

    pub fn fits(&self, line: &str) -> Result<(), String> {
        let Some(wide) = self.theme.wide else { return Ok(()) };
        let most = self.letters(wide);
        let long = line.chars().count();
        if long > most { Err(format!("a line of the list holds {most} letters, this one has {long}: {line}")) } else { Ok(()) }
    }

    pub fn glyph(&self, c: &mut Canvas, (sx, sy): (usize, usize), x: usize, y: usize, ch: char, ink: u32) {
        let t = &self.theme;
        let Some(i) = (ch as u32).checked_sub(t.first).map(|i| i as usize) else { return };
        if i >= t.grid[0] * t.grid[1] {
            return;
        }
        let from = (i % t.grid[0] * self.cell.0, i / t.grid[0] * self.cell.1);
        let (w, h) = (t.letter[0] * sx, t.letter[1] * sy);
        for v in 0..h {
            for u in 0..w {
                let px = self.sheet.sample(u, v, w, h, from, self.cell);
                let a = if self.opaque { px & 255 } else { px >> 24 };
                blend(&mut c.pixels[(y * sy + v) * c.width + x * sx + u], (a << 24) | ink);
            }
        }
    }

    pub fn note(&self, c: &mut Canvas, text: &str) -> Option<[[i32; 2]; 2]> {
        let t = &self.theme;
        let (scale, top, bottom) = upright(c);
        let (sx, sy) = scale;
        let lines: Vec<_> = text.lines().collect();
        let longest = lines.iter().map(|line| line.chars().count()).max().unwrap_or(0);
        let (wide, high) = (longest * t.advance + 2 * t.pad, t.letter[1] + lines.len().saturating_sub(1) * t.line + 2 * t.pad);
        let (x, y) = (c.layout.left + c.layout.game.0.saturating_sub(wide) / 2, top + t.pad);
        if wide > c.layout.game.0 || y + high > bottom {
            return None;
        }
        for v in y * sy..(y + high) * sy {
            c.pixels[v * c.width + x * sx..v * c.width + (x + wide) * sx].fill(0xff000000 | t.paper);
        }
        for (row, line) in lines.iter().enumerate() {
            let left = x + (wide - line.chars().count() * t.advance) / 2;
            for (n, ch) in line.chars().enumerate().filter(|(_, ch)| *ch != ' ') {
                self.glyph(c, scale, left + n * t.advance, y + t.pad + row * t.line, ch, t.accent);
            }
        }
        let (across, along) = (x - c.layout.left, y - top);
        Some([[across, across + wide - 1], [along, along + high - 1]].map(|side| side.map(|dot| dot as i32)))
    }

    pub fn page(&self, c: &mut Canvas, x: usize, width: usize, title: &str, lines: impl Iterator<Item = String>) {
        let t = &self.theme;
        let (scale, top, bottom) = upright(c);
        let (sx, sy) = scale;
        let head = top + t.pad + t.line;
        for y in top..bottom {
            let color = if y < head {
                t.heading
            } else if y < head + t.rule || y + t.rule >= bottom {
                t.accent
            } else {
                t.paper
            };
            for v in y * sy..(y + 1) * sy {
                c.pixels[v * c.width + x * sx..v * c.width + (x + width) * sx].fill(0xff000000 | color);
            }
        }
        let mut y = top + t.pad;
        let left = x + t.pad;
        let right = (x + width).saturating_sub(t.pad);
        for (n, line) in std::iter::once(title.to_string()).chain(lines).enumerate() {
            let mut col = left;
            let ink = if n == 0 || line.starts_with('>') { t.accent } else { t.ink };
            for ch in line.strip_prefix('>').unwrap_or(&line).chars() {
                if col + t.letter[0] > right {
                    col = left;
                    y += t.line;
                }
                if y + t.letter[1] > bottom || col + t.letter[0] > right {
                    return;
                }
                if ch != ' ' {
                    self.glyph(c, scale, col, y, ch, ink);
                }
                col += t.advance;
            }
            y += t.line;
            if n == 0 {
                y += t.pad + t.rule;
            }
        }
    }
}

pub fn save(picture: &Picture, path: &Path) -> Result<(), String> {
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, picture.width as u32, picture.height as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let data: Vec<_> = picture
        .pixels
        .iter()
        .flat_map(|p| {
            let [_, r, g, b] = p.to_be_bytes();
            [r, g, b]
        })
        .collect();
    {
        let mut w = enc.write_header().map_err(error)?;
        w.write_image_data(&data).map_err(error)?;
    }
    write(path, &bytes)
}
