use crate::mind::{Did, Host, Mind, Need, Value};
use crate::words::{Area, Pick, Word};

const WORDS: [&str; 52] = [
    "r8", "r16", "w8", "w16", "s8", "s16", "bytes", "call", "callFar", "unseen", "fill", "image", "mask", "copy", "grab", "recolour", "line", "palette", "readPalette", "wait", "waitFrame", "key", "keyCode", "clicks",
    "mouse", "placeMouse", "areas", "voice", "level", "instrument", "chipMode", "clock", "mode", "dos", "tickDone", "systemTick", "fileWrite", "fileRead", "tone", "sample", "card", "cardHeard", "page", "inks", "inkPage", "text", "cursor", "cursorRows", "layer", "pointer", "planes", "u16",
];
const PARTS: [&str; 5] = ["am", "level", "attack", "sustain", "wave"];
const MODES: [(f64, f64, f64, u8); 7] = [(320.0, 200.0, 256.0, 0x13), (320.0, 200.0, 16.0, 0x0D), (640.0, 200.0, 16.0, 0x0E), (640.0, 350.0, 16.0, 0x10), (640.0, 480.0, 16.0, 0x12), (320.0, 200.0, 4.0, 4), (640.0, 200.0, 2.0, 6)];
const TEXT_MODES: [(f64, u8); 2] = [(80.0, 3), (40.0, 1)];
const NEAR_THE_LINE: f64 = 1.01;
const POINTER: usize = 256;
const PLANES_A_DOT: u8 = 4;

pub(crate) fn is_word(name: &str) -> bool {
    WORDS.contains(&name) && name != "u16"
}

type Talk = Did<Result<Value, Need>>;

impl Mind {
    fn on(&mut self, host: &mut dyn Host, value: Value) -> Did<u16> {
        match value {
            Value::Undefined | Value::Null => Ok(host.screen().start),
            other => Ok(self.whole(other, "on")? as u16),
        }
    }

    fn there(&self, value: Value) -> Option<Value> {
        (!matches!(value, Value::Undefined | Value::Null)).then_some(value)
    }

    fn area(&mut self, host: &mut dyn Host, of: Value, on: &str, word: &str) -> Did<Area> {
        let on = self.on(host, self.field(of, on))?;
        let screen = host.screen();
        let mut sides = [0; 4];
        for (side, name) in sides.iter_mut().zip(["x", "y", "w", "h"]) {
            *side = self.whole(self.field(of, name), &format!("{word} {name}"))?.clamp(-1 << 24, 1 << 24) as i32;
        }
        if screen.is_text() {
            (sides[0], sides[2]) = (2 * sides[0], 2 * sides[2]);
        }
        let [x, y, w, h] = sides;
        if w < 0 || h < 0 || w > 2 * screen.wide || h > 2 * screen.high {
            return self.error(&format!("{word} size {w} x {h}"));
        }
        Ok(Area { on, x, y, w, h })
    }

    fn cells(&mut self, host: &mut dyn Host, to: Area, char: impl Fn(usize) -> Option<u8>, color: impl Fn(usize) -> Option<u8>) -> Did<Word> {
        let many = (to.w * to.h) as usize / 2;
        let is_whole = (0..many).all(|n| char(n).is_some() && color(n).is_some());
        let there = if is_whole { Ok(vec![0; 2 * many]) } else { host.grab(to) };
        let there = self.did(there)?;
        let px = (0..many).flat_map(|n| [char(n).unwrap_or(there[2 * n]), color(n).unwrap_or(there[2 * n + 1])]).collect();
        Ok(Word::Image { to, px, key: None })
    }

    fn color(&mut self, of: Value) -> Did<u8> {
        Ok(self.whole(self.field(of, "color"), "color")? as u8)
    }

    fn key_color(&self, of: Value) -> Option<u8> {
        self.there(self.field(of, "key")).map(|key| self.number(key)).filter(|key| (0.0..256.0).contains(key) && key.trunc() == *key).map(|key| key as u8)
    }

    fn values(&mut self, of: Value, truths: bool) -> Option<Vec<u8>> {
        if let Some(bytes) = self.bytes_of(of) {
            return Some(bytes.to_vec());
        }
        let items = self.items(of)?;
        Some(items.into_iter().map(|item| if truths { self.truth(item) as u8 } else { self.int(item) as u8 }).collect())
    }

