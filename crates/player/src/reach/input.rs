use super::*;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

#[derive(Clone)]
pub struct Stroke {
    keys: Vec<String>,
    mouse: Option<(usize, usize, Option<usize>)>,
    hold: u64,
    rest: u64,
}

fn number(word: &str) -> Result<u64> {
    word.parse::<u64>()
        .ok()
        .filter(|v| *v <= 30_000 && *v % FRAME_MS == 0)
        .ok_or_else(|| format!("invalid ms {word}"))
}

fn key(word: &str, hold: u64, rest: u64) -> Result<Stroke> {
    let keys = word
        .split('+')
        .map(|k| {
            machine::key_number(k)
                .and_then(machine::key_name)
                .map(String::from)
                .ok_or_else(|| format!("unknown key {k}"))
        })
        .collect::<Result<Vec<_>>>()?;
    if hold == 0 || keys.len() > 5 {
        return Err("bad chord or duration".into());
    }
    Ok(Stroke {
        keys,
        mouse: None,
        hold,
        rest,
    })
}

pub fn parse(words: &str, size: (usize, usize)) -> Result<Vec<Stroke>> {
    let mut result = Vec::new();
    for word in words.to_ascii_lowercase().split_whitespace() {
        let bits = word.split('/').collect::<Vec<_>>();
        match bits.as_slice() {
            ["repeat", count, name, hold, after] => {
                let n = count
                    .parse::<usize>()
                    .ok()
                    .filter(|v| (1..=40).contains(v))
                    .ok_or("repeat count must be 1..40")?;
                let tap = key(name, number(hold)?, number(after)?)?;
                result.extend(std::iter::repeat_n(tap, n));
            }
            ["wait", ms] => result.push(Stroke {
                keys: vec![],
                mouse: None,
                hold: 0,
                rest: number(ms)?,
            }),
            ["text", text]
                if text.len() <= 32 && text.bytes().all(|b| b.is_ascii_alphanumeric()) =>
            {
                for b in text.as_bytes() {
                    result.push(key(&(*b as char).to_string(), 60, 70)?);
                }
            }
            [kind @ ("click" | "rightclick" | "move"), x, y, args @ ..] if args.len() <= 2 => {
                let x = x
                    .parse::<usize>()
                    .ok()
                    .filter(|v| *v < size.0)
                    .ok_or("mouse x outside image")?;
                let y = y
                    .parse::<usize>()
                    .ok()
                    .filter(|v| *v < size.1)
                    .ok_or("mouse y outside image")?;
                let button = match *kind {
                    "click" => Some(0),
                    "rightclick" => Some(1),
                    _ => None,
                };
                result.push(Stroke {
                    keys: vec![],
                    mouse: Some((x, y, button)),
                    hold: args.first().map_or(Ok(100), |v| number(v))?.max(FRAME_MS),
                    rest: args.get(1).map_or(Ok(180), |v| number(v))?,
                });
            }
            [k, args @ ..] if args.len() <= 2 => result.push(key(
                k,
                args.first().map_or(Ok(80), |v| number(v))?,
                args.get(1).map_or(Ok(150), |v| number(v))?,
            )?),
            _ => return Err(format!("bad input {word}")),
        }
    }
    if result.len() > 80
        || words.split_whitespace().count() > 40
        || !(1..=30_000).contains(&duration(&result))
    {
        return Err("empty or too long".into());
    }
    Ok(result)
}

fn duration(list: &[Stroke]) -> u64 {
    list.iter().map(|s| s.hold + s.rest).sum()
}

pub fn random(mut seed: u64, mut ms: u64) -> Result<Vec<Stroke>> {
    let mut result = Vec::new();
    while ms > 0 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let k =
            machine::key_name(1 + seed as usize % (machine::KEY_COUNT - 1)).ok_or("no such key")?;
        let len = ms.min(350);
        let hold = len.min(100);
        result.push(key(k, hold, len - hold)?);
        ms -= len;
    }
    Ok(result)
}

pub fn script(steps: &[Step]) -> Result<String> {
    let mut out = String::new();
    let mut at = 0;
    for step in steps {
        for k in parse(&step.play, (usize::MAX, usize::MAX))? {
            if k.mouse.is_some() {
                return Err("a mouse play needs the reach reader".into());
            }
            for key in k.keys {
                out.push_str(&format!("+{at} press {key} {}\n", k.hold));
                at = 0;
            }
            at += k.hold + k.rest;
        }
    }
    out.push_str(&format!("+{} mark end\n", at));
    Ok(out)
}

pub fn screen(s: &Session) -> Picture {
    let (width, height, pixels) = s.machine.picture();
    Picture {
        width,
        height,
        pixels: pixels.to_vec(),
    }
}

pub fn shape(s: &Session) -> (usize, usize) {
    let (w, h, _) = s.machine.picture();
    (w, h)
}

pub fn grid(pics: &[Picture], columns: usize) -> Picture {
    let (w, h) = (320, 200);
    let width = w * columns;
    let height = h * pics.len().div_ceil(columns);
    let mut pixels = vec![0; width * height];
    for (i, p) in pics.iter().enumerate() {
        if p.pixels.is_empty() {
            continue;
        }
        let at = (i / columns) * width * h + (i % columns) * w;
        for y in 0..h {
            for x in 0..w {
                pixels[at + y * width + x] =
                    p.pixels[(y * p.height / h) * p.width + x * p.width / w];
            }
        }
    }
    Picture {
        width,
        height,
        pixels,
    }
}

pub struct Run {
    pub s: Session,
    pub start: u64,
    pub screens: HashSet<u64>,
    pub pictures: Vec<Picture>,
    mouse: Option<(i32, i32)>,
    pub snapshot: Option<(u64, PathBuf)>,
}

impl Run {
    pub fn cold(game: &Game) -> Result<Self> {
        Self::boot(game, None)
    }

    pub fn boot(game: &Game, core: Option<PathBuf>) -> Result<Self> {
        let mut s = game.start_with(&game::With {
            core,
            bare: true,
            ..Default::default()
        })?;
        s.run_up(60_000)?;
        if !s.is_untouched() {
            return Err("changes active".into());
        }
        Ok(Self {
            start: s.clock(),
            s,
            screens: HashSet::new(),
            pictures: Vec::new(),
            mouse: None,
            snapshot: None,
        })
    }

    pub fn apply(&mut self, plan: &[Stroke], capture: bool) -> Result<String> {
        let mut prints = Vec::new();
        self.pictures.clear();
        let duration = duration(plan);
        let samples = if duration <= 1_000 {
            (duration / FRAME_MS).saturating_sub(1).min(9)
        } else {
            6
        };
        let start = self.s.clock();
        let (w, h) = shape(&self.s);
        for k in plan {
            let point = if let Some((x, y, button)) = k.mouse {
                let (a, b) = self.s.layout().game;
                let x = (x * a / w.max(1)) as i32;
                let y = (y * b / h.max(1)) as i32;
                let (ox, oy) = self.mouse.unwrap_or(((a / 2) as i32, (b / 2) as i32));
                self.s.mouse(x, y, x - ox, y - oy);
                self.mouse = Some((x, y));
                button.map(|n| (x, y, n))
            } else {
                None
            };
            for (down, ms) in [(true, k.hold), (false, k.rest)] {
                for key in &k.keys {
                    self.s.key(key, down, false);
                }
                if let Some((x, y, n)) = point {
                    self.s.click(x, y, n, down);
                }
                for _ in 0..ms / FRAME_MS {
                    self.s.advance()?;
                    if let Some((at, path)) = &self.snapshot {
                        if self.s.clock() == *at {
                            game::keep_picture(&path.with_extension("png"), &screen(&self.s))?;
                            game::write(
                                &path.with_extension("moment"),
                                &self.s.save()?.to_bytes(),
                            )?;
                        }
                    }
                    let (w, h, p) = self.s.machine.picture();
                    let digest = crate::observe::pixels(w, h, p);
                    self.screens.insert(digest);
                    prints.extend_from_slice(&digest.to_le_bytes());
                    let mut sound = DefaultHasher::new();
                    self.s.sound().hash(&mut sound);
                    prints.extend_from_slice(&sound.finish().to_le_bytes());
                    if capture
                        && (self.pictures.len() as u64) < samples
                        && (self.s.clock() - start) * (samples + 1)
                            >= (self.pictures.len() as u64 + 1) * duration
                    {
                        self.pictures.push(screen(&self.s));
                    }
                }
            }
        }
        if !self.s.is_untouched() || self.s.clock() - start != duration {
            return Err("changed game or wrong elapsed time".into());
        }
        Ok(machine::sha256::hex(&prints))
    }

    pub fn perform(&mut self, play: &str, capture: bool) -> Result<Step> {
        let plan = parse(play, shape(&self.s))?;
        let digest = self.apply(&plan, capture)?;
        Ok(Step {
            play: play.into(),
            at: self.s.clock(),
            digest,
        })
    }

    pub fn terminal(&self) -> String {
        [machine::RAM, machine::VIDEO, machine::DISK]
            .iter()
            .map(|a| machine::sha256::hex(self.s.machine.memory(a)))
            .collect::<Vec<_>>()
            .join("/")
    }
}