    fn filled(&mut self, of: Value, name: &str, truths: bool, area: &Area, word: &str) -> Did<Vec<u8>> {
        let wanted = (area.w * area.h) as usize;
        let field = self.field(of, name);
        match self.values(field, truths) {
            Some(values) if values.len() == wanted => Ok(values),
            other => {
                let has = other.map_or("undefined".to_string(), |values| values.len().to_string());
                self.error(&format!("{word}: {name} must hold w*h = {wanted} values, has {has}"))
            }
        }
    }

    fn small(&self, of: Value, name: &str) -> Option<u8> {
        match self.field(of, name) {
            Value::Undefined => None,
            value => Some(self.int(value) as u8),
        }
    }

    fn switch(&self, of: Value) -> Option<bool> {
        match self.field(of, "on") {
            Value::Undefined => None,
            value => Some(self.truth(value)),
        }
    }

    fn channel(&mut self, of: Value) -> Did<u8> {
        match self.whole(self.field(of, "voice"), "voice")? {
            voice @ 0..=8 => Ok(voice as u8),
            other => self.error(&format!("voice {other} is not one of 0 to 8")),
        }
    }

    pub(crate) fn talk(&mut self, host: &mut dyn Host, name: u32, given: &[Value]) -> Talk {
        let first = given.first().copied().unwrap_or(Value::Undefined);
        let second = given.get(1).copied().unwrap_or(Value::Undefined);
        let name = self.name_text(name).to_string();
        let word = match name.as_str() {
            "bytes" => {
                let (segment, offset) = (self.whole(first, "segment")? as u16, self.whole(second, "offset")? as u16);
                let count = self.whole(given.get(2).copied().unwrap_or(Value::Undefined), "length")?;
                if !(0..=1 << 24).contains(&count) {
                    return self.error("Invalid typed array length");
                }
                let mut bytes = Vec::with_capacity(count as usize);
                for n in 0..count {
                    let byte = host.read(segment, offset.wrapping_add(n as u16));
                    bytes.push(self.did(byte)?);
                }
                return Ok(Ok(self.make(crate::mind::Thing::Bytes(bytes))));
            }
            "planes" => {
                let (segment, offset) = (self.whole(first, "segment")? as u16, self.whole(second, "offset")? as u16);
                let how = given.get(2).copied().unwrap_or(Value::Undefined);
                let [w, h, row, plane] = ["w", "h", "row", "plane"].map(|name| self.int(self.field(how, name)));
                let planes = self.small(how, "planes").unwrap_or(PLANES_A_DOT);
                let (bits, keep) = (self.small(how, "bits").unwrap_or(1), self.small(how, "keep").unwrap_or(0xFF));
                if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) || !matches!(bits, 1 | 2 | 4) || planes * bits > 8 {
                    return self.error("planes: w, h, row and plane are numbers: the size in dots, the bytes from one row to the next and from one plane to the next; bits of one dot side by side in a byte: 1, 2 or 4");
                }
                let (w, h) = (w as usize, h as usize);
                let mut dots = vec![0; w * h];
                for which in 0..planes as i32 {
                    for (y, dots) in dots.chunks_mut(w).enumerate() {
                        for (n, some) in dots.chunks_mut(8 / bits as usize).enumerate() {
                            let byte = host.read(segment, (offset as i32 + which * plane + y as i32 * row + n as i32) as u16);
                            let byte = self.did(byte)? & keep;
                            some.iter_mut().enumerate().for_each(|(at, dot)| *dot |= (byte >> (8 - bits - bits * at as u8) & ((1 << bits) - 1)) << (which as u8 * bits));
                        }
                    }
                }
                return Ok(Ok(self.make(crate::mind::Thing::Bytes(dots))));
            }
            "call" => return Ok(Err(Need::Call { segment: self.registers[9], offset: self.whole(first, "offset")? as u16, far: false })),
            "callFar" => return Ok(Err(Need::Call { segment: self.int(first) as u16, offset: self.int(second) as u16, far: true })),
            "unseen" => {
                let why = self.there(first).map_or("not in the evidence".to_string(), |why| self.told(why));
                return self.decline(&why);
            }
            "fill" => {
                let to = self.area(host, first, "on", "fill")?;
                if host.screen().is_text() {
                    let (char, color) = (self.small(first, "char"), self.small(first, "color"));
                    self.cells(host, to, |_| char, |_| color)?
                } else {
                    Word::Fill { to, color: self.color(first)? }
                }
            }
            "text" => {
                let (on, chars) = (self.on(host, self.field(first, "on"))?, self.field(first, "chars"));
                if !host.screen().is_text() {
                    return self.error("text: the screen is not one of characters");
                }
                let Some(chars) = self.values(chars, false) else { return self.error("text: chars (a list of character numbers) is missing") };
                let [x, y] = ["x", "y"].map(|name| self.whole(self.field(first, name), &format!("text {name}")));
                let color = self.field(first, "color");
                let colors = self.items(color).map(|items| items.into_iter().map(|one| self.int(one) as u8).collect::<Vec<u8>>());
                let one = if colors.is_none() { self.small(first, "color") } else { None };
                let to = Area { on, x: 2 * x? as i32, y: y? as i32, w: 2 * chars.len() as i32, h: 1 };
                self.cells(host, to, |n| Some(chars[n]), |n| colors.as_ref().map_or(one, |all| all.get(n).copied()))?
            }
            "image" => {
                let to = self.area(host, first, "on", "image")?;
                Word::Image { to, px: self.filled(first, "px", false, &to, "image")?, key: self.key_color(first) }
            }
            "mask" => {
                let to = self.area(host, first, "on", "mask")?;
                let bits = self.filled(first, "bits", true, &to, "mask")?;
                let back = self.there(self.field(first, "back")).map(|back| self.int(back)).filter(|&back| back >= 0).map(|back| back as u8);
                let code = self.there(self.field(first, "code")).map(|code| self.int(code));
                Word::Mask { to, bits, color: self.color(first)?, back, code }
            }
            "copy" => {
                let to = self.area(host, first, "on", "copy")?;
                let from = self.on(host, self.field(first, "from"))?;
                let across = if host.screen().is_text() { 2 } else { 1 };
                let (fx, fy) = (self.whole(self.field(first, "fx"), "fx")? as i32, self.whole(self.field(first, "fy"), "fy")? as i32);
                Word::Copy { from, fx: fx * across, fy, to, key: self.key_color(first) }
            }
            "grab" => {
                let area = self.area(host, first, "on", "grab")?;
                let px = host.grab(area);
                let px = self.did(px)?;
                return Ok(Ok(self.make(crate::mind::Thing::Bytes(px))));
            }
            "layer" => {
                let to = self.area(host, first, "on", "layer")?;
                let bits = self.filled(first, "bits", true, &to, "layer")?;
                let layer = self.whole(self.field(first, "layer"), "layer")?.clamp(0, 7) as u8;
                let there = host.grab(to);
                let mut px = self.did(there)?;
                px.iter_mut().zip(&bits).for_each(|(dot, &bit)| *dot = *dot & !(1 << layer) | ((bit != 0) as u8) << layer);
                Word::Image { to, px, key: None }
            }
            "recolour" => {
                let to = self.area(host, first, "on", "recolour")?;
                let map = self.field(first, "map");
                let mut table = vec![0; 256];
                if let Some(values) = self.values(map, false) {
                    table.iter_mut().zip(values).for_each(|(to, value)| *to = value);
                } else {
                    for (color, to) in table.iter_mut().enumerate() {
                        let value = self.call(host, map, &[Value::Number(color as f64)])?;
                        *to = self.int(value) as u8;
                    }
                }
                if host.screen().is_text() {
                    let there = host.grab(to);
                    let there = self.did(there)?;
                    self.cells(host, to, |n| Some(there[2 * n]), |n| Some(table[there[2 * n + 1] as usize]))?
                } else {
                    Word::Recolour { to, map: table }
                }
            }
            "line" => {
                let on = self.on(host, self.field(first, "on"))?;
                let color = self.color(first)?;
                let mut ends = [0; 4];
                for (end, name) in ends.iter_mut().zip(["x0", "y0", "x1", "y1"]) {
                    *end = self.whole(self.field(first, name), &format!("line {name}"))? as i32;
                }
                let list = self.field(first, "dots");
                let Some(list) = self.items(list) else { return self.error("line: dots (list of [x,y]) missing") };
                let [x0, y0, x1, y1] = ends.map(f64::from);
                let (across, down) = (x1 - x0, y1 - y0);
                let long = Some(across.hypot(down)).filter(|long| *long != 0.0).unwrap_or(1.0);
                let mut dots = Vec::new();
                for dot in list {
                    let dot = self.items(dot).unwrap_or_default();
                    let [x, y] = [0, 1].map(|n| dot.get(n).map_or(f64::NAN, |&one| self.number(one)));
                    if ((x - x0) * down - (y - y0) * across).abs() / long > NEAR_THE_LINE {
                        return self.error(&format!("line: dot {x},{y} is not on the line"));
                    }
                    dots.push((x as i32, y as i32));
                }
                Word::Line { on, ends, color, dots }
            }
            "palette" => {
                let start = self.whole(self.field(first, "first"), "first")? as u8;
                let list = self.field(first, "rgb");
                let Some(items) = self.items(list) else { return self.error("palette: rgb is missing") };
                let mut rgb = Vec::new();
                for item in items {
                    match self.items(item) {
                        Some(inner) => rgb.extend(inner.into_iter().map(|one| self.int(one) as u8 & 63)),
                        None => rgb.push(self.int(item) as u8 & 63),
                    }
                }
                Word::Palette { first: start, rgb }
            }
            "readPalette" => {
                let (start, count) = (self.whole(self.field(first, "first"), "first")?, self.whole(self.field(first, "count"), "count")?);
                let colours = host.colours(start.clamp(0, 255) as usize, count.clamp(0, 256) as usize);
                let colours = self.did(colours)?.into_iter().map(|one| Value::Number(one as f64)).collect();
                return Ok(Ok(self.make(crate::mind::Thing::List(colours))));
            }
            "wait" => {
                let ms = self.number(self.field(first, "ms"));
                if ms.is_nan() || ms < 0.0 {
                    return self.error("wait: ms");
                }
                return Ok(Err(Need::Wait(ms)));
            }
            "waitFrame" => return Ok(Err(Need::WaitFrame)),
            "key" => return Ok(Err(Need::Key)),
            "keyCode" => return Ok(Err(Need::KeyCode)),
            "clicks" => return Ok(Err(Need::Clicks(self.int(first) as u16 & 1))),
            "mouse" => return Ok(Err(Need::Mouse)),
            "placeMouse" => return Ok(Err(Need::PlaceMouse(self.whole(self.field(first, "x"), "x")? as i32, self.whole(self.field(first, "y"), "y")? as i32))),
            "pointer" => {
                let [x, y] = [self.whole(self.field(first, "x"), "x")? as i16, self.whole(self.field(first, "y"), "y")? as i16];
                let dots = self.field(first, "dots");
                let Some(dots) = self.values(dots, false).filter(|dots| dots.len() == POINTER) else { return self.error("pointer: dots must be 16 rows of 16 values: 0 dark, 1 light, 2 see-through, 3 the opposite of what is there") };
                return Ok(Err(Need::Pointer { x, y, dots }));
            }
            "areas" => {
                let mut picks = Vec::new();
                for one in self.items(first).unwrap_or_default() {
                    let [x0, y0, x1, y1, code] = ["x0", "y0", "x1", "y1", "code"].map(|name| self.int(self.field(one, name)));
                    picks.push(Pick { x0, y0, x1, y1, code });
                }
                let done = host.say(Word::Areas(picks));
                self.did(done)?;
                return Ok(Ok(first));
            }
            "voice" => {
                let voice = self.channel(first)?;
                let (low, high) = match self.field(first, "fnum") {
                    Value::Undefined => (self.small(first, "low"), self.small(first, "high")),
                    pitch => {
                        let pitch = self.int(pitch);
                        (Some(pitch as u8), Some((pitch >> 8) as u8))
                    }
                };
                let block = self.int(self.field(first, "block")) as u8;
                Word::Voice { voice, low, high: high.map(|high| (block & 7) << 2 | high & 3), on: self.switch(first) }
            }
            "level" => Word::Level { voice: self.channel(first)?, second: self.same(self.field(first, "op"), Value::Number(2.0)), value: self.int(self.field(first, "value")) as u8 },
            "instrument" => {
                let voice = self.channel(first)?;
                let parts = ["op1", "op2"].map(|name| {
                    let part = self.field(first, name);
                    PARTS.map(|name| self.small(part, name))
                });
                Word::Instrument { voice, parts, connect: self.small(first, "connect") }
            }
            "chipMode" => Word::ChipMode { waves: self.small(first, "waves"), notes: self.small(first, "notes"), rhythm: self.small(first, "rhythm") },
            "tone" => Word::Tone { divisor: self.there(self.field(first, "divisor")).map(|value| self.int(value) as u16), on: self.switch(first) },
            "sample" => Word::Sample(self.whole(self.field(first, "value"), "value")? as u8),
            "card" => {
                let port = self.whole(self.field(first, "port"), "port")? as u16;
                let done = host.say(Word::Card(port));
                self.did(done)?;
                return Ok(Ok(Value::Bool(host.has_card(port))));
            }
            "cardHeard" => {
                let port = self.whole(self.field(first, "port"), "port")? as u16;
                let Some(on) = self.switch(first) else { return self.error("cardHeard: on is missing") };
                Word::CardHeard { port, on }
            }
            "clock" => return Ok(Err(Need::Clock(self.whole(self.field(first, "divisor"), "divisor")? as u16))),
            "mode" => {
                if let Some(number) = self.small(first, "number") {
                    return Ok(Err(Need::Mode(number)));
                }
                let [w, h, columns] = ["w", "h", "columns"].map(|name| self.number(self.field(first, name)));
                let colours = self.there(self.field(first, "colours")).map_or(256.0, |colours| self.number(colours));
                let of_dots = MODES.iter().find(|one| (one.0, one.1, one.2) == (w, h, colours)).map(|one| one.3);
                let Some(number) = of_dots.or_else(|| TEXT_MODES.iter().find(|one| one.0 == columns).map(|one| one.1)) else {
                    return self.error("mode: no such screen; say w, h and colours, or columns, or number");
                };
                return Ok(Err(Need::Mode(number)));
            }
            "page" => return Ok(Err(Need::Page(self.whole(self.field(first, "n"), "page n")? as u8))),
            "cursor" => {
                let page = self.small(first, "page").unwrap_or(0);
                let [x, y] = ["x", "y"].map(|name| self.int(self.field(first, name)) as u8);
                return Ok(Err(Need::Cursor { page, x, y }));
            }
            "cursorRows" => {
                let [from, to] = ["first", "last"].map(|name| self.int(self.field(first, name)) as u8);
                return Ok(Err(Need::CursorRows(from, to)));
            }
            "inks" => {
                let start = self.whole(self.field(first, "first"), "first")?.clamp(0, 15) as u8;
                let to = self.field(first, "to");
                let Some(to) = self.values(to, false) else { return self.error("inks: to (a list of numbers) is missing") };
                Word::Inks { first: start, to }
            }
            "inkPage" => {
                let sixteens = self.there(self.field(first, "sixteens")).map(|on| self.truth(on));
                Word::InkPage { sixteens, page: self.small(first, "page") }
            }
            "dos" => return Ok(Err(Need::Dos)),
            "tickDone" => return Ok(Err(Need::TickDone)),
            "systemTick" => return Ok(Err(Need::SystemTick)),
            "fileWrite" => {
                let Some(bytes) = self.bytes_of(self.field(first, "bytes")).map(<[u8]>::to_vec) else { return self.error("fileWrite: bytes must be a Uint8Array") };
                return Ok(Err(Need::Write { handle: self.whole(self.field(first, "handle"), "handle")? as u16, bytes }));
            }
            "fileRead" => return Ok(Err(Need::Read { handle: self.whole(self.field(first, "handle"), "handle")? as u16, count: self.whole(self.field(first, "count"), "count")? as u16 })),
            other => return self.error(&format!("m.{other} is not a function")),
        };
        let done = host.say(word);
        self.did(done)?;
        Ok(Ok(Value::Undefined))
    }
}
